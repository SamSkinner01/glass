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
_ORDER = "dhms"


def parse_duration(text: str) -> int:
    """Parses `text` into whole seconds; raises DurationError."""
    if not text.strip():
        raise DurationError("empty")
    n = len(text)
    i = 0
    while i < n and text[i].isspace():
        i += 1
    total = 0
    seen: set[str] = set()
    last_rank = -1
    while i < n:
        if not ("0" <= text[i] <= "9"):
            raise DurationError("invalid", position=i)
        start = i
        while i < n and "0" <= text[i] <= "9":
            i += 1
        number = int(text[start:i])
        if i >= n or text[i] not in _SECONDS:
            raise DurationError("invalid", position=i)
        unit = text[i]
        i += 1
        if unit in seen:
            raise DurationError("repeated", unit=unit)
        rank = _ORDER.index(unit)
        if rank < last_rank:
            raise DurationError("out_of_order", unit=unit)
        seen.add(unit)
        last_rank = rank
        total += number * _SECONDS[unit]
        while i < n and text[i].isspace():
            i += 1
    return total
```
