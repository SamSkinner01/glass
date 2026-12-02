class LruCache:
    """A cache of at most `capacity` keys that forgets the least recently used key first."""

    def __init__(self, capacity: int):
        if capacity < 1:
            raise ValueError("capacity must be at least 1")
        self._capacity = capacity
        self._order: list[str] = []  # least recent first
        self._values: dict[str, int] = {}

    def _touch(self, key: str) -> None:
        if key in self._order:
            self._order.remove(key)
        self._order.append(key)

    def get(self, key: str) -> int | None:
        """The value for `key`, or None; a hit makes `key` the most recently used."""
        if key not in self._values:
            return None
        self._touch(key)
        return self._values[key]

    def peek(self, key: str) -> int | None:
        """The value for `key`, or None, without changing the order."""
        return self._values.get(key)

    def put(self, key: str, value: int) -> None:
        """Stores `value` under `key`, makes it the most recently used, and evicts if over capacity."""
        self._values[key] = value
        self._touch(key)
        if len(self._order) > self._capacity:
            oldest = self._order.pop(0)
            del self._values[oldest]

    def len(self) -> int:
        """How many keys are stored."""
        return len(self._order)

    def keys(self) -> list[str]:
        """The stored keys, most recently used first."""
        return list(reversed(self._order))
