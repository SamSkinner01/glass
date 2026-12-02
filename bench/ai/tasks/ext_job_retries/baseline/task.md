# Add retries to the job runner

The package below simulates a build farm. It reads a config file that defines workers and jobs, runs the jobs on a pool of workers in virtual time (whole milliseconds; there is no real clock), and prints a log of what happened and a summary. Each job has a script that says how each of its attempts turns out. Today a job runs exactly once, so a failure is final. Add retries with exponential backoff.

The package is split across ten modules:

- `jobs.py`: `Step` (`PASS` or `FAIL`), `Job`, `step_for(job, attempt) -> Step` (attempts count from 1; once the script runs out its last step repeats), `valid_name` and `parse_step`.
- `config.py`: `Config`, the `ConfigError` exception, `explain(error) -> str` and `parse_config(text) -> Config`, which raises `ConfigError`.
- `events.py`: `Outcome` (`SUCCEEDED`, `FAILED`, `TIMED_OUT`), the event dataclasses `Submit`, `Start` and `Finish`, the `Event` union and `job_of`.
- `timeline.py`: `Timeline`, the queue of pending events. Events come out in time order, and events due at the same time come out in the order they were pushed.
- `state.py`: the job state dataclasses `Waiting`, `Queued`, `Running`, `Succeeded` and `Failed`, the `JobState` union, `label(state) -> str`, `is_finished` and `next_state`.
- `logfmt.py`: `format_time(ms) -> str` and `format_event(at_ms, event) -> str`.
- `metrics.py`: `Metrics` and its `record` method.
- `pool.py`: `Run` and `simulate(config) -> Run`, the simulator.
- `report.py`: `summary(config, run) -> list[str]` and `job_line(name, state) -> str`.
- `main.py`: the entry point.

## How the simulator works today

- `simulate` pushes a `Submit` event for every job, at its `at` time, in config order. Then, until the timeline is empty, it takes the earliest time `t`, handles every event due at `t` in the order they come out, and then dispatches.
- Each handled event moves its job to the next state with `next_state`, is counted with `Metrics.record`, and appends `format_event(t, event)` to the log. `Submit` makes the job `Queued(since_ms=t, attempt=1)`.
- Dispatch: while a worker is idle and a job is `Queued`, the idle worker with the lowest number takes the queued job with the highest priority; ties go to the job queued earliest (`since_ms`), then to the job that comes first in the config. Starting is a `Start` event, handled at once. The attempt runs `step_for(job, attempt)` and takes `takes` ms, unless `timeout_ms` is set and `takes` is longer: then it stops after `timeout_ms` with `Outcome.TIMED_OUT`. Its `Finish` event is pushed for the end time.
- A `Finish` frees the worker and makes the job `Succeeded` or `Failed` (for `FAILED` and `TIMED_OUT` outcomes), with `attempts` set to the attempt number.

## What to change

1. **Settings.** `parse_config` accepts two new settings, written like the others (`KEY = VALUE`) and validated by the same rules and with the same messages (unknown key, set twice, whole number, range):
   - `max_retries`: from 0 to 10, default 0. How many times a failed job is tried again.
   - `backoff_ms`: from 1 to 600000, default 1000. The wait before the first retry.

   Add the fields `max_retries: int = 0` and `backoff_ms: int = 1000` to `Config`, after `jobs`. For example, `max_retries = 11` gives ``"line 1: `max_retries` must be from 0 to 10, got 11"``.
2. **A new config error.** Add a `ConfigError` kind `"needs_retries"`, raised as `ConfigError("needs_retries", L)` (no other fields). When `backoff_ms` is set but `max_retries` is 0 or not set, `parse_config` raises it, where `L` is the line that sets `backoff_ms`. This is checked after every line has been read (so errors on lines come first, and `max_retries` may come before or after `backoff_ms`), and before the `"no_jobs"` check. `explain` gives ``"line 4: `backoff_ms` needs `max_retries` above 0"``.
3. **The backoff.** Add `retry_delay_ms(backoff_ms: int, attempt: int) -> int` to `pool.py`: the wait after attempt `attempt` failed, `backoff_ms × 2^(attempt − 1)`. With `backoff_ms` 100 the waits are 100, 200, 400, ...
4. **Retrying.** When attempt `n` of a job ends with `Outcome.FAILED` or `Outcome.TIMED_OUT` at time `t` and `n <= max_retries`, the job doesn't fail. Instead:
   - its state becomes the new job state, a frozen dataclass `Retrying` with int fields `attempt` and `at_ms` in `state.py` (add it to the `JobState` union), here `Retrying(attempt=n + 1, at_ms=t + retry_delay_ms(backoff_ms, n))`;
   - the new event, a frozen dataclass `Retry` with fields `job: str` and `attempt: int` in `events.py` (add it to the `Event` union), with attempt `n + 1`, is pushed onto the timeline for that time, while the `Finish` is being handled;
   - the `Finish` event is logged exactly as before (`"... test failed on w2 (attempt 1)"`).

   When `n > max_retries`, the job ends `Failed(at_ms=t, attempts=n)` as before. So a job makes at most `max_retries + 1` attempts, and its final state's `attempts` is the number it made.
5. **The retry event.** When `Retry(job, attempt)` is handled at time `t`, the job becomes `Queued(since_ms=t, attempt=attempt)` and is dispatched like any queued job (priority, then `since_ms`, then config order). It is logged as `"[00:00.950] retry test (attempt 2)"`, that is `"[TIME] retry NAME (attempt N)"`.
6. **States.** `label` returns `"retrying"` for `Retrying`, and `is_finished` returns `False` for it. `job_line("test", Retrying(attempt=2, at_ms=950))` is `"test: retrying at 00:00.950 (attempt 2)"`.
7. **Metrics.** Add the field `retries: int = 0` to `Metrics`, after `failed`: the number of retries scheduled. The other counters keep their meaning: `submitted` counts jobs (a job that rejoins the queue for a retry is not submitted again), `started` counts attempts, `succeeded` and `failed` count jobs by how they finally ended, `busy_ms` adds up the running time of every attempt (failed and timed-out ones included), `wait_ms` adds up, for every attempt, the time from when it was queued to when it started, and `makespan_ms` is the time of the last state change.
8. **Summary.** `summary` gets a line `"retries: N"` (always, even when N is 0) right after the `"failed: N"` line.

For example, with `workers = 1`, `max_retries = 1`, `backoff_ms = 10` and the jobs `job a takes=100 script=fail,ok`, `job b takes=50` and `job c at=105 takes=50 priority=1`, the log is:

```
[00:00.000] submit a
[00:00.000] submit b
[00:00.000] start a on w1 (attempt 1)
[00:00.100] a failed on w1 (attempt 1)
[00:00.100] start b on w1 (attempt 1)
[00:00.105] submit c
[00:00.110] retry a (attempt 2)
[00:00.150] b succeeded on w1 (attempt 1)
[00:00.150] start c on w1 (attempt 1)
[00:00.200] c succeeded on w1 (attempt 1)
[00:00.200] start a on w1 (attempt 2)
[00:00.300] a succeeded on w1 (attempt 2)
```

and the metrics are `submitted=3, started=4, succeeded=3, failed=0, retries=1, busy_ms=300, wait_ms=235, makespan_ms=300`.

Keep every other behavior, message and signature as it is. The hidden tests call `parse_config`, `explain`, `simulate`, `retry_delay_ms`, `format_time`, `format_event`, `label`, `job_line`, `summary`, `step_for` and `Timeline`'s methods (and `len()` on a `Timeline`), compare `ConfigError`'s `kind`, `line` and `fields`, and build `Config`, `Job`, events, job states, `Metrics` and `Run` with keyword arguments. They import `Config`, `ConfigError`, `explain` and `parse_config` from `config`, `Finish`, `Outcome`, `Retry`, `Start` and `Submit` from `events`, `Job`, `Step` and `step_for` from `jobs`, `format_event` and `format_time` from `logfmt`, `Metrics` from `metrics`, `Run`, `retry_delay_ms` and `simulate` from `pool`, `job_line` and `summary` from `report`, `Failed`, `Queued`, `Retrying`, `Running`, `Succeeded`, `Waiting` and `label` from `state`, and `Timeline` from `timeline`.

Reply with every file you change, in full.
