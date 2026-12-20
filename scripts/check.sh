#!/bin/sh
# Everything that must pass before a change is done.
set -eu
cd "$(dirname "$0")/.."

scripts/versions.sh
scripts/format.sh --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace --quiet
cargo build --release

# Registry and git packages have a `source` line in Cargo.lock; local crates do not.
if grep -n '^source = ' Cargo.lock; then
    echo "error: external dependency in Cargo.lock" >&2
    exit 1
fi
echo "ok: all checks passed, zero external crates"
