#!/bin/sh
# Formats Rust with rustfmt and Metal with clang-format. Pass --check to only test.
set -eu
cd "$(dirname "$0")/.."

check=0
if [ "${1:-}" = "--check" ]; then
    check=1
fi

if [ "$check" -eq 1 ]; then
    cargo fmt --all -- --check
else
    cargo fmt --all
fi

clang_format=""
if command -v clang-format >/dev/null 2>&1; then
    clang_format=$(command -v clang-format)
elif command -v xcrun >/dev/null 2>&1 && xcrun --find clang-format >/dev/null 2>&1; then
    clang_format=$(xcrun --find clang-format)
else
    echo "error: clang-format is missing" >&2
    exit 1
fi

failed=0
for file in $(git ls-files '*.metal'); do
    if [ "$check" -eq 1 ]; then
        if ! "$clang_format" --dry-run --Werror "$file" >/dev/null; then
            echo "error: $file is not formatted" >&2
            failed=1
        fi
    else
        "$clang_format" -i "$file"
    fi
done

python3 - "$check" <<'PY' || failed=1
import pathlib, subprocess, sys

check = sys.argv[1] == "1"
listed = subprocess.check_output(
    ["git", "ls-files", "-z", "--cached", "--others", "--exclude-standard"]
)
skip = {".png", ".jpg", ".jpeg", ".gif", ".icns", ".ico", ".woff", ".woff2"}
failed = 0
for raw in listed.split(b"\0"):
    if not raw:
        continue
    path = pathlib.Path(raw.decode())
    if not path.is_file() or path.suffix.lower() in skip:
        continue
    data = path.read_bytes()
    if b"\0" in data:
        continue
    if data and not data.endswith(b"\n"):
        print(f"error: {path} has no newline at the end", file=sys.stderr)
        failed = 1
    if b"\r" in data:
        print(f"error: {path} has CRLF line endings", file=sys.stderr)
        failed = 1
    if b"\t" in data:
        print(f"error: {path} contains a tab", file=sys.stderr)
        failed = 1
    for i, line in enumerate(data.splitlines(), 1):
        if line.rstrip(b" \t") != line:
            print(f"error: {path}:{i} has trailing whitespace", file=sys.stderr)
            failed = 1
sys.exit(failed)
PY

exit $failed
