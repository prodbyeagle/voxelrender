#!/bin/sh
# Copies the hook in .githooks into this clone, for all of its worktrees. Run it again after a change to
# the hook.
set -eu
cd "$(dirname "$0")/.."

common=$(git rev-parse --git-common-dir)
mkdir -p "$common/hooks"
cp .githooks/pre-commit "$common/hooks/pre-commit"
chmod +x "$common/hooks/pre-commit" .githooks/pre-commit scripts/*.sh
echo "installed pre-commit hook into $common/hooks/pre-commit"
