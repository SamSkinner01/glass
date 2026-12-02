# Add retries to the job runner

The package below simulates a build farm. It reads a config file that defines workers and jobs, runs the jobs on a pool of workers in virtual time (whole milliseconds; there is no real clock), and prints a log of what happened and a summary. Each job has a script that says how each of its attempts turns out. Today a job runs exactly once, so a failure is final. Add retries with exponential backoff.

The package is split across ten modules:

- `src/jobs.gls`: `Step` (`Pass` or `Fail`), `Job`, `step_for(job: Job, attempt: Int) -> Step` (attempts count from 1; once the script runs out its last step repeats), `valid_name` and `parse_step`.
- `src/config.gls`: `Config`, `ConfigError`, `explain(error: ConfigError) -> String` and `parse_config(text: String) -> Result[Config, ConfigError]`.
- `src/events.gls`: `Outcome` (`Succeeded`, `Failed`, `TimedOut`), `Event` (`Submit`, `Start`, `Finish`) and `job_of`.
- `src/timeline.gls`: `Timeline`, the queue of pending events. Events come out in time order, and events due at the same time come out in the order they were pushed.
- `src/state.gls`: `JobState`, `label(state: JobState) -> String`, `is_finished` and `next_state`.
- `src/logfmt.gls`: `format_time(ms: Int) -> String` and `format_event(at_ms: Int, event: Event) -> String`.
- `src/metrics.gls`: `Metrics` and its `record` method.
- `src/pool.gls`: `Run` and `simulate(config: Config) -> Run`, the simulator.
- `src/report.gls`: `summary(config: Config, run: Run) -> List[String]` and `job_line(name: String, state: JobState) -> String`.
- `src/main.gls`: the entry point.

## How the simulator works today

- `simulate` pushes a `Submit` event for every job, at its `at` time, in config order. Then, until the timeline is empty, it takes the earliest time `t`, handles every event due at `t` in the order they come out, and then dispatches.
- Each handled event moves its job to the next state with `next_state`, is counted with `Metrics.record`, and appends `format_event(t, event)` to the log. `Submit` makes the job `Queued(since_ms: t, attempt: 1)`.
- Dispatch: while a worker is idle and a job is `Queued`, the idle worker with the lowest number takes the queued job with the highest priority; ties go to the job queued earliest (`since_ms`), then to the job that comes first in the config. Starting is a `Start` event, handled at once. The attempt runs `step_for(job, attempt)` and takes `takes` ms, unless `timeout_ms` is set and `takes` is longer: then it stops after `timeout_ms` with `Outcome.TimedOut`. Its `Finish` event is pushed for the end time.
- A `Finish` frees the worker and makes the job `Succeeded` or `Failed` (for `Failed` and `TimedOut` outcomes), with `attempts` set to the attempt number.

## What to change

1. **Settings.** `parse_config` accepts two new settings, written like the others (`KEY = VALUE`) and validated by the same rules and with the same messages (unknown key, set twice, whole number, range):
   - `max_retries`: from 0 to 10, default 0. How many times a failed job is tried again.
   - `backoff_ms`: from 1 to 600000, default 1000. The wait before the first retry.

   Add the fields `max_retries: Int = 0` and `backoff_ms: Int = 1000` to `Config`. For example, `max_retries = 11` gives ``"line 1: `max_retries` must be from 0 to 10, got 11"``.
2. **A new config error.** Add the variant `NeedsRetries(line: Int)` to `ConfigError`. When `backoff_ms` is set but `max_retries` is 0 or not set, `parse_config` returns `ConfigError.NeedsRetries(line: L)`, where `L` is the line that sets `backoff_ms`. This is checked after every line has been read (so errors on lines come first, and `max_retries` may come before or after `backoff_ms`), and before the `NoJobs` check. `explain` gives ``"line 4: `backoff_ms` needs `max_retries` above 0"``.
3. **The backoff.** Add `pub fn retry_delay_ms(backoff_ms: Int, attempt: Int) -> Int` to `src/pool.gls`: the wait after attempt `attempt` failed, `backoff_ms × 2^(attempt − 1)`. With `backoff_ms` 100 the waits are 100, 200, 400, ...
4. **Retrying.** When attempt `n` of a job ends with `Outcome.Failed` or `Outcome.TimedOut` at time `t` and `n <= max_retries`, the job doesn't fail. Instead:
   - its state becomes the new `JobState` variant `Retrying(attempt: Int, at_ms: Int)`, here `Retrying(attempt: n + 1, at_ms: t + retry_delay_ms(backoff_ms: backoff_ms, attempt: n))`;
   - the new `Event` variant `Retry(job: String, attempt: Int)`, with attempt `n + 1`, is pushed onto the timeline for that time, while the `Finish` is being handled;
   - the `Finish` event is logged exactly as before (`"... test failed on w2 (attempt 1)"`).

   When `n > max_retries`, the job ends `Failed(at_ms: t, attempts: n)` as before. So a job makes at most `max_retries + 1` attempts, and its final state's `attempts` is the number it made.
5. **The retry event.** When `Retry(job, attempt)` is handled at time `t`, the job becomes `Queued(since_ms: t, attempt: attempt)` and is dispatched like any queued job (priority, then `since_ms`, then config order). It is logged as `"[00:00.950] retry test (attempt 2)"`, that is `"[TIME] retry NAME (attempt N)"`.
6. **States.** `label` returns `"retrying"` for `Retrying`, and `is_finished` returns `false` for it. `job_line("test", state: JobState.Retrying(attempt: 2, at_ms: 950))` is `"test: retrying at 00:00.950 (attempt 2)"`.
7. **Metrics.** Add the field `retries: Int = 0` to `Metrics`: the number of retries scheduled. The other counters keep their meaning: `submitted` counts jobs (a job that rejoins the queue for a retry is not submitted again), `started` counts attempts, `succeeded` and `failed` count jobs by how they finally ended, `busy_ms` adds up the running time of every attempt (failed and timed-out ones included), `wait_ms` adds up, for every attempt, the time from when it was queued to when it started, and `makespan_ms` is the time of the last state change.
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

and the metrics are `submitted: 3, started: 4, succeeded: 3, failed: 0, retries: 1, busy_ms: 300, wait_ms: 235, makespan_ms: 300`.

Keep every other behavior, message and signature as it is. The hidden tests call `parse_config`, `explain`, `simulate`, `retry_delay_ms`, `format_time`, `format_event`, `label`, `job_line`, `summary`, `step_for` and `Timeline`'s methods, and build `Config`, `Job`, `Event`, `JobState`, `Metrics` and `Run` values with struct literals and variant constructors. No capabilities are needed beyond `io`, which `main` already declares.

Reply with every file you change, in full.
