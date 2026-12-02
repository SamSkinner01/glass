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


LEVELS = ("DEBUG", "INFO", "WARN", "ERROR")
_DIGIT_POSITIONS = (0, 1, 2, 3, 5, 6, 8, 9, 11, 12, 14, 15, 17, 18)
_FIXED = {4: "-", 7: "-", 10: "T", 13: ":", 16: ":", 19: "Z"}


def _is_valid(line: str) -> bool:
    if len(line) < 21:
        return False
    for i in _DIGIT_POSITIONS:
        if not ("0" <= line[i] <= "9"):
            return False
    for i, ch in _FIXED.items():
        if line[i] != ch:
            return False
    if line[20] != " ":
        return False
    level = line[21:].split(" ", 1)[0]
    return level in LEVELS


def merge_logs(inputs: list[str], output: str) -> int:
    """Merges the log files `inputs` into the file `output`, oldest line first,
    and returns the number of lines written."""
    entries: list[tuple[str, int, str]] = []
    seq = 0
    for path in inputs:
        try:
            with open(path, encoding="utf-8") as f:
                text = f.read()
        except OSError:
            raise LogError("unreadable", path) from None
        for number, raw in enumerate(text.split("\n"), start=1):
            line = raw[:-1] if raw.endswith("\r") else raw
            if not line.strip():
                continue
            if not _is_valid(line):
                raise LogError("bad_line", path, line=number)
            entries.append((line[:20], seq, line))
            seq += 1

    entries.sort(key=lambda e: (e[0], e[1]))
    try:
        with open(output, "w", encoding="utf-8") as f:
            for _, _, line in entries:
                f.write(line + "\n")
    except OSError:
        raise LogError("unwritable", output) from None
    return len(entries)
```
