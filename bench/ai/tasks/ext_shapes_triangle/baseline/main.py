import sys

from render import report
from shapes import parse_shape


def main() -> int:
    """Reads one shape per line from standard input and prints a report."""
    shapes = []
    for i, line in enumerate(sys.stdin.read().splitlines()):
        if not line.strip():
            continue
        try:
            shapes.append(parse_shape(line))
        except ValueError as e:
            print(f"error: line {i + 1}: {e}", file=sys.stderr)
            return 1
    print(report(shapes))
    return 0


if __name__ == "__main__":
    sys.exit(main())
