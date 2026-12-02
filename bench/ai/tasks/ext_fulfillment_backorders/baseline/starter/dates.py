from dataclasses import dataclass


@dataclass(frozen=True)
class Date:
    """A calendar day. Build one with parse_date or Date(year=..., month=..., day=...)."""
    year: int
    month: int
    day: int

    def key(self) -> int:
        """The date as the number yyyymmdd (2026-03-01 is 20260301), for comparing and sorting."""
        return self.year * 10000 + self.month * 100 + self.day

    def is_before(self, other: "Date") -> bool:
        """Whether this date comes before `other`."""
        return self.key() < other.key()

    def iso(self) -> str:
        """The date written YYYY-MM-DD: "2026-03-01"."""
        return f"{self.year}-{self.month:02d}-{self.day:02d}"


def parse_date(text: str) -> Date | None:
    """Parses a date written YYYY-MM-DD (four digits, `-`, two digits, `-`, two digits) that names
    a real day from 2000-01-01 to 2099-12-31, leap days included. Returns None otherwise."""
    if len(text) != 10 or text[4] != "-" or text[7] != "-":
        return None
    for i, c in enumerate(text):
        if i not in (4, 7) and not ("0" <= c <= "9"):
            return None
    year, month, day = int(text[0:4]), int(text[5:7]), int(text[8:10])
    if year < 2000 or year > 2099 or month < 1 or month > 12:
        return None
    if day < 1 or day > _days_in_month(year, month):
        return None
    return Date(year=year, month=month, day=day)


def _days_in_month(year: int, month: int) -> int:
    if month == 2:
        return 29 if _is_leap(year) else 28
    if month in (4, 6, 9, 11):
        return 30
    return 31


def _is_leap(year: int) -> bool:
    return year % 4 == 0 and (year % 100 != 0 or year % 400 == 0)
