---
name: ship
description: Turn finished work into a pull request the way AGENTS.md asks. Use when asked to ship, commit and open a PR, or get a change ready.
---

# Ship

`AGENTS.md` has the rules. These are the steps in order. Stop at the first one that fails and say why.

1. **Branch.** `git branch --show-current`. On `main`, make a branch in a new worktree first, named after
   the work, in lowercase with hyphens. Check `git status`: commit only files that belong to this work.
2. **Format.** `scripts/format.sh`.
3. **Speed.** If the change touches rendering, shaders, rings or world generation, use the `benchmark`
   skill. If it could not be measured, say so in the pull request.
4. **Commit.** English, a short subject, then a few sentences on what changed and why. Never skip hooks.
5. **Check.** `scripts/check.sh` on the committed state. It needs a Mac and must pass. Note
   `git rev-parse --short HEAD`. Any later commit means running it again.
6. **Pull request** against `main`. Say what changed and why, `scripts/check.sh passed on the Mac for
   <commit>`, the benchmark result if there is one, and `Fixes #n` for issues it closes.
7. **Merge** only when asked, and only when `scripts/lint.sh` is green on GitHub and `scripts/check.sh`
   passed for the last commit. Never push to `main`.

The repository is public: no local paths or personal details in commits or pull requests.
