//! `List[T]` in native code: one counted object holding the items inline,
//! `{i64 rc, i64 len, i64 cap, T items[cap]}`.
//!
//! Generated code reads `len` and items directly, and pushes in place when the list is
//! unique and has room; these functions are the slow paths (growth, copy-on-write, freeing)
//! and the bulk operations.

use crate::alloc;
use crate::panic::{panic_index, Site};
use crate::{TypeInfo, IMMORTAL};
use std::ptr;

#[repr(C)]
pub struct ListObj {
    pub rc: i64,
    pub len: i64,
    pub cap: i64,
}

pub const HEADER: usize = std::mem::size_of::<ListObj>();

/// The shared empty list: `[]` costs nothing.
#[no_mangle]
pub static mut glass_rt_empty_list: ListObj = ListObj { rc: IMMORTAL, len: 0, cap: 0 };

pub fn empty() -> *mut ListObj {
    &raw mut glass_rt_empty_list
}

#[inline]
pub unsafe fn data(l: *mut ListObj) -> *mut u8 {
    (l as *mut u8).add(HEADER)
}

#[inline]
fn bytes_for(cap: usize, size: usize) -> usize {
    HEADER + cap * size
}

/// A unique list with room for at least `cap` items of `size` bytes and length 0.
pub unsafe fn alloc_list(cap: usize, size: usize) -> *mut ListObj {
    if cap == 0 {
        return empty();
    }
    let total = alloc::usable_size(bytes_for(cap, size));
    let real_cap = (total - HEADER) / size;
    let l = alloc::alloc(total) as *mut ListObj;
    (*l).rc = 1;
    (*l).len = 0;
    (*l).cap = real_cap as i64;
    l
}

#[no_mangle]
pub unsafe extern "C" fn glass_rt_list_alloc(cap: i64, ti: *const TypeInfo) -> *mut ListObj {
    alloc_list(cap.max(0) as usize, (*ti).size as usize)
}

/// Frees a list whose count reached zero, releasing its items.
#[no_mangle]
pub unsafe extern "C" fn glass_rt_list_free(l: *mut ListObj, ti: *const TypeInfo) {
    let ti = &*ti;
    let size = ti.size as usize;
    if let Some(d) = ti.drop {
        let p = data(l);
        for i in 0..(*l).len as usize {
            d(p.add(i * size));
        }
    }
    alloc::free(l.cast(), bytes_for((*l).cap as usize, size));
}

/// Releases one reference to a list.
#[inline]
pub unsafe fn release(l: *mut ListObj, ti: *const TypeInfo) {
    if crate::rc_dec(&mut (*l).rc) {
        glass_rt_list_free(l, ti);
    }
}

/// A unique copy of `l` with room for `cap` items (items duplicated).
unsafe fn clone_with_cap(l: *mut ListObj, cap: usize, ti: &TypeInfo) -> *mut ListObj {
    let size = ti.size as usize;
    let len = (*l).len as usize;
    let n = alloc_list(cap.max(len), size);
    if len > 0 {
        ptr::copy_nonoverlapping(data(l), data(n), len * size);
        if let Some(d) = ti.dup {
            let p = data(n);
            for i in 0..len {
                d(p.add(i * size));
            }
        }
    }
    (*n).len = len as i64;
    n
}

/// Makes `*slot` unique (copy-on-write) and gives it room for `extra` more items.
#[no_mangle]
pub unsafe extern "C" fn glass_rt_list_reserve(slot: *mut *mut ListObj, extra: i64, ti: *const TypeInfo) {
    let ti = &*ti;
    let l = *slot;
    let len = (*l).len as usize;
    let need = len + extra.max(0) as usize;
    if (*l).rc == 1 {
        if need <= (*l).cap as usize {
            return;
        }
        let size = ti.size as usize;
        let want = need.max(len * 2).max(4);
        let total = alloc::usable_size(bytes_for(want, size));
        let n = alloc::realloc(l.cast(), bytes_for((*l).cap as usize, size), total) as *mut ListObj;
        (*n).cap = ((total - HEADER) / size) as i64;
        *slot = n;
        return;
    }
    let want = if need > len { need.max(len * 2).max(4) } else { len };
    let n = clone_with_cap(l, want, ti);
    release(l, ti);
    *slot = n;
}

/// Makes `*slot` unique (copy-on-write) without growing it.
#[no_mangle]
pub unsafe extern "C" fn glass_rt_list_unique(slot: *mut *mut ListObj, ti: *const TypeInfo) {
    if (**slot).rc != 1 {
        glass_rt_list_reserve(slot, 0, ti);
    }
}

/// Panics with the standard out-of-range message.
#[no_mangle]
pub unsafe extern "C" fn glass_rt_panic_list_index(i: i64, len: i64, site: *const Site) -> ! {
    panic_index(format!("index {i} is out of range for a list of length {len}"), site)
}

/// `a + b`: reuses `a`'s buffer when it is unique. Takes `a`, borrows `b`.
#[no_mangle]
pub unsafe extern "C" fn glass_rt_list_concat(a: *mut ListObj, b: *mut ListObj, ti: *const TypeInfo) -> *mut ListObj {
    let blen = (*b).len as usize;
    if blen == 0 {
        return a;
    }
    if (*a).len == 0 {
        release(a, ti);
        crate::rc_inc(&mut (*b).rc);
        return b;
    }
    let mut slot = a;
    if ptr::eq(a, b) {
        crate::rc_inc(&mut (*b).rc);
    }
    glass_rt_list_reserve(&mut slot, blen as i64, ti);
    let t = &*ti;
    let size = t.size as usize;
    let len = (*slot).len as usize;
    let dst = data(slot).add(len * size);
    ptr::copy_nonoverlapping(data(b), dst, blen * size);
    if let Some(d) = t.dup {
        for i in 0..blen {
            d(dst.add(i * size));
        }
    }
    (*slot).len = (len + blen) as i64;
    if ptr::eq(a, b) {
        release(b, ti);
    }
    slot
}

/// `xs.slice(start, end)`: a new list (items duplicated). Panics (R0003) out of range.
#[no_mangle]
pub unsafe extern "C" fn glass_rt_list_slice(l: *mut ListObj, start: i64, end: i64, ti: *const TypeInfo, site: *const Site) -> *mut ListObj {
    let len = (*l).len;
    if start < 0 || end < start || end > len {
        panic_index(format!("slice {start}..{end} is out of range for a list of length {len}"), site);
    }
    sub_list(l, start as usize, end as usize, ti)
}

/// Items `a..b` as a new list (items duplicated).
pub unsafe fn sub_list(l: *mut ListObj, a: usize, b: usize, ti: *const TypeInfo) -> *mut ListObj {
    let t = &*ti;
    let size = t.size as usize;
    let n = b - a;
    if a == 0 && b == (*l).len as usize {
        crate::rc_inc(&mut (*l).rc);
        return l;
    }
    let out = alloc_list(n, size);
    if n > 0 {
        ptr::copy_nonoverlapping(data(l).add(a * size), data(out), n * size);
        if let Some(d) = t.dup {
            for i in 0..n {
                d(data(out).add(i * size));
            }
        }
        (*out).len = n as i64;
    }
    out
}

/// `xs.take(n)` (a negative `n` takes nothing).
#[no_mangle]
pub unsafe extern "C" fn glass_rt_list_take(l: *mut ListObj, n: i64, ti: *const TypeInfo) -> *mut ListObj {
    let len = (*l).len;
    sub_list(l, 0, n.clamp(0, len) as usize, ti)
}

/// `xs.skip(n)`.
#[no_mangle]
pub unsafe extern "C" fn glass_rt_list_skip(l: *mut ListObj, n: i64, ti: *const TypeInfo) -> *mut ListObj {
    let len = (*l).len;
    sub_list(l, n.clamp(0, len) as usize, len as usize, ti)
}

/// `xs.reversed()`.
#[no_mangle]
pub unsafe extern "C" fn glass_rt_list_reversed(l: *mut ListObj, ti: *const TypeInfo) -> *mut ListObj {
    let t = &*ti;
    let size = t.size as usize;
    let n = (*l).len as usize;
    let out = alloc_list(n, size);
    for i in 0..n {
        let dst = data(out).add(i * size);
        ptr::copy_nonoverlapping(data(l).add((n - 1 - i) * size), dst, size);
        t.dup_at(dst);
    }
    if n > 0 {
        (*out).len = n as i64;
    }
    out
}

/// Index of the first item equal to `*x`, or -1.
#[no_mangle]
pub unsafe extern "C" fn glass_rt_list_index_of(l: *mut ListObj, x: *const u8, ti: *const TypeInfo) -> i64 {
    let t = &*ti;
    let size = t.size as usize;
    let eq = t.eq.expect("list element type has ==");
    for i in 0..(*l).len as usize {
        if eq(data(l).add(i * size), x) {
            return i as i64;
        }
    }
    -1
}

/// Removes and returns (through `out`) the last item; false when empty. `*slot` is made
/// unique first.
#[no_mangle]
pub unsafe extern "C" fn glass_rt_list_pop(slot: *mut *mut ListObj, out: *mut u8, ti: *const TypeInfo) -> bool {
    if (**slot).len == 0 {
        return false;
    }
    glass_rt_list_unique(slot, ti);
    let l = *slot;
    let size = (*ti).size as usize;
    (*l).len -= 1;
    ptr::copy_nonoverlapping(data(l).add((*l).len as usize * size), out, size);
    true
}

/// `xs.insert(at:, value:)`: takes `*x`. Panics (R0003) unless `0 <= at <= len`.
#[no_mangle]
pub unsafe extern "C" fn glass_rt_list_insert(slot: *mut *mut ListObj, at: i64, x: *const u8, ti: *const TypeInfo, site: *const Site) {
    let len = (**slot).len;
    if at < 0 || at > len {
        panic_index(format!("insert at {at} is out of range for a list of length {len}"), site);
    }
    glass_rt_list_reserve(slot, 1, ti);
    let l = *slot;
    let size = (*ti).size as usize;
    let p = data(l).add(at as usize * size);
    ptr::copy(p, p.add(size), (len - at) as usize * size);
    ptr::copy_nonoverlapping(x, p, size);
    (*l).len += 1;
}

/// `xs.remove_at(i)`: panics (R0003) out of range.
#[no_mangle]
pub unsafe extern "C" fn glass_rt_list_remove_at(slot: *mut *mut ListObj, at: i64, ti: *const TypeInfo, site: *const Site) {
    let len = (**slot).len;
    if at < 0 || at >= len {
        panic_index(format!("index {at} is out of range for a list of length {len}"), site);
    }
    glass_rt_list_unique(slot, ti);
    let l = *slot;
    let t = &*ti;
    let size = t.size as usize;
    let p = data(l).add(at as usize * size);
    t.drop_at(p);
    ptr::copy(p.add(size), p, (len - at - 1) as usize * size);
    (*l).len -= 1;
}

/// `xs.clear()`.
#[no_mangle]
pub unsafe extern "C" fn glass_rt_list_clear(slot: *mut *mut ListObj, ti: *const TypeInfo) {
    let l = *slot;
    if (*l).len == 0 {
        return;
    }
    if (*l).rc == 1 {
        let t = &*ti;
        let size = t.size as usize;
        for i in 0..(*l).len as usize {
            t.drop_at(data(l).add(i * size));
        }
        (*l).len = 0;
    } else {
        release(l, ti);
        *slot = empty();
    }
}

/// Structural `==` on lists.
#[no_mangle]
pub unsafe extern "C" fn glass_rt_list_eq(a: *mut ListObj, b: *mut ListObj, ti: *const TypeInfo) -> bool {
    if ptr::eq(a, b) && (*ti).kind != crate::KIND_FLOAT {
        return true;
    }
    let n = (*a).len;
    if n != (*b).len {
        return false;
    }
    let t = &*ti;
    let size = t.size as usize;
    let eq = t.eq.expect("list element type has ==");
    (0..n as usize).all(|i| eq(data(a).add(i * size), data(b).add(i * size)))
}

/// Lexicographic order of two lists, with the element order `cmp` (-1, 0, 1; 2 when
/// unordered, for NaN under `<`).
#[no_mangle]
pub unsafe extern "C" fn glass_rt_list_cmp(
    a: *mut ListObj,
    b: *mut ListObj,
    size: u64,
    cmp: unsafe extern "C" fn(*const u8, *const u8) -> i32,
) -> i32 {
    let size = size as usize;
    let (na, nb) = ((*a).len as usize, (*b).len as usize);
    for i in 0..na.min(nb) {
        let c = cmp(data(a).add(i * size), data(b).add(i * size));
        if c != 0 {
            return c;
        }
    }
    (na > nb) as i32 - (na < nb) as i32
}

/// Hash of a list (length and items).
#[no_mangle]
pub unsafe extern "C" fn glass_rt_list_hash(l: *mut ListObj, ti: *const TypeInfo) -> u64 {
    let t = &*ti;
    let size = t.size as usize;
    let hash = t.hash.expect("list element type is Hash");
    let mut h = crate::string::fmix((*l).len as u64 ^ 0x51_7cc1_b727_220a);
    for i in 0..(*l).len as usize {
        h = crate::string::fmix(h ^ hash(data(l).add(i * size)).wrapping_add(0x9E37_79B9_7F4A_7C15));
    }
    h
}

/// Sorts `*slot` in place (stable) with the total order `cmp`; `*slot` is made unique.
#[no_mangle]
pub unsafe extern "C" fn glass_rt_list_sort(
    slot: *mut *mut ListObj,
    ti: *const TypeInfo,
    cmp: unsafe extern "C" fn(*const u8, *const u8) -> i32,
) {
    let n = (**slot).len as usize;
    if n < 2 {
        return;
    }
    glass_rt_list_unique(slot, ti);
    let l = *slot;
    sort_in_place(data(l), (*ti).size as usize, n, None, cmp);
}

/// Sorts `*slot` by precomputed keys (`keys` holds one key of `ksize` bytes per item).
#[no_mangle]
pub unsafe extern "C" fn glass_rt_list_sort_by_keys(
    slot: *mut *mut ListObj,
    ti: *const TypeInfo,
    keys: *const u8,
    ksize: u64,
    cmp: unsafe extern "C" fn(*const u8, *const u8) -> i32,
) {
    let n = (**slot).len as usize;
    if n < 2 {
        return;
    }
    glass_rt_list_unique(slot, ti);
    let l = *slot;
    // The key list is a temporary the caller frees as a whole, so its order doesn't matter.
    sort_in_place(data(l), (*ti).size as usize, n, Some((keys.cast_mut(), ksize as usize)), cmp);
}

/// `sorted_by(key)` with a projection key (ADR-256): stable-sorts the list in `*slot` (made
/// unique first) by `cmp`, which compares two items by their keys.
#[no_mangle]
pub unsafe extern "C" fn glass_rt_list_sort_by_cmp(
    slot: *mut *mut ListObj,
    ti: *const TypeInfo,
    cmp: unsafe extern "C" fn(*const u8, *const u8) -> i32,
) {
    let n = (**slot).len as usize;
    if n < 2 {
        return;
    }
    glass_rt_list_unique(slot, ti);
    let l = *slot;
    sort_in_place(data(l), (*ti).size as usize, n, None, cmp);
}

/// An item's position before sorting.
trait Pos: Copy + Ord {
    fn at(i: usize) -> Self;
}
impl Pos for u32 {
    fn at(i: usize) -> Self {
        i as u32
    }
}
impl Pos for u64 {
    fn at(i: usize) -> Self {
        i as u64
    }
}

/// Stable-sorts the `n` items of `size` bytes at `base`, moving the items themselves, as
/// Go's and C's sorts do. `cmp` compares two items, or, given `keys` (`n` keys of `ksize`
/// bytes, one per item, which move with their items), two keys.
///
/// Each item also carries its starting position in a side array, and ties break on it:
/// every item then compares distinct, so this unstable sort (quicksort, insertion sort for
/// short ranges, heapsort if quicksort goes too deep) gives exactly the stable order.
/// Partitions scan memory in order, so a list much bigger than the cache sorts at memory
/// speed, with no index array to chase (ADR-256).
unsafe fn sort_in_place(
    base: *mut u8,
    size: usize,
    n: usize,
    keys: Option<(*mut u8, usize)>,
    cmp: unsafe extern "C" fn(*const u8, *const u8) -> i32,
) {
    fn run<P: Pos, const KEYS: bool>(s: Sorter<P, KEYS>, n: usize) {
        let depth = 2 * (usize::BITS - n.leading_zeros()) as usize;
        unsafe { s.quicksort(0, n, depth) }
    }
    let (keys, ksize) = keys.unwrap_or((ptr::null_mut(), 0));
    if n <= u32::MAX as usize {
        let mut pos: Vec<u32> = (0..n).map(Pos::at).collect();
        let pos = pos.as_mut_ptr();
        match keys.is_null() {
            true => run(Sorter::<u32, false> { base, size, keys, ksize, pos, cmp }, n),
            false => run(Sorter::<u32, true> { base, size, keys, ksize, pos, cmp }, n),
        }
    } else {
        let mut pos: Vec<u64> = (0..n).map(Pos::at).collect();
        let pos = pos.as_mut_ptr();
        match keys.is_null() {
            true => run(Sorter::<u64, false> { base, size, keys, ksize, pos, cmp }, n),
            false => run(Sorter::<u64, true> { base, size, keys, ksize, pos, cmp }, n),
        }
    }
}

/// `KEYS`: compare `keys` (which move with the items); otherwise the items themselves.
struct Sorter<P, const KEYS: bool> {
    base: *mut u8,
    size: usize,
    keys: *mut u8,
    ksize: usize,
    pos: *mut P,
    cmp: unsafe extern "C" fn(*const u8, *const u8) -> i32,
}

impl<P: Pos, const KEYS: bool> Sorter<P, KEYS> {
    /// Whether item `i` sorts before item `j`.
    #[inline(always)]
    unsafe fn less(&self, i: usize, j: usize) -> bool {
        let (a, b) = if KEYS {
            (self.keys.add(i * self.ksize), self.keys.add(j * self.ksize))
        } else {
            (self.base.add(i * self.size), self.base.add(j * self.size))
        };
        match (self.cmp)(a, b) {
            0 => *self.pos.add(i) < *self.pos.add(j),
            c => c < 0,
        }
    }

    #[inline(always)]
    unsafe fn swap(&self, i: usize, j: usize) {
        if i == j {
            return;
        }
        ptr::swap_nonoverlapping(self.base.add(i * self.size), self.base.add(j * self.size), self.size);
        if KEYS {
            ptr::swap_nonoverlapping(self.keys.add(i * self.ksize), self.keys.add(j * self.ksize), self.ksize);
        }
        ptr::swap(self.pos.add(i), self.pos.add(j));
    }

    /// Sorts items `lo..hi`.
    unsafe fn quicksort(&self, mut lo: usize, mut hi: usize, mut depth: usize) {
        while hi - lo > 16 {
            if depth == 0 {
                self.heapsort(lo, hi);
                return;
            }
            depth -= 1;
            // Median of three, moved to `lo` as the pivot.
            let mid = lo + (hi - lo) / 2;
            let (a, b, c) = (lo + 1, mid, hi - 1);
            let m = if self.less(a, b) {
                if self.less(b, c) { b } else if self.less(a, c) { c } else { a }
            } else if self.less(a, c) {
                a
            } else if self.less(b, c) {
                c
            } else {
                b
            };
            self.swap(lo, m);
            // Hoare partition around the pivot at `lo`; no two items are equal.
            let (mut i, mut j) = (lo + 1, hi - 1);
            loop {
                while i <= j && self.less(i, lo) {
                    i += 1;
                }
                while j >= i && self.less(lo, j) {
                    j -= 1;
                }
                if i >= j {
                    break;
                }
                self.swap(i, j);
                i += 1;
                j -= 1;
            }
            self.swap(lo, j);
            // Recurse into the smaller side, loop on the larger.
            if j - lo < hi - (j + 1) {
                self.quicksort(lo, j, depth);
                lo = j + 1;
            } else {
                self.quicksort(j + 1, hi, depth);
                hi = j;
            }
        }
        self.insertion_sort(lo, hi);
    }

    unsafe fn insertion_sort(&self, lo: usize, hi: usize) {
        for i in lo + 1..hi {
            let mut j = i;
            while j > lo && self.less(j, j - 1) {
                self.swap(j, j - 1);
                j -= 1;
            }
        }
    }

    unsafe fn heapsort(&self, lo: usize, hi: usize) {
        let n = hi - lo;
        let sift = |mut root: usize, end: usize| loop {
            let mut child = 2 * root + 1;
            if child >= end {
                break;
            }
            if child + 1 < end && self.less(lo + child, lo + child + 1) {
                child += 1;
            }
            if !self.less(lo + root, lo + child) {
                break;
            }
            self.swap(lo + root, lo + child);
            root = child;
        };
        for i in (0..n / 2).rev() {
            sift(i, n);
        }
        for end in (1..n).rev() {
            self.swap(lo, lo + end);
            sift(0, end);
        }
    }
}

/// Whether `xs` is sorted under the total order.
#[no_mangle]
pub unsafe extern "C" fn glass_rt_list_is_sorted(
    l: *mut ListObj,
    size: u64,
    cmp: unsafe extern "C" fn(*const u8, *const u8) -> i32,
) -> bool {
    let size = size as usize;
    let n = (*l).len as usize;
    (1..n).all(|i| cmp(data(l).add((i - 1) * size), data(l).add(i * size)) <= 0)
}

/// `xs.unique()`: the first occurrence of each item, in order.
#[no_mangle]
pub unsafe extern "C" fn glass_rt_list_unique_items(l: *mut ListObj, ti: *const TypeInfo) -> *mut ListObj {
    let t = &*ti;
    let size = t.size as usize;
    let n = (*l).len as usize;
    let set = crate::map::glass_rt_map_new(ti, &crate::map::UNIT_INFO);
    let mut set = set;
    let out = alloc_list(n, size);
    let mut k = 0;
    for i in 0..n {
        let p = data(l).add(i * size);
        let mut inserted = false;
        crate::map::glass_rt_map_slot(&mut set, p, true, &mut inserted, ti, &crate::map::UNIT_INFO, ptr::null());
        if inserted {
            ptr::copy_nonoverlapping(p, data(out).add(k * size), size);
            t.dup_at(data(out).add(k * size));
            k += 1;
        }
    }
    if n > 0 {
        (*out).len = k as i64;
    }
    crate::map::release(set);
    out
}

/// `(start..end).to_list()` / `(start..=end).to_list()`.
#[no_mangle]
pub unsafe extern "C" fn glass_rt_range_to_list(start: i64, end: i64, inclusive: bool) -> *mut ListObj {
    let hi = if inclusive { end as i128 + 1 } else { end as i128 };
    let n = (hi - start as i128).max(0) as usize;
    let l = alloc_list(n, 8);
    let p = data(l) as *mut i64;
    for i in 0..n {
        p.add(i).write(start + i as i64);
    }
    if n > 0 {
        (*l).len = n as i64;
    }
    l
}
