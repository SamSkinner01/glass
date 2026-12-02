```python path=main.py
import sys


class CliError(Exception):
    """A usage error; str(error) is the message."""


FLAG_ORDER = ("--lines", "--words", "--chars")


def run(args: list[str], stdin: str) -> str:
    """Counts the lines, words and characters of `stdin`, as selected by the flags in `args`; raises CliError."""
    for arg in args:
        if arg not in FLAG_ORDER:
            raise CliError(f"unknown argument: {arg}")
    chosen = set(args) if args else set(FLAG_ORDER)
    counts = {
        "--lines": stdin.count("\n"),
        "--words": len(stdin.split()),
        "--chars": len(stdin),
    }
    return " ".join(str(counts[flag]) for flag in FLAG_ORDER if flag in chosen)


def main() -> int:
    """Reads standard input, calls run with sys.argv[1:], prints the output; returns the exit status."""
    try:
        output = run(sys.argv[1:], sys.stdin.read())
    except CliError as e:
        print(f"error: {e}", file=sys.stderr)
        return 1
    print(output)
    return 0


if __name__ == "__main__":
    sys.exit(main())
```
