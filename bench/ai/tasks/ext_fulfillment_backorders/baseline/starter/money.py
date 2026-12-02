# Every amount of money is a whole number of cents in an `int`.


def format_cents(cents: int) -> str:
    """Writes an amount with a comma between thousands and two decimals: 123456 is "1,234.56",
    5 is "0.05" and -150000 is "-1,500.00"."""
    sign = "-" if cents < 0 else ""
    n = abs(cents)
    return f"{sign}{n // 100:,}.{n % 100:02d}"


def parse_price(text: str) -> int | None:
    """Parses a price as commands write it: 1 to 7 digits, a point and exactly two digits, at
    least 0.01. "12.50" is 1250; "12.5", "1,250.00", "-1.00" and "0.00" are None."""
    dot = text.find(".")
    if dot < 0:
        return None
    units, cents = text[:dot], text[dot + 1:]
    if not units or len(units) > 7 or len(cents) != 2:
        return None
    if not _all_digits(units) or not _all_digits(cents):
        return None
    value = int(units) * 100 + int(cents)
    if value < 1:
        return None
    return value


def percent_of(cents: int, percent: int) -> int:
    """`percent` percent of `cents`, rounded to the nearest cent with halves rounded up:
    percent_of(250, 5) is 13 (12.5 rounds up), percent_of(249, 5) is 12. Both must be >= 0."""
    assert cents >= 0 and percent >= 0
    return (cents * percent + 50) // 100


def _all_digits(text: str) -> bool:
    return all("0" <= c <= "9" for c in text)
