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
