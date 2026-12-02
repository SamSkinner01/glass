# File statistics per extension

Write the Python module `solution.py`. It walks a directory tree and reports, for each file extension, how many files have it and how many bytes they hold.

## What to implement

```python
from dataclasses import dataclass


@dataclass(frozen=True)
class ExtStat:
    """How many files have one extension, and their total size in bytes."""
    ext: str
    files: int
    bytes: int


class ScanError(Exception):
    """Why the directory couldn't be scanned.

    kind is "not_a_directory" or "unreadable"; path is set for both.
    """

    def __init__(self, kind: str, path: str):
        super().__init__(kind, path)
        self.kind = kind
        self.path = path


def extension_stats(directory: str) -> list[ExtStat]:
    """Statistics per extension for every file below `directory`, largest total first."""
```

Include `ExtStat` and `ScanError` exactly as shown. Use only the standard library.

## Rules

- Count every file in `directory` and in all of its subdirectories, at any depth, exactly once. Directories themselves aren't counted. Hidden files (names starting with `.`) count like any other file.
- The **extension** of a file depends only on its name (the last path component). Find the last `.` in the name. If there is none, or it is the first character of the name, the extension is `""`. Otherwise the extension is everything after that `.`, in lowercase. Examples: `a.TXT` → `"txt"`, `archive.tar.gz` → `"gz"`, `README` → `""`, `.bashrc` → `""`, `.config.json` → `"json"`, `notes.` → `""`.
- For each extension that occurs, `files` is the number of files with it and `bytes` is the sum of their sizes in bytes (not characters). Empty files count, with 0 bytes.
- Order the result by `bytes`, largest first; break ties by `ext` in ascending string order. An empty tree gives `[]`.

## Errors

- `ScanError("not_a_directory", directory)`: `directory` doesn't exist or isn't a directory. `path` is the argument as given.
- `ScanError("unreadable", path)`: a directory inside the tree can't be listed or a file can't be read. (The tests don't check this case.)

The tests build their directory trees in a temporary directory and pass absolute paths.
