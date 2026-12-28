---
name: benchmark
description: Measure whether a change made the game slower, with brick-bench and the 3 % rule. Always use before committing a change to rendering, shaders, rings or world generation, and when asked for frame times.
argument-hint: "[view] [base ref]"
---

# Benchmark

## Before measuring

Run `pgrep -fl "brickstorm|brick-bench|FL Studio"`. If anything shows up, do not measure: the game,
another session's benchmark or FL Studio makes the numbers wrong, and measuring makes them stutter.
Say what is running and stop. Do not kill it.

## Run

The working tree is compared with a commit, taking turns. Numbers from separate runs cannot be compared.

| Change | Command |
|---|---|
| Not committed yet | `cargo run --release -p brick-bench` |
| Committed on a branch | `cargo run --release -p brick-bench -- --base origin/main` |
| What a setting costs, such as particles | `cargo run --release -p brick-bench -- --against particles=0 --view snow` |
| One view | add `--view "sprint in the forest"` |
| Rings or their rectangles | also `cargo run --release -p brick-bench -- --flights` |
| World generation (CPU) | `cargo run --release -p brick-bench -- --generation` |

Run the command exactly as in the table, as the whole command: no `cd` in front, no redirect to a log,
no `tail`, no loop that waits until the machine is idle. The run says on stderr how far it is, and all
of that hides it from the user.

A full run takes minutes: run it in the background and do nothing heavy meanwhile. `--generation` and
`--flights` measure the working tree only. For generation, run it on the base commit too, one right
after the other. A `--view` name that belongs to the other mode measures nothing and still succeeds, so
check that the table has a row.

## Judge

- More than 3 % slower in any view fails, unless `PLAN.md` gives it a budget or the time is won back.
- More than 7.2 ms in any view fails, whatever it took before.
- Flights fail on holes: the run marks them.
- One view just over 3 % after a full run can be heat. Measure that view again on its own with
  `--view` before calling it a regression.

## Report

Give the table of views with old, new and change, the base commit, and pass or fail. Name any view that
was measured again and both results. Do not write new numbers into `PLAN.md` unless asked.
