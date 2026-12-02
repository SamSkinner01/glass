import sys

from config import ConfigError, explain, parse_config
from pool import simulate
from report import summary


def main() -> int:
    """Reads a config file from standard input, simulates it, and prints the log, a blank line and
    the summary."""
    try:
        config = parse_config(sys.stdin.read())
    except ConfigError as e:
        print(f"error: {explain(e)}", file=sys.stderr)
        return 1
    run = simulate(config)
    for line in run.log:
        print(line)
    print()
    for line in summary(config, run):
        print(line)
    return 0


if __name__ == "__main__":
    sys.exit(main())
