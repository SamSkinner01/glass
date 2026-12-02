LEVELS = ("DEBUG", "INFO", "WARN", "ERROR")
PATTERN = "dddd-dd-ddTdd:dd:ddZ"


class LogError(Exception):
    """Why the logs couldn't be merged.

    kind is "unreadable" or "unwritable" (path is set), or "bad_line" (path and line are set).
    """

    def __init__(self, kind: str, path: str, line: int | None = None):
        super().__init__(kind, path, line)
        self.kind = kind
        self.path = path
        self.line = line


def _is_valid(line: str) -> bool:
    if len(line) < 21:
        return False
    for p, c in zip(PATTERN, line):
        if p == "d":
            if c not in "0123456789":
                return False
        elif c != p:
            return False
    if line[20] != " ":
        return False
    rest = line[21:]
    return any(rest == level or rest.startswith(level + " ") for level in LEVELS)


def merge_logs(inputs: list[str], output: str) -> int:
    """Merges the log files `inputs` into the file `output`, oldest line first,
    and returns the number of lines written."""
    entries = []
    for path in inputs:
        try:
            with open(path, encoding="utf-8", newline="") as f:
                text = f.read()
        except OSError:
            raise LogError("unreadable", path) from None
        lines = text.split("\n")
        if lines and lines[-1] == "":
            lines.pop()
        for number, line in enumerate(lines, start=1):
            if line.endswith("\r"):
                line = line[:-1]
            if line.strip() == "":
                continue
            if not _is_valid(line):
                raise LogError("bad_line", path, number)
            entries.append(line)
    entries.sort(key=lambda line: line[:20])
    try:
        with open(output, "w", encoding="utf-8", newline="") as f:
            f.write("".join(line + "\n" for line in entries))
    except OSError:
        raise LogError("unwritable", output) from None
    return len(entries)
