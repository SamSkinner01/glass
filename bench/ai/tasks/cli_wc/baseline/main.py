import sys


class CliError(Exception):
    """A usage error; str(error) is the message."""


FLAGS = ("--lines", "--words", "--chars")


def run(args: list[str], stdin: str) -> str:
    """Counts lines, words and characters of `stdin` as selected by `args`; raises CliError."""
    chosen = set()
    for arg in args:
        if arg not in FLAGS:
            raise CliError(f"unknown argument: {arg}")
        chosen.add(arg)
    if not chosen:
        chosen = set(FLAGS)
    counts = {
        "--lines": stdin.count("\n"),
        "--words": len(stdin.split()),
        "--chars": len(stdin),
    }
    return " ".join(str(counts[f]) for f in FLAGS if f in chosen)


def main() -> int:
    try:
        print(run(sys.argv[1:], sys.stdin.read()))
    except CliError as e:
        print(f"error: {e}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
