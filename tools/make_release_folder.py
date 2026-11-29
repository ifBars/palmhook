"""Assemble a Palmhook release folder: `runtimes.json` and the files it names.

`palmhook-setup --from <folder>` installs from such a folder, and a GitHub
release with the same files is what the installer downloads by default. The
release workflow (`.github/workflows/runtime-builds.yml`) runs this script;
run it by hand to test an install before anything is published.

The folder holds built executables and DLLs. Never commit it.

Usage:

    python -I tools/make_release_folder.py --out <folder> [--palmhook 0.1.0]
        --runtime <preset> enabled=<exe> [original=<exe>] [key=value ...]
        [--runtime ...] --mod <dll> [--mod <dll> ...] [--setup <palmhook-setup.exe>]

`--runtime` takes a preset name from `installer/runtime-presets.json`
(`scarlettport`, `victory-nvidia`) or `custom`, then `key=value` pairs:

    enabled=<path>           the Palmhook-enabled build of the runtime's exe.
                             Leave it out for a runtime with Palmhook built in:
                             the installer then only adds mods.
    original=<path>          an unmodified exe of that version; it is hashed, not copied
    original-sha256=<hex>    or its SHA-256. Several, separated by commas, when more
                             than one upstream exe is the same source (one entry each).
                             A pinned preset uses its recorded release hash when
                             the source, version and executable are unchanged.
    version=<label>          the version the player sees, such as 0.5.7
    runtime, upstream, upstream_commit, executable, adapter, install_as,
    env_prefix, status, notes
                             override the preset; `custom` needs runtime and executable

`--mod <dll>` adds a mod installed as `mods/<file name>`. Append `,name=...`
or `,version=...` to change what the manifest says about it.

The enabled build must come from the same upstream source as the original
exe it is paired with. This script cannot check that; the build workflow
does, by building from the recorded commit.

Exit code 0 when the folder was written, 1 with a message otherwise.
"""
import argparse
import hashlib
import json
import re
import shutil
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
PRESETS = ROOT / "installer" / "runtime-presets.json"
SCHEMA = 1
RUNTIME_KEYS = (
    "runtime", "version", "upstream", "upstream_commit", "executable", "adapter",
    "install_as", "env_prefix", "status", "notes",
)
STATUSES = ("verified-in-game", "in-progress", "experimental")
# The installer accepts only plain file names (crates/palmhook-setup/src/manifest.rs).
PLAIN = re.compile(r"^[A-Za-z0-9._+() -]{1,120}$")
SHA256 = re.compile(r"^[0-9a-f]{64}$")


class Problem(Exception):
    pass


def sha256_of(path: Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as handle:
        for block in iter(lambda: handle.read(1 << 20), b""):
            digest.update(block)
    return digest.hexdigest()


def plain(name: str, extension: str = "") -> bool:
    return (
        bool(PLAIN.match(name))
        and name not in (".", "..")
        and not name.endswith((".", " "))
        and name.lower().endswith(extension)
    )


def existing(text: str, what: str) -> Path:
    path = Path(text)
    if not path.is_file():
        raise Problem(f"{what}: {text} is not a file")
    return path


def workspace_version() -> str:
    text = (ROOT / "Cargo.toml").read_text(encoding="utf-8")
    section = text.split("[workspace.package]", 1)[-1]
    match = re.search(r'^version\s*=\s*"([^"]+)"', section, re.MULTILINE)
    if not match:
        raise Problem("no [workspace.package] version in Cargo.toml; pass --palmhook")
    return match.group(1)


def slug(text: str) -> str:
    return re.sub(r"[^A-Za-z0-9.+-]+", "-", text).strip("-").lower()


def runtime_entries(spec: list[str], presets: dict, palmhook: str, files: dict) -> list[dict]:
    preset, pairs = spec[0], spec[1:]
    if preset != "custom" and preset not in presets:
        raise Problem(f"unknown preset {preset!r}; use one of {', '.join(presets)} or custom")
    pinned = presets.get(preset, {})
    fields = dict(pinned)
    given = {}
    for pair in pairs:
        key, sep, value = pair.partition("=")
        if not sep:
            raise Problem(f"--runtime {preset}: {pair!r} is not key=value")
        given[key] = value
    for key in RUNTIME_KEYS:
        if key in given:
            fields[key] = given.pop(key)
    enabled = given.pop("enabled", None)
    original = given.pop("original", None)
    hashes = [h.strip().lower() for h in given.pop("original-sha256", "").split(",") if h.strip()]
    if given:
        raise Problem(f"--runtime {preset}: unknown key {', '.join(given)}")

    label = f"--runtime {preset}"
    for key in ("runtime", "version", "executable"):
        if not fields.get(key):
            raise Problem(f"{label}: {key}=... is needed")
    if not plain(fields["executable"], ".exe"):
        raise Problem(f"{label}: executable must be a plain .exe file name")
    if fields.get("status") and fields["status"] not in STATUSES:
        raise Problem(f"{label}: status must be one of {', '.join(STATUSES)}")
    if original:
        hashes.append(sha256_of(existing(original, f"{label} original")))
    if not hashes and pinned.get("original_sha256"):
        identity = ("upstream", "upstream_commit", "version", "executable")
        if all(fields.get(key) == pinned.get(key) for key in identity):
            hashes.append(pinned["original_sha256"])
    if not hashes:
        raise Problem(f"{label}: give original=<exe> or original-sha256=<hex>")
    for value in hashes:
        if not SHA256.match(value):
            raise Problem(f"{label}: {value!r} is not a SHA-256")

    build = {}
    if enabled:
        source = existing(enabled, f"{label} enabled")
        install_as = fields.get("install_as") or fields["executable"][:-4] + "-palmhook.exe"
        if not plain(install_as, ".exe") or install_as.lower() == fields["executable"].lower():
            raise Problem(f"{label}: install_as must be a .exe name other than the original's")
        asset = f"{slug(preset if preset != 'custom' else fields['runtime'])}-{slug(fields['version'])}-palmhook-{slug(palmhook)}.exe"
        digest = sha256_of(source)
        if digest in hashes:
            raise Problem(f"{label}: the enabled build is the same file as the original")
        add_file(files, asset, source, digest)
        build = {"asset": asset, "asset_sha256": digest, "install_as": install_as}
    fields.pop("install_as", None)

    entries = []
    for value in dict.fromkeys(hashes):
        entry = {
            "runtime": fields["runtime"],
            "version": fields["version"],
            "upstream": fields.get("upstream", ""),
            "upstream_commit": fields.get("upstream_commit", ""),
            "executable": fields["executable"],
            "original_sha256": value,
            "adapter": fields.get("adapter", ""),
            **build,
            "env_prefix": fields.get("env_prefix", ""),
            "status": fields.get("status", ""),
            "notes": fields.get("notes", ""),
        }
        entries.append({key: item for key, item in entry.items() if item != ""})
    return entries


def mod_entry(spec: str, palmhook: str, files: dict) -> dict:
    text, *pairs = spec.split(",")
    source = existing(text, "--mod")
    if not plain(source.name, ".dll"):
        raise Problem(f"--mod: {source.name} must be a plain .dll file name")
    entry = {"name": source.stem.replace("_", "-"), "version": palmhook}
    for pair in pairs:
        key, sep, value = pair.partition("=")
        if not sep or key not in ("name", "version"):
            raise Problem(f"--mod {text}: {pair!r} must be name=... or version=...")
        entry[key] = value
    digest = sha256_of(source)
    add_file(files, source.name, source, digest)
    return {**entry, "asset": source.name, "asset_sha256": digest, "install_as": f"mods/{source.name}"}


def add_file(files: dict, name: str, source: Path, digest: str) -> None:
    known = files.get(name.lower())
    if known and known[2] != digest:
        raise Problem(f"two different files would both be the asset {name}")
    files[name.lower()] = (name, source, digest)


def main() -> int:
    parser = argparse.ArgumentParser(
        description="Assemble a Palmhook release folder for palmhook-setup --from.",
        epilog="See the top of this file for the --runtime keys.",
    )
    parser.add_argument("--out", required=True, type=Path, help="folder to write")
    parser.add_argument("--palmhook", help="Palmhook version (default: the workspace version)")
    parser.add_argument("--runtime", nargs="+", action="append", default=[], metavar="PRESET key=value")
    parser.add_argument("--mod", action="append", default=[], metavar="DLL")
    parser.add_argument("--setup", help="palmhook-setup.exe, copied in as a release asset")
    parser.add_argument("--presets", type=Path, default=PRESETS)
    parser.add_argument("--force", action="store_true", help="write into a folder that is not empty")
    args = parser.parse_args()

    try:
        palmhook = args.palmhook or workspace_version()
        presets = json.loads(args.presets.read_text(encoding="utf-8"))
        if not args.runtime and not args.mod:
            raise Problem("nothing to release: give --runtime and --mod")
        if args.out.exists() and any(args.out.iterdir()) and not args.force:
            raise Problem(f"{args.out} is not empty; pass --force to write into it")

        files: dict = {}
        for name in ("LICENSE", "NOTICE.md"):
            source = ROOT / name
            add_file(files, name, source, sha256_of(source))
        instructions = ROOT / "installer" / "START-HERE.txt"
        add_file(files, instructions.name, instructions, sha256_of(instructions))
        runtimes = []
        for spec in args.runtime:
            runtimes.extend(runtime_entries(spec, presets, palmhook, files))
        seen = set()
        for entry in runtimes:
            key = (entry["executable"].lower(), entry["original_sha256"])
            if key in seen:
                raise Problem(f"two runtime entries match {entry['executable']} {entry['original_sha256']}")
            seen.add(key)
        mods = [mod_entry(spec, palmhook, files) for spec in args.mod]
        if len({m["install_as"].lower() for m in mods}) != len(mods):
            raise Problem("two mods have the same file name")
        if args.setup:
            setup = existing(args.setup, "--setup")
            add_file(files, "palmhook-setup.exe", setup, sha256_of(setup))

        args.out.mkdir(parents=True, exist_ok=True)
        for name, source, digest in files.values():
            target = args.out / name
            shutil.copyfile(source, target)
            if sha256_of(target) != digest:
                raise Problem(f"{target} changed while it was copied")
        manifest = {"schema": SCHEMA, "palmhook": palmhook, "runtimes": runtimes, "mods": mods}
        text = json.dumps(manifest, indent=2) + "\n"
        (args.out / "runtimes.json").write_text(text, encoding="utf-8", newline="\n")
        sums = [(hashlib.sha256(text.encode("utf-8")).hexdigest(), "runtimes.json")]
        sums += [(digest, name) for name, _, digest in files.values()]
        lines = "".join(f"{digest}  {name}\n" for digest, name in sorted(sums, key=lambda s: s[1]))
        (args.out / "SHA256SUMS").write_text(lines, encoding="ascii", newline="\n")
    except (Problem, OSError, json.JSONDecodeError) as problem:
        print(f"make_release_folder: {problem}", file=sys.stderr)
        return 1

    print(f"{args.out}: Palmhook {palmhook}, {len(runtimes)} runtime entr{'y' if len(runtimes) == 1 else 'ies'}, {len(mods)} mod(s)")
    print(lines, end="")
    print(f"Check it: palmhook-setup --from \"{args.out}\" --dry-run <runtime folder>")
    return 0


if __name__ == "__main__":
    sys.exit(main())
