MAX_QTY = 100_000  # the largest quantity one command may name


def valid_sku(text: str) -> bool:
    """A SKU is 2 to 16 characters: an uppercase ASCII letter, then uppercase ASCII letters,
    digits and `-`."""
    if len(text) < 2 or len(text) > 16 or not _is_upper(text[0]):
        return False
    return all(_is_upper(c) or _is_digit(c) or c == "-" for c in text)


def valid_location(text: str) -> bool:
    """A location is 1 to 8 characters, each an uppercase ASCII letter or a digit."""
    return 1 <= len(text) <= 8 and all(_is_upper(c) or _is_digit(c) for c in text)


def valid_lot(text: str) -> bool:
    """A lot id is 1 to 12 characters, each an uppercase ASCII letter, a digit or `-`."""
    return 1 <= len(text) <= 12 and all(_is_upper(c) or _is_digit(c) or c == "-" for c in text)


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


def parse_delta(text: str) -> int | None:
    """Parses an adjustment: an optional `+` or `-` and digits, not zero, from -MAX_QTY to MAX_QTY."""
    if text.startswith("-"):
        sign, digits = -1, text[1:]
    elif text.startswith("+"):
        sign, digits = 1, text[1:]
    else:
        sign, digits = 1, text
    n = parse_digits(digits)
    if n is None or n == 0 or n > MAX_QTY:
        return None
    return sign * n


def _is_upper(c: str) -> bool:
    return "A" <= c <= "Z"


def _is_digit(c: str) -> bool:
    return "0" <= c <= "9"
