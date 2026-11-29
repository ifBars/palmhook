"""Generate SDK entries for named natives the scripts call, typed from the RDR2 and GTA V native databases.

The Xbox 1.0.2.1 scripts' native names follow RDR2's and GTA V's naming, but the hashes differ, so a
native is matched by name. Its parameter types are fitted to the cells the scripts pass in this build
(entity handles and packed x,y,z vectors take two cells, other scalars one, a pointer one); only
natives with exactly one layout that fits, no string or struct (`Any*`) pointers, and a matching
result size are written.

Typed pointers become pointer outputs (`-> Boolean + [Hash]` in the catalog, `Out(slot, cells)` in
the layout), except the handle a DELETE_*, REMOVE_BLIP, *_AS_NO_LONGER_NEEDED or
CLEAR_SEQUENCE_TASK native takes by reference: that is an ordinary argument the backend copies into
its scratch (`Ref(slot)`). Two-cell values get even slots and all values must fit SCRATCH_CELLS.
RDR2 is tried first. GTA V decides when RDR2 has no entry or no single fit, using its own
single fit or the one signature both databases allow. Names that read state (GET_, IS_, HAS_, DOES_,
...) are read-only; the rest need mutation.

The entries go between `// generated: gen_named_natives.py` markers in crates/palmhook/src/catalog.rs and
crates/palmhook/src/scarlett.rs, replacing the previous run's. Natives listed in tools/generated-excluded.json
(those the emulator or the static check rejected) are left out. Verify afterwards with
check_scarlett_profile.py and emulate_scarlett_wrappers.py, and the real-image test.

String parameters (`const char*`) are joaat hashes in this build: the scripts pass the 32-bit hash of the
text, and the wrapper loads it as a 4-byte value. With the executable given, such a parameter becomes a
Hash argument, but only when the wrapper reads that cell with a 4-byte load; a native whose wrapper loads
it as an 8-byte pointer is left out.

With the executable given, natives with no single fit get a second chance. Each layout must also match
how the wrapper reads every cell (float loads for Float, 4-byte or byte loads for Int, Hash and
Boolean, 8-byte loads for pointers, 16-byte or paired 8-byte loads for handles, 16-byte loads for
vectors). When the full signature has no fit, the last one or two parameters are dropped, as this build
often omits trailing parameters (GET_ENTITY_COORDS has no `realCoords`). The fallback is used only when
exactly one layout passes, and wrappers whose reads are all unknown are skipped.

usage: python -I gen_named_natives.py <rdr3 natives.json> <americas-native-index.json> [<gta5 natives.json> [<exe>]]
"""
import json
import re
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
SRC = HERE.parent / "crates" / "palmhook" / "src"
EXCLUDED = HERE / "generated-excluded.json"
BEGIN, END = "// generated: gen_named_natives.py (begin)", "// generated: gen_named_natives.py (end)"

HANDLE2 = {"Ped", "Entity", "Vehicle", "Object", "PersChar", "Pickup", "Train"}
KIND = {"float": "Float", "BOOL": "Boolean", "int": "Int", "Any": "Int", "Hash": "Hash", "Player": "Int",
        "Cam": "Int", "Blip": "Int", "ScrHandle": "Int", "Prompt": "Int", "ItemSet": "Int", "Interior": "Int",
        "Volume": "Int", "AnimScene": "Int", "PopZone": "Int", "FireId": "Int", "Group": "Int"}
RET = {"void": ("Unit", 0), "BOOL": ("Boolean", 1), "int": ("Int", 1), "Any": ("Int", 1), "Hash": ("Hash", 1),
       "float": ("Float", 1), "Vector3": ("Vector", 2), "Player": ("Int", 1), "Cam": ("Int", 1), "Blip": ("Int", 1),
       "ScrHandle": ("Int", 1), "Prompt": ("Int", 1), "ItemSet": ("Int", 1), "Interior": ("Int", 1),
       "Volume": ("Int", 1), "AnimScene": ("Int", 1)}
for t in HANDLE2:
    RET[t] = ("Entity", 2)
CELLS = {"Entity": 2, "Vector": 2}
# Pointer parameter types the backend can marshal, by the value they point at.
POINTER = {"int*": "Int", "float*": "Float", "Hash*": "Hash", "BOOL*": "Boolean", "Vector3*": "Vector",
           "Blip*": "Int", **{f"{t}*": "Entity" for t in HANDLE2}}
# Natives that take a handle by reference and may clear it.
BY_REFERENCE = re.compile(r"^_?DELETE_\w+$|^REMOVE_BLIP$|^SET_\w+_AS_NO_LONGER_NEEDED$|^CLEAR_SEQUENCE_TASK$")
SCRATCH_CELLS = 8
READS = ("GET_", "IS_", "HAS_", "DOES_", "ARE_", "CAN_", "WAS_", "_GET_", "_IS_", "_HAS_", "_DOES_", "_ARE_",
         "_CAN_", "_WAS_", "NETWORK_GET_", "NETWORK_IS_", "NETWORK_HAS_")


def layouts(params, cells, by_reference=False):
    """Kind tuples that fit `cells`. Pointer kinds are prefixed: `&Kind` by reference, `*Kind` output."""
    out = []

    def go(i, acc, kinds):
        if acc > cells:
            return
        if i == len(params):
            if acc == cells:
                out.append(tuple(kinds))
            return
        t = params[i]["type"]
        if t == "const char*":
            return go(i + 1, acc + 1, kinds + ["$Hash"])
        if t.endswith("*"):
            if t not in POINTER:
                return
            return go(i + 1, acc + 1, kinds + [("&" if by_reference else "*") + POINTER[t]])
        if t == "Vector3":
            return go(i + 1, acc + 2, kinds + ["Vector"])
        if t in HANDLE2:
            return go(i + 1, acc + 2, kinds + ["Entity"])
        if t == "float" and i + 2 < len(params) and all(params[j]["type"] == "float" for j in (i + 1, i + 2)):
            go(i + 3, acc + 2, kinds + ["Vector"])
        if t in KIND:
            go(i + 1, acc + 1, kinds + [KIND[t]])

    go(0, 0, [])
    return set(out)


def by_name(path):
    db = json.load(open(path, encoding="utf-8"))
    names = {v["name"]: v for items in db.values() for v in items.values()}
    for v in list(names.values()):
        for old in v.get("old_names") or []:
            names.setdefault(old, v)
    return names


def fits(v, entry):
    """Layouts of database entry `v` that fit the build's cells, with its result kind."""
    if not v or v["return_type"] not in RET:
        return set(), None
    result, out_cells = RET[v["return_type"]]
    if out_cells != entry["ret"]:
        return set(), None
    return layouts(v["params"], entry["cells"], BY_REFERENCE.match(v["name"]) is not None), result


def choose(entry, rdr, gta):
    """The single layout and result kind for a native, and which database typed it."""
    fit_r, result_r = fits(rdr, entry)
    if len(fit_r) == 1:
        return next(iter(fit_r)), result_r, "RDR2"
    fit_g, result_g = fits(gta, entry)
    if len(fit_g) == 1 and not fit_r:
        return next(iter(fit_g)), result_g, "GTA V"
    both = fit_r & fit_g
    if len(both) == 1 and result_r == result_g:
        return next(iter(both)), result_r, "RDR2 and GTA V"
    return None


ALLOWED = {"Float": "F", "Boolean": "BIb", "Int": "IbB", "Hash": "IbB", "$Hash": "I"}


def matches_reads(kinds, observed):
    """Every cell of `kinds` agrees with how the wrapper reads it ('?' is unknown)."""
    cell = 0
    for k in kinds:
        if k[0] in "&*":
            if observed[cell] not in "P?":
                return False
            cell += 1
        elif CELLS.get(k, 1) == 2:
            pair = observed[cell] + observed[cell + 1]
            allowed = ("Ww", "??", "W?") if k == "Vector" else ("Ww", "PP", "??", "W?", "P?", "?P")
            if pair not in allowed:
                return False
            cell += 2
        else:
            if observed[cell] != "?" and observed[cell] not in ALLOWED[k]:
                return False
            cell += 1
    return True


def choose_by_reads(entry, candidates, observed):
    """A single layout from the databases that the wrapper's reads allow, trying the full
    signature first and then with the last one or two parameters dropped."""
    if not observed or all(o == "?" for o in observed):
        return None
    for drop in (0, 1, 2):
        found = {}
        for label, v in candidates:
            if not v or v["return_type"] not in RET or RET[v["return_type"]][1] != entry["ret"]:
                continue
            params = v["params"][: len(v["params"]) - drop]
            if drop and len(params) == len(v["params"]):
                continue
            by_ref = BY_REFERENCE.match(v["name"]) is not None
            for lay in layouts(params, entry["cells"], by_ref):
                if matches_reads(lay, observed):
                    found.setdefault((lay, RET[v["return_type"]][0]), label)
        if len(found) == 1:
            (lay, result), label = next(iter(found.items()))
            how = "layout chosen by the wrapper's reads" if not drop else f"last {drop} parameter{'s' * (drop > 1)} dropped"
            return lay, result, f"{label}, {how}"
        if found:
            return None
    return None


def variant(name):
    return "".join(part.capitalize() for part in name.strip("_").lower().split("_") if part)


def main():
    db_path, index_path = sys.argv[1:3]
    index = json.load(open(index_path, encoding="utf-8"))
    rdr = {v["name"]: v for items in json.load(open(db_path, encoding="utf-8")).values() for v in items.values()}
    gta = by_name(sys.argv[3]) if len(sys.argv) > 3 else {}
    # How each wrapper reads its cells, to tell hashed strings from real pointers.
    cell_reads = {}
    if len(sys.argv) > 4:
        sys.path.insert(0, str(HERE))
        import infer_native_names as inf

        for name, reads in inf.wrapper_reads(sys.argv[4], index).items():
            cell_reads[name] = inf.observed(reads, index[name]["cells"])
    excluded = set(json.loads(EXCLUDED.read_text())["natives"]) if EXCLUDED.is_file() else set()

    catalog_path, scarlett_path = SRC / "catalog.rs", SRC / "scarlett.rs"
    catalog, scarlett = catalog_path.read_text(encoding="utf-8"), scarlett_path.read_text(encoding="utf-8")
    strip = lambda text: re.sub(rf"\n[ \t]*{re.escape(BEGIN)}.*?{re.escape(END)}[^\n]*", "", text, flags=re.S)
    catalog, scarlett = strip(catalog), strip(scarlett)
    have_names = set(re.findall(r'^\s+\w+: "\w+", "(\w+)", \[', catalog, re.M))
    have_variants = set(re.findall(r"^\s+(\w+): \"\w+\", \"\w+\", \[", catalog, re.M))

    decl, hashes, specs, sources = [], [], [], {}
    for name, entry in sorted(index.items()):
        if name.startswith("_0x") or name in have_names or name in excluded:
            continue
        chosen = choose(entry, rdr.get(name), gta.get(name))
        if not chosen and cell_reads:
            chosen = choose_by_reads(entry, [("RDR2", rdr.get(name)), ("GTA V", gta.get(name))], cell_reads.get(name))
        if not chosen:
            continue
        kinds, result, source = chosen
        if any(k == "$Hash" for k in kinds):
            observed, cell, hashed = cell_reads.get(name), 0, True
            for k in kinds:
                width = CELLS.get(k.lstrip("&*$"), 1) if k[0] not in "&*" else 1
                if k == "$Hash" and (observed is None or observed[cell] != "I"):
                    hashed = False
                cell += width
            if not hashed:
                continue
            kinds = tuple(k.lstrip("$") for k in kinds)
        puts, slot, at = [], 0, 0
        for k in kinds:
            if k[0] in "&*":
                width = CELLS.get(k[1:], 1)
                slot += slot % width  # two-cell values on an even slot
                puts.append(f"0x{at:02X}: " + (f"Ref({slot})" if k[0] == "&" else f"Out({slot}, {width})"))
                slot += width
                at += 8
            else:
                puts.append(f"0x{at:02X}: Arg")
                at += 8 * CELLS.get(k, 1)
        if slot > SCRATCH_CELLS:
            continue
        args = [k.lstrip("&") for k in kinds if not k.startswith("*")]
        outs = [k[1:] for k in kinds if k.startswith("*")]
        sources[source] = sources.get(source, 0) + 1
        var = variant(name)
        while var in have_variants:
            var += "N"
        have_variants.add(var)
        mut = "" if name.startswith(READS) else ", mutates"
        if source != "RDR2":
            decl.append(f"    // Typed from {source}.")
        plus = f" + [{', '.join(outs)}]" if outs else ""
        decl.append(f'    {var}: "{entry["cls"]}", "{name}", [{", ".join(args)}] -> {result}{plus}{mut};')
        h = int(entry["hash"], 16)
        hashes.append(f"        (0x{h:016X}, Native::{var}),")
        specs.append(f"    spec!({var}, 0x{h:016X}, 0x{int(entry['rva'], 16):08X}, {entry['cells']} -> {entry['ret']}, [{', '.join(puts)}]),")

    def insert(text, anchor, lines, indent):
        i = text.index(anchor)
        block = f"\n{indent}{BEGIN}\n" + "\n".join(lines) + f"\n{indent}{END}"
        return text[:i] + block + text[i:]

    # The end of the natives! block, of the hash table, and of the spec table.
    catalog = insert(catalog, "\n}\n\n/// Observed native hashes", decl, "    ")
    catalog = insert(catalog, "\n    ];\n\n    pub fn resolve_hash", hashes, "        ")
    end = scarlett.index("\n];", scarlett.index("spec!(DoesEntityExist"))
    scarlett = scarlett[:end] + f"\n    {BEGIN}\n" + "\n".join(specs) + f"\n    {END}" + scarlett[end:]
    catalog_path.write_text(catalog, encoding="utf-8", newline="\n")
    scarlett_path.write_text(scarlett, encoding="utf-8", newline="\n")
    print(f"{len(hashes)} natives generated ({sources}), {len(excluded)} excluded")


if __name__ == "__main__":
    main()
