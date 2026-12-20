# Agent rules

These rules apply to every thread and every chat. `CLAUDE.md` points here.

## Branches and worktrees

- Never edit, commit, or merge on `main`. `main` is only updated by merging a pull request.
- Every new thread or chat gets its own branch and its own git worktree, so work does not collide with another thread.
- If the current checkout is `main`, or another thread is already using this worktree, stop and continue in a new worktree on a new branch.
- Name the branch after the work, in lowercase with hyphens, for example `project-rules` or `faster-generation`.
- Install the commit hook once per clone: `scripts/install-hooks.sh`. It refuses commits on `main`.

## Before a change is done

- Run `scripts/check.sh`. It must pass.
- Format with `scripts/format.sh` so Rust, Metal, and the scripts stay uniform.
- If a crate changed, raise its version. See below.
- Performance comes first. Measure with `cargo run --release -p brick-bench` as `PLAN.md` describes. A change that makes any view more than 3 % slower is not committed, unless `PLAN.md` gives it a budget or it wins the time back elsewhere.

## Versions

Each crate has its own version `YY.M.N`:

- `YY` is the year without the century. December 2026 is `26`.
- `M` is the month, 1 to 12, without a leading zero. December is `12`, January is `1`.
- `N` counts the versions of that crate in that month, starting at `1`.

The first change to a crate in a month sets `N` to `1`. Every later commit in the same month that changes the crate raises `N` by one. Unchanged crates keep their version. `scripts/versions.sh` checks this.

Example: on 20 December 2026 the thirteenth change to a crate that month is `26.12.13`.

## Pull requests

- Open a pull request against `main`. Do not push commits onto `main`.
- GitHub Actions runs `scripts/check.sh` on every pull request and on every push to `main`.
- Merge only when that check is green.

## Code

- Zero crates, including dev-dependencies. Only `std` and the system frameworks of macOS. `scripts/check.sh` fails if `Cargo.lock` lists anything else.
- Code that is not about the game stays out of the game. It goes into its own crate, like `brick-ui`.
- Apple silicon and macOS only.
- Keep `unsafe` at the FFI boundary in `brick-sys` and `brick-gpu`. Document why a block is safe to call.
- Do not leave `dbg!`, `todo!`, or `unimplemented!` in the tree.
- Commit messages are English, like the existing history: a short subject, then a few sentences on what changed and why.

## Layout

| Path | Role |
|---|---|
| `PLAN.md` | Design, performance numbers, next steps |
| `scripts/check.sh` | Versions, format, Clippy, tests, release build |
| `scripts/format.sh` | `cargo fmt` and `clang-format` for `*.metal` |
| `scripts/versions.sh` | Per-crate `YY.M.N` versions |
| `crates/` | Workspace members |
