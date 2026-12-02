```glass path=src/solution.gls
/// A cache of at most `capacity` keys that forgets the least recently used key first.
pub struct LruCache {
    capacity: Int,
    order: List[String],
    values: Map[String, Int],
}

impl LruCache {
    /// An empty cache.
    pub fn new(capacity: Int) -> LruCache
        requires capacity >= 1
    {
        LruCache { capacity: capacity, order: [], values: [:] }
    }

    /// The value for `key`, or None; a hit makes `key` the most recently used.
    pub fn get(var self, key: String) -> Option[Int] {
        match self.values.get(key) {
            Some(value) => {
                self.touch(key: key)
                Some(value)
            },
            None => None,
        }
    }

    /// The value for `key`, or None, without changing the order.
    pub fn peek(self, key: String) -> Option[Int] {
        self.values.get(key)
    }

    /// Stores `value` under `key`, makes it the most recently used, and evicts if over capacity.
    pub fn put(var self, key: String, value: Int) {
        if !self.values.contains_key(key) && self.order.len() >= self.capacity {
            let last = self.order.len() - 1
            let victim = self.order[last]
            self.order.remove_at(last)
            self.values.remove(victim)
        }
        self.values[key] = value
        self.touch(key: key)
    }

    /// How many keys are stored.
    pub fn len(self) -> Int {
        self.order.len()
    }

    /// The stored keys, most recently used first.
    pub fn keys(self) -> List[String] {
        self.order
    }

    fn touch(var self, key: String) {
        self.order = [key] + self.order.filter(fn(k) => k != key)
    }
}
```
