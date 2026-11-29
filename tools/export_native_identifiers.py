"""Export native names, namespaces and hashes for the public explorer.

Usage: python -I tools/export_native_identifiers.py <local native index> <out.json>
"""

import json
import re
import sys
from pathlib import Path

IDENTIFIER = re.compile(r"[A-Za-z_][A-Za-z0-9_]*")
HASH = re.compile(r"0x[0-9A-F]{16}")


def main() -> None:
    if len(sys.argv) != 3:
        sys.exit(__doc__)
    source, output = map(Path, sys.argv[1:])
    index = json.loads(source.read_text(encoding="utf-8"))
    identifiers: dict[str, tuple[str, str] | None] = {}
    for name, entry in index.items():
        native_hash = "0x" + entry["hash"].upper().removeprefix("0X")
        if not HASH.fullmatch(native_hash) or native_hash in identifiers:
            sys.exit(f"Invalid or duplicate hash for {name}: {native_hash}")
        if name.lower() == f"_{native_hash.lower()}":
            identifiers[native_hash] = None
        else:
            namespace = entry["cls"]
            if not IDENTIFIER.fullmatch(name) or not IDENTIFIER.fullmatch(namespace):
                sys.exit(f"Invalid identifier for {native_hash}")
            identifiers[native_hash] = (namespace, name)
    rows = [f"  {json.dumps(key)}: {json.dumps(identifiers[key])}" for key in sorted(identifiers)]
    output.write_text("{\n" + ",\n".join(rows) + "\n}\n", encoding="utf-8", newline="\n")


if __name__ == "__main__":
    main()
