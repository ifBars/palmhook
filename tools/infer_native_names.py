"""Infer names for natives the Xbox 1.0.2.1 scripts call only by hash.

The executable lays out native wrappers alphabetically by their real names
within each source file. An unnamed wrapper's name therefore sorts between its
nearest officially named neighbours (names without a leading underscore;
community names are guesses and say nothing about order). That alone proves
the name starts with the neighbours' common prefix, such as `GET_PED_`.

A full name is proposed only when exactly one RDR2 native (a) has an official
name not already used in this build, (b) sorts inside the window, (c) belongs
to the namespace of the window's source file, (d) fits the wrapper's argument
and result cells, (e) matches how the wrapper reads each cell (float loads,
bool tests, 8-byte pointer loads, 16-byte handle and vector loads), and (f)
matches what the scripts pass in each cell (addresses only to pointers, no
small integer literals to strings or handles), and no other wrapper gets the
same name. `--holdout` hides a share of known names and reports how often
the method recovers them.

Reads the executable, the private native index and decompiled scripts; writes
only names, prefixes and hashes.

With `--gta5 <natives.json>`, GTA V names are candidates too. Each name carries its source (in both
databases, RDR2 only, GTA V only), `--holdout` reports accuracy per source, and `--sources` picks which
sources may name a native.

usage: python -I infer_native_names.py <exe> <index.json> <scripts dir> <rdr3 natives.json> <out.json>
       python -I infer_native_names.py <exe> <index.json> <scripts dir> <rdr3 natives.json> --holdout 0.2 [--seeds 8]
       [--gta5 <gta5 natives.json>] [--sources both,rdr,gta]
"""
import argparse
import bisect
import collections
import json
import math
import os
import random
import re
import sys

import pefile
from capstone import CS_ARCH_X86, CS_MODE_64, Cs
from capstone.x86 import X86_OP_MEM, X86_OP_REG

HANDLE = {"Ped", "Entity", "Vehicle", "Object", "PersChar", "Pickup", "Train"}
MIN_P = 0.02  # a read or token class rarer than this for a cell type rules a candidate out
NAME_SOURCE = "inference from wrapper order, argument reads and script calls (probable)"
PREFIX_SOURCE = "wrapper order (the name sorts between two named neighbours)"


# --- what each wrapper reads -------------------------------------------------

GPR = {}
for _r in ("ax", "cx", "dx", "bx", "sp", "bp", "si", "di"):
    for _n in (f"r{_r}", f"e{_r}", _r):
        GPR[_n] = f"r{_r}"
for _i in range(8, 16):
    for _n in (f"r{_i}", f"r{_i}d", f"r{_i}w", f"r{_i}b"):
        GPR[_n] = f"r{_i}"


def wrapper_reads(exe, index):
    """Per wrapper: (offset, size, class) of each access through the argument pointer."""
    pe = pefile.PE(exe, fast_load=True)
    pe.parse_data_directories(directories=[pefile.DIRECTORY_ENTRY["IMAGE_DIRECTORY_ENTRY_EXCEPTION"]])
    image = pe.get_memory_mapped_image()
    ends = {f.struct.BeginAddress: f.struct.EndAddress for f in pe.DIRECTORY_ENTRY_EXCEPTION}
    md = Cs(CS_ARCH_X86, CS_MODE_64)
    md.detail = True
    out = {}
    for name, e in index.items():
        rva = int(e["rva"], 16)
        ctx, args, reads = {"rcx"}, set(), []
        for insn in md.disasm(image[rva:min(ends.get(rva, rva + 0x200), rva + 0x400)], rva):
            if insn.mnemonic in ("ret", "int3"):
                break
            ops = insn.operands
            dest = ops[0] if ops and ops[0].type == X86_OP_REG else None
            dest_name = insn.reg_name(dest.reg) if dest else ""
            dest_reg = GPR.get(dest_name)
            for o in (o for o in ops if o.type == X86_OP_MEM):
                base = GPR.get(insn.reg_name(o.mem.base)) if o.mem.base else None
                if base in args and o.mem.index == 0 and 0 <= o.mem.disp < 0x100:
                    if dest_name.startswith(("xmm", "ymm")):
                        cls = "xf" if insn.mnemonic in ("vmovss", "movss", "vcvtss2sd", "vucomiss", "vcomiss") else "xv"
                    else:
                        cls = "gcmp" if insn.mnemonic in ("cmp", "test") and o.size == 4 else "g"
                    reads.append((o.mem.disp, o.size, cls))
            if insn.mnemonic == "mov" and dest_reg and len(ops) == 2:
                src = ops[1]
                if src.type == X86_OP_REG and GPR.get(insn.reg_name(src.reg)) in ctx:
                    ctx.add(dest_reg)
                    args.discard(dest_reg)
                    continue
                if (src.type == X86_OP_MEM and src.mem.base and GPR.get(insn.reg_name(src.mem.base)) in ctx
                        and src.mem.disp == 0 and src.mem.index == 0 and src.size == 8):
                    args.add(dest_reg)
                    ctx.discard(dest_reg)
                    continue
            if insn.mnemonic == "call":
                for r in ("rax", "rcx", "rdx", "r8", "r9", "r10", "r11"):
                    ctx.discard(r)
                    args.discard(r)
                continue
            if dest_reg and insn.mnemonic not in ("cmp", "test", "push"):
                ctx.discard(dest_reg)
                args.discard(dest_reg)
        out[name] = reads
    return out


def observed(reads, cells):
    """One class per cell: F float, B bool test, I 4-byte, P 8-byte, W/w a 16-byte pair, b byte, ? unread."""
    out = ["?"] * cells
    for off, size, cls in sorted(reads, key=lambda r: (r[0], -r[1])):
        c = off // 8
        if c >= cells or off % 8:
            continue
        if size == 16 and c + 1 < cells:
            out[c], out[c + 1] = "W", "w"
        elif size > 16 or out[c] != "?":
            continue
        elif size == 8:
            out[c] = "P"
        elif size == 4:
            out[c] = {"xf": "F", "gcmp": "B"}.get(cls, "I")
        elif size == 1:
            out[c] = "b"
    return out


# --- what the scripts pass ---------------------------------------------------

CALL = re.compile(r"\b(_0x[0-9A-F]{16}|[A-Z_][A-Z0-9_]{2,})\(")
FLOAT = re.compile(r"-?\d+\.\d+(e-?\d+)?f$")
INT = re.compile(r"-?\d+$")
HEX = re.compile(r"-?0x[0-9A-Fa-f]+U?L?$")


def split_args(text, start):
    depth, args, cur, i = 0, [], [], start
    while i < len(text):
        c = text[i]
        if c in "([{":
            depth += 1
        elif c in ")]}":
            if depth == 0:
                args.append("".join(cur).strip())
                return args
            depth -= 1
        elif c == "," and depth == 0:
            args.append("".join(cur).strip())
            cur = []
            i += 1
            continue
        elif c == '"':
            j = text.find('"', i + 1)
            cur.append(text[i:j + 1])
            i = j + 1
            continue
        cur.append(c)
        i += 1
    return None


def token_class(tok):
    """A address, T string constant, F float, Z zero, S small int, H large literal, V other."""
    if tok.startswith(("Vm.Address", "byte_offset")):
        return "A"
    if tok.startswith(("Vm.StringConstant", '"')):
        return "T"
    if FLOAT.match(tok):
        return "Z" if float(tok[:-1]) == 0 else "F"
    if INT.match(tok):
        v = int(tok)
        return "Z" if v == 0 else "S" if -1000 < v < 1000 else "H"
    if HEX.match(tok):
        if tok.startswith("-"):
            return "S"
        v = int(tok.rstrip("UL"), 16)
        return "Z" if v == 0 else "S" if v < 1000 else "H"
    return "V"


def script_args(scripts, index):
    """Per native: one Counter of token classes per argument cell."""
    out = {}
    for fn in sorted(os.listdir(scripts)):
        if not fn.endswith(".cs"):
            continue
        text = open(os.path.join(scripts, fn), encoding="utf-8", errors="replace").read()
        for m in CALL.finditer(text):
            name = m.group(1)
            if name not in index or "VmValue" in text[m.end():text.find("\n", m.end())]:
                continue
            args = split_args(text, m.end())
            if args is None:
                continue
            args = [a for a in args if a]
            if len(args) != index[name]["cells"]:
                continue
            cells = out.setdefault(name, [collections.Counter() for _ in args])
            for c, tok in enumerate(args):
                cells[c][token_class(tok)] += 1
    return out


# --- signatures ---------------------------------------------------------------

def expected(params, cells):
    """Per-cell type names for each layout of `params` that fills `cells`."""
    out = []

    def go(i, acc):
        if len(acc) > cells:
            return
        if i == len(params):
            if len(acc) == cells:
                out.append(acc)
            return
        t = params[i]["type"]
        if t.endswith("*"):
            return go(i + 1, acc + ["str" if "char" in t else "ptr"])
        if t == "Vector3":
            return go(i + 1, acc + ["vec", "vec2"])
        if t in HANDLE:
            return go(i + 1, acc + ["handle", "handle2"])
        if t == "float" and i + 2 < len(params) and all(params[j]["type"] == "float" for j in (i + 1, i + 2)):
            go(i + 3, acc + ["vec", "vec2"])
        go(i + 1, acc + [{"float": "float", "BOOL": "bool", "Hash": "hash"}.get(t, "int")])

    go(0, [])
    return out


def result_cells(return_type):
    return 0 if return_type == "void" else 2 if return_type in ("Vector3", *HANDLE) else 1


def official(name):
    return not name.startswith("_")


def key(name):
    return name.lstrip("_")


class Inference:
    def __init__(self, index, db, reads, args):
        """`db`: name -> (namespace, entry, source), source "both", "rdr" or "gta"."""
        self.index, self.db, self.reads, self.args = index, db, reads, args

    def models(self, hidden):
        """P(read class | type) and P(token class | type), from named natives with one layout."""
        reads_m = collections.defaultdict(collections.Counter)
        tokens_m = collections.defaultdict(collections.Counter)
        for n, e in self.index.items():
            if n.startswith("_0x") or n in hidden or n not in self.db:
                continue
            lays = expected(self.db[n][1]["params"], e["cells"])
            if len(lays) != 1:
                continue
            for t, o in zip(lays[0], observed(self.reads[n], e["cells"])):
                reads_m[t][o] += 1
            for t, counts in zip(lays[0], self.args.get(n, [])):
                total = sum(counts.values())
                for c, k in counts.items():
                    tokens_m[t][c] += k / total
        norm = lambda m: {t: {c: k / sum(cs.values()) for c, k in cs.items()} for t, cs in m.items()}  # noqa: E731
        return norm(reads_m), norm(tokens_m)

    def score(self, v, e, obs, calls, reads_m, tokens_m):
        if result_cells(v["return_type"]) != e["ret"]:
            return None
        best = None
        for lay in expected(v["params"], e["cells"]):
            total, ok = 0.0, True
            for t, o in zip(lay, obs):
                p = reads_m.get(t, {}).get(o, 0.0)
                if o != "?" and p < MIN_P:
                    ok = False
                    break
                total += math.log(max(p, MIN_P))
            for t, counts in zip(lay, calls or []) if ok else ():
                n = sum(counts.values())
                for c, k in counts.items():
                    p = tokens_m.get(t, {}).get(c, 0.0)
                    if k / n >= 0.5 and p < MIN_P:
                        ok = False
                    total += k / n * math.log(max(p, MIN_P))
            if ok:
                best = total if best is None else max(best, total)
        return best

    def solve(self, hidden=frozenset(), sources=("both", "rdr")):
        """{native: {"window": (lo, hi), "candidates": [(name, namespace, score)]}} for every
        wrapper whose name is unknown (hash-only, or hidden) and lies between two anchors."""
        reads_m, tokens_m = self.models(hidden)
        used = {key(n) for n in self.index if official(n) and n not in hidden}
        seq = sorted((int(e["rva"], 16), n) for n, e in self.index.items())
        runs, cur, last = [], [], None
        for rva, n in seq:
            anchor = official(n) and n not in hidden
            if anchor:
                if last is not None and key(n) < last:
                    runs.append(cur)
                    cur = []
                last = key(n)
            cur.append((n, anchor))
        runs.append(cur)
        by_key = sorted((key(n), n, ns, v, src) for n, (ns, v, src) in self.db.items()
                        if official(n) and key(n) not in used and src in sources)
        keys = [k for k, *_ in by_key]
        out = {}
        for run in runs:
            anchors = [(i, n) for i, (n, a) in enumerate(run) if a]
            spaces = {self.db[n][0] for _, n in anchors if n in self.db}
            for i, (n, anchor) in enumerate(run):
                if anchor or not (n.startswith("_0x") or n in hidden):
                    continue
                lo = next((a for j, a in reversed(anchors) if j < i), None)
                hi = next((a for j, a in anchors if j > i), None)
                if lo is None or hi is None:
                    continue
                e = self.index[n]
                obs = observed(self.reads[n], e["cells"])
                cands = []
                for k, name, ns, v, src in by_key[bisect.bisect_right(keys, key(lo)):bisect.bisect_left(keys, key(hi))]:
                    if spaces and ns not in spaces:
                        continue
                    sc = self.score(v, e, obs, self.args.get(n), reads_m, tokens_m)
                    if sc is not None:
                        cands.append((name, ns, sc, src))
                out[n] = {"window": (lo, hi), "candidates": sorted(cands, key=lambda c: -c[2])}
        return out


def load_names(path):
    """name -> (namespace, entry) from an alloc8or-format natives.json."""
    out = {}
    for ns, items in json.load(open(path, encoding="utf-8")).items():
        for v in items.values():
            out.setdefault(v["name"], (ns, v))
    return out


def accepted(results):
    """Single candidates no other wrapper also gets."""
    picks = {n: r["candidates"][0][0] for n, r in results.items() if len(r["candidates"]) == 1}
    twice = collections.Counter(picks.values())
    return {n: c for n, c in picks.items() if twice[c] == 1}


def prefix(lo, hi):
    a, b = key(lo), key(hi)
    i = 0
    while i < min(len(a), len(b)) and a[i] == b[i]:
        i += 1
    p = a[:i]
    return p[:p.rfind("_") + 1]


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("exe")
    ap.add_argument("index")
    ap.add_argument("scripts")
    ap.add_argument("rdr3")
    ap.add_argument("out", nargs="?")
    ap.add_argument("--holdout", type=float)
    ap.add_argument("--seeds", type=int, default=8)
    ap.add_argument("--gta5")
    ap.add_argument("--sources", default="both,rdr")
    args = ap.parse_args()
    sources = tuple(args.sources.split(","))
    index = json.load(open(args.index, encoding="utf-8"))
    rdr, gta = load_names(args.rdr3), (load_names(args.gta5) if args.gta5 else {})
    db = {}
    for name, (ns, v) in rdr.items():
        db[name] = (ns, v, "both" if name in gta else "rdr")
    for name, (ns, v) in gta.items():
        db.setdefault(name, (ns, v, "gta"))
    inf = Inference(index, db, wrapper_reads(args.exe, index), script_args(args.scripts, index))

    if args.holdout:
        pool = sorted(n for n in index if official(n) and n in db)
        found, right = collections.Counter(), collections.Counter()
        for seed in range(1, args.seeds + 1):
            shuffled = pool[:]
            random.Random(seed).shuffle(shuffled)
            hidden = frozenset(shuffled[: int(len(shuffled) * args.holdout)])
            picks = accepted(inf.solve(hidden, sources))
            for n in hidden & picks.keys():
                src = db[picks[n]][2]
                found[src] += 1
                right[src] += key(picks[n]) == key(n)
        total, ok = sum(found.values()), sum(right.values())
        detail = ", ".join(f"{s}: {right[s]}/{found[s]}" for s in sorted(found))
        print(f"holdout {args.holdout:.0%} x {args.seeds}: {total} names proposed, {ok} right ({ok / max(total, 1):.1%}); {detail}")
        return

    results = inf.solve(sources=sources)
    picks = accepted(results)
    names, prefixes, windows = {}, {}, {}
    for n, r in sorted(results.items()):
        if not n.startswith("_0x"):
            continue
        h = "0x" + index[n]["hash"].upper().removeprefix("0X")
        if n in picks:
            names[h] = {"name": picks[n], "source": NAME_SOURCE}
        p = prefix(*r["window"])
        if p:
            prefixes[h] = {"prefix": p, "source": PREFIX_SOURCE}
        windows[h] = list(r["window"])
    doc = {
        "$comment": "Names for natives the scripts only call by hash. Key: the 64-bit hash. Add an entry only with "
                    "evidence; the explorer shows the source. Generated by tools/infer_native_names.py, which also "
                    "reports its accuracy on known names with --holdout.",
        "names": names,
        "prefixes": prefixes,
        # The nearest officially named wrappers before and after: the real name sorts between them.
        "windows": windows,
    }
    if args.out:
        with open(args.out, "w", encoding="utf-8", newline="\n") as f:
            json.dump(doc, f, indent=1, sort_keys=False)
            f.write("\n")
    print(f"{len(names)} names, {len(prefixes)} prefixes, {len(windows)} windows for {sum(n.startswith('_0x') for n in index)} hash-only natives")


if __name__ == "__main__":
    main()
