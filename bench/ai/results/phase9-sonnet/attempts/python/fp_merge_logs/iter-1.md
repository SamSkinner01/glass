```python path=solution.py
class LogError(Exception):
    """Why the logs couldn't be merged.

    kind is "unreadable" or "unwritable" (path is set), or "bad_line" (path and line are set).
    """

    def __init__(self, kind: str, path: str, line: int | None = None):
        super().__init__(kind, path, line)
        self.kind = kind
        self.path = path
        self.line = line


_LEVELS = ("DEBUG", "INFO", "WARN", "ERROR")
_DIGITS = "0123456789"
# Pattern of the timestamp: "d" means an ASCII digit, anything else is literal.
_PATTERN = "dddd-dd-ddTdd:dd:ddZ"


def _valid(line: str) -> bool:
    if len(line) < 22:
        return False
    for ch, p in zip(line[:20], _PATTERN):
        if p == "d":
            if ch not in _DIGITS:
                return False
        elif ch != p:
            return False
    if line[20] != " ":
        return False
    rest = line[21:]
    for level in _LEVELS:
        if rest == level or rest.startswith(level + " "):
            return True
    return False


def merge_logs(inputs: list[str], output: str) -> int:
    """Merges the log files `inputs` into the file `output`, oldest line first,
    and returns the number of lines written."""
    entries: list[str] = []
    for path in inputs:
        try:
            with open(path, "r", encoding="utf-8", newline="") as f:
                text = f.read()
        except (OSError, UnicodeDecodeError):
            raise LogError("unreadable", path) from None
        for number, raw in enumerate(text.split("\n"), start=1):
            line = raw[:-1] if raw.endswith("\r") else raw
            if line.strip() == "":
                continue
            if not _valid(line):
                raise LogError("bad_line", path, number)
            entries.append(line)

    entries.sort(key=lambda ln: ln[:20])  # stable

    try:
        with open(output, "w", encoding="utf-8", newline="\n") as f:
            for line in entries:
                f.write(line + "\n")
    except OSError:
        raise LogError("unwritable", output) from None
    return len(entries)
```
