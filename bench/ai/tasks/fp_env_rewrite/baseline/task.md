# Update a KEY=VALUE settings file

Write the Python module `solution.py`. It applies a list of updates to a settings file of `KEY=VALUE` lines and writes the file back, keeping comments, blank lines and the order of the lines.

## What to implement

```python
from dataclasses import dataclass, field


@dataclass
class Changes:
    """What apply_updates changed; keys are listed in the order of the updates."""
    added: list[str] = field(default_factory=list)
    changed: list[str] = field(default_factory=list)
    removed: list[str] = field(default_factory=list)


class EnvError(Exception):
    """Why the file couldn't be updated.

    kind is "unreadable" or "unwritable" (path is set), or "malformed" (line is set).
    """

    def __init__(self, kind: str, path: str | None = None, line: int | None = None):
        super().__init__(kind, path, line)
        self.kind = kind
        self.path = path
        self.line = line


def apply_updates(path: str, updates: list[tuple[str, str | None]]) -> Changes:
    """Applies `updates` to the KEY=VALUE file at `path` and writes it back.
    A string value sets a key; None removes it."""
```

Include `Changes` and `EnvError` exactly as shown. Use only the standard library. Read and write the file as UTF-8.

## The file

```
# app settings
HOST=localhost
PORT=8080

DEBUG=true
```

- Lines are separated by `\n`. If the text ends with `\n`, that final newline doesn't start another line; a file without a final newline is read the same way. The files in the tests contain no `\r`.
- A line is **blank** if it is empty or only whitespace, and a **comment** if its first non-whitespace character is `#`. Blank and comment lines are kept exactly as they are, even if they contain `=`.
- Every other line is an **entry**. Its **key** is the text before the first `=`, with surrounding whitespace removed, and its **value** is all the text after the first `=`, exactly as written (it may be empty and may contain `=` or spaces). So `  NAME = Ada` has key `NAME` and value ` Ada`.
- An entry line without `=`, or whose key is empty, is malformed.

## Updates

Check every line first. Then apply the updates one at a time, in order. Keys are compared exactly (case-sensitive), and no key appears twice in `updates`.

- `(key, value)` with a string value:
  - If an entry with that key exists, look at the **first** one. If its value equals `value` exactly, nothing changes. Otherwise that line is replaced by `KEY=value` (no spaces around `=`) and the key is added to `changed`. Later entries with the same key are left alone.
  - If no entry has that key, the line `KEY=value` is added at the end of the file and the key is added to `added`.
- `(key, None)`: every entry with that key is removed. If at least one was removed, the key is added to `removed`.

Then write the file back, replacing it: every line followed by `\n` (so a non-empty result always ends with a newline, and an empty one is the empty string). The file is written even when nothing changed. Return the `Changes`.

## Errors

Nothing is written when there is an error.

- `EnvError("unreadable", path=path)`: the file can't be read (for example, it doesn't exist).
- `EnvError("malformed", line=n)`: the first malformed line; `n` is its 1-based line number.
- `EnvError("unwritable", path=path)`: the file can't be written.

The tests write their files in a temporary directory and pass absolute paths.
