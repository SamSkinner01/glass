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
        with open(path, "r", encoding="utf-8", newline="") as f:
            text = f.read()
    except (OSError, ValueError):
        raise EnvError("unreadable", path=path) from None

    if text == "":
        raw_lines: list[str] = []
    else:
        raw_lines = text.split("\n")
        if text.endswith("\n"):
            raw_lines.pop()

    # Each line is (text, key, value); key is None for blank and comment lines.
    lines: list[tuple[str, str | None, str | None]] = []
    for number, line in enumerate(raw_lines, start=1):
        stripped = line.strip()
        if not stripped or stripped.startswith("#"):
            lines.append((line, None, None))
            continue
        if "=" not in line:
            raise EnvError("malformed", line=number)
        raw_key, value = line.split("=", 1)
        key = raw_key.strip()
        if not key:
            raise EnvError("malformed", line=number)
        lines.append((line, key, value))

    changes = Changes()
    for key, new_value in updates:
        if new_value is None:
            kept = [entry for entry in lines if entry[1] != key]
            if len(kept) != len(lines):
                changes.removed.append(key)
            lines = kept
            continue
        index = next((i for i, entry in enumerate(lines) if entry[1] == key), None)
        if index is None:
            lines.append((f"{key}={new_value}", key, new_value))
            changes.added.append(key)
        elif lines[index][2] != new_value:
            lines[index] = (f"{key}={new_value}", key, new_value)
            changes.changed.append(key)

    output = "".join(entry[0] + "\n" for entry in lines)
    try:
        with open(path, "w", encoding="utf-8", newline="") as f:
            f.write(output)
    except (OSError, ValueError):
        raise EnvError("unwritable", path=path) from None
    return changes
```
