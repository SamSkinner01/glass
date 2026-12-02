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


def _parse(text: str, number: int):
    """(key, value, text) for an entry, or (None, None, text) for a blank or comment line."""
    stripped = text.strip()
    if stripped == "" or stripped.startswith("#"):
        return (None, None, text)
    at = text.find("=")
    if at < 0:
        raise EnvError("malformed", line=number)
    key = text[:at].strip()
    if key == "":
        raise EnvError("malformed", line=number)
    return (key, text[at + 1:], text)


def apply_updates(path: str, updates: list[tuple[str, str | None]]) -> Changes:
    """Applies `updates` to the KEY=VALUE file at `path` and writes it back."""
    try:
        with open(path, encoding="utf-8", newline="") as f:
            text = f.read()
    except OSError:
        raise EnvError("unreadable", path=path) from None
    raw = text.split("\n")
    if raw and raw[-1] == "":
        raw.pop()
    lines = [_parse(line, i + 1) for i, line in enumerate(raw)]
    changes = Changes()
    for key, value in updates:
        if value is not None:
            found = next((i for i, (k, _, _) in enumerate(lines) if k == key), None)
            if found is None:
                lines.append((key, value, f"{key}={value}"))
                changes.added.append(key)
            elif lines[found][1] != value:
                lines[found] = (key, value, f"{key}={value}")
                changes.changed.append(key)
        else:
            kept = [line for line in lines if line[0] != key]
            if len(kept) < len(lines):
                changes.removed.append(key)
            lines = kept
    try:
        with open(path, "w", encoding="utf-8", newline="") as f:
            f.write("".join(t + "\n" for _, _, t in lines))
    except OSError:
        raise EnvError("unwritable", path=path) from None
    return changes
