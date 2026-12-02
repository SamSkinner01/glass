import re
import sys


class CliError(Exception):
    """A usage error; str(error) is the message."""


FLAGS = {"--ignore-case", "--invert-match", "--count", "--line-number"}


def split_lines(text: str) -> list[str]:
    """The input's lines: split on \\n, without the empty piece after a final \\n."""
    pieces = text.split("\n")
    if pieces[-1] == "":
        pieces.pop()
    return pieces


def run(args: list[str], stdin: str) -> str:
    """Prints the lines of `stdin` that match the pattern in `args`; raises CliError."""
    flags = set()
    patterns = []
    for arg in args:
        if arg.startswith("-"):
            if arg not in FLAGS:
                raise CliError(f"unknown flag: {arg}")
            flags.add(arg)
        else:
            patterns.append(arg)
    if len(patterns) != 1:
        raise CliError("expected exactly one PATTERN")
    pattern = patterns[0]
    if "--ignore-case" in flags:
        pattern = "(?i)" + pattern
    try:
        regex = re.compile(pattern)
    except re.error as e:
        raise CliError(f"invalid pattern: {e}") from None
    invert = "--invert-match" in flags
    selected = [
        (number, line)
        for number, line in enumerate(split_lines(stdin), start=1)
        if (regex.search(line) is not None) != invert
    ]
    if "--count" in flags:
        return str(len(selected))
    if "--line-number" in flags:
        return "\n".join(f"{n}:{line}" for n, line in selected)
    return "\n".join(line for _, line in selected)


def main() -> int:
    try:
        print(run(sys.argv[1:], sys.stdin.read()))
    except CliError as e:
        print(f"error: {e}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
