from dataclasses import dataclass, field

from csv_reader import Record

REQUIRED = ["date", "region", "units", "amount"]
"""The columns a sales file must have, in the order a missing one is reported."""

MAX_UNITS = 100000
"""The largest number of units one row may have."""


@dataclass(frozen=True)
class Columns:
    """Where the required columns are in each row, and how many fields every row must have."""
    date: int
    region: int
    units: int
    amount: int
    fields: int


@dataclass(frozen=True)
class Sale:
    """One valid row: the trimmed date and region (as written), the units and the amount in cents."""
    line: int
    date: str
    region: str
    units: int
    cents: int


@dataclass
class Cleaned:
    """The valid sales in file order, and the line numbers of the rows that were skipped."""
    sales: list[Sale] = field(default_factory=list)
    skipped: list[int] = field(default_factory=list)


def find_columns(header: list[str]) -> Columns:
    """Finds the required columns in the header's fields; raises ValueError.

    Names are compared trimmed and lowercased, the first match wins and other columns are
    ignored. The error is "missing column `NAME`" for the first missing one in REQUIRED order.
    """
    names = [h.strip().lower() for h in header]
    at = []
    for name in REQUIRED:
        if name not in names:
            raise ValueError(f"missing column `{name}`")
        at.append(names.index(name))
    return Columns(date=at[0], region=at[1], units=at[2], amount=at[3], fields=len(header))


def clean(rows: list[Record], columns: Columns) -> Cleaned:
    """Turns data rows into sales, skipping the rows `to_sale` rejects."""
    out = Cleaned()
    for row in rows:
        sale = to_sale(row, columns)
        if sale is None:
            out.skipped.append(row.line)
        else:
            out.sales.append(sale)
    return out


def to_sale(row: Record, columns: Columns) -> Sale | None:
    """The sale in a row, or None if the row has the wrong number of fields, an invalid date,
    an empty region, or invalid units or amount. Fields are trimmed before they are checked."""
    if len(row.fields) != columns.fields:
        return None
    date = row.fields[columns.date].strip()
    region = row.fields[columns.region].strip()
    if not valid_date(date) or not region:
        return None
    units = parse_units(row.fields[columns.units].strip())
    cents = parse_amount(row.fields[columns.amount].strip())
    if units is None or cents is None:
        return None
    return Sale(line=row.line, date=date, region=region, units=units, cents=cents)


def valid_date(text: str) -> bool:
    """Whether `text` is YYYY-MM-DD with a month from 01 to 12 and a day from 01 to 31."""
    parts = text.split("-")
    if len(parts) != 3 or [len(p) for p in parts] != [4, 2, 2] or not all(_digits(p) for p in parts):
        return False
    month, day = int(parts[1]), int(parts[2])
    return 1 <= month <= 12 and 1 <= day <= 31


def parse_units(text: str) -> int | None:
    """A whole number of units from 1 to MAX_UNITS, written with digits only."""
    if not text or len(text) > 6 or not _digits(text):
        return None
    units = int(text)
    if units < 1 or units > MAX_UNITS:
        return None
    return units


def parse_amount(text: str) -> int | None:
    """An amount in cents: an optional `$`, then digits in which commas are ignored, then
    optionally `.` and one or two digits. At most 9 digits before the point; the amount must be
    above zero. "$1,234.5" is 123450."""
    body = text[1:] if text.startswith("$") else text
    parts = body.replace(",", "").split(".")
    whole = parts[0]
    if len(parts) > 2 or not whole or len(whole) > 9 or not _digits(whole):
        return None
    cents = int(whole) * 100
    if len(parts) == 2:
        fraction = parts[1]
        if not fraction or len(fraction) > 2 or not _digits(fraction):
            return None
        cents += int(fraction) * 10 if len(fraction) == 1 else int(fraction)
    if cents == 0:
        return None
    return cents


def _digits(text: str) -> bool:
    return all("0" <= c <= "9" for c in text)
