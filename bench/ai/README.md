# AI-authoring benchmark

This benchmark measures how well AI models write Glass compared with Python (PROMPT.md §10.1, ADR-150). Each task is a small programming job with hidden tests, written once for Glass and once for Python. The harness gives a model the task, runs the toolchain on its answer, feeds the diagnostics back, and repeats for up to five rounds.

Everything here is Python 3 standard library only.

**Status (2026-12-02):** 41 tasks. With the current `target/release/glass`, every reference passes its hidden tests in both languages (`bench/ai/run --reference --lang both`), and every bug-fix and extension starter fails them. `target/release/glass` may lag behind the debug build: pass `--glass` or set `$GLASS` to choose.

```
bench/ai/
  run                 the harness (executable)
  mock_server.py      local JSON API server for json_api and concurrency tasks
  pytest_lite.py      stand-in for pytest when it isn't installed
  tools/glass_lint.py heuristic Glass rule checks used by --validate
  tasks/<id>/         one directory per task (format below)
  results/            default output directory; only the published runs are committed
```

## Running it

```sh
# Measure a model on Glass, then on Python, 5 rounds each:
bench/ai/run --model-cmd "my-model-wrapper" --lang both

# Phase 3: parse and type-check rates only, nothing runs:
bench/ai/run --model-cmd "my-model-wrapper" --check-only

# Some tasks, 4 at a time, into a chosen directory:
bench/ai/run --model-cmd "..." --tasks 'api_*,conc_*' --jobs 4 --out /tmp/run1

# Score attempts that already exist on disk (no model is called):
bench/ai/run --score-dir /tmp/run1 --lang glass

# Check that the hidden tests pass on the reference solutions:
bench/ai/run --reference --lang both

# Check the task files themselves (layout, parse, type-check, lint):
bench/ai/run --validate
```

| Option | Meaning |
|---|---|
| `--model-cmd CMD` | Shell command that reads a prompt on stdin and writes the completion to stdout. |
| `--score-dir DIR` | Score attempts on disk instead of calling a model (layout below). |
| `--reference` | Score the reference solutions: Glass `reference/`, Python `baseline/*.py`. Exits 1 if any isn't green. |
| `--validate` | Check every task's layout and `meta.json`, parse every `.gls` file (`glass fmt --check`), type-check reference + hidden tests as a package (`glass check`), type-check starters, lint, and compile the Python files. |
| `--lang glass\|python\|both` | Language to measure (default `glass`). |
| `--check-only` | Stop after `glass check` (Python: after compiling). An attempt is green when it checks clean. |
| `--tasks GLOB` | Task ids to run, comma-separated globs (default `*`). |
| `--iterations N` | Model rounds per task (default 5). |
| `--out DIR` | Output directory (default `bench/ai/results/<timestamp>`; for `--score-dir`, the scored directory). |
| `--glass PATH` | The `glass` binary. Default: `$GLASS`, then `target/release/glass`, then `target/debug/glass` (with a warning when the debug build is newer than the release build). |
| `--prompt-format text\|text-nosystem\|json` | How the conversation is written to the model command (below). Default `text`. |
| `--jobs N` | Tasks to run in parallel (default 1). |
| `--model-timeout S`, `--model-retries N`, `--check-timeout S`, `--test-timeout S` | Limits (defaults 900, 2, 120, 300). |
| `--keep-scratch` | Keep each task's scratch package and record its path. |

The harness never substitutes a model of its own: without `--model-cmd`, `--score-dir`, `--reference` or `--validate` it stops with an error (§10.1).

## The model command

The command runs under `/bin/sh -c` in the repository root, once per round, and is stateless: every call gets the whole conversation so far.

- **stdin** depends on `--prompt-format`:
  - `text` (default): the system prompt in `<system>...</system>`, then each turn as `<user>...</user>` or `<assistant>...</assistant>`.
  - `text-nosystem`: the same without the system block; a one-message conversation is sent as the bare message. Use it with tools that take the system prompt separately, for example `--model-cmd 'llm -s "$(cat "$BENCH_SYSTEM_FILE")"'`.
  - `json`: `{"system": "...", "messages": [{"role": "user", "content": "..."}, ...]}`, for a wrapper around a chat API.
- **Environment:** `BENCH_SYSTEM_FILE` (path to the system prompt), `BENCH_PROMPT_FORMAT`, `BENCH_LANG`, `BENCH_TASK`, `BENCH_ITERATION`.
- **stdout** is the completion. A non-zero exit or empty output is retried (`--model-retries`); if it still fails, the task is reported as `model_error` and left out of the rates.
- **Token counts:** if the command prints a line `BENCH_USAGE {"input_tokens": N, "output_tokens": M}` to stderr, those numbers are used. Otherwise both are estimated as characters / 4, and the results say so.

### What the model sees

- **Glass system prompt:** exactly the output of `glass spec` (the language reference and the stdlib listing), nothing else. **Python:** no system prompt.
- **First user message:** the task's `task.md` (Python: `baseline/task.md`), then any starter files as fenced blocks, then the answer format.
- **Answer format:** every file the model creates or changes, complete, in a fenced block whose info string names the path:

  ````
  ```glass path=src/solution.gls
  ...
  ```
  ````

  Parsing is forgiving: fences of three or more backticks or tildes; `path=`, `file=`, `filename=` or `title=`; a bare path in the info string (`glass src/a.gls`); a first-line comment (`// src/a.gls`); or a path in the line just before the fence. A single unlabeled block is saved as the task's single expected file. Glass paths without `src/` get it added. Files the model leaves out keep their previous contents. The hidden test file's name is reserved, and the harness writes `glass.toml` itself.
- **Feedback:** after a failing round the next user message holds the tool output: the `glass check --json` diagnostics (errors and warnings, one JSON object per line), or the failing `glass test --json` results, or for Python the compile error or pytest output, truncated to 12,000 characters. It ends by asking for the fixed files in the same format.

## One round, step by step

**Glass.** The scratch package is `glass.toml` (package `bench_task`) plus the starter files plus every file the model has written so far.
1. `glass check --json .` on the package **without** the hidden tests. Any `E00xx` error means the attempt didn't parse; any error means it didn't type-check.
2. Unless `--check-only`: the hidden test files are copied in, the mock server is started if the task needs one, and `glass test --json --allow ... .` runs. The hidden tests are removed again afterwards.
3. The attempt is green when every hidden test passed. `glass test --json` prints one line per test, such as `{"test": "parse rename", "status": "failed", "failure": {...T0001 diagnostic...}, "panic_code": "R0009", ...}`; the lines are matched to the hidden tests by name (`test "..."` names in the hidden files), and a hidden test without a passing line counts as failed. If the hidden tests don't type-check against the attempt (a wrong signature), `glass test` prints ordinary diagnostics instead and every test counts as failed. Without per-test lines the exit status decides.

**Python.** The model's `.py` files are compiled (parse = type-check for Python, which has no checker in this loop), then the hidden `test_*.py` runs under `python3 -m pytest` if it's installed, or `pytest_lite.py` otherwise. `pytest_lite.py` rewrites asserts the way pytest does, so a failing comparison shows both values and where they first differ; the Python baseline gets feedback of the same quality either way.

Each round also records the static effect set `glass check` reports (`effects`), so an attempt that declares `net` or `fs` where the task needs neither is visible even if the tests never reach the call.

If a tool reports `not implemented` (the toolchain is still being built), the task is marked `tool_error` and left out of the rates.

## Metrics

Per task, then per category and overall, for each language (`results.json`, `summary.md`):

| Metric | Definition |
|---|---|
| first-attempt parse rate | round 1 produced files and had no `E00xx` error (Python: compiled) |
| first-attempt type-check rate | round 1 had no `glass check` error (Python: compiled) |
| first-attempt test pass rate | round 1 was green |
| pass rate within N | green in any round up to `--iterations` |
| mean iterations to green | over the tasks that went green |
| total tokens | input + output over all rounds (reported or estimated) |
| ungranted capability attempts | `R0009` diagnostics in `glass test` output (Glass only) |

`results.json` also counts error codes over all rounds and over first attempts, for the failure classification in `REPORT.md` (§10.1: spec unclear, diagnostic unhelpful, or the language invites the mistake). §10.1's targets: a first-attempt parse rate of at least 98%, and a Glass pass rate within 5 rounds at least equal to Python's.

## Output layout, and scoring attempts on disk

```
OUT/
  results.json  summary.md  system_prompt_glass.txt  system_prompt_python.txt
  glass/<task>/iter-1/prompt.txt       what was sent to the model
                      completion.md    what it answered
                      files/...        the files extracted from the answer
                      usage.json       token counts, if the command reported them
                      feedback.md      what the harness answered
  python/<task>/iter-1/...
```

`--score-dir DIR` reads the same layout, so a run can be rescored with a newer toolchain. For each task it looks in `DIR/<lang>/<task>/` and then `DIR/<task>/`, and takes rounds `iter-1`, `iter-2`, ... (also `attempt-N` or `N`) in order until one is green. A round is a directory holding `completion.md` (parsed with the same fence rules) or, failing that, `files/` (used as is), or a single file `iter-N.md`. `usage.json` is used if present; otherwise tokens are estimated from the reconstructed prompt and the completion.

## Task format

```
tasks/<id>/
  task.md            the Glass spec the model sees
  meta.json          category, difficulty, grants, files
  tests/src/*.gls    hidden Glass tests (copied into the package's src/)
  reference/src/*.gls  a correct Glass solution: every file the model is expected to write
  starter/src/*.gls  bug_fix and extension only: the code the model starts from
  mock.json          json_api and concurrency tasks: mock server routes
  baseline/
    task.md          the same task for Python
    test_solution.py hidden pytest tests with the same cases
    *.py             the reference Python solution (e.g. solution.py)
    starter/*.py     bug_fix and extension only
```

**Ids** are prefixed by category: `dt_` data transformation, `sp_` string parsing, `api_` JSON APIs, `fp_` file processing, `alg_` algorithms, `cli_` CLI tools, `conc_` concurrency, `fix_` bug fixes, `ext_` extensions.

**meta.json**

```json
{
  "id": "api_repo_stars",
  "category": "json_api",
  "difficulty": "easy",
  "allow": ["env=BENCH_MOCK_URL", "net=127.0.0.1:{port}"],
  "mock_server": true,
  "files": ["src/solution.gls"],
  "python_files": ["solution.py"],
  "summary": "One line for the task table."
}
```

- `category`: `data_transformation`, `string_parsing`, `json_api`, `file_processing`, `algorithms`, `cli_tools`, `concurrency`, `bug_fix` or `extension`. `difficulty`: `easy`, `medium` or `hard`, aimed at what a strong model solves in one to three rounds.
- `allow`: the `--allow` grants `glass test` gets; `{port}` becomes the mock server's port. Tests' own `fs` use needs no grant (below).
- `files`: the Glass files the model is expected to write or change; `python_files` likewise. Each must exist in `reference/` (Python: `baseline/`) and be named in `task.md`.
- `starter_compiles` (bug_fix only, default `true`): whether the broken starter type-checks. `--validate` checks the claim.

### How the hidden tests reach the solution

A task is a Glass **package** (§4.11, guide chapter 9). The harness writes `glass.toml`; the model writes modules under `src/`; the hidden tests are one more module, `src/bench_tests.gls`, that imports the solution's `pub` items like any other module would:

```glass
use solution.{DurationError, parse_duration}

test "single units" {
    assert(parse_duration("90s") == Ok(90))
}
```

So `task.md` must make every item the tests use `pub`, and give its exact signature. A model that gets a signature wrong sees the resulting type errors in `src/bench_tests.gls` when `glass test` checks the package; those count as test failures, not check failures, because round 1's check runs without the hidden tests. The tests are `test` blocks, so they may use any effect without `uses`, but helper functions in the test module declare theirs.

The Python side mirrors this: `baseline/test_solution.py` does `from solution import ...`. Error enums become exception classes whose definitions `baseline/task.md` gives verbatim, so the tests can check the same cases. The test files use plain `assert` and no pytest features, so they run under real pytest and under `pytest_lite.py`.

### Effects in tests

- **Files:** `glass test` roots `fs` in a fresh temporary directory, readable and writable without a grant, and relative paths resolve there. File-processing tests write their inputs with relative paths and pass them to the solution. The Python tests use `tempfile.TemporaryDirectory()` and absolute paths.
- **Network:** tasks with `"mock_server": true` get a mock server (below). Its address reaches the tests through the environment variable **`BENCH_MOCK_URL`** (`http://127.0.0.1:PORT`), read in the test module with `std.env`, which is why those tasks grant `env=BENCH_MOCK_URL` and `net=127.0.0.1:{port}`. The solution never reads the environment: its functions take a `base_url` parameter, and the tests pass the address in.
- **Anything else** the solution tries without a grant panics with R0009, which the harness counts.

### Mock server

`mock_server.py --routes tasks/<id>/mock.json` binds a free port on 127.0.0.1, prints `MOCK_PORT <port>`, and serves until killed. The harness starts a fresh server for every test run, so stateful routes start over each round.

```json
{"routes": [
  {"method": "GET", "path": "/users/ada/repos", "status": 200, "json": [{"name": "engine"}]},
  {"method": "GET", "path": "/items", "query": {"page": "2"}, "json": {"items": [], "next_page": null}},
  {"method": "POST", "path": "/orders", "require_headers": {"Authorization": "Bearer t0k3n"},
   "expect_json": {"sku": "A-1", "quantity": 2}, "status": 201, "json": {"orderId": "o-1"}},
  {"method": "GET", "path": "/flaky", "responses": [{"status": 503, "json": {}}, {"status": 200, "json": {"ok": true}}]},
  {"method": "GET", "path": "/slow/1", "delay_ms": 200, "group": "slow", "json": {"id": 1}},
  {"method": "GET", "path": "/garbled", "text": "[{\"name\": "}
]}
```

- The first route whose method, path, `query` (a subset of the request's query), `match_json` (the whole request body, compared as JSON) and `match_headers` match wins; nothing matching gives 404 `{"error": "no route"}`. Use `match_json` to answer different bodies on one path.
- Once a route has matched, a `require_headers` mismatch gives 401 and an `expect_json` body mismatch gives 400. Header names are case-insensitive.
- `responses` answers successive matching requests in order, then repeats the last one.
- `json` sends a JSON body; `text` sends a raw body (for malformed JSON).
- `group` counts requests: `GET /__stats` returns `{"slow": {"requests": 5, "max_in_flight": 3}}`, so a concurrency test can check a parallelism limit. Only upper bounds are safe to assert: the VM runs tasks on one OS thread (ADR-211), so the observed parallelism may be 1.

## Adding a task

1. Pick an id with the category prefix and create the directory with every file above. Keep the spec self-contained: anything the tests check (error variants and messages, ordering, rounding, edge cases) must be stated in `task.md`, and the tests must not depend on anything it leaves open.
2. Write `reference/` and the hidden tests. Add a property test where a property is natural; the Python version uses a seeded `random.Random` loop with the same edge cases first.
3. Format the Glass files: `target/release/glass fmt tasks/<id>`.
4. Run `bench/ai/run --validate --tasks <id>` until it reports no problems, parse errors, check errors or lint warnings.
5. Run `bench/ai/run --reference --lang both --tasks <id>` until both are green. (A `glass` binary without `glass test` makes the Glass half report `tool_error`; `--check-only` still works.)
6. Add the task to the table below.

Python module names must not shadow an installed package: under `python3 -I`, a task's `audit.py`, `report.py` or `requests.py` loses to the system's own module.

## Tasks

47 tasks in 9 categories: 9 easy, 20 medium, 18 hard. The eight hard multi-file tasks added in 0.1.1 (`ext_job_retries`, `ext_ledger_currency`, `ext_router_params`, `ext_stock_lots`, `fix_dep_resolver`, `fix_rate_limiter`, `fix_report_pipeline`, `fix_template_engine`) have starters of 453 to 744 lines over 8 to 12 modules. Each bug-fix task has one bug its report doesn't mention, which only the stated intended behavior reveals.

The six added after 0.2.1 are harder still, because Claude Sonnet solved every earlier hard task in Python at the first attempt. Four are spec-heavy single-package tasks with 44 to 50 hidden tests each: `alg_recurrence`, `alg_spreadsheet`, `alg_unified_diff` and `dt_expense_split`. The other two are large multi-file tasks: `ext_fulfillment_backorders` (a 1,492-line starter in 16 modules) and `fix_mini_interpreter` (1,635 lines in 15 modules, five bugs, two of them unreported). Their authors tuned them against blind Python attempts by Claude Sonnet (see [REPORT.md](REPORT.md)).

| Task | Category | Difficulty | Grants | What it tests |
|---|---|---|---|---|
| `dt_dedupe_contacts` | data_transformation | medium | - | Merge contacts by normalized email: first non-empty name, tag union in order, invalid emails set aside. |
| `dt_expense_split` | data_transformation | hard | - | Split a group's multi-currency expenses from a text ledger: strict amounts, half-even conversion per expense, largest-remainder shares, greedy settlement, exact errors and a fixed-width report. |
| `dt_inverted_index` | data_transformation | medium | - | Build a word -> document-ids index with ASCII tokenizing and first-seen key order; AND search. |
| `dt_pivot_table` | data_transformation | medium | - | Pivot (date, category, cents) rows into per-date columns with an other column, totals and CSV output. |
| `dt_sales_by_region` | data_transformation | easy | - | Group sales by region into totals and counts, sorted by total then name; refunds included. |
| `sp_ini_parser` | string_parsing | hard | - | Parse INI text into nested maps: sections, comments, quotes, merging, line-numbered errors. |
| `sp_parse_duration` | string_parsing | easy | - | Parse "1h30m"-style durations into seconds, with positioned errors. |
| `sp_query_string` | string_parsing | medium | - | Parse and encode URL query strings: '+', %XX bytes decoded as UTF-8, positioned errors, round-trip property. |
| `sp_semver_sort` | string_parsing | medium | - | Parse SemVer 2.0.0 strictly, compare by precedence (pre-release rules), and sort stably. |
| `api_create_order` | json_api | medium | `env=BENCH_MOCK_URL`, `net=127.0.0.1:{port}` | POST a camelCase JSON order with a bearer token; decode the reply and map 401/422 to errors. |
| `api_paginate` | json_api | medium | `env=BENCH_MOCK_URL`, `net=127.0.0.1:{port}` | Follow nextPage links through a paged JSON catalog and total the in-stock items. |
| `api_repo_stars` | json_api | easy | `env=BENCH_MOCK_URL`, `net=127.0.0.1:{port}` | GET a user's repositories, drop forks, sort by stars; map HTTP failures to an error enum. |
| `api_retry` | json_api | medium | `env=BENCH_MOCK_URL`, `net=127.0.0.1:{port}` | Poll a job endpoint with a bounded retry policy (429/503/running) and exact error cases. |
| `fp_csv_totals` | file_processing | easy | - | Read a CSV file, total amounts per category in first-seen order, report bad rows by line. |
| `fp_dir_stats` | file_processing | medium | - | Walk a directory tree and report file count and bytes per extension, largest first. |
| `fp_env_rewrite` | file_processing | medium | - | Apply set/remove updates to a KEY=VALUE file in place, preserving comments and order. |
| `fp_merge_logs` | file_processing | medium | - | Validate and merge several timestamped log files into one sorted output file (stable on ties). |
| `alg_lru_cache` | algorithms | medium | - | An LRU cache as a struct with var self methods, checked against a model in property tests. |
| `alg_merge_intervals` | algorithms | easy | - | Merge overlapping or adjacent integer intervals (a struct with an invariant) into a minimal sorted list. |
| `alg_recurrence` | algorithms | hard | - | Expand RRULE-style date recurrences: per-period BY-part filters, ISO/WKST week numbers, BYSETPOS, ordinal weekdays, RDATE/EXDATE, exactly ordered parse errors and end rules. |
| `alg_shortest_path` | algorithms | hard | - | Dijkstra over named nodes returning the cheapest route; property-tested against a Bellman-Ford oracle. |
| `alg_spreadsheet` | algorithms | hard | - | Evaluate a spreadsheet: Excel precedence with postfix %, fixed-point decimals rounded half away from zero, exact numeric-text conversion, lazy IF, aggregates, COUNTIF/SUMIF criteria with wildcards and resized sum areas, error propagation order and static cycle detection. |
| `alg_topo_sort` | algorithms | medium | - | Build order for steps with dependencies (alphabetical tie-break), reporting unknown dependencies and cycles. |
| `alg_unified_diff` | algorithms | hard | - | Line diff (most keeps, then fewest changes, then kind order), unified output that also minimizes hunks for its context, with headings and no-newline markers, a strict multi-file patch applier with numbered errors, and a scaled diffstat; round-trip properties. |
| `cli_grep` | cli_tools | medium | - | A grep-like tool over stdin: regex pattern, --ignore-case/--invert-match/--count/--line-number. |
| `cli_todo` | cli_tools | hard | - | A to-do CLI with subcommands over a JSON database file: exact messages, ids never reused, no writes on failure. |
| `cli_wc` | cli_tools | easy | - | A wc-like tool: --lines/--words/--chars flags, counts in a fixed order, a main that reads stdin. |
| `conc_crawl` | concurrency | hard | `env=BENCH_MOCK_URL`, `net=127.0.0.1:{port}` | Breadth-first crawl of linked JSON pages, one parallel batch per level, each page fetched once. |
| `conc_fetch_all` | concurrency | medium | `env=BENCH_MOCK_URL`, `net=127.0.0.1:{port}` | Fetch many items in parallel with a concurrency limit, keeping input order and per-item errors. |
| `conc_par_wordfreq` | concurrency | medium | - | Count words across documents by splitting the work over parallel tasks and merging the counts. |
| `fix_bank_ledger` | bug_fix | medium | - | Bug report against a three-module ledger: swapped transfer legs, truncated interest, a summary that skips a line. |
| `fix_compile_errors` | bug_fix | easy | - | Make an inventory module written with other languages' habits type-check (mutability, Option, named args, exhaustive match, Int/Float, capabilities) and fix one logic bug. |
| `fix_dep_resolver` | bug_fix | hard | - | Bug report against an eight-module dependency resolver: versions compared as text, a wrong tilde bound, dependency edges lost so cycles go unseen, and an install order that ignores the name tie-break. |
| `fix_mini_interpreter` | bug_fix | hard | - | Symptom-only bug report against a fifteen-module interpreter and formatter for a small language: positions after a multi-line string, closures sharing a for-loop variable, and dropped parentheses, plus unreported floor-division and `not`-precedence bugs. |
| `fix_moving_average` | bug_fix | easy | - | Fix the logic bugs in a small statistics module (window off-by-one, integer division, unsorted median). |
| `fix_rate_limiter` | bug_fix | hard | - | Symptom-only bug report against a nine-module token-bucket rate limiter: lost fractional refill, unnormalized configured routes, off-by-one retry-after, plus an unreported missing burst cap. |
| `fix_report_pipeline` | bug_fix | hard | - | Bug report against an eight-module CSV-to-report pipeline: an inch mark opens a quote, an extra empty page, truncated averages, and an unreported region-key mismatch in the filter. |
| `fix_template_engine` | bug_fix | hard | - | Symptom-only bug report against a nine-module template engine: literal-brace escape, nested-section lookup order, double escaping, and an unreported column bug after multi-line comments. |
| `fix_tokenizer` | bug_fix | medium | - | Bug report against an expression tokenizer: lost final token, split `<=`, escaped quote ends a string. |
| `ext_fulfillment_backorders` | extension | hard | - | Add backorders and partial shipments to a sixteen-module order-fulfillment system: two-pass restock fills (whole backorders first, then one partial fill), new order statuses, per-shipment invoices that bill discount and tax as running totals of the order line and credit shipping once the order reaches free shipping, cancelling, a version 2 save format that still reads version 1, and backorder reports. |
| `ext_inventory_rename` | extension | medium | - | Add a Rename command to a five-module inventory tool: enum variant, parser, store error, messages. |
| `ext_job_retries` | extension | hard | - | Add retries with exponential backoff to a ten-module job-runner simulation: config keys and a new error, a Retrying state and Retry event handled at every match site, log, metrics and summary lines. |
| `ext_ledger_currency` | extension | hard | - | Add currencies to an eleven-module double-entry ledger: a Money type through postings, balancing, balances and reports, a currency directive, two new errors. |
| `ext_payment_wallet` | extension | medium | - | Add a Wallet payment method to a five-module receipt printer: JSON-tagged enum variant, validation, fee rule, masked label. |
| `ext_router_params` | extension | hard | - | Add path parameters to a twelve-module in-memory HTTP router: segment enum, static-over-parameter precedence, 405 with a sorted allow header, duplicate and conflicting route errors. |
| `ext_shapes_triangle` | extension | easy | - | Add a Triangle variant to a four-module shape reporter: parser, geometry, labels. |
| `ext_stock_lots` | extension | hard | - | Track lots with expiry dates in a twelve-module warehouse stock tool: FEFO shipping that skips expired lots, lot-aware adjust/transfer, a discard command, new errors, audit lines and a by-lot report. |