from dataclasses import dataclass

MAX_DIGITS = 12
"""The most digits an amount may have before the decimal point."""

CURRENCIES = ["CAD", "CHF", "EUR", "GBP", "USD"]
"""The currency codes a journal may use."""

DEFAULT_CURRENCY = "USD"
"""The currency of amounts without a code, until a `currency` line sets another."""


@dataclass(frozen=True)
class Money:
    """An amount in cents of one currency."""
    cents: int
    currency: str


def parse_amount(text: str) -> int | None:
    """Parses an amount such as "12.50", "-3", "0.7" or "1000" into cents.

    An amount is an optional `-`, 1 to MAX_DIGITS digits, and optionally a `.` followed by one
    or two digits. Anything else ("+5", "1.", ".5", "1.234", "1,000", "") gives None.
    """
    negative = text.startswith("-")
    body = text[1:] if negative else text
    whole, dot, fraction = body.partition(".")
    if not whole or len(whole) > MAX_DIGITS or not _all_digits(whole):
        return None
    cents = int(whole) * 100
    if dot:
        if not fraction or len(fraction) > 2 or not _all_digits(fraction):
            return None
        cents += int(fraction) * 10 if len(fraction) == 1 else int(fraction)
    return -cents if negative else cents


def format_amount(cents: int) -> str:
    """Formats cents with thousands separators and two decimals: -123456 is "-1,234.56", 5 is "0.05"."""
    sign = "-" if cents < 0 else ""
    magnitude = abs(cents)
    return f"{sign}{magnitude // 100:,}.{magnitude % 100:02d}"


def _all_digits(text: str) -> bool:
    return all("0" <= c <= "9" for c in text)
