def valid_date(text: str) -> bool:
    """Whether `text` is a real calendar date written YYYY-MM-DD, such as "2026-02-28"."""
    parts = text.split("-")
    if len(text) != 10 or len(parts) != 3:
        return False
    if [len(p) for p in parts] != [4, 2, 2]:
        return False
    if not all("0" <= c <= "9" for p in parts for c in p):
        return False
    year, month, day = (int(p) for p in parts)
    return 1 <= month <= 12 and 1 <= day <= days_in_month(year, month)


def days_in_month(year: int, month: int) -> int:
    """The number of days in a month of the Gregorian calendar."""
    if month == 2:
        return 29 if _is_leap(year) else 28
    if month in (4, 6, 9, 11):
        return 30
    return 31


def _is_leap(year: int) -> bool:
    return (year % 4 == 0 and year % 100 != 0) or year % 400 == 0
