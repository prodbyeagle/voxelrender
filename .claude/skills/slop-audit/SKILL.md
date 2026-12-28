---
name: slop-audit
description: Find junk code (dead code, duplicates, weak tests, stale comments, needless guards) and real bugs, using few tokens. Use when asked for a "slop audit" or to clean up the codebase.
argument-hint: "[diff | full | <path>]"
---

# Slop audit

Report only. Do not change code. File issues only if asked.

## Token budget

- Work alone: no subagents and no workflow.
- The catalog below is the starting point. Search the web for what it misses: at most 5 searches.
- Read each file once. Read a neighbor only to answer a concrete question about a finding.

## Scope

| Argument | Read |
|---|---|
| none or `diff` | Files changed since the last audit: `git diff --name-only <last>..HEAD` |
| `<path>` | Every file under that path |
| `full` | Every file in `crates`, `scripts`, `.githooks`, `.github`, and `assets/*.cfg` |

Last full audit: `074fc2d`, 2026-12-28, issue #90. The one before is #52.

A full audit is about 56,000 lines. Say that it is expensive before starting one. Go crate by crate and
write findings to a scratch file after each, so nothing is read twice. Only if the user asks for
subagents: at most 3, on a cheaper model, one group of crates each.

## Steps

1. Read issues #90 and #52 and the open issues they link. Do not report what is already there, or what
   they list as defended and kept, unless the code has changed.
2. Search the web for real reports of junk that coding agents add, above all newer ones. Do not reread
   the pages under "Sources already read". Use generic queries, without project or personal details.
   A new type needs an example you saw on a page; add it to the catalog and its page to the sources.
3. Read the files in scope in full. Use `rg` for callers and copies across the repo.
4. Challenge every finding: try to prove the code is needed. Drop it if you can. Check:
   - assets that `build.rs` collects (an icon `x.png` is used as `X`, or by name in a `.cfg`)
   - Metal sources, which are joined and compiled at runtime
   - `repr(C)` and FFI layouts, Objective-C selectors
   - files users have on disk (settings, waypoints, presets, explored maps) and command-line flags
   - `PLAN.md`, `README.md`, issues and pull requests that link a file
5. Count each line once. Net lines = removed lines minus replacement lines.
6. Report bugs apart from slop, each with a concrete input that goes wrong. Say what was only read and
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

## Sources already read

- https://arxiv.org/abs/2612.02421
- https://arxiv.org/abs/2612.33355
- https://arxiv.org/html/2412.14137v1
- https://arxiv.org/html/2601.21276v1
- https://arxiv.org/html/2612.22284v1
- https://blog.gaborkozar.me/2026/12/23/against-agentic-coding.html
- https://dev.to/a95yman/the-test-your-ai-rewrote-to-go-green-5gmk
- https://dev.to/arkhan/your-coding-agent-didnt-fix-the-bug-it-just-rewrote-the-test-to-assert-the-failure-3dpo
- https://dev.to/toniantunovic/the-hidden-cost-of-code-duplication-in-ai-assisted-development-2d15
- https://dev.to/yuvrajangadsingh/i-scanned-31-ai-built-repos-each-tool-leaves-behind-a-different-mess-4k3
- https://dev.to/zeybek/the-code-nobody-read-10kd
- https://github.com/Bee-Flow/Bee-Flow/pull/391
- https://github.com/Hamplard-Hub/Hamplard-backend/issues/632
- https://github.com/Human-Agent-Society/reef/pull/2510
- https://github.com/Orva-Studio/hance/pull/64
- https://github.com/Pyrucast/pyrucast/pull/60
- https://github.com/anthropics/claude-code/issues/10170
- https://github.com/anthropics/claude-code/issues/2488
- https://github.com/anthropics/claude-code/issues/31890
- https://github.com/anthropics/claude-code/issues/33781
- https://github.com/anthropics/claude-code/issues/37137
- https://github.com/anthropics/claude-code/issues/42828
- https://github.com/anthropics/claude-code/issues/50701
- https://github.com/anthropics/claude-code/issues/53553
- https://github.com/anthropics/claude-code/issues/5941
- https://github.com/anthropics/claude-code/issues/61305
- https://github.com/anthropics/claude-code/issues/6142
- https://github.com/anthropics/claude-code/issues/65961
- https://github.com/anthropics/claude-code/issues/72191
- https://github.com/anthropics/claude-code/issues/7749
- https://github.com/anthropics/claude-code/issues/85130
- https://github.com/anthropics/claude-code/issues/94170
- https://github.com/appwrite-labs/swoole-rs/pull/5091
- https://github.com/automate-the-things/xkey-android/issues/693
- https://github.com/bex-co/bex/pull/513
- https://github.com/delightening/ipig_system/pull/366
- https://github.com/devinrosen/conductor-ai/issues/3054
- https://github.com/draquel/VoxelWorlds/pull/187
- https://github.com/everruns/everruns/pull/3685
- https://github.com/forrestchang/andrej-karpathy-skills/blob/main/EXAMPLES.md
- https://github.com/fullsend-ai/agents/issues/219
- https://github.com/johngaynor/hive/pull/703
- https://github.com/keaz/aicore/issues/496
- https://github.com/milocaetano/quantick/pull/2010
- https://github.com/mimsy/volute/issues/732
- https://github.com/pauljohanneskraft/Acai/issues/512
- https://github.com/pauljohanneskraft/Acai/pull/638
- https://github.com/pch/rawmakase/pull/245
- https://github.com/rabnab/MolDyAt/pull/261
- https://github.com/schankst/go-xen-api-client/issues/14
- https://github.com/storytold/craft-libs/pull/7514
- https://github.com/thawkins/codemason/pull/255
- https://github.com/vladf1/sloppy-tanks/pull/148
- https://hn.algolia.com/api/v1/items/46771564
- https://kenrinzero.github.io/ai-code-audit-taxonomy/taxonomy/patterns/swallowed-exceptions/
- https://kenrinzero.github.io/ai-code-audit-taxonomy/taxonomy/patterns/unreachable-defensive-guard/
- https://news.ycombinator.com/item?id=45407342
- https://raw.githubusercontent.com/OneMoreLint/korsai/main/docs/rules.md
- https://thai-lint.readthedocs.io/en/latest/clone-abuse-linter/
- https://www.anaconda.com/blog/deslopping-ai-code
- https://www.gitclear.com/ai_assistant_code_quality_2025_research
- https://www.lesswrong.com/posts/TsDcAZJB9sdj57KCo/beware-llms-pathological-guardrailing
- https://www.michaelbromley.co.uk/blog/the-problem-with-your-ai-tests/
