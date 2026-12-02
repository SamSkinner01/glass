import sys

from session import process


def main() -> int:
    """Reads commands from standard input, one per line, and prints the history and the final stock."""
    try:
        result = process(sys.stdin.read().splitlines())
    except ValueError as e:
        print(f"error: {e}", file=sys.stderr)
        return 1
    for entry in result.history:
        print(entry)
    for sku, qty in result.stock.items():
        print(f"{sku}: {qty}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
