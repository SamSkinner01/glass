# A word-count tool

Write the Python module `main.py`: a small `wc`-like command-line tool. Its logic lives in `run`, which the hidden tests call directly, and `main` connects it to the command line.

## What to implement

```python
class CliError(Exception):
    """A usage error; str(error) is the message."""


def run(args: list[str], stdin: str) -> str:
    """Counts the lines, words and characters of `stdin`, as selected by the flags in `args`; raises CliError."""


def main() -> int:
    """Reads standard input, calls run with sys.argv[1:], prints the output; returns the exit status."""


if __name__ == "__main__":
    sys.exit(main())
```

Include the `CliError` class exactly as shown. On a `CliError`, `main` prints `error: MESSAGE` to stderr and returns 1.

## Rules

- `args` may contain the flags `--lines`, `--words` and `--chars`, in any order. The tests never repeat a flag.
- Any other argument (an unknown flag such as `--bytes` or `-l`, or a positional argument such as a file name) is an error: raise `CliError` with a message of your choice.
- With no flags, all three counts are printed. Otherwise only the selected ones.
- The output is the selected counts, always in the order lines, words, characters, separated by single spaces, with no trailing newline or padding: `"2 4 24"`.
- **Lines** is the number of `\n` characters in the input (so `"a\nb"` has 1 line, and `""` has 0).
- **Words** is the number of maximal runs of non-whitespace characters (the length of `str.split()`).
- **Characters** is the number of Unicode characters (not bytes), newlines included: `"héllo"` has 5.
