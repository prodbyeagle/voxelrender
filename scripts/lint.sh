#!/bin/sh
# Everything that can be checked without a Mac: format, Clippy and that there are no external crates.
set -eu
cd "$(dirname "$0")/.."

scripts/format.sh --check

# Clippy never links the game, so other systems can check the code for a Mac, too. They need a C
# compiler, for the build script of brick-app, and the target: rustup target add aarch64-apple-darwin
if [ "$(uname)" = Darwin ]; then
    cargo clippy --workspace --all-targets -- -D warnings
else
    cargo clippy --workspace --all-targets --target aarch64-apple-darwin -- -D warnings
fi

# Registry and git packages have a `source` line in Cargo.lock; local crates do not.
if grep -n '^source = ' Cargo.lock; then
    echo "error: external dependency in Cargo.lock" >&2
    exit 1
fi
echo "ok: format and lints passed, zero external crates"
