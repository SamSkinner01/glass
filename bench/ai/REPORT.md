# Phase 9: AI authoring evaluation

**Date:** 2026-12-02
**Tasks:** all 33 in `bench/ai/tasks/`, in 9 categories, each with hidden Glass tests and a Python/pytest baseline.
**Raw data:** `bench/ai/results/phase9-sonnet/` and `bench/ai/results/phase9-haiku/` hold every model reply for every round (`attempts/<lang>/<task>/iter-N.md`), plus `results.json` and `summary.md`. The Phase 3 run is in `bench/ai/results/phase3-early/` (see `REPORT-early.md`).

## How it was run

§10.1 says the model command comes from the user. The user was asleep and asked not to be prompted, so **Claude subagents stood in for the model command**, as in Phase 3. Two models were used:

- **Claude Sonnet.** Its first attempts are the Phase 3 replies, written before ADR-219 and the `index_expr` checker fix. Rescoring them with the current toolchain makes them *not* an independent measurement of parse rate, because the fixes were made after seeing them.
- **Claude Haiku**, a smaller model. Its first attempts are fresh, written against the current `glass spec` *after* every Phase 3 fix. **They are the independent measurement.**

The protocol matched the harness's as closely as possible:

- Each stand-in read only its system prompt (`glass spec` for Glass, nothing for Python) and the harness-generated messages: the first prompt, then the harness's own feedback for later rounds. It never ran a command or saw anything else.
- Replies were scored by `bench/ai/run --score-dir` with the real toolchain, which also generated the feedback for the next round (`feedback-N.md`, the harness's exact text).
- Tasks were independent; each model's 33 tasks were split across three stand-ins.

**Rerun this with the user's `--model-cmd` before drawing firm conclusions.** On 33 tasks, one task is 3 percentage points. Token counts are estimates (characters ÷ 3.6), because the stand-ins don't report usage.

## Results against the v1 targets

| Target (§10.1) | Sonnet | Haiku | Met? |
|---|---|---|---|
| First-attempt parse rate ≥ 98% | 100% (33/33)* | **100% (33/33)** | **yes** |
| Pass rate within 5 iterations ≥ Python's | 100% vs 100% | 100% vs 100% | **yes** |

\* After ADR-219. Before it, Sonnet's first attempts parsed at 97.0%; see `REPORT-early.md`.

## All metrics

| Metric | Sonnet Glass | Sonnet Python | Haiku Glass | Haiku Python |
|---|---|---|---|---|
| First-attempt parse rate | 100% | 100% | 100% | 100% |
| First-attempt type-check rate | 93.9% | 100% | 90.9% | 100% |
| First-attempt test pass rate | 93.9% | 100% | 90.9% | 100% |
| Pass rate within 5 iterations | **100%** | 100% | **100%** | 100% |
| Mean iterations to green | 1.06 | 1.00 | 1.09 | 1.00 |
| Output tokens (all rounds) | 22.3k | 21.2k | 23.9k | 20.3k |
| Input tokens (all rounds) | 436k | 32k | 449k | 32k |
| Ungranted capability attempts (R0009) | 0 | n/a | 0 | n/a |

**Every Glass attempt that type-checked passed all of its hidden tests**, in both models and every round: 66 of 66 attempts. That's the language's central bet. When the checker accepts the program, the program is right. Python reached the same pass rate with no type checker, so on these tasks the comparison is a tie for correctness. Glass's cost is one extra round on 2 to 3 tasks out of 33.

**Tokens.** The output tokens a model writes are nearly the same in both languages (within 5% for Sonnet, 18% for Haiku). Input tokens are 14 times higher for Glass, because every request carries `glass spec` (about 12.7k tokens), which a model needs to write a language it has never seen. That prompt is identical across requests, so provider prompt caching removes most of the cost. A model that learned Glass in training wouldn't need it at all.

By category, both models scored 100% at first attempt on data transformation, JSON APIs, algorithms, concurrency and extension tasks. Every first-attempt miss was in string parsing, CLI tools, file processing or bug fixes, and every one was fixed in round 2. Full per-category tables are in each `summary.md`.

## Every failure, classified

| Model | Task | First-attempt diagnostics | Class | Action |
|---|---|---|---|---|
| Sonnet | `cli_grep` | E0005 ×4 (+ cascades) | **(c)** language invites it | **ADR-219** (assignment as match arm body); passes on first attempt now |
| Sonnet | `dt_pivot_table` | E0504 | **(b)** checker bug | fixed (`index_expr`); passes on first attempt now |
| Sonnet | `cli_todo` | E0207 ×3 | rule as designed | round 2, using the certain fix |
| Sonnet | `sp_semver_sort` | E0207 ×1 | rule as designed | round 2, using the certain fix |
| Haiku | `fp_env_rewrite` | E0101 ×2 (`fs` without `use std.fs`) | **(b)** fix only in a note | **ADR-220:** the missing std import is now a certain fix; round 2 |
| Haiku | `cli_todo` | E0115 (unused `use std.io`) | rule as designed | round 2, using the certain fix |
| Haiku | `fix_compile_errors` | E0601 (`print` without `uses io`) | rule as designed: the task *is* fixing compile errors and this was one of the planted ones | round 2, using the certain fix |

**Recurring failures.** Only one failure recurred: **E0207 (named arguments)** in Sonnet's attempts, firing in 2 of 33 tasks. Each time it was a function with two `String` parameters, called positionally, where a swap compiles but gives a wrong answer (`cmd_by_id(verb, rest, db_path)`, and an asymmetric comparator). ADR-041's threshold for revisiting the rule is E0207 firing on more than 10% of calls with no swap risk; every observed case had real swap risk. **The rule stays.** Haiku never tripped it.

**(a) spec unclear: no failures** in either model, across 66 first attempts. Nothing failed because `LANGUAGE.md` or `STDLIB.md` was missing or wrong.

**`--fix` alone.** All 5 rule-as-designed first-attempt failures, and the ADR-220 case, would check clean after a single `glass check --fix`, with no model round at all. Counting `--fix` as free tooling, both models' first attempts reach **100% type-check and 100% pass** on the current toolchain.

## What this does and doesn't show

- **It shows** that two Claude models, given only the 12.7k-token spec, write Glass that parses 100% of the time and passes hidden tests at the same final rate as Python, with similar output tokens.
- **It doesn't show** that Glass beats Python. These 33 tasks are well-specified and small enough that both models solve every Python task first time, so there's no headroom where Glass's checker could pull ahead. A harder task set, with larger multi-file extension tasks and longer bug-fix programs, was the recommended next step. 0.1.1 added one; [its results](#011-eight-hard-multi-file-tasks) follow.
- **Stand-in caveat:** both models are Claude models. A non-Claude model, or a small local model using `grammar/glass.gbnf` for constrained decoding, may behave differently.

## 0.1.1: eight hard multi-file tasks

**Tasks:** the eight hard tasks added in 0.1.1: four extensions (`ext_job_retries`, `ext_ledger_currency`, `ext_router_params`, `ext_stock_lots`) and four bug fixes (`fix_dep_resolver`, `fix_rate_limiter`, `fix_report_pipeline`, `fix_template_engine`). Their starters are 453 to 744 lines over 8 to 12 modules, 2.5 to 4 times the largest Phase 9 starter (183 lines). An extension changes 6 to 8 modules and several enums, so match sites in other modules must be found. Each bug-fix task has four bugs in three or four modules, and its report leaves one out: only the spec's statement of intended behavior reveals it.
**Raw data:** `bench/ai/results/hard-haiku/` and `bench/ai/results/hard-sonnet/`, laid out like the Phase 9 data.

The protocol was the same as above: Claude Haiku and Claude Sonnet subagents stood in for the model command, with separate stand-ins per language, each reading only its system prompt and the harness's messages. Every round was scored with a copy of `glass` frozen before the first reply was read (built at commit 2505059), so no compiler change made during the run could affect the scores.

| Metric | Sonnet Glass | Sonnet Python | Haiku Glass | Haiku Python |
|---|---|---|---|---|
| First-attempt parse rate | 100% | 100% | 100% | 100% |
| First-attempt type-check rate | 87.5% | 100% | 87.5% | 100% |
| First-attempt test pass rate | 87.5% | 100% | 87.5% | 87.5% |
| Pass rate within 5 iterations | **100%** | 100% | **100%** | 100% |
| Mean iterations to green | 1.13 | 1.00 | 1.13 | 1.13 |
| Output tokens (all rounds) | 31.4k | 28.6k | 33.5k | 30.0k |
| Input tokens (all rounds) | 177k | 59k | 178k | 74k |

Every first-attempt miss, in either language:

| Model | Language | Task | First-attempt failure | Class | Outcome |
|---|---|---|---|---|---|
| Sonnet | Glass | `ext_router_params` | E0405: `Segment.Static(other)` binds a payload field by position | rule as designed (payload fields are matched by name) | round 2. `glass check --fix` alone also makes it pass 21/21 |
| Haiku | Glass | `ext_router_params` | E0207 ×2: `more_specific(...)` and `same_shape(...)`, each taking two `List[Segment]`, called positionally | rule as designed | round 2. `glass check --fix` alone also makes it pass 21/21 |
| Haiku | Python | `ext_stock_lots` | `NameError` on import: `reports.py` uses `@dataclass` without importing it, so none of the 22 tests ran | a static mistake that Python reports only when the code runs | round 2 |

**What it shows:**
- **Parity holds on much larger code.** Both models finished every task in both languages within two rounds. All four unreported bugs were found by both models in both languages, at the first attempt.
- **Correct once it compiles.** Every Glass attempt that type-checked passed all of its hidden tests: 16 of 16 here, and 82 of 82 across both evaluations. No Glass attempt failed a test for a wrong answer, and neither did any Python attempt. These tasks still don't separate the languages on logic.
- **The misses were the same kind in both languages:** a mistake a checker finds without running anything. Glass reported its misses before running, with certain fixes. With `glass check --fix` counted as tooling, both models' Glass first attempts reach 100%. Python reported its one miss as a crash on import.
- **Sonnet still solves every Python task at the first attempt.** Even at this size, there's no headroom for Glass to show an advantage over Python with these models. A weaker or non-Claude model, or larger tasks still, would be needed to measure one.
- **E0207.** `more_specific` compares two route shapes asymmetrically, so a swap is a real bug. `same_shape` is symmetric, so naming its arguments adds nothing. Across both evaluations, 1 of 6 E0207 firings had no swap risk. That's above ADR-041's 10% revisit line, but six firings aren't evidence yet. Watch it in the next run rather than changing the rule now.
- **Tokens.** Glass's output tokens are 10 to 12% above Python's. Its input tokens are 2.4 to 3 times Python's, because every request carries `glass spec`, which matters less beside these larger prompts than it did in Phase 9 (14 times).

