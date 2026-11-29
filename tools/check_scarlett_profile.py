"""Static check: every WrapperSpec in crates/palmhook/src/scarlett.rs matches the
pinned executable under the same rule as `wrapper_matches`. Reads the PE
read-only; executes nothing."""
import hashlib
import re
import sys

import pefile

EXE, SOURCE = sys.argv[1], sys.argv[2]
EXPECTED_SHA256 = "e95020b2fa4a721db3df59fdecf75621730ac559d8835252f6c3b658d5a08993"

data = open(EXE, "rb").read()
sha = hashlib.sha256(data).hexdigest()
if sha != EXPECTED_SHA256:
    sys.exit(f"refusing: executable SHA-256 {sha}")
pe = pefile.PE(data=data, fast_load=True)
text = open(SOURCE, encoding="utf-8").read()
specs = re.findall(r"spec!\((\w+), (0x[0-9A-F]+), (0x[0-9A-F]+), (\d+) -> (\d+)", text)
failures = 0
for name, h, rva, args, ret in specs:
    hash_ = int(h, 16)
    code = pe.get_data(int(rva, 16), 0x100)
    status = b"\x83\x79\x10\x00" in code[:16]
    movabs = b"\x48\xb9" + hash_.to_bytes(8, "little") in code
    ok = status and movabs
    failures += not ok
    print(f"{'ok  ' if ok else 'FAIL'} {name:32} {rva} {h} status={status} hash={movabs}")
print(f"{len(specs)} specs, {failures} failures, sha256 {sha}")
sys.exit(1 if failures else 0)
