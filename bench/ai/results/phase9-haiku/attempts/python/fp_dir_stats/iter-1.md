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
    idx = name.rfind(".")
    if idx <= 0:
        return ""
    return name[idx + 1:].lower()


def _raise_walk_error(err: OSError) -> None:
    raise ScanError("unreadable", str(err.filename))


def extension_stats(directory: str) -> list[ExtStat]:
    """Statistics per extension for every file below `directory`, largest total first."""
    if not os.path.isdir(directory):
        raise ScanError("not_a_directory", directory)
    counts: dict[str, int] = {}
    sizes: dict[str, int] = {}
    for root, _dirs, files in os.walk(directory, onerror=_raise_walk_error):
        for name in files:
            path = os.path.join(root, name)
            try:
                size = os.path.getsize(path)
            except OSError:
                raise ScanError("unreadable", path) from None
            ext = _extension(name)
            counts[ext] = counts.get(ext, 0) + 1
            sizes[ext] = sizes.get(ext, 0) + size
    stats = [ExtStat(ext=e, files=counts[e], bytes=sizes[e]) for e in counts]
    stats.sort(key=lambda s: (-s.bytes, s.ext))
    return stats
```
