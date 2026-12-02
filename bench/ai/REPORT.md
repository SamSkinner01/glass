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


## After 0.2.1: six tasks built to break the Python ceiling

**Why:** on every earlier task, Sonnet solved Python at the first attempt, so the benchmark couldn't separate the languages. These six tasks were written to be hard enough that a strong model misses something at its first attempt, in either language. The difficulty comes from rules, not vagueness: every rule a test checks is stated in the spec.
**Tasks:**
- four spec-heavy single-package tasks:
  - `alg_recurrence`: RRULE-style date recurrences, with week numbering and ordered parse errors;
  - `alg_spreadsheet`: a formula evaluator, with Excel precedence, fixed-point rounding, criteria functions and static cycle detection;
  - `alg_unified_diff`: a line diff with exact tie-breaks, unified output, a strict multi-file patch applier and a diffstat;
  - `dt_expense_split`: a multi-currency expense split, with half-even conversion, largest-remainder shares and greedy settlement.
- two large multi-file tasks:
  - `ext_fulfillment_backorders`: a 1,492-line starter in 16 modules, where the change touches 10;
  - `fix_mini_interpreter`: 1,635 lines in 15 modules, with five bugs, two of them unreported.

They have 43 to 50 hidden tests each, 283 in all.
**Raw data:** `bench/ai/results/hard2-haiku/` and `bench/ai/results/hard2-sonnet/`, laid out like the earlier runs.

**Protocol:** as before. Claude Haiku and Claude Sonnet subagents stood in for the model command, with separate stand-ins per model and language, each handling three tasks. A stand-in read only its system prompt (`glass spec` for Glass, nothing for Python) and the harness's messages, written by `bench/ai/tools/standin_prompts.py`. It ran nothing. Every round was scored with a `glass` frozen before the first reply was read. That build was commit 9467968 plus the `Some(..)`/`Ok(..)`/`Err(..)` fix below, which was made while the tasks were being written, before any stand-in started.

**How the tasks were tuned, which biases the comparison:**
- Each task's author tested it against blind, one-shot Sonnet attempts in Python, and added rules until such attempts failed tests.
- No Glass attempt was used for tuning.
- So any difference below is tilted against Python.
- Even so, careful Sonnet attempts kept passing the final Python specs of `alg_recurrence`, `alg_unified_diff` and `dt_expense_split` during authoring.

| Metric | Sonnet Glass | Sonnet Python | Haiku Glass | Haiku Python |
|---|---|---|---|---|
| First-attempt parse rate | 100% | 100% | 100% | 100% |
| First-attempt type-check rate | 83% (5/6) | 100% | 67% (4/6) | 100% |
| First-attempt test pass rate | 83% (5/6) | **100% (6/6)** | 67% (4/6) | 83% (5/6) |
| First attempt with `glass check --fix` applied | **100%** | n/a | **100%** | n/a |
| Pass rate within 5 iterations | 100% | 100% | 100% | 100% |
| Mean iterations to green | 1.17 | 1.00 | 1.33 | 1.17 |
| Lines written at the first attempt | 5,727 | 4,019 | 5,575 | 4,224 |
| Output tokens, all rounds (estimated, characters ÷ 4) | 56k | 35k | 58k | 42k |
| Input tokens, all rounds (estimated) | 153k | 54k | 198k | 63k |

Every first-attempt miss, in either language:

| Model | Language | Task | First-attempt failure | Class | Outcome |
|---|---|---|---|---|---|
| Sonnet | Glass | `alg_spreadsheet` | E0405 ×11: payload bound by position, as in `Val.N(x)` and `Tok.Word(w)`, on variants with **one** field each | rule as designed (payload fields are matched by name) | round 2. `glass check --fix` alone makes it pass 44/44 |
| Haiku | Glass | `alg_spreadsheet` | E0404: `Some(..)`, by analogy with `Type.Variant(..)` | rule as designed. The certain fix (`Some(_)`) is new; see below | round 2. `--fix` alone: 44/44 |
| Haiku | Glass | `ext_fulfillment_backorders` | E0009 ×2: a continued expression with `-` at the start of the next line | rule as designed | round 2. `--fix` alone: 43/43 |
| Haiku | Python | `alg_unified_diff` | 49/50: a second `\ No newline` line after a complete hunk was taken as part of the body instead of being an error | logic | round 2 |

**What it shows:**
- **The ceiling holds.** Both models solved all six tasks in both languages within two rounds. Sonnet's Python passed every task at the first attempt again, and so did Haiku's on five of six. At least for Claude models, more precise rules don't make a fully specified task hard. Careful models implement what is written, even non-local rules such as the diff's fewest-hunks requirement and the restock's two-pass fill.
- **Glass's logic was right every time.** Every Glass first attempt that type-checked passed every hidden test. The three that didn't type-check each failed on one mechanical rule, and applying the checker's certain fixes alone made each pass all its tests. That is 12 of 12 type-checked Glass attempts here, and 94 of 94 across all three AI evaluations.
- **Python's one miss was logic; Glass's were all syntax-level.**
  - Haiku's Python diff ran and failed a test, and needed a second model round.
  - Every Glass miss was caught before anything ran, with a certain fix. With `glass check --fix` counted as tooling, both models' Glass first attempts reach 100%, while Haiku's Python stays at 83%.
  - One run of six tasks is too small to call that a difference.
- **Glass costs more tokens.**
  - Glass needed 32% (Haiku) to 42% (Sonnet) more lines than Python, and 39% (Haiku) to 62% (Sonnet) more output tokens.
  - That's a larger gap than on the earlier hard tasks (10 to 12%). These tasks lean on things Python's standard library gives for free: `datetime` for the calendar, and `decimal`.
  - Input tokens are 2.8 to 3.2 times Python's, because of `glass spec`.

**Changes made from this run** (they don't change the scores above):
- **E0404 `Some(..)`, `Ok(..)`, `Err(..)`.** These used to fail with "takes exactly one pattern", which has no fix. They now say "`Some` holds one value, not fields: write `Some(_)`", with a certain fix. A task author hit `Err(..)`; Haiku later hit `Some(..)`. The fix was in the frozen build.
- **E0013 named-argument shorthand.** `f(width:)` used to say "expected an expression". It now says "`width:` needs a value: arguments have no shorthand", with the certain fix `width: width`. A task author hit it. This came after the frozen build, but no stand-in wrote it.
- **The benchmark's own linter (`tools/glass_lint.py`)** had three false positives, which the task authors found. It flagged E0009 on a `-` line that starts a block, `..name` as a field access, and a type argument in a lambda parameter as a parameter name. All three are fixed.

**Open question for the language: E0405 on single-field variants.**
- Twice now, E0405 alone stood between Sonnet and a first-attempt pass: `Segment.Static(other)` in 0.1.1, and eleven bindings here.
- Every one was a variant with a single field, where a positional binding can't be ambiguous. Neither can it be for `Some(x)`, which Glass already allows.
- Allowing `Variant(x)` when the variant has exactly one field would have made Sonnet's Glass first attempts 6 of 6 here.
- That changes ADR-049 (patterns match payload fields by name), so it is left for a decision rather than made here.

**Protocol notes:**
- Two stand-ins briefly broke the no-commands rule, and neither affects the scores:
  - One Haiku stand-in read its own assigned prompt files with `cat` instead of the Read tool.
  - One Sonnet stand-in tried to write its round-2 reply with a script; the permission check denied it, and it wrote the file by hand.
- Token counts are estimates, because stand-ins don't report usage.
