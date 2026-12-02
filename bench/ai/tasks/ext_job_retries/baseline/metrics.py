from dataclasses import dataclass

from state import Failed, JobState, Queued, Retrying, Running, Succeeded, Waiting


@dataclass
class Metrics:
    """Counters for a run.

    submitted: jobs submitted; started: attempts started; succeeded and failed: jobs that finished
    successfully or unsuccessfully; retries: retries scheduled; busy_ms: total time workers spent running attempts; wait_ms:
    total time attempts spent queued before they started; makespan_ms: when the last state change
    happened.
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
                if before == Waiting():
                    self.submitted += 1
            case Running():
                self.started += 1
                self.wait_ms += at_ms - _since(before)
            case Succeeded():
                self.succeeded += 1
                self.busy_ms += at_ms - _since(before)
            case Failed():
                self.failed += 1
                self.busy_ms += at_ms - _since(before)
            case Retrying():
                self.retries += 1
                self.busy_ms += at_ms - _since(before)
            case _:
                raise TypeError(f"not a job state: {after!r}")


def _since(state: JobState) -> int:
    """When a queued or running job entered that state."""
    match state:
        case Queued(since_ms=since_ms) | Running(since_ms=since_ms):
            return since_ms
    raise ValueError(f"{state!r} has no start time")
