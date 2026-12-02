# The largest quantity one order line, restock or saved record may name.
MAX_QTY = 10000


def valid_sku(text: str) -> bool:
    """A SKU is 2 to 12 characters: an uppercase ASCII letter, then uppercase ASCII letters, digits
    and `-`."""
    if len(text) < 2 or len(text) > 12 or not _is_upper(text[0]):
        return False
    return all(_is_upper(c) or _is_digit(c) or c == "-" for c in text)


def valid_code(text: str) -> bool:
    """A warehouse code is 2 to 6 uppercase ASCII letters."""
    return 2 <= len(text) <= 6 and all(_is_upper(c) for c in text)


def valid_order_id(text: str) -> bool:
    """An order id is 2 to 10 characters: an uppercase ASCII letter, then uppercase ASCII letters,
    digits and `-`. Order ids compare as strings, so `O-10` comes before `O-9`."""
    if len(text) < 2 or len(text) > 10 or not _is_upper(text[0]):
        return False
    return all(_is_upper(c) or _is_digit(c) or c == "-" for c in text)


def valid_customer(text: str) -> bool:
    """A customer is 1 to 16 characters, each an ASCII letter, a digit or `_`."""
    return 1 <= len(text) <= 16 and all(_is_upper(c) or _is_lower(c) or _is_digit(c) or c == "_" for c in text)


def parse_digits(text: str) -> int | None:
    """Parses 1 to 9 ASCII digits with no sign: "007" is 7. Anything else is None."""
    if not text or len(text) > 9 or not all(_is_digit(c) for c in text):
        return None
    return int(text)


def parse_quantity(text: str) -> int | None:
    """Parses a quantity: digits only, from 1 to MAX_QTY."""
    n = parse_digits(text)
    if n is None or n < 1 or n > MAX_QTY:
        return None
    return n


def parse_priority(text: str) -> int | None:
    """Parses a warehouse priority: digits only, from 1 to 99."""
    n = parse_digits(text)
    if n is None or n < 1 or n > 99:
        return None
    return n


def _is_upper(c: str) -> bool:
    return "A" <= c <= "Z"


def _is_lower(c: str) -> bool:
    return "a" <= c <= "z"


def _is_digit(c: str) -> bool:
    return "0" <= c <= "9"
