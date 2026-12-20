#!/bin/sh
# Points this clone at the hooks in .githooks, including every worktree.
set -eu
cd "$(dirname "$0")/.."

common=$(git rev-parse --git-common-dir)
mkdir -p "$common/hooks"
cp .githooks/pre-commit "$common/hooks/pre-commit"
chmod +x "$common/hooks/pre-commit" .githooks/pre-commit scripts/*.sh
echo "installed pre-commit hook into $common/hooks/pre-commit"
