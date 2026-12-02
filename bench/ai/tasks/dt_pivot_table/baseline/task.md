# Pivot table of expenses

Write the Python module `solution.py`. It turns a list of expenses into a pivot table with one line per date and one column per category, and writes the table as CSV.

## What to implement

```python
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


def dollars(cents: int) -> str:
    """Formats cents as dollars: 1234 is "12.34", -5 is "-0.05"."""


def to_csv(table: list[PivotRow], categories: list[str]) -> str:
    """The table as CSV text, amounts in dollars."""
```

Include `Row` and `PivotRow` exactly as shown.

## `pivot`

- **Columns:** one per entry of `categories`, in the given order, then one final "other" column. So every `amounts` list has `len(categories) + 1` entries. `categories` has no duplicates and may be empty.
- A row's `category` goes to the column with exactly that name (case-sensitive); a category not in the list goes to the "other" column.
- **Lines:** one `PivotRow` per distinct `date`, in ascending order of `date` (plain string order, which is date order for "YYYY-MM-DD"). Its `label` is the date, `amounts[i]` is the sum of `cents` of that date's rows in column `i` (0 if there are none), and `total` is the sum of its `amounts`.
- After the date lines comes one line labeled `"TOTAL"` whose `amounts` are the column sums and whose `total` is the sum of everything. It is always there, even for an empty `rows` (then all zeros).
- Negative amounts (refunds) are added like any other.

## `dollars`

`"-"` if `cents` is negative, then the whole dollars, a `.`, and the remaining cents as exactly two digits: `0` → `"0.00"`, `5` → `"0.05"`, `-5` → `"-0.05"`, `1234` → `"12.34"`, `-1234567` → `"-12345.67"`.

## `to_csv`

- The first line is the header: `date`, then each category, then `other` and `total`, joined with `,`. For `categories = ["food", "rent"]` that is `date,food,rent,other,total`.
- Then one line per `PivotRow` of `table`, in order: the label, each amount, then the total, amounts formatted with `dollars`, joined with `,`.
- Lines are joined with `"\n"`, with no newline at the end. No quoting is needed: tests use category names without commas or quotes.

Amounts in the tests stay between -10^12 and 10^12.
