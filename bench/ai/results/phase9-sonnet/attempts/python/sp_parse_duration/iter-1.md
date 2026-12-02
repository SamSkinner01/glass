```python path=solution.py
class DurationError(Exception):
    """Why a duration couldn't be parsed.

    kind is "empty", "invalid", "repeated" or "out_of_order".
    position is set for "invalid"; unit is set for "repeated" and "out_of_order".
    """

    def __init__(self, kind: str, position: int | None = None, unit: str | None = None):
        super().__init__(kind, position, unit)
        self.kind = kind
        self.position = position
        self.unit = unit


_SECONDS = {"d": 86400, "h": 3600, "m": 60, "s": 1}
_RANK = {"d": 0, "h": 1, "m": 2, "s": 3}
_DIGITS = "0123456789"


def parse_duration(text: str) -> int:
    """Parses `text` into whole seconds; raises DurationError."""
    n = len(text)
    if not text.strip():
        raise DurationError("empty")

    i = 0
    while i < n and text[i].isspace():
        i += 1

    seen: set[str] = set()
    last_rank = -1
    total = 0
    while True:
        # A number: one or more ASCII digits.
        if i >= n or text[i] not in _DIGITS:
            raise DurationError("invalid", position=i)
        start = i
        while i < n and text[i] in _DIGITS:
            i += 1
        amount = int(text[start:i])

        # A unit, right after the digits.
        if i >= n or text[i] not in _SECONDS:
            raise DurationError("invalid", position=i)
        unit = text[i]
        i += 1

        if unit in seen:
            raise DurationError("repeated", unit=unit)
        if _RANK[unit] < last_rank:
            raise DurationError("out_of_order", unit=unit)
        seen.add(unit)
        last_rank = _RANK[unit]
        total += amount * _SECONDS[unit]

        while i < n and text[i].isspace():
            i += 1
        if i >= n:
            return total
```
