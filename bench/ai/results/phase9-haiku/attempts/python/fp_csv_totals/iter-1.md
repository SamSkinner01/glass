```python path=solution.py
import re
from dataclasses import dataclass

HEADER = "date,category,amount_cents"
AMOUNT_RE = re.compile(r"[+-]?[0-9]+")


@dataclass(frozen=True)
class CategoryTotal:
    """The total of one category."""
    category: str
    total_cents: int
    rows: int


class ReportError(Exception):
    """Why the totals couldn't be computed.

    kind is "missing" (path is set), "bad_header", or "bad_row" (line is set).
    """

    def __init__(self, kind: str, path: str | None = None, line: int | None = None):
        super().__init__(kind, path, line)
        self.kind = kind
        self.path = path
        self.line = line


def category_totals(path: str) -> list[CategoryTotal]:
    """Totals per category, in the order the categories first appear in the file."""
    try:
        with open(path, encoding="utf-8") as f:
            text = f.read()
    except OSError:
        raise ReportError("missing", path=path) from None

    lines = [line[:-1] if line.endswith("\r") else line for line in text.split("\n")]
    if not lines or lines[0] != HEADER:
        raise ReportError("bad_header")

    totals: dict[str, list[int]] = {}
    for number, line in enumerate(lines[1:], start=2):
        if not line.strip():
            continue
        fields = line.split(",")
        if len(fields) != 3 or not AMOUNT_RE.fullmatch(fields[2]):
            raise ReportError("bad_row", line=number)
        category, amount = fields[1], int(fields[2])
        entry = totals.setdefault(category, [0, 0])
        entry[0] += amount
        entry[1] += 1
    return [CategoryTotal(category=c, total_cents=t, rows=r) for c, (t, r) in totals.items()]
```
