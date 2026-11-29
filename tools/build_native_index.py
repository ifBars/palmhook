"""Index the natives the decompiled story scripts declare and call.

Input: a folder of decompiled scripts as C# files in which each native is
declared as

    public static <type> NAME(<VmValue args>) => Vm.Native(0x<hash>UL, 0x<rva>U, <result cells>)

inside `public static class <NAMESPACE>` blocks, and called as
`Native.<NAMESPACE>.NAME(...)`. The decompiler is not part of Palmhook; any
output in this shape works.

Output: JSON keyed by native name, with the namespace, 64-bit hash, wrapper
RVA, result cells, argument cells, and how often and in how many files the
scripts call it. `gen_named_natives.py` and `survey_natives.py` read it.

The index is derived from your own copy of the game. Keep it on your
computer; never commit or upload it.

Usage: python -I build_native_index.py <decompiled scripts dir> <out.json>
"""
import collections
import json
import re
import sys
from pathlib import Path

DECL = re.compile(
    r"public static (?:class (\w+)|\S+ (\w+)\(([^)]*)\) => Vm\.Native\((0x[0-9A-F]+)UL, (0x[0-9A-F]+)U, (\d+))"
)
CALL = re.compile(r"Native\.(?:(\w+)\.)?(\w+)\(")


def main() -> None:
    if len(sys.argv) != 3:
        sys.exit(__doc__)
    root, out = Path(sys.argv[1]), Path(sys.argv[2])
    namespace = None
    natives = {}
    uses = collections.Counter()
    files = collections.defaultdict(set)
    for path in sorted(root.glob("*.cs")):
        with path.open(encoding="utf-8", errors="replace") as source:
            for line in source:
                m = DECL.search(line)
                if m:
                    if m[1]:
                        namespace = m[1]
                        continue
                    natives[m[2]] = {
                        "cls": namespace,
                        "hash": m[4],
                        "rva": m[5],
                        "ret": int(m[6]),
                        "cells": m[3].count("VmValue"),
                    }
                    continue
                for call in CALL.finditer(line):
                    uses[call[2]] += 1
                    files[call[2]].add(path.name)
    for name, entry in natives.items():
        entry["uses"] = uses[name]
        entry["files"] = len(files[name])
    out.write_text(json.dumps(natives, indent=0), encoding="utf-8")
    print(f"{len(natives)} natives indexed into {out}")


if __name__ == "__main__":
    main()
