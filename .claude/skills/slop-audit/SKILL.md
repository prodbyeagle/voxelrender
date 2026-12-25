---
name: slop-audit
description: Find junk code (dead code, duplicates, weak tests, stale comments, needless guards) and real bugs, using few tokens. Use for "slop audit", "clean up the codebase" or a check before a pull request.
argument-hint: "[diff | full | <path>]"
---

# Slop audit

Report only. Do not change code. File issues only if asked.

## Token budget

- Work alone: no subagents, no workflow, no web search. The catalog below replaces research.
- Read each file once. Read a neighbor only to answer a concrete question about a finding.

## Scope

| Argument | Read |
|---|---|
| none or `diff` | Files changed since the last audit: `git diff --name-only <last>..HEAD` |
| `<path>` | Every file under that path |
| `full` | Every file in `crates`, `scripts`, `.githooks`, `.github`, and `assets/*.cfg` |

Last full audit: `b1da1c8`, 2026-12-25, issue #52.

A full audit is about 41,000 lines. Say that it is expensive before starting one. Go crate by crate and
write findings to a scratch file after each, so nothing is read twice. Only if the user asks for
subagents: at most 3, on a cheaper model, one group of crates each.

## Steps

1. Read issue #52 and the open issues it links. Do not report what is already there, or what it lists
   as defended and kept, unless the code has changed.
2. Read the files in scope in full. Use `rg` for callers and copies across the repo.
3. Challenge every finding: try to prove the code is needed. Drop it if you can. Check:
   - assets that `build.rs` collects (an icon `x.png` is used as `X`, or by name in a `.cfg`)
   - Metal sources, which are joined and compiled at runtime
   - `repr(C)` and FFI layouts, Objective-C selectors
   - files users have on disk (settings, waypoints, presets, explored maps) and command-line flags
   - `PLAN.md`, `README.md`, issues and pull requests that link a file
4. Count each line once. Net lines = removed lines minus replacement lines.
5. Report bugs apart from slop, each with a concrete input that goes wrong. Say what was only read and
   not run.

## Catalog

| Type | Spot | Not slop when |
|---|---|---|
| Test that cannot fail | No production code called, expected value computed like the code, returns early | Slow reference compared with fast code |
| Weak assert | Only "not empty" or a total, though the exact result is known | The bound is the contract |
| Test bent to a bug | Expected values changed together with the code | The behavior changed on purpose |
| Narrating comment | Repeats the next line or the signature | Says why, a unit, an invariant or a safety rule |
| History comment | "used to", "now", "moved from" | Link that explains a workaround still there |
| Stale text | A claim in a comment or doc that the code contradicts | Clearly marked history |
| Leftover | Finished plans, reports, screenshots, debug prints | Still linked or used |
| Empty wrapper | Passes the same arguments on | Adds a type, unit, invariant or safe boundary |
| Speculative abstraction | A trait or config object with one use | A second user exists today |
| Unused knob | Every caller passes the same, field never read | Layout shared with a shader |
| Dead code | `pub` item only named where defined, unused shader function | Called by name from Metal, FFI or Objective-C |
| Unneeded legacy | Aliases and old paths nobody relies on | Reads data users have on disk |
| Impossible case | Fallback for input no caller can produce | Input from disk, user, OS or GPU |
| Silent error | `let _ =`, `.ok()`, `unwrap_or_default` on load | Harmless best effort |
| Fake fallback | Made-up result after a failure | Visible, logged and tested |
| Duplicate logic | Same behavior under other names | Measured hot-path specialization |
| Retyped constant | Same rule typed twice, Rust and Metal mirrors with no check | Equal by coincidence |
| Needless per-frame work | Allocation, clone or lookup every frame | Cold path, or no difference in the benchmark |

## Report

One table: type, findings, net lines, risk, main files. Then bugs by severity. Keep it short, and give
line ranges only on request or in issues. Issues are public: no local paths, link lines at a commit.
