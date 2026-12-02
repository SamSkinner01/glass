"""Amounts of money: the currency table, parsing, formatting and conversion."""

CURRENCIES = {"USD": 2, "EUR": 2, "GBP": 2, "CHF": 2, "JPY": 0, "KWD": 3}

MAX_DIGITS = 9
"""The most digits an amount may have before the decimal point."""


class AmountError(Exception):
    """Why an amount couldn't be parsed.

    kind is "malformed", "grouping", "leading_zero", "too_many_decimals" or "too_large";
    allowed is the number of decimals the currency allows, set only for "too_many_decimals".
    """

    def __init__(self, kind: str, allowed: int | None = None):
        super().__init__(kind, allowed)
        self.kind = kind
        self.allowed = allowed


def decimals_of(code: str) -> int | None:
    """The number of decimals of the currency `code`, or None if the code isn't known."""
    return CURRENCIES.get(code)


def _ascii_digits(text: str) -> bool:
    return all("0" <= c <= "9" for c in text)


def parse_amount(text: str, decimals: int) -> int:
    """Parses an amount with at most `decimals` decimals into minor units; raises AmountError."""
    negative = text.startswith("-")
    body = text[1:] if text[:1] in ("+", "-") else text
    if body == "" or body.count(".") > 1 or not all(c in ",." or "0" <= c <= "9" for c in body):
        raise AmountError("malformed")
    whole, dot, fraction = body.partition(".")
    if whole == "" or (dot and (fraction == "" or "," in fraction)):
        raise AmountError("malformed")
    if "," in whole:
        groups = whole.split(",")
        if not (1 <= len(groups[0]) <= 3 and all(len(g) == 3 for g in groups[1:])):
            raise AmountError("grouping")
    digits = whole.replace(",", "")
    if len(digits) > 1 and digits.startswith("0"):
        raise AmountError("leading_zero")
    if len(fraction) > decimals:
        raise AmountError("too_many_decimals", allowed=decimals)
    if len(digits) > MAX_DIGITS:
        raise AmountError("too_large")
    value = int(digits) * 10**decimals
    if fraction:
        value += int(fraction.ljust(decimals, "0"))
    return -value if negative else value


def format_amount(minor: int, decimals: int) -> str:
    """Formats minor units with thousands separators and exactly `decimals` decimals."""
    sign = "-" if minor < 0 else ""
    whole, fraction = divmod(abs(minor), 10**decimals)
    text = f"{sign}{whole:,}"
    if decimals > 0:
        text += "." + str(fraction).rjust(decimals, "0")
    return text


def parse_rate(text: str) -> int | None:
    """Parses an exchange rate such as "1.0843" into millionths; None if it isn't valid."""
    whole, dot, fraction = text.partition(".")
    if not (1 <= len(whole) <= 4 and _ascii_digits(whole)):
        return None
    if dot and not (1 <= len(fraction) <= 6 and _ascii_digits(fraction)):
        return None
    value = int(whole) * 1_000_000 + (int(fraction.ljust(6, "0")) if fraction else 0)
    return value if value > 0 else None


def convert(minor: int, from_decimals: int, to_decimals: int, rate: int) -> int:
    """Converts `minor` units at `rate` millionths into target minor units, rounding half to even."""
    numerator = abs(minor) * rate * 10**to_decimals
    denominator = 10 ** (from_decimals + 6)
    quotient, remainder = divmod(numerator, denominator)
    if 2 * remainder > denominator or (2 * remainder == denominator and quotient % 2 == 1):
        quotient += 1
    return -quotient if minor < 0 else quotient
