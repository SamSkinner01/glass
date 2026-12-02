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
    last = name.rfind(".")
    if last <= 0:
        return ""
    return name[last + 1:].lower()


def _files_below(directory: str) -> list[tuple[str, str]]:
    try:
        names = sorted(os.listdir(directory))
    except OSError:
        raise ScanError("unreadable", directory) from None
    out = []
    for name in names:
        path = os.path.join(directory, name)
        if os.path.isdir(path):
            out += _files_below(path)
        else:
            out.append((name, path))
    return out


def extension_stats(directory: str) -> list[ExtStat]:
    """Statistics per extension for every file below `directory`, largest total first."""
    if not os.path.isdir(directory):
        raise ScanError("not_a_directory", directory)
    stats: dict[str, list[int]] = {}
    for name, path in _files_below(directory):
        try:
            size = os.path.getsize(path)
        except OSError:
            raise ScanError("unreadable", path) from None
        entry = stats.setdefault(_extension(name), [0, 0])
        entry[0] += 1
        entry[1] += size
    result = [ExtStat(ext=e, files=f, bytes=b) for e, (f, b) in stats.items()]
    return sorted(result, key=lambda s: (-s.bytes, s.ext))
