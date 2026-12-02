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
class Succeeded:
    """Finished successfully at `at_ms`, after `attempts` attempts."""

    at_ms: int
    attempts: int


@dataclass(frozen=True)
class Failed:
    """Finished unsuccessfully at `at_ms`, after `attempts` attempts."""

    at_ms: int
    attempts: int


@dataclass(frozen=True)
class Retrying:
    """Waiting to join the queue again at `at_ms`, for attempt `attempt`."""

    attempt: int
    at_ms: int


# Where a job is in its life.
JobState = Waiting | Queued | Running | Succeeded | Failed | Retrying


def label(state: JobState) -> str:
    """One word for the state: "waiting", "queued", "running", "succeeded", "failed" or "retrying"."""
    match state:
        case Waiting():
            return "waiting"
        case Queued():
            return "queued"
        case Running():
            return "running"
        case Succeeded():
            return "succeeded"
        case Failed():
            return "failed"
        case Retrying():
            return "retrying"
    raise TypeError(f"not a job state: {state!r}")


def is_finished(state: JobState) -> bool:
    """Whether the job has finished, one way or the other."""
    match state:
        case Succeeded() | Failed():
            return True
        case Waiting() | Queued() | Running() | Retrying():
            return False
    raise TypeError(f"not a job state: {state!r}")


def next_state(state: JobState, event: Event, at_ms: int) -> JobState:
    """The state after `event` happens, at `at_ms`, to a job in `state`.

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
            return Failed(at_ms=at_ms, attempts=attempt)
        case (Retrying(attempt=attempt), Retry()):
            return Queued(since_ms=at_ms, attempt=attempt)
    raise RuntimeError(f"job `{job_of(event)}` is {label(state)} and can't take {event!r}")
