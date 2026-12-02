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
    """The wait before attempt `attempt` is over: the job joins the queue again."""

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
