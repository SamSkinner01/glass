```glass path=src/config.gls
use jobs.{Job, Step, parse_step, valid_name}

/// The longest time a config file may name, in milliseconds (one hour).
pub const MAX_MS: Int = 3600000

/// A parsed config file.
pub struct Config {
    /// How many workers run jobs.
    workers: Int = 1,
    /// An attempt that would run longer than this is stopped after this long and times out.
    timeout_ms: Option[Int] = None,
    /// How many times a failed job is tried again.
    max_retries: Int = 0,
    /// The wait before the first retry, in milliseconds; each later wait doubles.
    backoff_ms: Int = 1000,
    /// The jobs, in file order.
    jobs: List[Job] = [],
}

/// Why a config file was rejected. Lines count from 1.
pub enum ConfigError {
    Syntax(line: Int, text: String),
    UnknownSetting(line: Int, key: String),
    DuplicateSetting(line: Int, key: String),
    BadNumber(line: Int, key: String, value: String),
    OutOfRange(line: Int, key: String, value: Int, min: Int, max: Int),
    NeedsRetries(line: Int),
    BadName(line: Int, name: String),
    DuplicateJob(line: Int, name: String),
    UnknownField(line: Int, field: String),
    DuplicateField(line: Int, field: String),
    BadStep(line: Int, step: String),
    MissingField(line: Int, job: String, field: String),
    NoJobs,
}

/// A message for people, such as "line 2: unknown setting `retries`".
pub fn explain(error: ConfigError) -> String {
    match error {
        ConfigError.Syntax(line, text) => "line ${line}: cannot parse `${text}`",
        ConfigError.UnknownSetting(line, key) => "line ${line}: unknown setting `${key}`",
        ConfigError.DuplicateSetting(line, key) => "line ${line}: `${key}` is set twice",
        ConfigError.BadNumber(line, key, value) => {
            "line ${line}: `${key}` must be a whole number, got `${value}`"
        },
        ConfigError.OutOfRange(line, key, value, min, max) => {
            "line ${line}: `${key}` must be from ${min} to ${max}, got ${value}"
        },
        ConfigError.NeedsRetries(line) => {
            "line ${line}: `backoff_ms` needs `max_retries` above 0"
        },
        ConfigError.BadName(line, name) => "line ${line}: invalid job name `${name}`",
        ConfigError.DuplicateJob(line, name) => "line ${line}: job `${name}` is defined twice",
        ConfigError.UnknownField(line, field) => "line ${line}: unknown job field `${field}`",
        ConfigError.DuplicateField(line, field) => {
            "line ${line}: job field `${field}` is given twice"
        },
        ConfigError.BadStep(line, step) => {
            "line ${line}: script steps must be `ok` or `fail`, got `${step}`"
        },
        ConfigError.MissingField(line, job, field) => "line ${line}: job `${job}` needs `${field}`",
        ConfigError.NoJobs => "no jobs defined",
    }
}

/// Parses a config file: settings (`KEY = VALUE`) and jobs (`job NAME FIELD=VALUE ...`), one per
/// line. Blank lines and lines starting with `#` are skipped. The error is the first problem in
/// file order, except that `backoff_ms` without retries is checked after every line has been read.
pub fn parse_config(text: String) -> Result[Config, ConfigError] {
    var settings: Map[String, Int] = [:]
    var jobs: List[Job] = []
    var backoff_line: Option[Int] = None
    for (i, raw) in text.lines().enumerate() {
        let line = i + 1
        let trimmed = raw.trim()
        if trimmed.is_empty() || trimmed.starts_with("#") {
            continue
        }
        if trimmed.split_whitespace()[0] == "job" {
            jobs.push(parse_job(line, text: trimmed, taken: jobs.map(fn(j) => j.name))?)
        } else {
            let (key, value) = parse_setting(line, text: trimmed, seen: settings)?
            if key == "backoff_ms" {
                backoff_line = Some(line)
            }
            settings[key] = value
        }
    }
    match backoff_line {
        Some(at) => {
            if settings.get("max_retries").unwrap_or(0) == 0 {
                return Err(ConfigError.NeedsRetries(line: at))
            }
        },
        None => {},
    }
    if jobs.is_empty() {
        return Err(ConfigError.NoJobs)
    }
    Ok(
        Config {
            workers: settings.get("workers").unwrap_or(1),
            timeout_ms: settings.get("timeout_ms"),
            max_retries: settings.get("max_retries").unwrap_or(0),
            backoff_ms: settings.get("backoff_ms").unwrap_or(1000),
            jobs: jobs,
        },
    )
}

/// The smallest and largest value of each setting.
fn setting_range(key: String) -> Option[(Int, Int)] {
    match key {
        "workers" => Some((1, 16)),
        "timeout_ms" => Some((1, MAX_MS)),
        "max_retries" => Some((0, 10)),
        "backoff_ms" => Some((1, 600000)),
        _ => None,
    }
}

fn parse_setting(
    line: Int,
    text: String,
    seen: Map[String, Int],
) -> Result[(String, Int), ConfigError] {
    let (key, value) = split_pair(text).ok_or(ConfigError.Syntax(line: line, text: text))?
    let (min, max) = setting_range(key).ok_or(ConfigError.UnknownSetting(line: line, key: key))?
    if seen.contains_key(key) {
        return Err(ConfigError.DuplicateSetting(line: line, key: key))
    }
    Ok((key, number(line: line, key: key, value: value, min: min, max: max)?))
}

fn parse_job(line: Int, text: String, taken: List[String]) -> Result[Job, ConfigError] {
    let words = text.split_whitespace()
    if words.len() < 2 {
        return Err(ConfigError.Syntax(line: line, text: text))
    }
    let name = words[1]
    if !valid_name(name) {
        return Err(ConfigError.BadName(line: line, name: name))
    }
    if taken.contains(name) {
        return Err(ConfigError.DuplicateJob(line: line, name: name))
    }
    var job = Job { name: name, at_ms: 0, takes_ms: 0, priority: 0, script: [Step.Pass] }
    var seen: List[String] = []
    for word in words.skip(2) {
        let (field, value) = split_pair(word).ok_or(ConfigError.Syntax(line: line, text: word))?
        if seen.contains(field) {
            return Err(ConfigError.DuplicateField(line: line, field: field))
        }
        seen.push(field)
        match field {
            "at" => job.at_ms = number(line: line, key: field, value: value, min: 0, max: MAX_MS)?,
            "takes" => {
                job.takes_ms = number(line: line, key: field, value: value, min: 1, max: MAX_MS)?
            },
            "priority" => {
                job.priority = number(line: line, key: field, value: value, min: 0, max: 9)?
            },
            "script" => job.script = parse_script(line, text: value)?,
            _ => return Err(ConfigError.UnknownField(line: line, field: field)),
        }
    }
    if !seen.contains("takes") {
        return Err(ConfigError.MissingField(line: line, job: name, field: "takes"))
    }
    Ok(job)
}

/// Splits `key=value` at the first `=`. Both sides are trimmed and must not be empty.
fn split_pair(text: String) -> Option[(String, String)] {
    let at = text.index_of("=")?
    let key = text.slice(start: 0, end: at).trim()
    let value = text.slice(start: at + 1, end: text.len()).trim()
    if key.is_empty() || value.is_empty() {
        return None
    }
    Some((key, value))
}

/// A whole number of at most nine digits, from `min` to `max`.
fn number(line: Int, key: String, value: String, min: Int, max: Int) -> Result[Int, ConfigError] {
    let chars = value.chars()
    if chars.is_empty() || chars.len() > 9 || !chars.all(fn(c) => c.is_digit()) {
        return Err(ConfigError.BadNumber(line: line, key: key, value: value))
    }
    let n = value.parse_int().expect("nine digits always fit")
    if n < min || n > max {
        return Err(ConfigError.OutOfRange(line: line, key: key, value: n, min: min, max: max))
    }
    Ok(n)
}

/// A comma-separated list of steps, `ok` or `fail`.
fn parse_script(line: Int, text: String) -> Result[List[Step], ConfigError] {
    var steps: List[Step] = []
    for word in text.split(",") {
        steps.push(parse_step(word).ok_or(ConfigError.BadStep(line: line, step: word))?)
    }
    Ok(steps)
}
```

```glass path=src/events.gls
/// How an attempt ended.
pub enum Outcome {
    Succeeded,
    Failed,
    TimedOut,
}

/// Something that happens to a job at a moment of virtual time.
pub enum Event {
    /// The job's submit time has come: it joins the queue for its first attempt.
    Submit(job: String),
    /// Worker `worker` starts attempt `attempt` of the job.
    Start(job: String, worker: Int, attempt: Int),
    /// Attempt `attempt` of the job ends on worker `worker`.
    Finish(job: String, worker: Int, attempt: Int, outcome: Outcome),
    /// The wait before attempt `attempt` of the job is over: it rejoins the queue.
    Retry(job: String, attempt: Int),
}

/// The name of the job an event is about.
pub fn job_of(event: Event) -> String {
    match event {
        Event.Submit(job) => job,
        Event.Start(job, ..) => job,
        Event.Finish(job, ..) => job,
        Event.Retry(job, ..) => job,
    }
}
```

```glass path=src/logfmt.gls
use events.{Event, Outcome}

/// A virtual time as "MM:SS.mmm": whole minutes (at least two digits), seconds and milliseconds.
pub fn format_time(ms: Int) -> String {
    let minutes = "${ms / 60000}".pad_left(2, fill: '0')
    let seconds = "${ms / 1000 % 60}".pad_left(2, fill: '0')
    let millis = "${ms % 1000}".pad_left(3, fill: '0')
    "${minutes}:${seconds}.${millis}"
}

/// One log line: the time in brackets, then what happened.
pub fn format_event(at_ms: Int, event: Event) -> String {
    let text = match event {
        Event.Submit(job) => "submit ${job}",
        Event.Start(job, worker, attempt) => "start ${job} on w${worker} (attempt ${attempt})",
        Event.Finish(job, worker, attempt, outcome) => {
            "${job} ${outcome_text(outcome)} on w${worker} (attempt ${attempt})"
        },
        Event.Retry(job, attempt) => "retry ${job} (attempt ${attempt})",
    }
    "[${format_time(at_ms)}] ${text}"
}

fn outcome_text(outcome: Outcome) -> String {
    match outcome {
        Outcome.Succeeded => "succeeded",
        Outcome.Failed => "failed",
        Outcome.TimedOut => "timed out",
    }
}
```

```glass path=src/metrics.gls
use state.{JobState}

/// Counters for a run.
pub struct Metrics {
    /// Jobs submitted.
    submitted: Int = 0,
    /// Attempts started.
    started: Int = 0,
    /// Jobs that finished successfully.
    succeeded: Int = 0,
    /// Jobs that finished unsuccessfully.
    failed: Int = 0,
    /// Retries scheduled.
    retries: Int = 0,
    /// Total time workers spent running attempts.
    busy_ms: Int = 0,
    /// Total time attempts spent queued before they started.
    wait_ms: Int = 0,
    /// When the last state change happened.
    makespan_ms: Int = 0,
}

impl Metrics {
    /// Counts one job's change from `before` to `after`, at `at_ms`.
    pub fn record(var self, at_ms: Int, before: JobState, after: JobState) {
        self.makespan_ms = at_ms
        match after {
            JobState.Waiting => {},
            JobState.Queued(..) => {
                if before == JobState.Waiting {
                    self.submitted += 1
                }
            },
            JobState.Running(..) => {
                self.started += 1
                self.wait_ms += at_ms - since(before)
            },
            JobState.Retrying(..) => {
                self.retries += 1
                self.busy_ms += at_ms - since(before)
            },
            JobState.Succeeded(..) => {
                self.succeeded += 1
                self.busy_ms += at_ms - since(before)
            },
            JobState.Failed(..) => {
                self.failed += 1
                self.busy_ms += at_ms - since(before)
            },
        }
    }
}

/// When a queued or running job entered that state.
fn since(state: JobState) -> Int {
    match state {
        JobState.Queued(since_ms, ..) | JobState.Running(since_ms, ..) => since_ms,
        JobState.Waiting | JobState.Retrying(..) | JobState.Succeeded(..) | JobState.Failed(..) => {
            panic("${state} has no start time")
        },
    }
}
```

```glass path=src/pool.gls
use config.{Config}
use events.{Event, Outcome, job_of}
use jobs.{Job, Step, step_for}
use logfmt.{format_event}
use metrics.{Metrics}
use state.{JobState, is_finished, next_state}
use timeline.{Timeline}

/// What a simulated run produced.
pub struct Run {
    /// One line per event, in the order the events were handled (see `format_event`).
    log: List[String],
    /// Each job's final state, in config order.
    states: Map[String, JobState],
    metrics: Metrics,
}

/// Runs every job in `config` on `config.workers` workers, in virtual time, until nothing is left
/// to happen.
pub fn simulate(config: Config) -> Run {
    var sim = Sim.new(config)
    while true {
        let now = match sim.timeline.next_time() {
            Some(t) => t,
            None => break,
        }
        while sim.timeline.next_time() == Some(now) {
            let item = sim.timeline.pop().expect("an event is due now")
            sim.handle(item.at_ms, event: item.event)
        }
        sim.dispatch(now)
    }
    for e in sim.states.entries() {
        if !is_finished(e.value) {
            panic("job `${e.key}` never finished")
        }
    }
    Run { log: sim.log, states: sim.states, metrics: sim.metrics }
}

/// The wait after attempt `attempt` failed: `backoff_ms` doubled for each attempt before it.
pub fn retry_delay_ms(backoff_ms: Int, attempt: Int) -> Int {
    var delay = backoff_ms
    var n = attempt
    while n > 1 {
        delay = delay * 2
        n -= 1
    }
    delay
}

/// The simulator between events.
struct Sim {
    config: Config,
    timeline: Timeline,
    states: Map[String, JobState],
    /// The idle workers' numbers, lowest first.
    idle: List[Int],
    log: List[String],
    metrics: Metrics,
}

impl Sim {
    fn new(config: Config) -> Self {
        var timeline = Timeline.new()
        var states: Map[String, JobState] = [:]
        for job in config.jobs {
            timeline.push(job.at_ms, event: Event.Submit(job: job.name))
            states[job.name] = JobState.Waiting
        }
        Sim {
            config: config,
            timeline: timeline,
            states: states,
            idle: (1..=config.workers).to_list(),
            log: [],
            metrics: Metrics {},
        }
    }

    /// Handles one event that is due at `at_ms`.
    fn handle(var self, at_ms: Int, event: Event) {
        match event {
            Event.Finish(worker, ..) => self.idle = (self.idle + [worker]).sorted(),
            Event.Submit(..) | Event.Start(..) | Event.Retry(..) => {},
        }
        self.apply(at_ms, event: event)
    }

    /// Moves the event's job to its next state, then counts and logs the change. A failed attempt
    /// that will be retried schedules its `Retry` event.
    fn apply(var self, at_ms: Int, event: Event) {
        let job = job_of(event)
        let before = self.states[job]
        let retry_at = self.retry_time(at_ms, event: event)
        let after = next_state(before, event: event, at_ms: at_ms, retry_at: retry_at)
        self.states[job] = after
        self.metrics.record(at_ms, before: before, after: after)
        self.log.push(format_event(at_ms, event: event))
        match (retry_at, event) {
            (Some(due), Event.Finish(attempt, ..)) => {
                self.timeline.push(due, event: Event.Retry(job: job, attempt: attempt + 1))
            },
            _ => {},
        }
    }

    /// When the failed attempt in `event` is retried, if it is: the time its `Retry` is due.
    fn retry_time(self, at_ms: Int, event: Event) -> Option[Int] {
        match event {
            Event.Finish(attempt, outcome, ..) => {
                match outcome {
                    Outcome.Succeeded => None,
                    Outcome.Failed | Outcome.TimedOut => {
                        if attempt <= self.config.max_retries {
                            let wait = retry_delay_ms(backoff_ms: self.config.backoff_ms, attempt: attempt)
                            Some(at_ms + wait)
                        } else {
                            None
                        }
                    },
                }
            },
            Event.Submit(..) | Event.Start(..) | Event.Retry(..) => None,
        }
    }

    /// Hands queued jobs to idle workers at `now`, lowest-numbered worker first.
    fn dispatch(var self, now: Int) {
        while !self.idle.is_empty() {
            let (job, attempt) = match self.next_queued() {
                Some(pick) => pick,
                None => break,
            }
            let worker = self.idle[0]
            self.idle.remove_at(0)
            self.apply(now, event: Event.Start(job: job.name, worker: worker, attempt: attempt))
            let (took, outcome) = attempt_result(self.config, job: job, attempt: attempt)
            let finish = Event.Finish(
                job: job.name,
                worker: worker,
                attempt: attempt,
                outcome: outcome,
            )
            self.timeline.push(now + took, event: finish)
        }
    }

    /// The queued job to start next, and which attempt it is: the highest priority first, then
    /// the one queued earliest, then the one that comes first in the config.
    fn next_queued(self) -> Option[(Job, Int)] {
        var best: Option[(Job, Int)] = None
        var best_key = (0, 0, 0)
        for (i, job) in self.config.jobs.enumerate() {
            match self.states[job.name] {
                JobState.Queued(since_ms, attempt) => {
                    let key = (0 - job.priority, since_ms, i)
                    if best.is_none() || key < best_key {
                        best = Some((job, attempt))
                        best_key = key
                    }
                },
                JobState.Waiting | JobState.Running(..) | JobState.Retrying(..) => {},
                JobState.Succeeded(..) | JobState.Failed(..) => {},
            }
        }
        best
    }
}

/// How long attempt `attempt` of `job` runs, and how it ends. An attempt that would run longer
/// than the timeout is stopped when the timeout runs out.
fn attempt_result(config: Config, job: Job, attempt: Int) -> (Int, Outcome) {
    match config.timeout_ms {
        Some(limit) if job.takes_ms > limit => (limit, Outcome.TimedOut),
        _ => {
            match step_for(job, attempt: attempt) {
                Step.Pass => (job.takes_ms, Outcome.Succeeded),
                Step.Fail => (job.takes_ms, Outcome.Failed),
            }
        },
    }
}
```

```glass path=src/report.gls
use config.{Config}
use logfmt.{format_time}
use metrics.{Metrics}
use pool.{Run}
use state.{JobState}

/// The summary printed after the log: totals, then one line per job in config order.
pub fn summary(config: Config, run: Run) -> List[String] {
    let m = run.metrics
    var lines = [
        "jobs: ${config.jobs.len()} on ${plural(config.workers, word: "worker")}",
        "succeeded: ${m.succeeded}",
        "failed: ${m.failed}",
        "retries: ${m.retries}",
        "makespan: ${format_time(m.makespan_ms)}",
        "utilization: ${utilization(m, workers: config.workers)}%",
        "average wait: ${average_wait(m)} ms",
    ]
    for job in config.jobs {
        lines.push(job_line(job.name, state: run.states[job.name]))
    }
    lines
}

/// One line about a job, such as "build: succeeded at 00:00.300 after 1 attempt".
pub fn job_line(name: String, state: JobState) -> String {
    let text = match state {
        JobState.Waiting => "waiting",
        JobState.Queued(since_ms, attempt) => {
            "queued since ${format_time(since_ms)} (attempt ${attempt})"
        },
        JobState.Running(worker, attempt, since_ms) => {
            "running on w${worker} since ${format_time(since_ms)} (attempt ${attempt})"
        },
        JobState.Retrying(attempt, at_ms) => {
            "retrying at ${format_time(at_ms)} (attempt ${attempt})"
        },
        JobState.Succeeded(at_ms, attempts) => {
            "succeeded at ${format_time(at_ms)} after ${plural(attempts, word: "attempt")}"
        },
        JobState.Failed(at_ms, attempts) => {
            "failed at ${format_time(at_ms)} after ${plural(attempts, word: "attempt")}"
        },
    }
    "${name}: ${text}"
}

/// "1 worker", "2 workers".
fn plural(n: Int, word: String) -> String {
    if n == 1 { "1 ${word}" } else { "${n} ${word}s" }
}

/// The share of worker time spent running attempts, as a whole percentage rounded down.
fn utilization(m: Metrics, workers: Int) -> Int {
    if m.makespan_ms == 0 {
        return 0
    }
    m.busy_ms * 100 / (m.makespan_ms * workers)
}

/// The average time an attempt waited in the queue, rounded down.
fn average_wait(m: Metrics) -> Int {
    if m.started == 0 {
        return 0
    }
    m.wait_ms / m.started
}
```

```glass path=src/state.gls
use events.{Event, Outcome, job_of}

/// Where a job is in its life.
pub enum JobState {
    /// Not submitted yet.
    Waiting,
    /// Ready to run attempt `attempt`, since `since_ms`.
    Queued(since_ms: Int, attempt: Int),
    /// Attempt `attempt` has been running on worker `worker` since `since_ms`.
    Running(worker: Int, attempt: Int, since_ms: Int),
    /// Waiting to run attempt `attempt` again, which rejoins the queue at `at_ms`.
    Retrying(attempt: Int, at_ms: Int),
    /// Finished successfully at `at_ms`, after `attempts` attempts.
    Succeeded(at_ms: Int, attempts: Int),
    /// Finished unsuccessfully at `at_ms`, after `attempts` attempts.
    Failed(at_ms: Int, attempts: Int),
}

/// One word for the state: "waiting", "queued", "running", "retrying", "succeeded" or "failed".
pub fn label(state: JobState) -> String {
    match state {
        JobState.Waiting => "waiting",
        JobState.Queued(..) => "queued",
        JobState.Running(..) => "running",
        JobState.Retrying(..) => "retrying",
        JobState.Succeeded(..) => "succeeded",
        JobState.Failed(..) => "failed",
    }
}

/// Whether the job has finished, one way or the other.
pub fn is_finished(state: JobState) -> Bool {
    match state {
        JobState.Succeeded(..) | JobState.Failed(..) => true,
        JobState.Waiting | JobState.Queued(..) | JobState.Running(..) | JobState.Retrying(..) => false,
    }
}

/// The state after `event` happens, at `at_ms`, to a job in `state`. A finished attempt that
/// failed becomes `Retrying` when `retry_at` is Some (the time its retry is due), and `Failed`
/// otherwise. Panics if the event can't happen in that state, which would be a bug in the
/// simulator.
pub fn next_state(state: JobState, event: Event, at_ms: Int, retry_at: Option[Int]) -> JobState {
    match (state, event) {
        (JobState.Waiting, Event.Submit(..)) => JobState.Queued(since_ms: at_ms, attempt: 1),
        (JobState.Queued(attempt, ..), Event.Start(worker, ..)) => {
            JobState.Running(worker: worker, attempt: attempt, since_ms: at_ms)
        },
        (JobState.Running(attempt, ..), Event.Finish(outcome, ..)) => {
            match outcome {
                Outcome.Succeeded => JobState.Succeeded(at_ms: at_ms, attempts: attempt),
                Outcome.Failed | Outcome.TimedOut => {
                    match retry_at {
                        Some(due) => JobState.Retrying(attempt: attempt + 1, at_ms: due),
                        None => JobState.Failed(at_ms: at_ms, attempts: attempt),
                    }
                },
            }
        },
        (JobState.Retrying(attempt, ..), Event.Retry(..)) => {
            JobState.Queued(since_ms: at_ms, attempt: attempt)
        },
        (s, e) => panic("job `${job_of(e)}` is ${label(s)} and can't take ${e}"),
    }
}
```
