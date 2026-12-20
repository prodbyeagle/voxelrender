#!/bin/sh
# Every crate has its own version. It has to go up with every commit that changes the crate:
# the last number for fixes, the middle one for anything new or different.
set -eu
cd "$(dirname "$0")/.."

failed=0
for crate in crates/*/; do
    manifest="${crate}Cargo.toml"
    version=$(sed -n 's/^version = "\(.*\)"/\1/p' "$manifest")
    # What is not committed yet counts, or else the last commit.
    if [ -n "$(git status --porcelain -- "$crate")" ]; then
        base=HEAD
    else
        base=HEAD~1
        git diff --quiet "$base" HEAD -- "$crate" && continue
    fi
    old=$(git show "$base:$manifest" 2>/dev/null | sed -n 's/^version = "\(.*\)"/\1/p')
    if [ "$version" = "$old" ]; then
        echo "error: $crate changed, but its version is still $version" >&2
        failed=1
    fi
done
exit $failed
