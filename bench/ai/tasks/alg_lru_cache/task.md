# LRU cache

Write the Glass module `src/solution.gls`. It provides a fixed-size cache from `String` keys to `Int` values that forgets the least recently used key when it is full.

## What to implement

```glass
/// A cache of at most `capacity` keys that forgets the least recently used key first.
pub struct LruCache {
    // fields of your choice
}

impl LruCache {
    /// An empty cache.
    pub fn new(capacity: Int) -> LruCache
        requires capacity >= 1

    /// The value for `key`, or None; a hit makes `key` the most recently used.
    pub fn get(var self, key: String) -> Option[Int]

    /// The value for `key`, or None, without changing the order.
    pub fn peek(self, key: String) -> Option[Int]

    /// Stores `value` under `key`, makes it the most recently used, and evicts if over capacity.
    pub fn put(var self, key: String, value: Int)

    /// How many keys are stored.
    pub fn len(self) -> Int

    /// The stored keys, most recently used first.
    pub fn keys(self) -> List[String]
}
```

The struct's fields are up to you; the tests use only `LruCache.new` and the methods above. Keep `new`'s `requires` clause.

## Rules

- A key becomes the **most recently used** when it is stored with `put` (new key or existing key) or found by `get`. `peek`, `len` and `keys` never change the order, and `get` of a missing key changes nothing.
- `put` on an existing key replaces its value. `put` of a new key into a full cache (one holding `capacity` keys) first makes room by removing the **least recently used** key, so the cache never holds more than `capacity` keys.
- `keys()` lists every stored key exactly once, most recently used first.

Example with capacity 2: `put("a", 1)`, `put("b", 2)` → keys `["b", "a"]`; `get("a")` is `Some(1)` → keys `["a", "b"]`; `put("c", 3)` evicts `b` → keys `["c", "a"]`.

No capabilities are needed.
