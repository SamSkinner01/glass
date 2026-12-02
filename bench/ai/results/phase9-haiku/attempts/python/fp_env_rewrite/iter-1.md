```python path=solution.py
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
    try:
        with open(path, encoding="utf-8") as f:
            text = f.read()
    except OSError:
        raise EnvError("unreadable", path=path) from None

    lines = text.split("\n")
    if text.endswith("\n"):
        lines.pop()
    if text == "":
        lines = []

    # Each record is [key, text]; key is None for blank and comment lines.
    records: list[list] = []
    for number, line in enumerate(lines, start=1):
        if not line.strip() or line.lstrip().startswith("#"):
            records.append([None, line])
            continue
        if "=" not in line:
            raise EnvError("malformed", line=number)
        key = line.split("=", 1)[0].strip()
        if not key:
            raise EnvError("malformed", line=number)
        records.append([key, line])

    changes = Changes()
    for key, value in updates:
        if value is not None:
            match = next((r for r in records if r[0] == key), None)
            if match is None:
                records.append([key, f"{key}={value}"])
                changes.added.append(key)
            else:
                current = match[1].split("=", 1)[1]
                if current != value:
                    match[1] = f"{key}={value}"
                    changes.changed.append(key)
        else:
            before = len(records)
            records = [r for r in records if r[0] != key]
            if len(records) < before:
                changes.removed.append(key)

    out = "".join(r[1] + "\n" for r in records)
    try:
        with open(path, "w", encoding="utf-8") as f:
            f.write(out)
    except OSError:
        raise EnvError("unwritable", path=path) from None
    return changes
```
