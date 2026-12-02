# Category totals from a CSV file

Write the Python module `solution.py`. It reads a CSV file of expenses and totals the amounts per category.

## What to implement

```python
from dataclasses import dataclass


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
```

Include `CategoryTotal` and `ReportError` exactly as shown. Use only the standard library.

## The file

```
date,category,amount_cents
2026-01-03,food,1250
2026-01-04,rent,90000
2026-01-04,food,-250
```

- Lines are separated by `\n`. A `\r` at the end of a line is ignored, so files with `\r\n` line endings work the same way. A final newline at the end of the file is optional.
- The first line must be exactly `date,category,amount_cents`.
- Every other line is either **blank** (empty or only whitespace), which is skipped, or a **row**: exactly three fields separated by commas. Fields are not quoted and not trimmed.
- The third field is the amount in cents: an optional `+` or `-` followed by one or more ASCII digits, with nothing else (no spaces, no decimal point, no underscores). Negative amounts are refunds and count like any other amount.
- Categories are compared exactly (case-sensitive). The `date` field is not checked.

## Result

- One `CategoryTotal` per category, in the order each category first appears. `total_cents` is the sum of its amounts and `rows` is how many rows it has.
- A file with only the header (and maybe blank lines) gives `[]`.

## Errors

- `ReportError("missing", path=path)`: the file can't be read (for example, it doesn't exist). `path` is the argument as given.
- `ReportError("bad_header")`: the file is empty or its first line isn't exactly the header.
- `ReportError("bad_row", line=n)`: the first row that doesn't have exactly three fields or whose amount isn't an integer as described above. `n` is the 1-based line number in the file, counting the header and blank lines (the header is line 1).

The tests write their CSV files in a temporary directory and pass absolute paths.
