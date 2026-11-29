"""Write the mod menu's body-shapes.json from your own PedBodyTypes.meta.

The menu ships the body shape preset names only. Their values are game data,
so each player generates them from their own copy of the game:

1. Extract `PedBodyTypes.meta` (the `CPedVariationBodyTypeManager` data with
   a `<BodyShapePresets>` block) from your game files with a tool you trust.
2. python -I tools/gen_body_shapes.py <PedBodyTypes.meta> <menu folder>/body-shapes.json
3. Start the game. The menu reads the file from its folder
   (`VI_MOD_MENU_DIR`, default `palmhook-menu` in the working folder).

Output:

    {"source": "PedBodyTypes.meta",
     "expressions": ["GCBreasts", ...],
     "presets": {"PED_BODYSHAPE_THIN": [0.0, ...], ...}}

A preset that leaves an expression out gets 0 (neutral) for it. Keep the
file on your computer; never commit or upload it.
"""
import json
import re
import sys
from pathlib import Path


def main() -> None:
    if len(sys.argv) != 3:
        sys.exit(__doc__)
    source, out = Path(sys.argv[1]), Path(sys.argv[2])
    text = source.read_text(encoding="utf-8-sig")
    if "<BodyShapePresets>" not in text:
        sys.exit(f"{source}: no <BodyShapePresets> block")
    block = text.split("<BodyShapePresets>")[1].split("</BodyShapePresets>")[0]
    presets = re.findall(r'<Item key="(PED_BODYSHAPE_\w+)">(.*?)</Expressions>', block, re.S)
    if not presets:
        sys.exit(f"{source}: no PED_BODYSHAPE_* presets found")
    ids = None
    rows = {}
    for key, body in presets:
        pairs = re.findall(
            r"<Id>(\w+)</Id>\s*<Values content=\"float_array\">\s*([-0-9.]+)\s*</Values>", body
        )
        names = [p[0] for p in pairs]
        if ids is None:
            ids = names
        missing = set(names) - set(ids)
        if missing:
            sys.exit(f"{key}: expressions not in the first preset: {sorted(missing)}")
        got = {n: float(v) for n, v in pairs}
        rows[key] = [got.get(i, 0.0) for i in ids]
    out.parent.mkdir(parents=True, exist_ok=True)
    out.write_text(
        json.dumps({"source": source.name, "expressions": ids, "presets": rows}, indent=1) + "\n",
        encoding="utf-8",
    )
    print(f"{len(rows)} presets, {len(ids)} expressions -> {out}")


if __name__ == "__main__":
    main()
