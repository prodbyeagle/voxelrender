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

Each crate has a version `YY.M.N`: year, month, and a running number, for example `26.12.13`. It helps with debugging. Raising it is optional, and nothing checks it. The one of `brick-app` also goes into `world.cfg`: the game warns when it opens a world from another version, so a change to the land should raise it.

## Pull requests

- Open a pull request against `main`. Do not push commits onto `main`.
- GitHub Actions runs `scripts/lint.sh` on Linux, on every pull request and on every push to `main`: format, Clippy and zero crates. It runs no tests and builds no game, as its Macs are often not available.
- Every push to `main` also builds a nightly and a debug app on a Mac and publishes them as a prerelease, and a release is started by hand, see `.github/workflows/release.yml`. It checks nothing.
- Say in the pull request that `scripts/check.sh` passed on the Mac, and for which commit.
- Merge only when both are green: `scripts/lint.sh` on GitHub, and `scripts/check.sh` on the Mac.

## Code

- Zero crates, including dev-dependencies. Only `std` and the system frameworks of macOS. `scripts/lint.sh` fails if `Cargo.lock` lists anything else.
- Code that is not about the game stays out of the game. It goes into its own crate, like `brick-ui`.
- Apple silicon and macOS only.
- Keep `unsafe` at the boundary to macOS: in `brick-sys`, `brick-gpu` and `window.rs` of `brick-app`. Elsewhere there is only `Pod`, for what goes to the GPU as bytes. New `unsafe` says in a `SAFETY` comment why it is sound. Much of the older code does not.
- Do not leave `dbg!`, `todo!`, or `unimplemented!` in the tree.
- Commit messages are English [Conventional Commits](https://www.conventionalcommits.org): `type(scope): subject`, such as `fix(gen): keep lakes without mountains`. Types: `feat`, `fix`, `perf`, `refactor`, `docs`, `test`, `build`, `ci`, `chore`. The scope is a crate without `brick-`, and optional. One short line, no body: details go into the pull request description. Pull request titles follow the same form.

## Skills

Skills live in `.claude/skills/`. Use them without being asked, when their case comes up. Agents that
cannot load skills read the `SKILL.md` instead.

| When | Skill |
|---|---|
| A change touches what is on screen: `brick-ui`, screens, menus, HUD, map, icons, text | `ui-check`, before saying the change is done |
| A change touches rendering, shaders, rings or world generation | `benchmark`, before committing |
| Committing, pushing or opening a pull request | `ship` |
| The user asks for an audit or a cleanup of the codebase | `slop-audit` |

## Layout

| Path | Role |
|---|---|
| `PLAN.md` | What is open, planned, and broken. Performance numbers and the 3 % rule |
| `docs/history.md` | What was built, and how it works today |
| `scripts/check.sh` | `scripts/lint.sh`, tests, release build. Needs a Mac |
| `scripts/lint.sh` | Format, Clippy, zero crates. Runs anywhere |
| `scripts/format.sh` | `cargo fmt` and `clang-format` for `*.metal` |
| `scripts/bundle.sh` | The app, zipped, as `release`, `nightly` or `dev`. Needs a Mac |
| `crates/` | Workspace members |
