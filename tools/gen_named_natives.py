"""Generate SDK entries for named natives the scripts call, typed from the RDR2 native database.

The Xbox 1.0.2.1 scripts' native names follow RDR2's naming, but the hashes differ, so a native is
matched by name. Its RDR2 parameter types are fitted to the cells the scripts pass in this build
(entity handles and packed x,y,z vectors take two cells, other scalars one); only natives with
exactly one layout that fits, no pointer or string parameters, and a matching result size are
written. Names that read state (GET_, IS_, HAS_, DOES_, ...) are read-only; the rest need mutation.

The entries go between `// generated: gen_named_natives.py` markers in crates/palmhook/src/catalog.rs and
crates/palmhook/src/scarlett.rs, replacing the previous run's. Natives listed in tools/generated-excluded.json
(those the emulator or the static check rejected) are left out. Verify afterwards with
check_scarlett_profile.py and emulate_scarlett_wrappers.py, and the real-image test.

usage: python -I gen_named_natives.py <rdr3 natives.json> <americas-native-index.json>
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
READS = ("GET_", "IS_", "HAS_", "DOES_", "ARE_", "CAN_", "WAS_", "_GET_", "_IS_", "_HAS_", "_DOES_", "_ARE_",
         "_CAN_", "_WAS_", "NETWORK_GET_", "NETWORK_IS_", "NETWORK_HAS_")


def layouts(params, cells):
    out = []

    def go(i, acc, kinds):
        if acc > cells:
            return
        if i == len(params):
            if acc == cells:
                out.append(tuple(kinds))
            return
        t = params[i]["type"]
        if t.endswith("*"):
            return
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


def variant(name):
    return "".join(part.capitalize() for part in name.strip("_").lower().split("_") if part)


def main():
    db_path, index_path = sys.argv[1:3]
    db = json.load(open(db_path, encoding="utf-8"))
    index = json.load(open(index_path, encoding="utf-8"))
    byname = {v["name"]: v for items in db.values() for v in items.values()}
    excluded = set(json.loads(EXCLUDED.read_text())["natives"]) if EXCLUDED.is_file() else set()

    catalog_path, scarlett_path = SRC / "catalog.rs", SRC / "scarlett.rs"
    catalog, scarlett = catalog_path.read_text(encoding="utf-8"), scarlett_path.read_text(encoding="utf-8")
    strip = lambda text: re.sub(rf"\n[ \t]*{re.escape(BEGIN)}.*?{re.escape(END)}[^\n]*", "", text, flags=re.S)
    catalog, scarlett = strip(catalog), strip(scarlett)
    have_names = set(re.findall(r'^\s+\w+: "\w+", "(\w+)", \[', catalog, re.M))
    have_variants = set(re.findall(r"^\s+(\w+): \"\w+\", \"\w+\", \[", catalog, re.M))

    decl, hashes, specs = [], [], []
    for name, entry in sorted(index.items()):
        if name.startswith("_0x") or name in have_names or name in excluded:
            continue
        v = byname.get(name)
        if not v or v["return_type"] not in RET:
            continue
        result, out_cells = RET[v["return_type"]]
        if out_cells != entry["ret"]:
            continue
        fit = layouts(v["params"], entry["cells"])
        if len(fit) != 1:
            continue
        kinds = next(iter(fit))
        var = variant(name)
        while var in have_variants:
            var += "N"
        have_variants.add(var)
        mut = "" if name.startswith(READS) else ", mutates"
        decl.append(f'    {var}: "{entry["cls"]}", "{name}", [{", ".join(kinds)}] -> {result}{mut};')
        h = int(entry["hash"], 16)
        hashes.append(f"        (0x{h:016X}, Native::{var}),")
        at, puts = 0, []
        for k in kinds:
            puts.append(f"0x{at:02X}: Arg")
            at += 8 * CELLS.get(k, 1)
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
    catalog_path.write_text(catalog, encoding="utf-8")
    scarlett_path.write_text(scarlett, encoding="utf-8")
    print(f"{len(decl)} natives generated, {len(excluded)} excluded")


if __name__ == "__main__":
    main()
