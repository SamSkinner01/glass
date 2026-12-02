import sys

from config import format_limit, parse_config
from replay import format_outcome, replay
from request_log import parse_requests
from summary import summarize


def main() -> int:
    """Reads the config, a line `---`, then the request log from standard input. Prints the
    limits in effect, the decision for every request, then the summary."""
    lines = sys.stdin.read().splitlines()
    if "---" not in lines:
        print("error: expected a line `---` after the config", file=sys.stderr)
        return 1
    split = lines.index("---")
    try:
        config = parse_config(lines[:split])
    except ValueError as e:
        print(f"error: config {e}", file=sys.stderr)
        return 1
    try:
        requests = parse_requests(lines[split + 1:])
    except ValueError as e:
        print(f"error: log {e}", file=sys.stderr)
        return 1
    print(f"default: {format_limit(config.default)}")
    for route, limit in config.routes.items():
        print(f"{route}: {format_limit(limit)}")
    for client in config.exempt:
        print(f"exempt: {client}")
    outcomes = replay(config, requests)
    for outcome in outcomes:
        print(format_outcome(outcome))
    for line in summarize(outcomes):
        print(line)
    return 0


if __name__ == "__main__":
    sys.exit(main())
