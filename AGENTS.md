# Agent rules

These rules apply to every thread and every chat. `CLAUDE.md` points here.

## Branches and worktrees

- Never edit, commit, or merge on `main`. `main` is only updated by merging a pull request.
- Every new thread or chat gets its own branch and its own git worktree, so work does not collide with another thread.
- If the current checkout is `main`, or another thread is already using this worktree, stop and continue in a new worktree on a new branch.
- Name the branch after the work, in lowercase with hyphens, for example `project-rules` or `faster-generation`.
- Install the commit hook once per clone: `scripts/install-hooks.sh`. It refuses commits on `main`.

## Before a change is done

- Run `scripts/check.sh` on the Mac. It must pass. GitHub does not run the tests, so nobody else will notice.
- Format with `scripts/format.sh` so Rust, Metal, and the scripts stay uniform.
- Performance comes first. Measure with `cargo run --release -p brick-bench` as `PLAN.md` describes. A change that makes any view more than 3 % slower is not committed, unless `PLAN.md` gives it a budget or it wins the time back elsewhere.

## Versions

Each crate has a version `YY.M.N`: year, month, and a running number, for example `26.12.13`. It only helps with debugging. Raising it is optional, and nothing checks it.

## Pull requests

- Open a pull request against `main`. Do not push commits onto `main`.
- GitHub Actions runs `scripts/lint.sh` on Linux, on every pull request and on every push to `main`: format, Clippy and zero crates. It runs no tests and builds no game, as its Macs are often not available.
- Say in the pull request that `scripts/check.sh` passed on the Mac, and for which commit.
- Merge only when both are green: `scripts/lint.sh` on GitHub, and `scripts/check.sh` on the Mac.

## Code

- Zero crates, including dev-dependencies. Only `std` and the system frameworks of macOS. `scripts/lint.sh` fails if `Cargo.lock` lists anything else.
- Code that is not about the game stays out of the game. It goes into its own crate, like `brick-ui`.
- Apple silicon and macOS only.
- Keep `unsafe` at the FFI boundary in `brick-sys` and `brick-gpu`. Document why a block is safe to call.
- Do not leave `dbg!`, `todo!`, or `unimplemented!` in the tree.
- Commit messages are English, like the existing history: a short subject, then a few sentences on what changed and why.

## Skills

Skills live in `.claude/skills/`. Agents that do not load them on their own read the `SKILL.md` that
fits the task: `benchmark`, `ship`, `slop-audit` or `ui-check`.

## Layout

| Path | Role |
|---|---|
| `PLAN.md` | Design, performance numbers, next steps |
| `scripts/check.sh` | `scripts/lint.sh`, tests, release build. Needs a Mac |
| `scripts/lint.sh` | Format, Clippy, zero crates. Runs anywhere |
| `scripts/format.sh` | `cargo fmt` and `clang-format` for `*.metal` |
| `crates/` | Workspace members |
