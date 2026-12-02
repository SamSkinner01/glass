```python path=main.py
import sys


class CliError(Exception):
    """A usage error; str(error) is the message."""


FLAGS = ("--lines", "--words", "--chars")


def run(args: list[str], stdin: str) -> str:
    """Counts the lines, words and characters of `stdin`, as selected by the flags in `args`; raises CliError."""
    selected = set()
    for arg in args:
        if arg in FLAGS:
            selected.add(arg)
        else:
            raise CliError(f"unknown argument: {arg}")
    if not selected:
        selected = set(FLAGS)
    counts = {
        "--lines": stdin.count("\n"),
        "--words": len(stdin.split()),
        "--chars": len(stdin),
    }
    return " ".join(str(counts[f]) for f in FLAGS if f in selected)


def main() -> int:
    """Reads standard input, calls run with sys.argv[1:], prints the output; returns the exit status."""
    text = sys.stdin.read()
    try:
        output = run(sys.argv[1:], text)
    except CliError as e:
        print(f"error: {e}", file=sys.stderr)
        return 1
    print(output)
    return 0


if __name__ == "__main__":
    sys.exit(main())
```
