"""Check that the repository holds nothing the publishing policy forbids.

Palmhook publishes its own code and documentation, and names and hashes from
the game. It never publishes game files or anything taken from them. This
check runs in CI on every push and pull request, and before every release:

- no executables, libraries, debug symbols, game archives, images, audio or
  video (by extension);
- no file larger than 2 MB;
- no paths from a developer's machine (user folders, local game folders);
- no email addresses.

It checks the files Git tracks (`git ls-files`), or every file under the
repository when Git is unavailable, skipping build output.

Usage: python -I tools/check_publish_policy.py [repo root]
Exit code 0 when clean, 1 with a list of problems otherwise.
"""
import os
import re
import subprocess
import sys
from pathlib import Path

MAX_BYTES = 2 * 1024 * 1024

# Never in the repository: binaries, symbols, game archives and resources,
# images, audio, video and font binaries outside the website's licensed set.
FORBIDDEN = re.compile(
    r"\.(exe|dll|pdb|lib|exp|so|dylib|sys|msi|rpf|ttpf|xvd|xex|ysc|ydr|ydd|yft|ytd|ymap|ytyp|ybn|awc"
    r"|dds|png|jpe?g|gif|webp|bmp|tga|ico|psd|wav|ogg|mp3|flac|bik|bk2|mp4|webm|mkv|avi|mov"
    r"|ttf|otf|zip|7z|rar|bin|dmp|sav)$",
    re.IGNORECASE,
)

# Files that may break a rule above, each with the reason. Keep this short.
ALLOWED = {
    # The website's own fonts, each shipped with its OFL licence text.
    "website/src/assets/overpass.woff2": "OFL font",
    "website/src/assets/overpass-mono.woff2": "OFL font",
}

# Text that points at a developer's machine.
LOCAL_PATH = re.compile(
    r"[A-Za-z]:[\\/]+(?:Users[\\/]+(?!<|%|\$|Public\b)[A-Za-z0-9._-]+|GTA6\b)"
    r"|ztrx-state|americas_scripts|tmp[\\/]extracted",
    re.IGNORECASE,
)
EMAIL = re.compile(r"\b[A-Za-z0-9._%+-]+@[A-Za-z0-9-]+(?:\.[A-Za-z0-9-]+)*\.[A-Za-z]{2,}\b")
# Placeholders and package-style names that look like addresses but are not.
EMAIL_OK = re.compile(r"@(?:example\.(?:com|org)|users\.noreply\.github\.com)$", re.IGNORECASE)

SKIP_DIRS = {".git", "target", "node_modules", "dist", "local", "__pycache__"}
TEXT_LIMIT = MAX_BYTES  # text files are scanned whole; larger ones already fail
# Lock files list package names such as `@scope/name@1.0.0`.
NO_EMAIL_SCAN = {"website/bun.lock", "Cargo.lock"}
# The policy files themselves spell out the patterns they reject.
NO_PATH_SCAN = {"tools/check_publish_policy.py", "website/publish-check.test.ts"}


def tracked(root: Path) -> list[str]:
    try:
        out = subprocess.run(
            ["git", "-C", str(root), "ls-files", "-z"],
            check=True,
            capture_output=True,
        ).stdout
        files = [f for f in out.decode("utf-8").split("\0") if f]
        if files:
            return files
    except (OSError, subprocess.CalledProcessError):
        pass
    found = []
    for dirpath, dirnames, filenames in os.walk(root):
        dirnames[:] = [d for d in dirnames if d not in SKIP_DIRS]
        for name in filenames:
            found.append(Path(dirpath, name).relative_to(root).as_posix())
    return found


def is_text(data: bytes) -> bool:
    return b"\0" not in data[:8192]


def check(root: Path) -> list[str]:
    problems = []
    for rel in sorted(tracked(root)):
        path = root / rel
        if not path.is_file():
            continue
        size = path.stat().st_size
        if rel in ALLOWED:
            continue
        if FORBIDDEN.search(rel):
            problems.append(f"{rel}: file type not allowed")
            continue
        if size > MAX_BYTES:
            problems.append(f"{rel}: {size / 1048576:.1f} MB is over the 2 MB limit")
            continue
        data = path.read_bytes()
        if not is_text(data):
            problems.append(f"{rel}: binary file")
            continue
        text = data.decode("utf-8", errors="replace")
        if rel not in NO_PATH_SCAN:
            for m in LOCAL_PATH.finditer(text):
                line = text.count("\n", 0, m.start()) + 1
                problems.append(f"{rel}:{line}: machine path {m.group()!r}")
        if rel not in NO_EMAIL_SCAN:
            for m in EMAIL.finditer(text):
                if not EMAIL_OK.search(m.group()):
                    line = text.count("\n", 0, m.start()) + 1
                    problems.append(f"{rel}:{line}: email address")
    return problems


def main() -> int:
    root = Path(sys.argv[1] if len(sys.argv) > 1 else Path(__file__).resolve().parent.parent)
    problems = check(root)
    for p in problems:
        print(p)
    if problems:
        print(f"{len(problems)} problem(s). See docs/legal.md and CONTRIBUTING.md.")
        return 1
    print("publish policy: clean")
    return 0


if __name__ == "__main__":
    sys.exit(main())
