"""Decode the zlib streams of an RPF9 archive and keep the ones that hold
text (XML, meta, txt), for building the SDK's name and hash reference data.

Usage: python -I extract_rpf_text.py <archive.rpf> <out dir>

Reads the archive only. RPF9 stores a file as consecutive zlib chunks of up
to 64 KiB decoded each, flushed but not finished, so a chunk is kept when it
decodes to text whether or not its stream ends. Chunks that follow each
other directly in the archive are joined into one document. Each document
is written as `<offset>.txt`, with offsets, sizes and SHA-256 digests in
`streams.json`. The decoded game text stays in the output folder (keep it
out of Git and public uploads); only names and hashes derived from it go
into the SDK.
"""
import hashlib
import json
import sys
import zlib
from pathlib import Path

HEADERS = (b"\x78\x01", b"\x78\x5e", b"\x78\x9c", b"\x78\xda")
CHUNK = 64 << 20


def looks_textual(data: bytes) -> bool:
    if len(data) < 32:
        return False
    sample = data[:4096]
    printable = sum(1 for b in sample if 32 <= b < 127 or b in (9, 10, 13))
    return printable / len(sample) > 0.95


def chunks(archive: Path):
    """(offset, consumed bytes, decoded text) for every textual zlib chunk."""
    size = archive.stat().st_size
    with archive.open("rb") as stream:
        base = 0
        while base < size:
            stream.seek(base)
            buf = stream.read(CHUNK + (1 << 20))
            if not buf:
                return
            at, limit = 0, min(len(buf), CHUNK)
            while at < limit:
                hits = [h for h in (buf.find(x, at, limit) for x in HEADERS) if h >= 0]
                if not hits:
                    break
                at = min(hits)
                window = buf[at:at + (1 << 20)]
                d = zlib.decompressobj()
                try:
                    data = d.decompress(window, 1 << 20)
                except zlib.error:
                    at += 1
                    continue
                if looks_textual(data):
                    consumed = len(window) - len(d.unconsumed_tail) - len(d.unused_data)
                    yield base + at, consumed, data
                    at += max(2, consumed)
                else:
                    at += 1
            base += CHUNK


def main() -> None:
    archive, out = Path(sys.argv[1]), Path(sys.argv[2])
    out.mkdir(parents=True, exist_ok=True)
    docs = []  # [start offset, next expected offset, bytes]
    for offset, consumed, data in chunks(archive):
        # Joined when this chunk starts within 16 bytes (alignment) of the last end.
        if docs and 0 <= offset - docs[-1][1] < 16 and len(docs[-1][2]) % 65536 == 0:
            docs[-1][1] = offset + consumed
            docs[-1][2] += data
        else:
            docs.append([offset, offset + consumed, bytearray(data)])
    index = []
    for start, _, data in docs:
        data = bytes(data)
        (out / f"{start:012x}.txt").write_bytes(data)
        index.append({"offset": start, "bytes": len(data), "sha256": hashlib.sha256(data).hexdigest()})
    (out / "streams.json").write_text(json.dumps({
        "archive": str(archive),
        "archive_bytes": archive.stat().st_size,
        "documents": index,
    }, indent=1))
    print(f"{len(index)} text documents, {sum(s['bytes'] for s in index)} bytes -> {out}")


main()
