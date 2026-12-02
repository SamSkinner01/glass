```python path=csv_reader.py
from dataclasses import dataclass


@dataclass
class Record:
    """One non-blank line of CSV text: its line number, counting every line from 1, and its fields."""
    line: int
    fields: list[str]


class CsvError(Exception):
    """Why CSV text couldn't be read: the line number and "unclosed quote" or
    "text after closing quote"."""

    def __init__(self, line: int, reason: str):
        super().__init__(line, reason)
        self.line = line
        self.reason = reason


def parse_csv(text: str) -> list[Record]:
    """Splits CSV text into records, one for each line that isn't empty or only whitespace.

    Raises CsvError.
    """
    records = []
    for i, line in enumerate(text.splitlines()):
        if not line.strip():
            continue
        try:
            fields = parse_line(line)
        except ValueError as e:
            raise CsvError(i + 1, str(e)) from None
        records.append(Record(line=i + 1, fields=fields))
    return records


def parse_line(line: str) -> list[str]:
    """The fields of one line, split at commas; raises ValueError(reason).

    A field whose first character is `"` is quoted: it runs to the next `"` that isn't doubled,
    and inside it `""` stands for one `"` and commas are ordinary characters. A `"` anywhere else
    is an ordinary character. Nothing is trimmed. Reasons: "unclosed quote", or "text after
    closing quote" when a quoted field's closing quote isn't followed by a comma or the end of
    the line.
    """
    fields = []
    i = 0
    n = len(line)
    while True:
        if i < n and line[i] == '"':
            i += 1
            chars = []
            while True:
                if i >= n:
                    raise ValueError("unclosed quote")
                if line[i] == '"':
                    if i + 1 < n and line[i + 1] == '"':
                        chars.append('"')
                        i += 2
                        continue
                    i += 1
                    break
                chars.append(line[i])
                i += 1
            fields.append("".join(chars))
            if i < n and line[i] != ",":
                raise ValueError("text after closing quote")
        else:
            end = line.find(",", i)
            if end == -1:
                end = n
            fields.append(line[i:end])
            i = end
        if i >= n:
            return fields
        i += 1
```

```python path=filters.py
from enum import Enum

from clean import Sale
from regions import region_key
from stats import Group


class SortBy(Enum):
    """How to order the groups in the report."""
    TOTAL = "total"
    ORDERS = "orders"
    AVERAGE = "average"
    REGION = "region"


def only_regions(sales: list[Sale], wanted: list[str]) -> list[Sale]:
    """The sales whose region is the same region as one of `wanted` (by region key); every sale
    when `wanted` is empty. Order is kept."""
    if not wanted:
        return list(sales)
    keys = {region_key(w) for w in wanted}
    return [s for s in sales if region_key(s.region) in keys]


def sort_groups(groups: list[Group], by: SortBy) -> list[Group]:
    """The groups in report order: largest first for TOTAL, ORDERS and AVERAGE, with ties in
    alphabetical order of region; alphabetical order of region for REGION."""
    match by:
        case SortBy.TOTAL:
            return sorted(groups, key=lambda g: (-g.total_cents, g.region))
        case SortBy.ORDERS:
            return sorted(groups, key=lambda g: (-g.orders, g.region))
        case SortBy.AVERAGE:
            return sorted(groups, key=lambda g: (-g.average_cents, g.region))
        case SortBy.REGION:
            return sorted(groups, key=lambda g: g.region)
    raise ValueError(f"not a sort order: {by!r}")


def sort_by(name: str) -> SortBy | None:
    """The sort order named on the command line: "total", "orders", "average" or "region"."""
    for option in SortBy:
        if option.value == name:
            return option
    return None
```

```python path=pages.py
def page_count(items: int, size: int) -> int:
    """How many pages `items` items fill at `size` per page: ceil(items / size), and one for no items."""
    return max(1, -(-items // size))


def paginate(items: list, size: int) -> list[list]:
    """`items` in pages of `size`, the last one possibly shorter; `[[]]` when `items` is empty."""
    return [items[p * size:(p + 1) * size] for p in range(page_count(len(items), size))]
```

```python path=stats.py
from dataclasses import dataclass

from clean import Sale
from regions import display_region, region_key


@dataclass(frozen=True)
class Group:
    """The figures for one region, or for all of them."""
    region: str
    orders: int
    units: int
    total_cents: int
    average_cents: int


def summarize(sales: list[Sale]) -> list[Group]:
    """One group per region key, in order of first appearance, named by `display_region`."""
    by_key: dict[str, list[Sale]] = {}
    for sale in sales:
        by_key.setdefault(region_key(sale.region), []).append(sale)
    return [_figures(display_region(key), group) for key, group in by_key.items()]


def overall(sales: list[Sale]) -> Group:
    """The figures for all the sales together, under the name "All regions"."""
    return _figures("All regions", sales)


def average_cents(total: int, count: int) -> int:
    """`total / count` rounded to the nearest whole number, halves rounded up, for `total` >= 0.
    0 when `count` is 0."""
    if count == 0:
        return 0
    return (2 * total + count) // (2 * count)


def _figures(region: str, sales: list[Sale]) -> Group:
    total = sum(s.cents for s in sales)
    return Group(
        region=region,
        orders=len(sales),
        units=sum(s.units for s in sales),
        total_cents=total,
        average_cents=average_cents(total, len(sales)),
    )
```
