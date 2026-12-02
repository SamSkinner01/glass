# LRU cache

Write the Python module `solution.py`. It provides a fixed-size cache from `str` keys to `int` values that forgets the least recently used key when it is full.

## What to implement

```python
class LruCache:
    """A cache of at most `capacity` keys that forgets the least recently used key first."""

    def __init__(self, capacity: int):
        """An empty cache; raises ValueError if capacity < 1."""

    def get(self, key: str) -> int | None:
        """The value for `key`, or None; a hit makes `key` the most recently used."""

    def peek(self, key: str) -> int | None:
        """The value for `key`, or None, without changing the order."""

    def put(self, key: str, value: int) -> None:
        """Stores `value` under `key`, makes it the most recently used, and evicts if over capacity."""

    def len(self) -> int:
        """How many keys are stored."""

    def keys(self) -> list[str]:
        """The stored keys, most recently used first."""
```

The attributes are up to you; the tests use only the constructor and the methods above.

## Rules

- A key becomes the **most recently used** when it is stored with `put` (new key or existing key) or found by `get`. `peek`, `len` and `keys` never change the order, and `get` of a missing key changes nothing.
- `put` on an existing key replaces its value. `put` of a new key into a full cache (one holding `capacity` keys) first makes room by removing the **least recently used** key, so the cache never holds more than `capacity` keys.
- `keys()` lists every stored key exactly once, most recently used first.

Example with capacity 2: `put("a", 1)`, `put("b", 2)` → keys `["b", "a"]`; `get("a")` is `1` → keys `["a", "b"]`; `put("c", 3)` evicts `b` → keys `["c", "a"]`.
