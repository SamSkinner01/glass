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
    width = len(categories) + 1
    index = {name: i for i, name in enumerate(categories)}
    by_date: dict[str, list[int]] = {}
    for row in rows:
        col = index.get(row.category, width - 1)
        amounts = by_date.setdefault(row.date, [0] * width)
        amounts[col] += row.cents

    table = []
    column_sums = [0] * width
    for date in sorted(by_date):
        amounts = by_date[date]
        table.append(PivotRow(label=date, amounts=list(amounts), total=sum(amounts)))
        for i, a in enumerate(amounts):
            column_sums[i] += a
    table.append(PivotRow(label="TOTAL", amounts=column_sums, total=sum(column_sums)))
    return table


def dollars(cents: int) -> str:
    """Formats cents as dollars: 1234 is "12.34", -5 is "-0.05"."""
    sign = "-" if cents < 0 else ""
    whole, rest = divmod(abs(cents), 100)
    return f"{sign}{whole}.{rest:02d}"


def to_csv(table: list[PivotRow], categories: list[str]) -> str:
    """The table as CSV text, amounts in dollars."""
    lines = [",".join(["date", *categories, "other", "total"])]
    for r in table:
        lines.append(",".join([r.label, *(dollars(a) for a in r.amounts), dollars(r.total)]))
    return "\n".join(lines)
```
