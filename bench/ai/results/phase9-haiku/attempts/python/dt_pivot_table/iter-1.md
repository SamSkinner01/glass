```python path=solution.py
from dataclasses import dataclass


@dataclass(frozen=True)
class Row:
    """One expense: `date` is "YYYY-MM-DD"."""
    date: str
    category: str
    cents: int


@dataclass(frozen=True)
class PivotRow:
    """One line of the pivot table."""
    label: str
    amounts: list[int]
    total: int


def pivot(rows: list[Row], categories: list[str]) -> list[PivotRow]:
    """One line per date, oldest first, then a "TOTAL" line."""
    n_cols = len(categories) + 1
    column = {name: i for i, name in enumerate(categories)}
    by_date: dict[str, list[int]] = {}
    for row in rows:
        amounts = by_date.setdefault(row.date, [0] * n_cols)
        amounts[column.get(row.category, n_cols - 1)] += row.cents
    lines = [PivotRow(label=d, amounts=list(by_date[d]), total=sum(by_date[d])) for d in sorted(by_date)]
    col_sums = [sum(line.amounts[i] for line in lines) for i in range(n_cols)]
    lines.append(PivotRow(label="TOTAL", amounts=col_sums, total=sum(col_sums)))
    return lines


def dollars(cents: int) -> str:
    """Formats cents as dollars: 1234 is "12.34", -5 is "-0.05"."""
    sign = "-" if cents < 0 else ""
    a = abs(cents)
    return f"{sign}{a // 100}.{a % 100:02d}"


def to_csv(table: list[PivotRow], categories: list[str]) -> str:
    """The table as CSV text, amounts in dollars."""
    lines = [",".join(["date", *categories, "other", "total"])]
    for row in table:
        lines.append(",".join([row.label, *(dollars(a) for a in row.amounts), dollars(row.total)]))
    return "\n".join(lines)
```
