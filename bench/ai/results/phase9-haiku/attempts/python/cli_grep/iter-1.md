```python path=main.py
import re
import sys


class CliError(Exception):
    """A usage error; str(error) is the message."""


FLAGS = ("--ignore-case", "--invert-match", "--count", "--line-number")


def run(args: list[str], stdin: str) -> str:
    """Selects the lines of `stdin` that match the pattern given in `args`, and formats them; raises CliError."""
    flags: set[str] = set()
    patterns: list[str] = []
    for arg in args:
        if arg.startswith("-"):
            if arg not in FLAGS:
                raise CliError(f"unknown option: {arg}")
            flags.add(arg)
        else:
            patterns.append(arg)
    if len(patterns) != 1:
        raise CliError(f"expected exactly one PATTERN, got {len(patterns)}")
    pattern = patterns[0]
    if "--ignore-case" in flags:
        pattern = "(?i)" + pattern
    try:
        regex = re.compile(pattern)
    except re.error as e:
        raise CliError(f"invalid regular expression: {e}") from None

    if stdin == "":
        lines: list[str] = []
    else:
        lines = stdin.split("\n")
        if stdin.endswith("\n"):
            lines.pop()

    invert = "--invert-match" in flags
    selected = [(n, line) for n, line in enumerate(lines, start=1)
                if bool(regex.search(line)) != invert]

    if "--count" in flags:
        return str(len(selected))
    if "--line-number" in flags:
        return "\n".join(f"{n}:{line}" for n, line in selected)
    return "\n".join(line for _, line in selected)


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
