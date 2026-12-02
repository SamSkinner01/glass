//! Glass `Map[K, V]`: an insertion-ordered hash table (§6: "the same design as Python's
//! dict"), reference-counted and copy-on-write (§4.3).
//!
//! Layout: an `entries` vector in insertion order (hash, key, value inline) plus an
//! open-addressing index of `u64` slots. A slot holds the top 32 bits of the hash and the
//! entry index + 1 (0 = empty), so most failed probes never touch `entries`. Linear probing,
//! load factor at most 3/4. No deletion (no spike program removes keys).
//!
//! Mutation goes through `inner_mut`, which is the copy-on-write uniqueness check
//! (`Rc::make_mut`). Places (§4.3, §9.1 item 6) are `place()`: one uniqueness check on the
//! map, then a `&mut` into the slot so the caller's next `var self` call (for example
//! `GList::push`) does its own uniqueness check on the value and mutates in place.

use std::rc::Rc;

pub trait GKey: Clone {
    fn ghash(&self) -> u64;
    fn geq(&self, other: &Self) -> bool;
}

/// Keys whose hash is `hash_bytes` of their bytes (String).
pub trait KeyBytes {
    fn key_bytes(&self) -> &[u8];
}

impl GKey for i64 {
    #[inline]
    fn ghash(&self) -> u64 {
        crate::hash::hash_int(*self)
    }
    #[inline]
    fn geq(&self, other: &Self) -> bool {
        self == other
    }
}

#[derive(Clone)]
pub struct Entry<K, V> {
    hash: u64,
    pub key: K,
    pub value: V,
}

#[derive(Clone)]
pub struct Inner<K, V> {
    slots: Vec<u64>,
    entries: Vec<Entry<K, V>>,
}

pub struct GMap<K, V>(Option<Rc<Inner<K, V>>>);

impl<K, V> Clone for GMap<K, V> {
    fn clone(&self) -> Self {
        GMap(self.0.clone())
    }
}

impl<K, V> Default for GMap<K, V> {
    fn default() -> Self {
        GMap(None)
    }
}

enum Find {
    Found(usize),
    Vacant(usize),
}

impl<K: GKey, V: Clone> Inner<K, V> {
    fn new() -> Self {
        Inner { slots: vec![0; 8], entries: Vec::new() }
    }

    #[inline]
    fn find(&self, h: u64, k: &K) -> Find {
        let mask = self.slots.len() - 1;
        let tag = h >> 32;
        let mut i = (h as usize) & mask;
        loop {
            let s = self.slots[i];
            if s == 0 {
                return Find::Vacant(i);
            }
            if s >> 32 == tag {
                let idx = (s & 0xffff_ffff) as usize - 1;
                if self.entries[idx].key.geq(k) {
                    return Find::Found(idx);
                }
            }
            i = (i + 1) & mask;
        }
    }

    /// Insert a key known to be absent at the vacant slot `slot`; returns the entry index.
    #[inline]
    fn insert_at(&mut self, slot: usize, h: u64, k: K, v: V) -> usize {
        let idx = self.entries.len();
        self.entries.push(Entry { hash: h, key: k, value: v });
        self.slots[slot] = ((h >> 32) << 32) | (idx as u64 + 1);
        if self.entries.len() * 4 > self.slots.len() * 3 {
            self.grow();
        }
        idx
    }

    fn grow(&mut self) {
        let cap = self.slots.len() * 2;
        assert!(cap < (1usize << 32), "Map too large");
        let mask = cap - 1;
        let mut slots = vec![0u64; cap];
        for (idx, e) in self.entries.iter().enumerate() {
            let mut i = (e.hash as usize) & mask;
            while slots[i] != 0 {
                i = (i + 1) & mask;
            }
            slots[i] = ((e.hash >> 32) << 32) | (idx as u64 + 1);
        }
        self.slots = slots;
    }
}

impl<K: GKey, V: Clone> GMap<K, V> {
    pub fn new() -> Self {
        GMap(None)
    }

    /// The copy-on-write uniqueness check every mutation starts with.
    #[inline]
    fn inner_mut(&mut self) -> &mut Inner<K, V> {
        if self.0.is_none() {
            self.0 = Some(Rc::new(Inner::new()));
        }
        Rc::make_mut(self.0.as_mut().unwrap())
    }

    #[inline]
    pub fn len(&self) -> i64 {
        self.0.as_ref().map_or(0, |m| m.entries.len() as i64)
    }

    /// `m.get(k)` borrowing the result. Callers that keep the value clone it explicitly,
    /// which is the reference-count increment Glass would emit.
    #[inline]
    pub fn get(&self, k: &K) -> Option<&V> {
        let m = self.0.as_ref()?;
        match m.find(k.ghash(), k) {
            Find::Found(idx) => Some(&m.entries[idx].value),
            Find::Vacant(_) => None,
        }
    }

    /// `m[k]` as an expression: panics if the key is missing.
    #[inline]
    pub fn index(&self, k: &K) -> &V {
        match self.get(k) {
            Some(v) => v,
            None => panic!("key not found in Map"),
        }
    }

    #[inline]
    pub fn contains_key(&self, k: &K) -> bool {
        self.get(k).is_some()
    }

    /// `m[k] = v`
    #[inline]
    pub fn set(&mut self, k: K, v: V) {
        let h = k.ghash();
        let m = self.inner_mut();
        match m.find(h, &k) {
            Find::Found(idx) => m.entries[idx].value = v,
            Find::Vacant(slot) => {
                m.insert_at(slot, h, k, v);
            }
        }
    }

    /// `m[k]` as a place (§4.3): uniqueness check on the map, panic if missing, then a
    /// mutable reference into the slot. No copy-out.
    #[inline]
    pub fn place(&mut self, k: &K) -> &mut V {
        let h = k.ghash();
        let m = self.inner_mut();
        match m.find(h, k) {
            Find::Found(idx) => &mut m.entries[idx].value,
            Find::Vacant(_) => panic!("key not found in Map"),
        }
    }

    /// `m.update(key: k, default: d, f)`: insert `d` if missing, then move the value out of
    /// its slot, apply `f`, and store the result (§9.1 item 6). Hashes once.
    #[inline]
    pub fn update<F: FnOnce(V) -> V>(&mut self, k: K, default: V, f: F)
    where
        V: Default,
    {
        let h = k.ghash();
        let m = self.inner_mut();
        let idx = match m.find(h, &k) {
            Find::Found(idx) => idx,
            Find::Vacant(slot) => m.insert_at(slot, h, k, default),
        };
        let slot = &mut m.entries[idx].value;
        let v = std::mem::take(slot);
        *slot = f(v);
    }

    /// PROPOSED OPTIMIZATION (not in §9.1; measured as a sensitivity only):
    /// `m.update(key: s.slice(start: a, end: b), default: d, f)` where the slice is used only
    /// as this key. Look up with a borrowed view of the bytes and build the String only if the
    /// key is missing, the way Go's compiler handles `m[string(b)]`.
    #[inline]
    pub fn update_view<F: FnOnce(V) -> V>(
        &mut self,
        view: &[u8],
        make_key: impl FnOnce() -> K,
        default: V,
        f: F,
    ) where
        V: Default,
        K: KeyBytes,
    {
        let h = crate::hash::hash_bytes(view);
        let m = self.inner_mut();
        let mask = m.slots.len() - 1;
        let tag = h >> 32;
        let mut i = (h as usize) & mask;
        let idx = loop {
            let s = m.slots[i];
            if s == 0 {
                break m.insert_at(i, h, make_key(), default);
            }
            if s >> 32 == tag {
                let idx = (s & 0xffff_ffff) as usize - 1;
                if m.entries[idx].key.key_bytes() == view {
                    break idx;
                }
            }
            i = (i + 1) & mask;
        };
        let slot = &mut m.entries[idx].value;
        let v = std::mem::take(slot);
        *slot = f(v);
    }

    /// Insertion-ordered view of the entries.
    #[inline]
    pub fn entries(&self) -> &[Entry<K, V>] {
        self.0.as_ref().map_or(&[], |m| m.entries.as_slice())
    }

    /// Consume the map, taking its entries in insertion order (moved if unique).
    pub fn into_entries(self) -> Vec<Entry<K, V>> {
        match self.0 {
            None => Vec::new(),
            Some(rc) => Rc::try_unwrap(rc).unwrap_or_else(|shared| (*shared).clone()).entries,
        }
    }

    /// Hook for the Lean-style comparison: the address of the map object's strong count.
    pub fn strong_count_ptr(&self) -> Option<*mut usize> {
        self.0.as_ref().map(|rc| unsafe { (Rc::as_ptr(rc) as *const u8).sub(16) as *mut usize })
    }
}
