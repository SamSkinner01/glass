```python path=solution.py
import re
from dataclasses import dataclass

_AMOUNT = re.compile(r"[+-]?[0-9]+")
_HEADER = "date,category,amount_cents"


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
        with open(path, "r", encoding="utf-8", newline="") as f:
            text = f.read()
    except (OSError, UnicodeDecodeError):
        raise ReportError("missing", path=path) from None

    lines = text.split("\n")
    lines = [ln[:-1] if ln.endswith("\r") else ln for ln in lines]

    if lines[0] != _HEADER:
        raise ReportError("bad_header")

    totals: dict[str, int] = {}
    counts: dict[str, int] = {}
    for number, line in enumerate(lines[1:], start=2):
        if line.strip() == "":
            continue
        fields = line.split(",")
        if len(fields) != 3 or not _AMOUNT.fullmatch(fields[2]):
            raise ReportError("bad_row", line=number)
        category = fields[1]
        totals[category] = totals.get(category, 0) + int(fields[2])
        counts[category] = counts.get(category, 0) + 1

    return [CategoryTotal(category=c, total_cents=totals[c], rows=counts[c]) for c in totals]
```
