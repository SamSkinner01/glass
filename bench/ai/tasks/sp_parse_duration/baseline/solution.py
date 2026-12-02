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


UNITS = "dhms"
SIZES = [86400, 3600, 60, 1]


def parse_duration(text: str) -> int:
    """Parses `text` into whole seconds; raises DurationError."""
    i, n = 0, len(text)
    used = [False] * 4
    last_rank = -1
    total = 0
    while True:
        while i < n and text[i].isspace():
            i += 1
        if i >= n:
            break
        start = i
        while i < n and text[i] in "0123456789":
            i += 1
        if i == start or i >= n:
            raise DurationError("invalid", position=i)
        rank = UNITS.find(text[i])
        if rank < 0:
            raise DurationError("invalid", position=i)
        unit = text[i]
        if used[rank]:
            raise DurationError("repeated", unit=unit)
        if rank < last_rank:
            raise DurationError("out_of_order", unit=unit)
        used[rank] = True
        last_rank = rank
        total += int(text[start:i]) * SIZES[rank]
        i += 1
    if last_rank < 0:
        raise DurationError("empty")
    return total
