#!/bin/sh
# Everything that must pass before a change is done. Needs a Mac, as the tests use its GPU.
set -eu
cd "$(dirname "$0")/.."

scripts/lint.sh
cargo test --workspace --quiet
cargo build --release
echo "ok: all checks passed"
