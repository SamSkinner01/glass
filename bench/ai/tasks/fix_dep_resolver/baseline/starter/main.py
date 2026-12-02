import sys

from plan import PlanError, explain, plan


def main() -> int:
    """Reads a manifest from standard input and prints its install plan."""
    try:
        lines = plan(sys.stdin.read())
    except PlanError as e:
        print(f"error: {explain(e)}", file=sys.stderr)
        return 1
    for line in lines:
        print(line)
    return 0


if __name__ == "__main__":
    sys.exit(main())
