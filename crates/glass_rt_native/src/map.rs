//! `Map[K, V]` and `Set[T]` in native code: an insertion-ordered hash table with Python's
//! dict layout (§6: iteration follows insertion order).
//!
//! * `entries`: a dense array of `{u64 hash, K key, V value}` in insertion order. A removed
//!   entry becomes a tombstone (hash [`DEAD`]) until the table is compacted.
//! * `index`: open addressing with linear probing over `u64` slots holding the entry number
//!   plus one in the low 32 bits and the hash's high 32 bits in the high half, so a probe
//!   rarely touches an entry it doesn't want (Phase 0 spike, §6).
//! * A `Set[T]` is a map whose value type has size 0.
//! * The null pointer is the empty map, so `[:]` allocates nothing.
//!
//! Keys of type `String` and `Int` are hashed and compared inline; other types go through
//! their [`TypeInfo`].

use crate::alloc;
use crate::list::{self, ListObj};
use crate::panic::{panic_with, Site};
use crate::show::Sb;
use crate::string::{fmix, hash_bytes, GStr};
use crate::{TypeInfo, KIND_INT, KIND_STRING};
use std::ptr;

#[repr(C)]
pub struct MapObj {
    pub rc: i64,
    /// Live entries.
    pub len: u64,
    pub kti: *const TypeInfo,
    pub vti: *const TypeInfo,
    entries: *mut u8,
    /// Entries in use, tombstones included.
    used: u64,
    cap: u64,
    index: *mut u64,
    mask: u64,
    voff: u64,
    stride: u64,
    /// The entry the last `find` returned (`NONE` if none), so `m[k] = m.get(k)...` looks
    /// the key up once: the store checks this entry's key before hashing. Written and read
    /// only while one thread runs Glass code.
    last: u64,
}

const NONE: u64 = u64::MAX;

const DEAD: u64 = u64::MAX;
const SLOT_DELETED: u64 = u64::MAX;

/// The value type of a set: nothing.
#[export_name = "glass_rt_unit_info"]
pub static UNIT_INFO: TypeInfo =
    TypeInfo { size: 0, align: 1, kind: 0, dup: None, drop: None, eq: None, hash: None, cmp: None, show: None };

#[inline]
fn round_up(x: u64, a: u64) -> u64 {
    (x + a - 1) & !(a - 1)
}

#[inline(always)]
unsafe fn hash_key(kti: &TypeInfo, k: *const u8) -> u64 {
    let h = match kti.kind {
        KIND_STRING => hash_bytes((*(k as *const GStr)).bytes()),
        KIND_INT => fmix(*(k as *const i64) as u64),
        _ => (kti.hash.expect("key type is Hash"))(k),
    };
    // Reserve DEAD for tombstones.
    if h == DEAD {
        h - 1
    } else {
        h
    }
}

#[inline(always)]
unsafe fn key_eq(kti: &TypeInfo, a: *const u8, b: *const u8) -> bool {
    match kti.kind {
        KIND_STRING => {
            let (x, y) = (&*(a as *const GStr), &*(b as *const GStr));
            (x.w0 == y.w0 && x.w1 == y.w1) || ((!x.is_inline() || !y.is_inline()) && crate::string::bytes_eq(x.bytes(), y.bytes()))
        }
        KIND_INT => *(a as *const i64) == *(b as *const i64),
        _ => (kti.eq.expect("key type has =="))(a, b),
    }
}

impl MapObj {
    #[inline]
    unsafe fn entry(&self, i: u64) -> *mut u8 {
        self.entries.add((i * self.stride) as usize)
    }
    #[inline]
    unsafe fn key(&self, i: u64) -> *mut u8 {
        self.entry(i).add(8)
    }
    #[inline]
    unsafe fn value(&self, i: u64) -> *mut u8 {
        self.entry(i).add(self.voff as usize)
    }
    #[inline]
    unsafe fn hash_at(&self, i: u64) -> u64 {
        *(self.entry(i) as *const u64)
    }

    /// The entry number holding `key`, if any.
    #[inline]
    unsafe fn find(&self, key: *const u8, h: u64) -> Option<u64> {
        let kti = &*self.kti;
        let hi = h >> 32;
        let mut i = h & self.mask;
        loop {
            let s = *self.index.add(i as usize);
            if s == 0 {
                return None;
            }
            if s != SLOT_DELETED && s >> 32 == hi {
                let e = (s & 0xFFFF_FFFF) - 1;
                if self.hash_at(e) == h && key_eq(kti, self.key(e), key) {
                    return Some(e);
                }
            }
            i = (i + 1) & self.mask;
        }
    }

    unsafe fn insert_slot(&mut self, h: u64, e: u64) {
        let mut i = h & self.mask;
        loop {
            let s = *self.index.add(i as usize);
            if s == 0 || s == SLOT_DELETED {
                *self.index.add(i as usize) = ((h >> 32) << 32) | (e + 1);
                return;
            }
            i = (i + 1) & self.mask;
        }
    }

    /// Rebuilds the index with `slots` slots, dropping tombstones from `entries`.
    unsafe fn rebuild(&mut self, slots: u64) {
        if self.used != self.len {
            let mut w = 0u64;
            for r in 0..self.used {
                if self.hash_at(r) != DEAD {
                    if w != r {
                        ptr::copy_nonoverlapping(self.entry(r), self.entry(w), self.stride as usize);
                    }
                    w += 1;
                }
            }
            self.used = w;
        }
        if !self.index.is_null() {
            alloc::free(self.index.cast(), ((self.mask + 1) * 8) as usize);
        }
        self.index = alloc::alloc((slots * 8) as usize) as *mut u64;
        ptr::write_bytes(self.index, 0, slots as usize);
        self.mask = slots - 1;
        for e in 0..self.used {
            let h = self.hash_at(e);
            self.insert_slot(h, e);
        }
    }

    /// Makes room for one more entry.
    unsafe fn grow(&mut self) {
        if self.used == self.cap {
            if self.used > self.len * 2 && self.len > 0 {
                let slots = self.mask + 1;
                self.rebuild(slots);
            } else {
                let ncap = (self.cap * 2).max(4);
                let old = (self.cap * self.stride) as usize;
                let new = alloc::usable_size((ncap * self.stride) as usize);
                self.entries = alloc::realloc(self.entries, old, new);
                self.cap = new as u64 / self.stride;
            }
        }
        if (self.used + 1) * 3 > (self.mask + 1) * 2 {
            let slots = (self.mask + 1) * 2;
            self.rebuild(slots);
        }
    }
}

/// A new, empty, unique map.
#[no_mangle]
pub unsafe extern "C" fn glass_rt_map_new(kti: *const TypeInfo, vti: *const TypeInfo) -> *mut MapObj {
    with_capacity(kti, vti, 0)
}

unsafe fn with_capacity(kti: *const TypeInfo, vti: *const TypeInfo, n: u64) -> *mut MapObj {
    let m = alloc::alloc(std::mem::size_of::<MapObj>()) as *mut MapObj;
    let (k, v) = (&*kti, &*vti);
    let voff = round_up(8 + k.size, v.align.max(1));
    let stride = round_up(voff + v.size, 8);
    let cap = n.max(4);
    let ebytes = alloc::usable_size((cap * stride) as usize);
    let mut slots = 8u64;
    while cap * 3 > slots * 2 {
        slots *= 2;
    }
    m.write(MapObj {
        rc: 1,
        len: 0,
        kti,
        vti,
        entries: alloc::alloc(ebytes),
        used: 0,
        cap: ebytes as u64 / stride,
        index: alloc::alloc((slots * 8) as usize) as *mut u64,
        mask: slots - 1,
        voff,
        stride,
        last: NONE,
    });
    ptr::write_bytes((*m).index, 0, slots as usize);
    m
}

/// Frees a map whose count reached zero.
#[no_mangle]
pub unsafe extern "C" fn glass_rt_map_free(m: *mut MapObj) {
    let mm = &*m;
    let (k, v) = (&*mm.kti, &*mm.vti);
    if k.drop.is_some() || v.drop.is_some() {
        for e in 0..mm.used {
            if mm.hash_at(e) != DEAD {
                k.drop_at(mm.key(e));
                v.drop_at(mm.value(e));
            }
        }
    }
    alloc::free(mm.entries, (mm.cap * mm.stride) as usize);
    alloc::free(mm.index.cast(), ((mm.mask + 1) * 8) as usize);
    alloc::free(m.cast(), std::mem::size_of::<MapObj>());
}

/// Releases one reference (null is the empty map).
#[inline]
pub unsafe fn release(m: *mut MapObj) {
    if !m.is_null() && crate::rc_dec(&mut (*m).rc) {
        glass_rt_map_free(m);
    }
}

/// A unique copy of `m` (keys and values duplicated).
unsafe fn clone_map(m: *mut MapObj) -> *mut MapObj {
    let mm = &*m;
    let n = with_capacity(mm.kti, mm.vti, mm.len);
    let (k, v) = (&*mm.kti, &*mm.vti);
    for e in 0..mm.used {
        let h = mm.hash_at(e);
        if h == DEAD {
            continue;
        }
        push_entry(&mut *n, h, mm.key(e), mm.value(e));
        let last = (*n).used - 1;
        k.dup_at((*n).key(last));
        v.dup_at((*n).value(last));
    }
    n
}

/// Appends an entry (bitwise copies of `key` and `value`; `value` may be null: left unset).
unsafe fn push_entry(m: &mut MapObj, h: u64, key: *const u8, value: *const u8) -> u64 {
    m.grow();
    let e = m.used;
    *(m.entry(e) as *mut u64) = h;
    let k = &*m.kti;
    ptr::copy_nonoverlapping(key, m.key(e), k.size as usize);
    if !value.is_null() {
        ptr::copy_nonoverlapping(value, m.value(e), (*m.vti).size as usize);
    }
    m.used += 1;
    m.len += 1;
    m.insert_slot(h, e);
    e
}

/// Makes `*slot` a unique map (creating it if null).
#[inline]
unsafe fn make_unique(slot: *mut *mut MapObj, kti: *const TypeInfo, vti: *const TypeInfo) -> *mut MapObj {
    let m = *slot;
    if m.is_null() {
        let n = glass_rt_map_new(kti, vti);
        *slot = n;
        return n;
    }
    if (*m).rc != 1 {
        let n = clone_map(m);
        release(m);
        *slot = n;
        return n;
    }
    m
}

/// The value stored under `key`, or null (`m` may be null).
#[no_mangle]
pub unsafe extern "C" fn glass_rt_map_find(m: *mut MapObj, key: *const u8) -> *mut u8 {
    if m.is_null() || (*m).len == 0 {
        return ptr::null_mut();
    }
    let mm = &*m;
    let h = hash_key(&*mm.kti, key);
    match mm.find(key, h) {
        Some(e) => {
            if !crate::mt() {
                (*m).last = e;
            }
            mm.value(e)
        }
        None => ptr::null_mut(),
    }
}

/// The value slot for `key` in a unique `*slot`. A missing key panics (R0004), unless
/// `insert`: then the key is inserted (duplicated) with an unset value and `*inserted` is
/// set, so the caller stores the value without releasing an old one.
#[no_mangle]
pub unsafe extern "C" fn glass_rt_map_slot(
    slot: *mut *mut MapObj,
    key: *const u8,
    insert: bool,
    inserted: *mut bool,
    kti: *const TypeInfo,
    vti: *const TypeInfo,
    site: *const Site,
) -> *mut u8 {
    let m = make_unique(slot, kti, vti);
    let mm = &mut *m;
    let k = &*mm.kti;
    // The key the last `find` found (`m[k] = m.get(k).unwrap_or(0) + 1`): no second hash.
    let e = mm.last;
    if e < mm.used && !crate::mt() && mm.hash_at(e) != DEAD && key_eq(k, mm.key(e), key) {
        if !inserted.is_null() {
            *inserted = false;
        }
        return mm.value(e);
    }
    let h = hash_key(k, key);
    if let Some(e) = mm.find(key, h) {
        if !inserted.is_null() {
            *inserted = false;
        }
        return mm.value(e);
    }
    if !insert {
        missing_key(k, key, site);
    }
    let e = push_entry(mm, h, key, ptr::null());
    k.dup_at(mm.key(e));
    if !inserted.is_null() {
        *inserted = true;
    }
    mm.value(e)
}

#[cold]
unsafe fn missing_key(k: &TypeInfo, key: *const u8, site: *const Site) -> ! {
    let mut sb = Sb::new();
    if let Some(show) = k.show {
        show(&mut sb, key);
    }
    let shown = String::from_utf8_lossy(sb.as_bytes()).into_owned();
    sb.free();
    panic_with(
        "R0004",
        format!("key {shown} is not in the map"),
        vec!["use `.get(key)` for an Option, or check `contains_key` first".into()],
        site,
    )
}

/// A missing key panic for generated code (the value read path).
#[no_mangle]
pub unsafe extern "C" fn glass_rt_panic_missing_key(key: *const u8, kti: *const TypeInfo, site: *const Site) -> ! {
    missing_key(&*kti, key, site)
}

/// `m.remove(key)`.
#[no_mangle]
pub unsafe extern "C" fn glass_rt_map_remove(slot: *mut *mut MapObj, key: *const u8, kti: *const TypeInfo, vti: *const TypeInfo) {
    if glass_rt_map_find(*slot, key).is_null() {
        return;
    }
    let m = make_unique(slot, kti, vti);
    let mm = &mut *m;
    let k = &*mm.kti;
    let h = hash_key(k, key);
    let mut i = h & mm.mask;
    loop {
        let s = *mm.index.add(i as usize);
        if s == 0 {
            return;
        }
        if s != SLOT_DELETED {
            let e = (s & 0xFFFF_FFFF) - 1;
            if mm.hash_at(e) == h && key_eq(k, mm.key(e), key) {
                *mm.index.add(i as usize) = SLOT_DELETED;
                k.drop_at(mm.key(e));
                (*mm.vti).drop_at(mm.value(e));
                *(mm.entry(e) as *mut u64) = DEAD;
                mm.len -= 1;
                if mm.len == 0 {
                    mm.used = 0;
                    ptr::write_bytes(mm.index, 0, (mm.mask + 1) as usize);
                }
                return;
            }
        }
        i = (i + 1) & mm.mask;
    }
}

/// `m.clear()`.
#[no_mangle]
pub unsafe extern "C" fn glass_rt_map_clear(slot: *mut *mut MapObj) {
    release(*slot);
    *slot = ptr::null_mut();
}

#[no_mangle]
pub unsafe extern "C" fn glass_rt_map_len(m: *mut MapObj) -> i64 {
    if m.is_null() {
        0
    } else {
        (*m).len as i64
    }
}

/// Calls `f(key, value)` for each entry in insertion order.
pub unsafe fn for_each(m: *mut MapObj, mut f: impl FnMut(*mut u8, *mut u8)) {
    if m.is_null() {
        return;
    }
    let mm = &*m;
    for e in 0..mm.used {
        if mm.hash_at(e) != DEAD {
            f(mm.key(e), mm.value(e));
        }
    }
}

/// `m.keys()` (or a set's items): a new list, items duplicated.
#[no_mangle]
pub unsafe extern "C" fn glass_rt_map_keys(m: *mut MapObj, kti: *const TypeInfo) -> *mut ListObj {
    let k = &*kti;
    let n = glass_rt_map_len(m) as usize;
    let l = list::alloc_list(n, k.size as usize);
    let mut i = 0;
    for_each(m, |kp, _| {
        let dst = list::data(l).add(i * k.size as usize);
        ptr::copy_nonoverlapping(kp, dst, k.size as usize);
        k.dup_at(dst);
        i += 1;
    });
    if n > 0 {
        (*l).len = n as i64;
    }
    l
}

/// `m.values()`.
#[no_mangle]
pub unsafe extern "C" fn glass_rt_map_values(m: *mut MapObj, vti: *const TypeInfo) -> *mut ListObj {
    let v = &*vti;
    let n = glass_rt_map_len(m) as usize;
    let l = list::alloc_list(n, v.size as usize);
    let mut i = 0;
    for_each(m, |_, vp| {
        let dst = list::data(l).add(i * v.size as usize);
        ptr::copy_nonoverlapping(vp, dst, v.size as usize);
        v.dup_at(dst);
        i += 1;
    });
    if n > 0 {
        (*l).len = n as i64;
    }
    l
}

/// `m.entries()`: a list of `Entry { key, value }` (layout from `eti`: the value at the
/// key's size rounded up to the value's alignment).
#[no_mangle]
pub unsafe extern "C" fn glass_rt_map_entries(m: *mut MapObj, eti: *const TypeInfo, kti: *const TypeInfo, vti: *const TypeInfo) -> *mut ListObj {
    let (k, v, e) = (&*kti, &*vti, &*eti);
    let n = glass_rt_map_len(m) as usize;
    let l = list::alloc_list(n, e.size as usize);
    let voff = round_up(k.size, v.align.max(1)) as usize;
    let mut i = 0;
    for_each(m, |kp, vp| {
        let dst = list::data(l).add(i * e.size as usize);
        ptr::copy_nonoverlapping(kp, dst, k.size as usize);
        ptr::copy_nonoverlapping(vp, dst.add(voff), v.size as usize);
        k.dup_at(dst);
        v.dup_at(dst.add(voff));
        i += 1;
    });
    if n > 0 {
        (*l).len = n as i64;
    }
    l
}

/// A map from a list of `(K, V)` tuples (later duplicates win; `tti` is the tuple type).
#[no_mangle]
pub unsafe extern "C" fn glass_rt_map_from_pairs(l: *mut ListObj, tti: *const TypeInfo, kti: *const TypeInfo, vti: *const TypeInfo) -> *mut MapObj {
    let (k, v, t) = (&*kti, &*vti, &*tti);
    let n = (*l).len as usize;
    if n == 0 {
        return ptr::null_mut();
    }
    let mut m = with_capacity(kti, vti, n as u64);
    let voff = round_up(k.size, v.align.max(1)) as usize;
    for i in 0..n {
        let p = list::data(l).add(i * t.size as usize);
        let mut inserted = false;
        let slot = glass_rt_map_slot(&mut m, p, true, &mut inserted, kti, vti, ptr::null());
        if !inserted {
            v.drop_at(slot);
        }
        ptr::copy_nonoverlapping(p.add(voff), slot, v.size as usize);
        v.dup_at(slot);
    }
    m
}

/// A set from a list.
#[no_mangle]
pub unsafe extern "C" fn glass_rt_set_from_list(l: *mut ListObj, kti: *const TypeInfo) -> *mut MapObj {
    let k = &*kti;
    let n = (*l).len as usize;
    if n == 0 {
        return ptr::null_mut();
    }
    let mut m = with_capacity(kti, &UNIT_INFO, n as u64);
    for i in 0..n {
        let mut inserted = false;
        glass_rt_map_slot(&mut m, list::data(l).add(i * k.size as usize), true, &mut inserted, kti, &UNIT_INFO, ptr::null());
    }
    m
}

/// `Set.insert`: the item is borrowed (duplicated if inserted).
#[no_mangle]
pub unsafe extern "C" fn glass_rt_set_insert(slot: *mut *mut MapObj, key: *const u8, kti: *const TypeInfo) {
    let mut inserted = false;
    glass_rt_map_slot(slot, key, true, &mut inserted, kti, &UNIT_INFO, ptr::null());
}

/// `Set.remove`.
#[no_mangle]
pub unsafe extern "C" fn glass_rt_set_remove(slot: *mut *mut MapObj, key: *const u8, kti: *const TypeInfo) {
    glass_rt_map_remove(slot, key, kti, &UNIT_INFO)
}

/// Set union, intersection (`op` 1) and difference (`op` 2) (`op` 0 is union).
#[no_mangle]
pub unsafe extern "C" fn glass_rt_set_op(a: *mut MapObj, b: *mut MapObj, op: i32, kti: *const TypeInfo) -> *mut MapObj {
    let mut out: *mut MapObj = ptr::null_mut();
    match op {
        0 => {
            for_each(a, |k, _| glass_rt_set_insert(&mut out, k, kti));
            for_each(b, |k, _| glass_rt_set_insert(&mut out, k, kti));
        }
        1 => for_each(a, |k, _| {
            if !glass_rt_map_find(b, k).is_null() {
                glass_rt_set_insert(&mut out, k, kti)
            }
        }),
        _ => for_each(a, |k, _| {
            if glass_rt_map_find(b, k).is_null() {
                glass_rt_set_insert(&mut out, k, kti)
            }
        }),
    }
    out
}

/// Structural `==` ignoring insertion order.
#[no_mangle]
pub unsafe extern "C" fn glass_rt_map_eq(a: *mut MapObj, b: *mut MapObj, kti: *const TypeInfo, vti: *const TypeInfo) -> bool {
    let (la, lb) = (glass_rt_map_len(a), glass_rt_map_len(b));
    if la != lb {
        return false;
    }
    if la == 0 {
        return true;
    }
    let _ = kti;
    let v = &*vti;
    let mut ok = true;
    for_each(a, |k, va| {
        if !ok {
            return;
        }
        let vb = glass_rt_map_find(b, k);
        if vb.is_null() {
            ok = false;
        } else if v.size > 0 {
            ok = (v.eq.expect("value type has =="))(va, vb);
        }
    });
    ok
}

/// Order-independent hash.
#[no_mangle]
pub unsafe extern "C" fn glass_rt_map_hash(m: *mut MapObj, kti: *const TypeInfo, vti: *const TypeInfo) -> u64 {
    let (k, v) = (&*kti, &*vti);
    let mut acc = 0u64;
    for_each(m, |kp, vp| {
        let mut h = hash_key(k, kp);
        if v.size > 0 {
            h = fmix(h ^ (v.hash.expect("value type is Hash"))(vp));
        }
        acc = acc.wrapping_add(h);
    });
    fmix(acc ^ glass_rt_map_len(m) as u64)
}

/// Show: `["a": 1]`, `[:]`; with `set`, `Set.from([1, 2])`.
#[no_mangle]
pub unsafe extern "C" fn glass_rt_show_map(sb: *mut Sb, m: *mut MapObj, kti: *const TypeInfo, vti: *const TypeInfo, set: bool) {
    let sb = &mut *sb;
    let (k, v) = (&*kti, &*vti);
    if set {
        sb.push(b"Set.from([");
    } else if glass_rt_map_len(m) == 0 {
        sb.push(b"[:]");
        return;
    } else {
        sb.push(b"[");
    }
    let mut first = true;
    for_each(m, |kp, vp| {
        if !first {
            sb.push(b", ");
        }
        first = false;
        (k.show.expect("key type is Show"))(sb, kp);
        if !set {
            sb.push(b": ");
            (v.show.expect("value type is Show"))(sb, vp);
        }
    });
    sb.push(if set { b"])" as &[u8] } else { b"]" });
}
