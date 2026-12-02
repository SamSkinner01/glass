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
    by_date: dict[str, list[int]] = {}
    for r in rows:
        col = categories.index(r.category) if r.category in categories else width - 1
        by_date.setdefault(r.date, [0] * width)[col] += r.cents
    out = []
    totals = [0] * width
    for date in sorted(by_date):
        amounts = by_date[date]
        for i, a in enumerate(amounts):
            totals[i] += a
        out.append(PivotRow(label=date, amounts=amounts, total=sum(amounts)))
    out.append(PivotRow(label="TOTAL", amounts=totals, total=sum(totals)))
    return out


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
