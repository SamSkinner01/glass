```python path=main.py
import re
import sys

FLAGS = {"--ignore-case", "--invert-match", "--count", "--line-number"}


class CliError(Exception):
    """A usage error; str(error) is the message."""


def run(args: list[str], stdin: str) -> str:
    """Selects the lines of `stdin` that match the pattern given in `args`, and formats them; raises CliError."""
    flags = set()
    patterns = []
    for a in args:
        if a.startswith("-"):
            if a not in FLAGS:
                raise CliError(f"unknown flag: {a}")
            flags.add(a)
        else:
            patterns.append(a)
    if len(patterns) == 0:
        raise CliError("missing pattern")
    if len(patterns) > 1:
        raise CliError("too many patterns")
    pattern = patterns[0]
    if "--ignore-case" in flags:
        pattern = "(?i)" + pattern
    try:
        regex = re.compile(pattern)
    except re.error as e:
        raise CliError(f"invalid pattern: {e}") from None

    lines = stdin.split("\n")
    if lines and lines[-1] == "":
        lines.pop()

    invert = "--invert-match" in flags
    selected = []
    for i, line in enumerate(lines, start=1):
        matched = regex.search(line) is not None
        if matched != invert:
            selected.append((i, line))

    if "--count" in flags:
        return str(len(selected))
    if "--line-number" in flags:
        return "\n".join(f"{n}:{line}" for n, line in selected)
    return "\n".join(line for _, line in selected)


def main() -> int:
    """Reads standard input, calls run with sys.argv[1:], prints the output; returns the exit status."""
    data = sys.stdin.read()
    try:
        out = run(sys.argv[1:], data)
    except CliError as e:
        print(f"error: {e}", file=sys.stderr)
        return 1
    print(out)
    return 0


if __name__ == "__main__":
    sys.exit(main())
```
