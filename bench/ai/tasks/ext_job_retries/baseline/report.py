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
        case Succeeded(at_ms=at_ms, attempts=attempts):
            text = f"succeeded at {format_time(at_ms)} after {_plural(attempts, 'attempt')}"
        case Failed(at_ms=at_ms, attempts=attempts):
            text = f"failed at {format_time(at_ms)} after {_plural(attempts, 'attempt')}"
        case Retrying(attempt=attempt, at_ms=at_ms):
            text = f"retrying at {format_time(at_ms)} (attempt {attempt})"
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
