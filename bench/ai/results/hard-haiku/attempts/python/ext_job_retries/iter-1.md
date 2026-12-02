```python path=config.py
from dataclasses import dataclass, field

from jobs import Job, Step, parse_step, valid_name

# The longest time a config file may name, in milliseconds (one hour).
MAX_MS = 3_600_000


@dataclass
class Config:
    """A parsed config file.

    workers: how many workers run jobs; timeout_ms: an attempt that would run longer than this is
    stopped after this long and times out (None: no timeout); jobs: the jobs, in file order;
    max_retries: how many times a failed attempt is tried again (0: never); backoff_ms: the wait
    before the first retry, doubled for each retry after that.
    """

    workers: int = 1
    timeout_ms: int | None = None
    jobs: list[Job] = field(default_factory=list)
    max_retries: int = 0
    backoff_ms: int = 1000


class ConfigError(Exception):
    """Why a config file was rejected.

    kind is one of "syntax" (text), "unknown_setting" (key), "duplicate_setting" (key),
    "bad_number" (key, value), "out_of_range" (key, value, min, max), "bad_name" (name),
    "duplicate_job" (name), "unknown_field" (field), "duplicate_field" (field), "bad_step" (step),
    "missing_field" (job, field), "needs_retries" (no fields) or "no_jobs"; the names in
    parentheses are the keys of `fields`. line counts from 1, and is None for "no_jobs".
    """

    def __init__(self, kind: str, line: int | None = None, **fields):
        super().__init__(kind, line, fields)
        self.kind = kind
        self.line = line
        self.fields = fields


def explain(error: ConfigError) -> str:
    """A message for people, such as "line 2: unknown setting `retries`"."""
    f = error.fields
    line = error.line
    match error.kind:
        case "syntax":
            return f"line {line}: cannot parse `{f['text']}`"
        case "unknown_setting":
            return f"line {line}: unknown setting `{f['key']}`"
        case "duplicate_setting":
            return f"line {line}: `{f['key']}` is set twice"
        case "bad_number":
            return f"line {line}: `{f['key']}` must be a whole number, got `{f['value']}`"
        case "out_of_range":
            return f"line {line}: `{f['key']}` must be from {f['min']} to {f['max']}, got {f['value']}"
        case "bad_name":
            return f"line {line}: invalid job name `{f['name']}`"
        case "duplicate_job":
            return f"line {line}: job `{f['name']}` is defined twice"
        case "unknown_field":
            return f"line {line}: unknown job field `{f['field']}`"
        case "duplicate_field":
            return f"line {line}: job field `{f['field']}` is given twice"
        case "bad_step":
            return f"line {line}: script steps must be `ok` or `fail`, got `{f['step']}`"
        case "missing_field":
            return f"line {line}: job `{f['job']}` needs `{f['field']}`"
        case "needs_retries":
            return f"line {line}: `backoff_ms` needs `max_retries` above 0"
        case "no_jobs":
            return "no jobs defined"
    raise ValueError(f"unknown ConfigError kind {error.kind!r}")


def parse_config(text: str) -> Config:
    """Parses a config file: settings (`KEY = VALUE`) and jobs (`job NAME FIELD=VALUE ...`), one per
    line. Blank lines and lines starting with `#` are skipped. Raises ConfigError for the first
    problem in file order, except that "needs_retries" is checked once every line has been read."""
    settings: dict[str, int] = {}
    jobs: list[Job] = []
    backoff_line: int | None = None
    for i, raw in enumerate(text.splitlines()):
        line = i + 1
        trimmed = raw.strip()
        if not trimmed or trimmed.startswith("#"):
            continue
        if trimmed.split()[0] == "job":
            jobs.append(_parse_job(line, trimmed, [j.name for j in jobs]))
        else:
            key, value = _parse_setting(line, trimmed, settings)
            settings[key] = value
            if key == "backoff_ms":
                backoff_line = line
    if backoff_line is not None and settings.get("max_retries", 0) == 0:
        raise ConfigError("needs_retries", backoff_line)
    if not jobs:
        raise ConfigError("no_jobs")
    return Config(
        workers=settings.get("workers", 1),
        timeout_ms=settings.get("timeout_ms"),
        jobs=jobs,
        max_retries=settings.get("max_retries", 0),
        backoff_ms=settings.get("backoff_ms", 1000),
    )


def _setting_range(key: str) -> tuple[int, int] | None:
    """The smallest and largest value of each setting."""
    match key:
        case "workers":
            return (1, 16)
        case "timeout_ms":
            return (1, MAX_MS)
        case "max_retries":
            return (0, 10)
        case "backoff_ms":
            return (1, 600_000)
    return None


def _parse_setting(line: int, text: str, seen: dict[str, int]) -> tuple[str, int]:
    pair = _split_pair(text)
    if pair is None:
        raise ConfigError("syntax", line, text=text)
    key, value = pair
    bounds = _setting_range(key)
    if bounds is None:
        raise ConfigError("unknown_setting", line, key=key)
    if key in seen:
        raise ConfigError("duplicate_setting", line, key=key)
    return key, _number(line, key, value, bounds[0], bounds[1])


def _parse_job(line: int, text: str, taken: list[str]) -> Job:
    words = text.split()
    if len(words) < 2:
        raise ConfigError("syntax", line, text=text)
    name = words[1]
    if not valid_name(name):
        raise ConfigError("bad_name", line, name=name)
    if name in taken:
        raise ConfigError("duplicate_job", line, name=name)
    at_ms, takes_ms, priority, script = 0, 0, 0, [Step.PASS]
    seen: list[str] = []
    for word in words[2:]:
        pair = _split_pair(word)
        if pair is None:
            raise ConfigError("syntax", line, text=word)
        key, value = pair
        if key in seen:
            raise ConfigError("duplicate_field", line, field=key)
        seen.append(key)
        match key:
            case "at":
                at_ms = _number(line, key, value, 0, MAX_MS)
            case "takes":
                takes_ms = _number(line, key, value, 1, MAX_MS)
            case "priority":
                priority = _number(line, key, value, 0, 9)
            case "script":
                script = _parse_script(line, value)
            case _:
                raise ConfigError("unknown_field", line, field=key)
    if "takes" not in seen:
        raise ConfigError("missing_field", line, job=name, field="takes")
    return Job(name=name, at_ms=at_ms, takes_ms=takes_ms, priority=priority, script=script)


def _split_pair(text: str) -> tuple[str, str] | None:
    """Splits `key=value` at the first `=`. Both sides are stripped and must not be empty."""
    if "=" not in text:
        return None
    key, value = text.split("=", 1)
    key, value = key.strip(), value.strip()
    if not key or not value:
        return None
    return key, value


def _number(line: int, key: str, value: str, low: int, high: int) -> int:
    """A whole number of at most nine digits, from `low` to `high`."""
    if not value or len(value) > 9 or not all("0" <= c <= "9" for c in value):
        raise ConfigError("bad_number", line, key=key, value=value)
    n = int(value)
    if n < low or n > high:
        raise ConfigError("out_of_range", line, key=key, value=n, min=low, max=high)
    return n


def _parse_script(line: int, text: str) -> list[Step]:
    """A comma-separated list of steps, `ok` or `fail`."""
    steps = []
    for word in text.split(","):
        step = parse_step(word)
        if step is None:
            raise ConfigError("bad_step", line, step=word)
        steps.append(step)
    return steps
```

```python path=events.py
from dataclasses import dataclass
from enum import Enum


class Outcome(Enum):
    """How an attempt ended."""

    SUCCEEDED = "succeeded"
    FAILED = "failed"
    TIMED_OUT = "timed out"


@dataclass(frozen=True)
class Submit:
    """The job's submit time has come: it joins the queue for its first attempt."""

    job: str


@dataclass(frozen=True)
class Start:
    """Worker `worker` starts attempt `attempt` of the job."""

    job: str
    worker: int
    attempt: int


@dataclass(frozen=True)
class Finish:
    """Attempt `attempt` of the job ends on worker `worker`."""

    job: str
    worker: int
    attempt: int
    outcome: Outcome


@dataclass(frozen=True)
class Retry:
    """The job's attempt `attempt` is due: the failed job rejoins the queue."""

    job: str
    attempt: int


# Something that happens to a job at a moment of virtual time.
Event = Submit | Start | Finish | Retry


def job_of(event: Event) -> str:
    """The name of the job an event is about."""
    match event:
        case Submit(job=job) | Start(job=job) | Finish(job=job) | Retry(job=job):
            return job
    raise TypeError(f"not an event: {event!r}")
```

```python path=logfmt.py
from events import Event, Finish, Outcome, Retry, Start, Submit


def format_time(ms: int) -> str:
    """A virtual time as "MM:SS.mmm": whole minutes (at least two digits), seconds and milliseconds."""
    return f"{ms // 60000:02d}:{ms // 1000 % 60:02d}.{ms % 1000:03d}"


def format_event(at_ms: int, event: Event) -> str:
    """One log line: the time in brackets, then what happened."""
    match event:
        case Submit(job=job):
            text = f"submit {job}"
        case Start(job=job, worker=worker, attempt=attempt):
            text = f"start {job} on w{worker} (attempt {attempt})"
        case Finish(job=job, worker=worker, attempt=attempt, outcome=outcome):
            text = f"{job} {_outcome_text(outcome)} on w{worker} (attempt {attempt})"
        case Retry(job=job, attempt=attempt):
            text = f"retry {job} (attempt {attempt})"
        case _:
            raise TypeError(f"not an event: {event!r}")
    return f"[{format_time(at_ms)}] {text}"


def _outcome_text(outcome: Outcome) -> str:
    match outcome:
        case Outcome.SUCCEEDED:
            return "succeeded"
        case Outcome.FAILED:
            return "failed"
        case Outcome.TIMED_OUT:
            return "timed out"
    raise TypeError(f"not an outcome: {outcome!r}")
```

```python path=metrics.py
from dataclasses import dataclass

from state import Failed, JobState, Queued, Retrying, Running, Succeeded, Waiting


@dataclass
class Metrics:
    """Counters for a run.

    submitted: jobs submitted; started: attempts started; succeeded and failed: jobs that finished
    successfully or unsuccessfully; retries: retries scheduled; busy_ms: total time workers spent
    running attempts; wait_ms: total time attempts spent queued before they started; makespan_ms:
    when the last state change happened.
    """

    submitted: int = 0
    started: int = 0
    succeeded: int = 0
    failed: int = 0
    retries: int = 0
    busy_ms: int = 0
    wait_ms: int = 0
    makespan_ms: int = 0

    def record(self, at_ms: int, before: JobState, after: JobState) -> None:
        """Counts one job's change from `before` to `after`, at `at_ms`."""
        self.makespan_ms = at_ms
        match after:
            case Waiting():
                pass
            case Queued():
                if not isinstance(before, Retrying):
                    self.submitted += 1
            case Running():
                self.started += 1
                self.wait_ms += at_ms - _since(before)
            case Retrying():
                self.retries += 1
                self.busy_ms += at_ms - _since(before)
            case Succeeded():
                self.succeeded += 1
                self.busy_ms += at_ms - _since(before)
            case Failed():
                self.failed += 1
                self.busy_ms += at_ms - _since(before)
            case _:
                raise TypeError(f"not a job state: {after!r}")


def _since(state: JobState) -> int:
    """When a queued or running job entered that state."""
    match state:
        case Queued(since_ms=since_ms) | Running(since_ms=since_ms):
            return since_ms
    raise ValueError(f"{state!r} has no start time")
```

```python path=pool.py
from dataclasses import dataclass

from config import Config
from events import Event, Finish, Outcome, Retry, Start, Submit, job_of
from jobs import Job, Step, step_for
from logfmt import format_event
from metrics import Metrics
from state import Failed, JobState, Queued, Retrying, Running, Succeeded, Waiting, is_finished, next_state
from timeline import Timeline


@dataclass
class Run:
    """What a simulated run produced.

    log: one line per event, in the order the events were handled (see `format_event`);
    states: each job's final state, in config order; metrics: the run's counters.
    """

    log: list[str]
    states: dict[str, JobState]
    metrics: Metrics


def simulate(config: Config) -> Run:
    """Runs every job in `config` on `config.workers` workers, in virtual time, until nothing is
    left to happen."""
    sim = _Sim(config)
    while (now := sim.timeline.next_time()) is not None:
        while sim.timeline.next_time() == now:
            item = sim.timeline.pop()
            sim.handle(item.at_ms, item.event)
        sim.dispatch(now)
    for name, state in sim.states.items():
        if not is_finished(state):
            raise RuntimeError(f"job `{name}` never finished")
    return Run(log=sim.log, states=sim.states, metrics=sim.metrics)


def retry_delay_ms(backoff_ms: int, attempt: int) -> int:
    """The wait after attempt `attempt` failed: `backoff_ms` doubled once for each attempt before it."""
    return backoff_ms * 2 ** (attempt - 1)


class _Sim:
    """The simulator between events."""

    def __init__(self, config: Config) -> None:
        self.config = config
        self.timeline = Timeline()
        self.states: dict[str, JobState] = {}
        for job in config.jobs:
            self.timeline.push(job.at_ms, Submit(job=job.name))
            self.states[job.name] = Waiting()
        self.idle = list(range(1, config.workers + 1))  # the idle workers' numbers, lowest first
        self.log: list[str] = []
        self.metrics = Metrics()

    def handle(self, at_ms: int, event: Event) -> None:
        """Handles one event that is due at `at_ms`."""
        match event:
            case Finish(worker=worker):
                self.idle = sorted(self.idle + [worker])
            case Submit() | Start() | Retry():
                pass
            case _:
                raise TypeError(f"not an event: {event!r}")
        self.apply(at_ms, event)

    def apply(self, at_ms: int, event: Event) -> None:
        """Moves the event's job to its next state, then counts and logs the change. A failed attempt
        that may be retried schedules its Retry event."""
        job = job_of(event)
        before = self.states[job]
        after = next_state(before, event, at_ms, self.retry_wait(event))
        self.states[job] = after
        self.metrics.record(at_ms, before, after)
        self.log.append(format_event(at_ms, event))
        if isinstance(after, Retrying):
            self.timeline.push(after.at_ms, Retry(job=job, attempt=after.attempt))

    def retry_wait(self, event: Event) -> int | None:
        """How long a failed attempt waits before it is retried, or None when the attempt is final."""
        if (isinstance(event, Finish) and event.outcome != Outcome.SUCCEEDED
                and event.attempt <= self.config.max_retries):
            return retry_delay_ms(self.config.backoff_ms, event.attempt)
        return None

    def dispatch(self, now: int) -> None:
        """Hands queued jobs to idle workers at `now`, lowest-numbered worker first."""
        while self.idle:
            pick = self.next_queued()
            if pick is None:
                break
            job, attempt = pick
            worker = self.idle.pop(0)
            self.apply(now, Start(job=job.name, worker=worker, attempt=attempt))
            took, outcome = _attempt_result(self.config, job, attempt)
            self.timeline.push(now + took, Finish(job=job.name, worker=worker, attempt=attempt, outcome=outcome))

    def next_queued(self) -> tuple[Job, int] | None:
        """The queued job to start next, and which attempt it is: the highest priority first, then
        the one queued earliest, then the one that comes first in the config."""
        best = None
        best_key = None
        for i, job in enumerate(self.config.jobs):
            match self.states[job.name]:
                case Queued(since_ms=since_ms, attempt=attempt):
                    key = (-job.priority, since_ms, i)
                    if best is None or key < best_key:
                        best = (job, attempt)
                        best_key = key
                case Waiting() | Running() | Succeeded() | Failed() | Retrying():
                    pass
                case other:
                    raise TypeError(f"not a job state: {other!r}")
        return best


def _attempt_result(config: Config, job: Job, attempt: int) -> tuple[int, Outcome]:
    """How long attempt `attempt` of `job` runs, and how it ends. An attempt that would run longer
    than the timeout is stopped when the timeout runs out."""
    if config.timeout_ms is not None and job.takes_ms > config.timeout_ms:
        return config.timeout_ms, Outcome.TIMED_OUT
    match step_for(job, attempt):
        case Step.PASS:
            return job.takes_ms, Outcome.SUCCEEDED
        case Step.FAIL:
            return job.takes_ms, Outcome.FAILED
    raise TypeError("not a step")
```

```python path=report.py
from config import Config
from logfmt import format_time
from metrics import Metrics
from pool import Run
from state import Failed, JobState, Queued, Retrying, Running, Succeeded, Waiting


def summary(config: Config, run: Run) -> list[str]:
    """The summary printed after the log: totals, then one line per job in config order."""
    m = run.metrics
    lines = [
        f"jobs: {len(config.jobs)} on {_plural(config.workers, 'worker')}",
        f"succeeded: {m.succeeded}",
        f"failed: {m.failed}",
        f"retries: {m.retries}",
        f"makespan: {format_time(m.makespan_ms)}",
        f"utilization: {_utilization(m, config.workers)}%",
        f"average wait: {_average_wait(m)} ms",
    ]
    for job in config.jobs:
        lines.append(job_line(job.name, run.states[job.name]))
    return lines


def job_line(name: str, state: JobState) -> str:
    """One line about a job, such as "build: succeeded at 00:00.300 after 1 attempt"."""
    match state:
        case Waiting():
            text = "waiting"
        case Queued(since_ms=since_ms, attempt=attempt):
            text = f"queued since {format_time(since_ms)} (attempt {attempt})"
        case Running(worker=worker, attempt=attempt, since_ms=since_ms):
            text = f"running on w{worker} since {format_time(since_ms)} (attempt {attempt})"
        case Retrying(attempt=attempt, at_ms=at_ms):
            text = f"retrying at {format_time(at_ms)} (attempt {attempt})"
        case Succeeded(at_ms=at_ms, attempts=attempts):
            text = f"succeeded at {format_time(at_ms)} after {_plural(attempts, 'attempt')}"
        case Failed(at_ms=at_ms, attempts=attempts):
            text = f"failed at {format_time(at_ms)} after {_plural(attempts, 'attempt')}"
        case _:
            raise TypeError(f"not a job state: {state!r}")
    return f"{name}: {text}"


def _plural(n: int, word: str) -> str:
    """"1 worker", "2 workers"."""
    return f"1 {word}" if n == 1 else f"{n} {word}s"


def _utilization(m: Metrics, workers: int) -> int:
    """The share of worker time spent running attempts, as a whole percentage rounded down."""
    if m.makespan_ms == 0:
        return 0
    return m.busy_ms * 100 // (m.makespan_ms * workers)


def _average_wait(m: Metrics) -> int:
    """The average time an attempt waited in the queue, rounded down."""
    if m.started == 0:
        return 0
    return m.wait_ms // m.started
```

```python path=state.py
from dataclasses import dataclass

from events import Event, Finish, Outcome, Retry, Start, Submit, job_of


@dataclass(frozen=True)
class Waiting:
    """Not submitted yet."""


@dataclass(frozen=True)
class Queued:
    """Ready to run attempt `attempt`, since `since_ms`."""

    since_ms: int
    attempt: int


@dataclass(frozen=True)
class Running:
    """Attempt `attempt` has been running on worker `worker` since `since_ms`."""

    worker: int
    attempt: int
    since_ms: int


@dataclass(frozen=True)
class Retrying:
    """Attempt `attempt - 1` failed; attempt `attempt` is due to queue again at `at_ms`."""

    attempt: int
    at_ms: int


@dataclass(frozen=True)
class Succeeded:
    """Finished successfully at `at_ms`, after `attempts` attempts."""

    at_ms: int
    attempts: int


@dataclass(frozen=True)
class Failed:
    """Finished unsuccessfully at `at_ms`, after `attempts` attempts."""

    at_ms: int
    attempts: int


# Where a job is in its life.
JobState = Waiting | Queued | Running | Retrying | Succeeded | Failed


def label(state: JobState) -> str:
    """One word for the state: "waiting", "queued", "running", "retrying", "succeeded" or "failed"."""
    match state:
        case Waiting():
            return "waiting"
        case Queued():
            return "queued"
        case Running():
            return "running"
        case Retrying():
            return "retrying"
        case Succeeded():
            return "succeeded"
        case Failed():
            return "failed"
    raise TypeError(f"not a job state: {state!r}")


def is_finished(state: JobState) -> bool:
    """Whether the job has finished, one way or the other."""
    match state:
        case Succeeded() | Failed():
            return True
        case Waiting() | Queued() | Running() | Retrying():
            return False
    raise TypeError(f"not a job state: {state!r}")


def next_state(state: JobState, event: Event, at_ms: int, retry_wait: int | None = None) -> JobState:
    """The state after `event` happens, at `at_ms`, to a job in `state`. When a running attempt
    fails and `retry_wait` is not None, the job is retrying after that wait.

    Raises RuntimeError if the event can't happen in that state, which would be a bug in the simulator.
    """
    match (state, event):
        case (Waiting(), Submit()):
            return Queued(since_ms=at_ms, attempt=1)
        case (Queued(attempt=attempt), Start(worker=worker)):
            return Running(worker=worker, attempt=attempt, since_ms=at_ms)
        case (Running(attempt=attempt), Finish(outcome=outcome)):
            if outcome == Outcome.SUCCEEDED:
                return Succeeded(at_ms=at_ms, attempts=attempt)
            if retry_wait is not None:
                return Retrying(attempt=attempt + 1, at_ms=at_ms + retry_wait)
            return Failed(at_ms=at_ms, attempts=attempt)
        case (Retrying(), Retry(attempt=attempt)):
            return Queued(since_ms=at_ms, attempt=attempt)
    raise RuntimeError(f"job `{job_of(event)}` is {label(state)} and can't take {event!r}")
```
