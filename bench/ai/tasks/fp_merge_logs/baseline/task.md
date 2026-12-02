# Merge log files

Write the Python module `solution.py`. It merges several log files into one file, oldest line first.

## What to implement

```python
class LogError(Exception):
    """Why the logs couldn't be merged.

    kind is "unreadable" or "unwritable" (path is set), or "bad_line" (path and line are set).
    """

    def __init__(self, kind: str, path: str, line: int | None = None):
        super().__init__(kind, path, line)
        self.kind = kind
        self.path = path
        self.line = line


def merge_logs(inputs: list[str], output: str) -> int:
    """Merges the log files `inputs` into the file `output`, oldest line first,
    and returns the number of lines written."""
```

Include `LogError` exactly as shown. Use only the standard library. Read and write files as UTF-8.

## Log lines

Lines are separated by `\n`; a `\r` at the end of a line is dropped. A line that is empty or only whitespace is **blank** and is skipped. Every other line must be **valid**:

- Its first 20 characters are a timestamp of the form `YYYY-MM-DDTHH:MM:SSZ`: an ASCII digit (`0`–`9`) at every position marked with a letter here, and exactly the characters `-`, `-`, `T`, `:`, `:` and `Z` at the other positions. Only this shape is checked, not whether the date exists.
- Character 21 is a single space.
- The rest of the line is one of the levels `DEBUG`, `INFO`, `WARN` or `ERROR`, either alone or followed by a space and a message (any text, possibly empty).

For example `2026-01-05T10:00:00Z INFO server started` and `2026-01-05T10:00:01Z WARN` are valid; `2026-1-05T10:00:00Z INFO x`, `2026-01-05 10:00:00Z INFO x`, `2026-01-05T10:00:00Z NOTICE x` and `2026-01-05T10:00:00Z INFOx` are not. Positions count characters, not bytes; messages may contain any Unicode text.

## Merging

- Read the inputs in the order given. Read and check one file completely before reading the next.
- Order all valid lines by their timestamp, oldest first (with this fixed format, comparing the 20-character timestamps as strings gives chronological order). Lines with equal timestamps keep their input order: earlier files first, and within a file, earlier lines first.
- Write the lines to `output`, each followed by `\n`, replacing any existing file. Lines are written exactly as read (minus the dropped `\r`). With no valid lines, `output` becomes an empty file and the result is `0`.
- Return the number of lines written.

## Errors

Nothing is written when there is an error.

- `LogError("unreadable", path)`: an input can't be read (for example, it doesn't exist).
- `LogError("bad_line", path, line)`: the first invalid line, checking files in input order and lines in file order. `line` is the 1-based line number in that file, counting blank lines.
- `LogError("unwritable", path)`: `output` can't be written.

`path` is always the path as it was passed in.

The tests write their files in a temporary directory and pass absolute paths.
