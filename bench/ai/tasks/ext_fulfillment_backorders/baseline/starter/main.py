import sys
from dataclasses import dataclass

from commands import command_date, parse_command
from dates import Date
from engine import apply
from errors import FulfillmentError, explain
from events import Event, format_event
from persist import save
from reports import activity_report, order_report, stock_report
from store import State


@dataclass
class Session:
    """The state after running a script, and the events it caused, in order."""

    state: State
    events: list[Event]


def resume(state: State, lines: list[str]) -> Session:
    """Runs script lines in order, starting from `state` (which isn't changed). Blank lines and
    lines whose first non-blank character is `#` are skipped. The first line that fails raises
    ValueError("line N: message"), where N counts every line from 1 and message is the
    `parse_command` error, "date D comes before D0" when the line's date D is earlier than the
    date of the last dated command D0, or `explain` of the command's FulfillmentError."""
    current = state
    events: list[Event] = []
    last: Date | None = None
    for i, text in enumerate(lines):
        trimmed = text.strip()
        if not trimmed or trimmed.startswith("#"):
            continue
        at = f"line {i + 1}"
        try:
            command = parse_command(text)
        except ValueError as e:
            raise ValueError(f"{at}: {e}") from None
        date = command_date(command)
        if date is not None:
            if last is not None and date.is_before(last):
                raise ValueError(f"{at}: date {date.iso()} comes before {last.iso()}")
            last = date
        try:
            current, caused = apply(current, command)
        except FulfillmentError as e:
            raise ValueError(f"{at}: {explain(e)}") from None
        events += caused
    return Session(state=current, events=events)


def run(lines: list[str]) -> Session:
    """Runs script lines starting from an empty state."""
    return resume(State.new(), lines)


def main() -> int:
    """Reads a script from standard input, runs it, and prints the event log, the stock report,
    the order report, the activity report and the saved state, each under a heading."""
    try:
        session = run(sys.stdin.read().split("\n"))
    except ValueError as e:
        print(f"error: {e}", file=sys.stderr)
        return 1
    print("# events")
    for event in session.events:
        print(format_event(event))
    print("# stock")
    for line in stock_report(session.state):
        print(line)
    print("# orders")
    for line in order_report(session.state):
        print(line)
    print("# activity")
    for line in activity_report(session.events):
        print(line)
    print("# saved")
    print(save(session.state).rstrip())
    return 0


if __name__ == "__main__":
    sys.exit(main())
