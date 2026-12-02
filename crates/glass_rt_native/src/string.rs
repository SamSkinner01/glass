//! Glass `String` in native code (PROMPT.md §9.1 item 7, ADR-205, ADR-207).
//!
//! A [`GStr`] is 16 bytes, passed in two registers:
//!
//! * **Inline** (bit 63 of word 1 clear): up to 15 UTF-8 bytes in bytes 0..15; byte 15 holds
//!   the length, plus `0x40` when the text isn't all ASCII. No allocation, no count. All
//!   zeros is the empty string.
//! * **Heap** (bit 63 of word 1 set): word 0 points to a [`StrObj`]; the low bits of word 1
//!   are the byte length.
//!
//! A [`StrObj`] stores the byte length, the character count, and either its own bytes (after
//! the header, with spare capacity for unique append) or a view into a parent object's
//! bytes (a slice that shares its buffer). Non-ASCII objects get a sparse character index
//! (one entry per 64 characters) the first time a position is looked up, so `slice` is
//! O(1) amortized.

use crate::alloc;
use crate::list::{self, ListObj};
use crate::panic::{panic_index, Site};
use std::ptr;

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct GStr {
    pub w0: u64,
    pub w1: u64,
}

/// The heap form of a string.
#[repr(C)]
pub struct StrObj {
    pub rc: i64,
    pub byte_len: u64,
    pub char_len: u64,
    /// The first byte: just after this header for an owning object, inside `parent` for a
    /// view.
    pub data: *const u8,
    /// The object whose bytes a view uses (null for an owning object).
    pub parent: *mut StrObj,
    /// Bytes allocated after the header (0 for a view).
    pub cap: u64,
    /// Byte offsets of characters 0, 64, 128, ... (non-ASCII only; built on demand, by
    /// whichever thread first needs it).
    pub index: *mut Vec<u64>,
    /// The last position looked up (non-ASCII only): character `cur_char` starts at byte
    /// `cur_byte`. Walking a string with `slice` moves from here, not from an index entry.
    /// Read and written only while one thread runs Glass code.
    pub cur_char: u64,
    pub cur_byte: u64,
}

pub const HEADER: usize = std::mem::size_of::<StrObj>();
const INLINE_MAX: usize = 15;
const STRIDE: usize = 64;
/// ADR-205: a slice under 1/4 of its buffer copies when sharing would waste more than this.
const SHARE_WASTE_LIMIT: usize = 64;

pub const EMPTY: GStr = GStr { w0: 0, w1: 0 };
const HEAP_BIT: u64 = 1 << 63;

#[inline]
fn count_chars(b: &[u8]) -> usize {
    b.iter().filter(|&&c| (c as i8) >= -0x40).count()
}

#[inline]
fn utf8_width(lead: u8) -> usize {
    if lead < 0x80 {
        1
    } else if lead < 0xE0 {
        2
    } else if lead < 0xF0 {
        3
    } else {
        4
    }
}

impl GStr {
    #[inline]
    pub fn is_inline(&self) -> bool {
        self.w1 >> 63 == 0
    }

    #[inline]
    pub fn obj(&self) -> *mut StrObj {
        self.w0 as *mut StrObj
    }

    /// The UTF-8 bytes. Borrowed from `self` for inline strings.
    #[inline]
    pub fn bytes(&self) -> &[u8] {
        unsafe {
            if self.is_inline() {
                let len = ((self.w1 >> 56) & 0x0F) as usize;
                std::slice::from_raw_parts(self as *const GStr as *const u8, len)
            } else {
                let o = &*self.obj();
                std::slice::from_raw_parts(o.data, o.byte_len as usize)
            }
        }
    }

    #[inline]
    pub fn as_str(&self) -> &str {
        unsafe { std::str::from_utf8_unchecked(self.bytes()) }
    }

    #[inline]
    pub fn byte_len(&self) -> usize {
        if self.is_inline() {
            ((self.w1 >> 56) & 0x0F) as usize
        } else {
            (self.w1 & !HEAP_BIT) as usize
        }
    }

    /// The length in characters.
    #[inline]
    pub fn char_len(&self) -> usize {
        if self.is_inline() {
            let tag = (self.w1 >> 56) as u8;
            if tag & 0x40 == 0 {
                (tag & 0x0F) as usize
            } else {
                count_chars(self.bytes())
            }
        } else {
            unsafe { (*self.obj()).char_len as usize }
        }
    }

    #[inline]
    pub fn is_ascii(&self) -> bool {
        if self.is_inline() {
            (self.w1 >> 56) & 0x40 == 0
        } else {
            unsafe { (*self.obj()).char_len == (*self.obj()).byte_len }
        }
    }

    /// Adds a reference.
    #[inline]
    pub unsafe fn dup(self) -> GStr {
        if !self.is_inline() {
            crate::rc_inc(&mut (*self.obj()).rc);
        }
        self
    }

    /// Releases a reference.
    #[inline]
    pub unsafe fn release(self) {
        if !self.is_inline() {
            let o = self.obj();
            if crate::rc_dec(&mut (*o).rc) {
                free_obj(o);
            }
        }
    }

    /// Byte offset of character `c` (`c <= char_len`).
    pub fn byte_offset(&self, c: usize) -> usize {
        if self.is_ascii() {
            return c;
        }
        let b = self.bytes();
        if self.is_inline() || c < STRIDE {
            return advance(b, 0, c);
        }
        unsafe {
            let o = self.obj();
            // The cursor is a cache in the object, so only one thread may use it.
            let single = !crate::mt();
            if single {
                let (cc, cb) = ((*o).cur_char as usize, (*o).cur_byte as usize);
                let at = if c >= cc && c - cc < STRIDE {
                    Some(advance(b, cb, c - cc))
                } else if c < cc && cc - c < STRIDE {
                    Some(retreat(b, cb, cc - c))
                } else {
                    None
                };
                if let Some(at) = at {
                    (*o).cur_char = c as u64;
                    (*o).cur_byte = at as u64;
                    return at;
                }
            }
            let idx = &*char_index(o, b);
            let at = advance(b, idx[c / STRIDE] as usize, c % STRIDE);
            if single {
                (*o).cur_char = c as u64;
                (*o).cur_byte = at as u64;
            }
            at
        }
    }
}

/// The character index of `o` (whose bytes are `b`), built on first use. Two threads may
/// race to build it: one wins, the other frees its copy.
unsafe fn char_index(o: *mut StrObj, b: &[u8]) -> *const Vec<u64> {
    use std::sync::atomic::{AtomicPtr, Ordering};
    let slot = &*(ptr::addr_of_mut!((*o).index) as *const AtomicPtr<Vec<u64>>);
    let p = slot.load(Ordering::Acquire);
    if !p.is_null() {
        return p;
    }
    let mut idx = Vec::with_capacity(b.len() / STRIDE + 1);
    let (mut at, mut n) = (0usize, 0usize);
    while at < b.len() {
        if n % STRIDE == 0 {
            idx.push(at as u64);
        }
        at += utf8_width(b[at]);
        n += 1;
    }
    if n % STRIDE == 0 {
        idx.push(at as u64);
    }
    let new = Box::into_raw(Box::new(idx));
    match slot.compare_exchange(ptr::null_mut(), new, Ordering::AcqRel, Ordering::Acquire) {
        Ok(_) => new,
        Err(existing) => {
            drop(Box::from_raw(new));
            existing
        }
    }
}

/// The byte offset `n` characters before byte `at`.
#[inline]
fn retreat(bytes: &[u8], mut at: usize, n: usize) -> usize {
    for _ in 0..n {
        at -= 1;
        while bytes[at] & 0xC0 == 0x80 {
            at -= 1;
        }
    }
    at
}

/// `advance` without bounds checks: `n` characters must follow `at`.
#[inline(always)]
unsafe fn walk(p: *const u8, mut at: usize, n: usize) -> usize {
    for _ in 0..n {
        at += utf8_width(*p.add(at));
    }
    at
}

#[cold]
#[inline(never)]
unsafe fn slice_out_of_range(start: i64, end: i64, n: i64, site: *const Site) -> ! {
    panic_index(format!("slice(start: {start}, end: {end}) is out of range for a String of length {n}"), site)
}

#[inline]
fn advance(bytes: &[u8], mut at: usize, n: usize) -> usize {
    for _ in 0..n {
        at += utf8_width(bytes[at]);
    }
    at
}

/// Frees a string object whose count reached zero.
#[no_mangle]
pub unsafe extern "C" fn glass_rt_str_free(o: *mut StrObj) {
    let parent = (*o).parent;
    if !(*o).index.is_null() {
        drop(Box::from_raw((*o).index));
    }
    alloc::free(o.cast(), HEADER + (*o).cap as usize);
    if !parent.is_null() && crate::rc_dec(&mut (*parent).rc) {
        glass_rt_str_free(parent);
    }
}

unsafe fn free_obj(o: *mut StrObj) {
    glass_rt_str_free(o)
}

/// A new owning object with room for `cap` bytes (rounded up to the allocator's class).
unsafe fn new_obj(cap: usize) -> *mut StrObj {
    let size = alloc::usable_size(HEADER + cap);
    let o = alloc::alloc(size) as *mut StrObj;
    (*o).rc = 1;
    (*o).byte_len = 0;
    (*o).char_len = 0;
    (*o).data = (o as *const u8).add(HEADER);
    (*o).parent = ptr::null_mut();
    (*o).cap = (size - HEADER) as u64;
    (*o).index = ptr::null_mut();
    (*o).cur_char = 0;
    (*o).cur_byte = 0;
    o
}

/// The `n <= 15` bytes at `src` as the two words of an inline string (zero-padded, before
/// the length byte is set), loaded into registers: building them in memory with
/// overlapping stores and reading them back stalls store forwarding.
#[inline(always)]
unsafe fn load_small(src: *const u8, n: usize) -> (u64, u64) {
    if n >= 8 {
        let lo = ptr::read_unaligned(src as *const u64);
        let tail = ptr::read_unaligned(src.add(n - 8) as *const u64);
        // Bytes 8..n are the top n - 8 bytes of `tail`.
        let hi = if n == 8 { 0 } else { tail >> ((16 - n) * 8) };
        (lo, hi)
    } else if n >= 4 {
        let lo = ptr::read_unaligned(src as *const u32) as u64;
        let hi = ptr::read_unaligned(src.add(n - 4) as *const u32) as u64;
        (lo | (hi << ((n - 4) * 8)), 0)
    } else {
        let mut v = 0u64;
        if n > 0 {
            v = *src as u64;
        }
        if n > 1 {
            v |= (*src.add(1) as u64) << 8;
        }
        if n > 2 {
            v |= (*src.add(2) as u64) << 16;
        }
        (v, 0)
    }
}

/// A string holding `bytes` (valid UTF-8) with `chars` characters.
pub fn from_bytes_counted(bytes: &[u8], chars: usize) -> GStr {
    let n = bytes.len();
    if n <= INLINE_MAX {
        let (w0, w1) = unsafe { load_small(bytes.as_ptr(), n) };
        let ascii = chars == n;
        return GStr { w0, w1: w1 | ((if ascii { 0 } else { 0x40 }) | n as u64) << 56 };
    }
    unsafe {
        let o = new_obj(n);
        ptr::copy_nonoverlapping(bytes.as_ptr(), (*o).data as *mut u8, n);
        (*o).byte_len = n as u64;
        (*o).char_len = chars as u64;
        GStr { w0: o as u64, w1: HEAP_BIT | n as u64 }
    }
}

pub fn from_str(s: &str) -> GStr {
    from_bytes_counted(s.as_bytes(), count_chars(s.as_bytes()))
}

pub fn from_string(s: String) -> GStr {
    from_str(&s)
}

/// `a + b`: appends in place when `a` is a unique owning object (unique append, §9.1
/// item 13). Takes ownership of `a`; borrows `b`.
#[no_mangle]
pub unsafe extern "C" fn glass_rt_str_concat(a: GStr, b: GStr) -> GStr {
    let bb = b.bytes();
    if bb.is_empty() {
        return a;
    }
    let al = a.byte_len();
    if al == 0 {
        a.release();
        return b.dup();
    }
    let total = al + bb.len();
    let bchars = b.char_len();
    if !a.is_inline() {
        let o = a.obj();
        if (*o).rc == 1 && (*o).parent.is_null() && !ptr::eq(o, b.obj()) {
            if (*o).cap as usize >= total {
                ptr::copy_nonoverlapping(bb.as_ptr(), ((*o).data as *mut u8).add(al), bb.len());
            } else {
                let want = total.max(al * 2);
                let size = alloc::usable_size(HEADER + want);
                let old = HEADER + (*o).cap as usize;
                let n = alloc::realloc(o.cast(), old, size) as *mut StrObj;
                (*n).data = (n as *const u8).add(HEADER);
                (*n).cap = (size - HEADER) as u64;
                ptr::copy_nonoverlapping(bb.as_ptr(), ((*n).data as *mut u8).add(al), bb.len());
                if !(*n).index.is_null() {
                    drop(Box::from_raw((*n).index));
                    (*n).index = ptr::null_mut();
                }
                return finish_append(n, total, bchars);
            }
            if !(*o).index.is_null() {
                drop(Box::from_raw((*o).index));
                (*o).index = ptr::null_mut();
            }
            return finish_append(o, total, bchars);
        }
    }
    let achars = a.char_len();
    let s = if total <= INLINE_MAX {
        let mut buf = [0u8; INLINE_MAX];
        buf[..al].copy_from_slice(a.bytes());
        buf[al..total].copy_from_slice(bb);
        from_bytes_counted(&buf[..total], achars + bchars)
    } else {
        let o = new_obj(total.max(32));
        ptr::copy_nonoverlapping(a.bytes().as_ptr(), (*o).data as *mut u8, al);
        ptr::copy_nonoverlapping(bb.as_ptr(), ((*o).data as *mut u8).add(al), bb.len());
        (*o).byte_len = total as u64;
        (*o).char_len = (achars + bchars) as u64;
        GStr { w0: o as u64, w1: HEAP_BIT | total as u64 }
    };
    a.release();
    s
}

unsafe fn finish_append(o: *mut StrObj, total: usize, bchars: usize) -> GStr {
    (*o).byte_len = total as u64;
    (*o).char_len += bchars as u64;
    GStr { w0: o as u64, w1: HEAP_BIT | total as u64 }
}

/// `s.len()`.
#[no_mangle]
pub extern "C" fn glass_rt_str_len(s: GStr) -> i64 {
    s.char_len() as i64
}

/// The part of `s` from byte `bs` to `be` (`chars` characters): inline when short, a view
/// sharing the buffer when it is a large part of it, else a copy.
pub unsafe fn sub(s: &GStr, bs: usize, be: usize, chars: usize) -> GStr {
    let n = be - bs;
    if bs == 0 && be == s.byte_len() {
        return s.dup();
    }
    if n <= INLINE_MAX || s.is_inline() {
        return from_bytes_counted(&s.bytes()[bs..be], chars);
    }
    let o = s.obj();
    let root = if (*o).parent.is_null() { o } else { (*o).parent };
    let root_len = (*root).byte_len as usize;
    if n * 4 < root_len && root_len - n > SHARE_WASTE_LIMIT {
        return from_bytes_counted(&s.bytes()[bs..be], chars);
    }
    let v = alloc::alloc(HEADER) as *mut StrObj;
    (*v).rc = 1;
    (*v).byte_len = n as u64;
    (*v).char_len = chars as u64;
    (*v).data = (*o).data.add(bs);
    (*v).parent = root;
    (*v).cap = 0;
    (*v).index = ptr::null_mut();
    (*v).cur_char = 0;
    (*v).cur_byte = 0;
    crate::rc_inc(&mut (*root).rc);
    GStr { w0: v as u64, w1: HEAP_BIT | n as u64 }
}

/// `s.slice(start:, end:)`: panics (R0003) out of range.
#[no_mangle]
pub unsafe extern "C" fn glass_rt_str_slice(s: GStr, start: i64, end: i64, site: *const Site) -> GStr {
    // The hot case: up to 15 characters of a big string, at or after where the last slice
    // of it ended (`src.slice(start: i, end: i + 1)` in a loop). The cursor (see
    // `byte_offset`) is left at the slice's end, so the next one starts there.
    if !s.is_inline() && !crate::mt() {
        let o = s.obj();
        let (a, e) = (start as u64, end as u64);
        if a <= e && e <= (*o).char_len && e - a <= INLINE_MAX as u64 {
            let p = (*o).data;
            let ascii = (*o).char_len == (*o).byte_len;
            let cc = (*o).cur_char;
            let bs = if ascii {
                Some(a as usize)
            } else if a >= cc && a - cc < STRIDE as u64 {
                Some(walk(p, (*o).cur_byte as usize, (a - cc) as usize))
            } else {
                None
            };
            if let Some(bs) = bs {
                let k = (e - a) as usize;
                let be = if ascii { e as usize } else { walk(p, bs, k) };
                let n = be - bs;
                if n <= INLINE_MAX {
                    if !ascii {
                        (*o).cur_char = e;
                        (*o).cur_byte = be as u64;
                    }
                    let (w0, w1) = load_small(p.add(bs), n);
                    return GStr { w0, w1: w1 | ((if n == k { 0 } else { 0x40 }) | n as u64) << 56 };
                }
            }
        }
    }
    let n = s.char_len() as i64;
    if start < 0 || end > n || start > end {
        slice_out_of_range(start, end, n, site);
    }
    let (a, e) = (start as usize, end as usize);
    if s.is_ascii() {
        return sub(&s, a, e, e - a);
    }
    let bs = s.byte_offset(a);
    let be = if e - a < STRIDE { advance(s.bytes(), bs, e - a) } else { s.byte_offset(e) };
    sub(&s, bs, be, e - a)
}

/// Structural `==` on strings.
#[no_mangle]
pub extern "C" fn glass_rt_str_eq(a: GStr, b: GStr) -> bool {
    if a.w0 == b.w0 && a.w1 == b.w1 {
        return true;
    }
    if a.is_inline() && b.is_inline() {
        return false;
    }
    bytes_eq(a.bytes(), b.bytes())
}

/// `a == b`, without a `memcmp` call up to 32 bytes (map keys, words, short lines).
#[inline]
pub fn bytes_eq(a: &[u8], b: &[u8]) -> bool {
    let n = a.len();
    if n != b.len() {
        return false;
    }
    if (8..=32).contains(&n) {
        unsafe {
            let (p, q) = (a.as_ptr(), b.as_ptr());
            let w = |o: usize| ptr::read_unaligned(p.add(o) as *const u64) ^ ptr::read_unaligned(q.add(o) as *const u64);
            // Overlapping words cover every byte: [0, 8) and [n - 8, n), then the middle.
            let mut d = w(0) | w(n - 8);
            if n > 16 {
                d |= w(8) | w(n - 16);
            }
            return d == 0;
        }
    }
    a == b
}

/// Byte-wise (code point) ordering: -1, 0, 1.
#[no_mangle]
pub extern "C" fn glass_rt_str_cmp(a: GStr, b: GStr) -> i32 {
    match a.bytes().cmp(b.bytes()) {
        std::cmp::Ordering::Less => -1,
        std::cmp::Ordering::Equal => 0,
        std::cmp::Ordering::Greater => 1,
    }
}

#[inline]
pub fn fmix(mut h: u64) -> u64 {
    h ^= h >> 33;
    h = h.wrapping_mul(0xff51afd7ed558ccd);
    h ^= h >> 33;
    h = h.wrapping_mul(0xc4ceb9fe1a85ec53);
    h ^= h >> 33;
    h
}

/// The 128-bit product of `a` and `b`, folded to 64 bits: every input bit reaches every
/// output bit, low ones included (the map index uses the low bits).
#[inline(always)]
fn fold_mul(a: u64, b: u64) -> u64 {
    let p = (a as u128) * (b as u128);
    (p as u64) ^ ((p >> 64) as u64)
}

/// A fast 64-bit hash of bytes, in the style of foldhash: up to 16 bytes take two
/// multiplications. Iteration order never depends on it (maps keep insertion order).
#[inline]
pub fn hash_bytes(b: &[u8]) -> u64 {
    const K0: u64 = 0x243F_6A88_85A3_08D3;
    const K1: u64 = 0x1319_8A2E_0370_7344;
    const K2: u64 = 0xA409_3822_299F_31D0;
    const K3: u64 = 0x082E_FA98_EC4E_6C89;
    let n = b.len();
    let p = b.as_ptr();
    let r64 = |o: usize| unsafe { ptr::read_unaligned(p.add(o) as *const u64) };
    let r32 = |o: usize| unsafe { ptr::read_unaligned(p.add(o) as *const u32) as u64 };
    let (lo, hi, mut h) = if n <= 16 {
        let (lo, hi) = if n >= 8 {
            (r64(0), r64(n - 8))
        } else if n >= 4 {
            (r32(0), r32(n - 4))
        } else if n > 0 {
            // First, middle and last bytes cover lengths 1 to 3.
            (b[0] as u64 | (b[n / 2] as u64) << 8 | (b[n - 1] as u64) << 16, 0)
        } else {
            (0, 0)
        };
        (lo, hi, K0)
    } else {
        let mut h = K0;
        let mut o = 0;
        while o + 16 < n {
            h = fold_mul(r64(o) ^ K1, r64(o + 8) ^ h);
            o += 16;
        }
        (r64(n - 16), r64(n - 8), h)
    };
    h = fold_mul(lo ^ K1 ^ h, hi ^ K2 ^ n as u64);
    fold_mul(h, K3)
}

#[no_mangle]
pub extern "C" fn glass_rt_str_hash(s: GStr) -> u64 {
    hash_bytes(s.bytes())
}

#[no_mangle]
pub extern "C" fn glass_rt_int_hash(v: i64) -> u64 {
    fmix(v as u64)
}

/// A list of strings from Rust strings (for `split`, `lines`, ...).
pub unsafe fn list_of_strs<'a>(items: impl ExactSizeIterator<Item = GStr> + 'a) -> *mut ListObj {
    let n = items.len();
    let l = list::alloc_list(n, 16);
    let data = list::data(l) as *mut GStr;
    for (i, s) in items.enumerate() {
        data.add(i).write(s);
    }
    (*l).len = n as i64;
    l
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inline_and_heap_round_trip() {
        for text in ["", "a", "héllo", "exactly15bytes!", "sixteen bytes!!!", "a much longer string with ünïcode"] {
            let s = from_str(text);
            assert_eq!(s.as_str(), text);
            assert_eq!(s.char_len(), text.chars().count());
            assert_eq!(s.is_inline(), text.len() <= 15);
            unsafe { s.release() };
        }
    }

    #[test]
    fn concat_appends_in_place_when_unique() {
        unsafe {
            let mut s = from_str("");
            for i in 0..100 {
                s = glass_rt_str_concat(s, from_str(&format!("{i},")));
            }
            let expect: String = (0..100).map(|i| format!("{i},")).collect();
            assert_eq!(s.as_str(), expect);
            assert_eq!(s.char_len(), expect.len());
            s.release();
        }
    }

    #[test]
    fn slices_of_non_ascii() {
        unsafe {
            let text: String = (0..300).map(|i| if i % 3 == 0 { 'é' } else { 'x' }).collect();
            let s = from_str(&text);
            let chars: Vec<char> = text.chars().collect();
            for (a, b) in [(0, 1), (5, 70), (64, 128), (100, 299), (299, 300), (0, 300)] {
                let t = glass_rt_str_slice(s, a, b, ptr::null());
                let want: String = chars[a as usize..b as usize].iter().collect();
                assert_eq!(t.as_str(), want);
                assert_eq!(t.char_len(), (b - a) as usize);
                t.release();
            }
            s.release();
        }
    }

    /// Generated code reads these fields directly (`str_slice` in glass_codegen's
    /// helpers.rs, and heap string literals in emit.rs).
    #[test]
    fn str_obj_layout_matches_generated_code() {
        use std::mem::offset_of;
        assert_eq!(offset_of!(StrObj, byte_len), 8);
        assert_eq!(offset_of!(StrObj, char_len), 16);
        assert_eq!(offset_of!(StrObj, data), 24);
        assert_eq!(offset_of!(StrObj, cur_char), 56);
        assert_eq!(offset_of!(StrObj, cur_byte), 64);
        assert_eq!(HEADER, 72);
    }

    #[test]
    fn short_slices_walk_with_the_cursor() {
        unsafe {
            // Sequential, repeated, backward and far slices of 1..=5 characters, mixing
            // 1- to 4-byte characters, checked against `str` slicing.
            let text: String = (0..2000).map(|i| ['a', 'é', '中', '😀', 'z'][(i * 7 + i / 5) % 5]).collect();
            let s = from_str(&text);
            let chars: Vec<char> = text.chars().collect();
            let mut starts: Vec<usize> = (0..400).collect();
            starts.extend([1999, 3, 3, 900, 899, 64, 0, 1500, 1501, 1437]);
            for a in starts {
                for k in 0..=5 {
                    let b = (a + k).min(chars.len());
                    let t = glass_rt_str_slice(s, a as i64, b as i64, ptr::null());
                    let want: String = chars[a..b].iter().collect();
                    assert_eq!(t.as_str(), want, "slice({a}, {b})");
                    assert_eq!(t.char_len(), b - a);
                    assert_eq!(t.is_ascii(), want.is_ascii());
                    t.release();
                }
            }
            s.release();
        }
    }

    #[test]
    fn bytes_eq_matches_slices() {
        let base: Vec<u8> = (0..40).collect();
        for n in 0..=40 {
            assert!(bytes_eq(&base[..n], &base[..n]));
            for i in 0..n {
                let mut other = base[..n].to_vec();
                other[i] ^= 1;
                assert!(!bytes_eq(&base[..n], &other), "n = {n}, i = {i}");
            }
            if n > 0 {
                assert!(!bytes_eq(&base[..n], &base[..n - 1]));
            }
        }
    }

    #[test]
    fn small_loads_match_the_bytes() {
        let src: Vec<u8> = (1..=15).collect();
        for n in 0..=15 {
            let (w0, w1) = unsafe { load_small(src.as_ptr(), n) };
            let mut got = [0u8; 16];
            got[..8].copy_from_slice(&w0.to_le_bytes());
            got[8..].copy_from_slice(&w1.to_le_bytes());
            let mut want = [0u8; 16];
            want[..n].copy_from_slice(&src[..n]);
            assert_eq!(got, want, "n = {n}");
        }
    }
}
