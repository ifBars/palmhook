"""Survey natives before adding them to the SDK: cell counts from the index,
distinct call patterns from the decompiled scripts (variables collapsed to
`_`, so the literal arguments stand out), and the real wrapper's argument
reads and result writes in the emulator.

Usage: python -I survey_natives.py <exe> <index.json> <scripts dir> NAME [NAME...]
Reads the executable and scripts only.
"""
import collections
import json
import os
import re
import subprocess
import sys

here = os.path.dirname(os.path.abspath(__file__))
exe, index_path, scripts = sys.argv[1:4]
names = sys.argv[4:]
sys.argv = [sys.argv[0], exe, os.path.join(here, "..", "crates", "palmhook", "src", "scarlett.rs"), os.path.join(here, "..", "crates", "palmhook", "src", "catalog.rs")]
sys.path.insert(0, here)
import emulate_scarlett_wrappers as emu  # noqa: E402

index = json.load(open(index_path, encoding="utf-8"))
var = re.compile(r"\b(?:v_[0-9A-F]+_\d+(?:\[\d\])?|local_\d+|p\d+|stack_[0-9A-F]+_\d+|Global_\w+|load_\w+\([^)]*\))")

for name in names:
    entry = index.get(name)
    if not entry:
        print(f"== {name}: not in the index")
        continue
    rva = int(entry["rva"], 16)
    print(f"== {name} {entry['hash']} rva {entry['rva']} cells {entry['cells']} -> {entry['ret']} uses {entry['uses']}")
    out = subprocess.run(
        ["rg", "-F", "--no-filename", "-o", "-N", "-m", "40", f"{name}(", "-A", "0", "--glob", "*.ysc.cs", scripts],
        capture_output=True, text=True,
    )
    lines = subprocess.run(
        ["rg", "-F", "--no-filename", "-N", "-m", "60", f".{name}(", "--glob", "*.ysc.cs", scripts],
        capture_output=True, text=True,
    ).stdout.splitlines()
    shapes = collections.Counter()
    for line in lines:
        call = line[line.index(f".{name}(") + 1:]
        call = call.split("); //")[0] + ")"
        shapes[var.sub("_", call)] += 1
    for shape, n in shapes.most_common(5):
        print(f"   {n:3}x {shape}")
    reads, writes = set(), set()
    for value in (0, 1):
        r, w, e, err, _ = emu.emulate(rva, value)
        reads |= set(r)
        writes |= {x for x in w if not (isinstance(x, tuple) and x[0] == "args")}
        if err:
            print("   emulator:", err)
        if e:
            print("   args pointer escapes:", e)
    print("   reads ", sorted(f"+{o:#x}/{s}" for o, s in reads))
    print("   writes", sorted(f"+{o:#x}/{s}" for o, s in writes))
