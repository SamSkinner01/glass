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
        """Moves the event's job to its next state, then counts and logs the change."""
        job = job_of(event)
        before = self.states[job]
        after = self.retry_if_allowed(job, next_state(before, event, at_ms))
        self.states[job] = after
        self.metrics.record(at_ms, before, after)
        self.log.append(format_event(at_ms, event))

    def retry_if_allowed(self, job: str, state: JobState) -> JobState:
        """Turns a failure into a retry when the job has retries left, and schedules the retry."""
        match state:
            case Failed(at_ms=at_ms, attempts=attempts) if attempts <= self.config.max_retries:
                due = at_ms + retry_delay_ms(self.config.backoff_ms, attempts)
                self.timeline.push(due, Retry(job=job, attempt=attempts + 1))
                return Retrying(attempt=attempts + 1, at_ms=due)
        return state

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


def retry_delay_ms(backoff_ms: int, attempt: int) -> int:
    """How long to wait after attempt `attempt` failed before the job joins the queue again:
    `backoff_ms` times 2 to the power `attempt - 1`."""
    return backoff_ms * 2 ** (attempt - 1)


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
