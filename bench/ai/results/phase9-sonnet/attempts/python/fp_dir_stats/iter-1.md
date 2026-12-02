```python path=solution.py
import os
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


def _extension(name: str) -> str:
    i = name.rfind(".")
    if i <= 0:
        return ""
    return name[i + 1:].lower()


def extension_stats(directory: str) -> list[ExtStat]:
    """Statistics per extension for every file below `directory`, largest total first."""
    if not os.path.isdir(directory):
        raise ScanError("not_a_directory", directory)

    def on_error(err: OSError) -> None:
        raise ScanError("unreadable", getattr(err, "filename", None) or directory)

    counts: dict[str, int] = {}
    sizes: dict[str, int] = {}
    for root, _dirs, files in os.walk(directory, onerror=on_error):
        for name in files:
            path = os.path.join(root, name)
            try:
                try:
                    size = os.stat(path).st_size
                except OSError:
                    size = os.lstat(path).st_size
            except OSError:
                raise ScanError("unreadable", path) from None
            ext = _extension(name)
            counts[ext] = counts.get(ext, 0) + 1
            sizes[ext] = sizes.get(ext, 0) + size
    result = [ExtStat(ext=e, files=counts[e], bytes=sizes[e]) for e in counts]
    result.sort(key=lambda s: (-s.bytes, s.ext))
    return result
```
