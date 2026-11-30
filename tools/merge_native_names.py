"""Add other projects' names for hash-only natives to website/native-names.json, checked against wrapper order.

Run tools/infer_native_names.py first: it writes Palmhook's own names, the proven name prefixes and each
native's order window (the nearest officially named wrappers before and after it). This tool then reads
other projects' native tables for the same build and adds, per hash-only native:

- `names`: one name to show. Palmhook's own inferred name wins. Otherwise a name another project proposes,
  but only an official-style name (no leading underscore) that sorts inside the native's window: wrappers
  are laid out alphabetically by their real names, so a name outside the window cannot be right. A name
  two sources agree on goes first. Every other in-window proposal is kept under `alternatives`.
- `labels`: for natives with no such name, a community label (leading underscore) describing what the
  native seems to do. Labels are not Rockstar names, and the window cannot check them.

Each entry names its project, the project's own confidence for it, and the commit it was read from.

Sources (download them yourself; pass the commit you read them at):
  --openrage <natives-gta6-merged.json> <commit>   ragetools/openrage, assets/gta6_script_names (MIT)
  --shvi <natives.json> <commit>                   modpapi/scripthook-vi, nativedb/db/1794606036 (CC BY 4.0)

usage: python -I merge_native_names.py website/native-names.json --openrage F C --shvi F C
"""
import argparse
import collections
import json

OPENRAGE = "openrage"
SHVI = "scripthook-vi"
CREDIT = {
    OPENRAGE: "openrage (ragetools/openrage, MIT)",
    SHVI: "scripthook-vi nativedb (modpapi/scripthook-vi, CC BY 4.0)",
}


def key(name):
    return name.lstrip("_")


def openrage_names(path):
    out = {}
    for ns, items in json.load(open(path, encoding="utf-8")).items():
        if not isinstance(items, dict):
            continue
        for h, v in items.items():
            if isinstance(v, dict) and isinstance(v.get("name"), str):
                out["0x" + h[2:].upper()] = (v["name"], str(v.get("confidence", "")))
    return out


def shvi_names(path):
    out = {}
    for ns, items in json.load(open(path, encoding="utf-8")).items():
        for h, v in items.items():
            vi = v.get("vi") or {}
            out["0x" + h[2:].upper()] = (v["name"], str(vi.get("confidence", "")))
    return out


def is_name(name):
    return bool(name) and not name.startswith("_0x") and not name.upper().startswith("UNK")


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("names_json")
    ap.add_argument("--identifiers", default="website/native-identifiers.json",
                    help="the explorer's public identifiers; hash-only natives map to null")
    ap.add_argument("--openrage", nargs=2, metavar=("FILE", "COMMIT"))
    ap.add_argument("--shvi", nargs=2, metavar=("FILE", "COMMIT"))
    args = ap.parse_args()
    doc = json.load(open(args.names_json, encoding="utf-8"))
    windows = doc.get("windows", {})
    identifiers = json.load(open(args.identifiers, encoding="utf-8"))
    hashes = {h for h, identity in identifiers.items() if identity is None}
    sources = {}
    if args.openrage:
        sources[OPENRAGE] = (openrage_names(args.openrage[0]), args.openrage[1])
    if args.shvi:
        sources[SHVI] = (shvi_names(args.shvi[0]), args.shvi[1])

    # Only natives the scripts call by hash alone: every hash in the inference output is one.
    own = {h: v for h, v in doc.get("names", {}).items() if not v.get("project")}
    names, labels, counts = {}, {}, collections.Counter()
    for h in sorted(hashes):
        window = windows.get(h)
        proposals, label = [], None
        for project, (table, commit) in sources.items():
            entry = table.get(h)
            if not entry or not is_name(entry[0]):
                continue
            name, confidence = entry
            where = f"{CREDIT[project]}, confidence {confidence or 'unstated'}, commit {commit[:12]}"
            if name.startswith("_"):
                label = label or {"label": name, "source": where, "project": project}
            elif window and key(window[0]) < key(name) < key(window[1]):
                proposals.append({"name": name, "source": where + "; sorts inside its wrapper-order window",
                                  "project": project})
        if h in own:
            entry = dict(own[h])
            others = [p for p in proposals if key(p["name"]) != key(entry["name"])]
            agree = [p["project"] for p in proposals if key(p["name"]) == key(entry["name"])]
            if agree:
                entry["agrees"] = sorted(agree)
            if others:
                entry["alternatives"] = others
            names[h] = entry
            counts["own name"] += 1
            continue
        if proposals:
            votes = collections.Counter(key(p["name"]) for p in proposals)
            proposals.sort(key=lambda p: -votes[key(p["name"])])
            first = dict(proposals[0])
            agree = sorted({p["project"] for p in proposals if key(p["name"]) == key(first["name"])} - {first["project"]})
            if agree:
                first["agrees"] = agree
            rest = [p for p in proposals[1:] if key(p["name"]) != key(first["name"])]
            if rest:
                first["alternatives"] = rest
            names[h] = first
            counts["two sources agree" if agree else f"{first['project']} only"] += 1
        elif label:
            labels[h] = label
            counts["label"] += 1
    doc["names"] = names
    doc["labels"] = labels
    doc["$comment"] = (
        "Names for natives the scripts only call by hash. Key: the 64-bit hash. `names` holds Palmhook's own "
        "inferred names (tools/infer_native_names.py) and other projects' names that sort inside the native's "
        "wrapper-order window (tools/merge_native_names.py), each with its source; `labels` holds community "
        "descriptions that are not Rockstar names; `prefixes` and `windows` come from the wrapper order. "
        "Add an entry only with evidence."
    )
    with open(args.names_json, "w", encoding="utf-8", newline="\n") as f:
        json.dump(doc, f, indent=1)
        f.write("\n")
    print(", ".join(f"{k}: {v}" for k, v in counts.most_common()), f"| names {len(names)}, labels {len(labels)}")


if __name__ == "__main__":
    main()
