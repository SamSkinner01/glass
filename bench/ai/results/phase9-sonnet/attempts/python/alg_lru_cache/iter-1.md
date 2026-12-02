```python path=solution.py
from collections import OrderedDict


class LruCache:
    """A cache of at most `capacity` keys that forgets the least recently used key first."""

    def __init__(self, capacity: int):
        """An empty cache; raises ValueError if capacity < 1."""
        if capacity < 1:
            raise ValueError("capacity must be at least 1")
        self._capacity = capacity
        # Last item is the most recently used.
        self._data: OrderedDict[str, int] = OrderedDict()

    def get(self, key: str) -> int | None:
        """The value for `key`, or None; a hit makes `key` the most recently used."""
        if key not in self._data:
            return None
        self._data.move_to_end(key)
        return self._data[key]

    def peek(self, key: str) -> int | None:
        """The value for `key`, or None, without changing the order."""
        return self._data.get(key)

    def put(self, key: str, value: int) -> None:
        """Stores `value` under `key`, makes it the most recently used, and evicts if over capacity."""
        if key in self._data:
            self._data[key] = value
            self._data.move_to_end(key)
            return
        while len(self._data) >= self._capacity:
            self._data.popitem(last=False)
        self._data[key] = value

    def len(self) -> int:
        """How many keys are stored."""
        return len(self._data)

    def keys(self) -> list[str]:
        """The stored keys, most recently used first."""
        return list(reversed(self._data.keys()))
```
