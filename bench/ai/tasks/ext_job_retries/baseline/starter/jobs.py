from dataclasses import dataclass
from enum import Enum


class Step(Enum):
    """One step of a job's script: how an attempt that runs to the end turns out."""

    PASS = "ok"
    FAIL = "fail"


@dataclass(frozen=True)
class Job:
    """A job from the config file.

    at_ms is when the job is submitted, in virtual milliseconds; takes_ms is how long one attempt
    runs; priority is from 0 to 9, and a higher priority runs first; script has one step per
    attempt, in order, and its last step repeats once the script runs out.
    """

    name: str
    at_ms: int
    takes_ms: int
    priority: int
    script: list[Step]


def step_for(job: Job, attempt: int) -> Step:
    """The step that attempt number `attempt` (counting from 1) runs: the script's step at that
    position, or its last step once the script has run out."""
    return job.script[min(attempt - 1, len(job.script) - 1)]


def valid_name(name: str) -> bool:
    """A job name is a lowercase ASCII letter followed by lowercase ASCII letters, digits, `-` and `_`."""
    if not name or not ("a" <= name[0] <= "z"):
        return False
    return all("a" <= c <= "z" or "0" <= c <= "9" or c in "-_" for c in name)


def parse_step(word: str) -> Step | None:
    """Parses one script word, `ok` or `fail`."""
    match word:
        case "ok":
            return Step.PASS
        case "fail":
            return Step.FAIL
    return None
