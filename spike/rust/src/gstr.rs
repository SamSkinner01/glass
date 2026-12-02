//! Glass `String` (PROMPT.md §4.2, §9.1 item 7).
//!
//! Representation: one reference-counted heap object holding an 8-byte header followed by
//! the UTF-8 bytes. The header packs the character count and the "all ASCII" flag; the byte
//! length comes from the fat pointer. A `GStr` value is 16 bytes, the same as a Go string
//! header. `len()` and ASCII `slice()` are O(1).
//!
//! MODEL GAPS (each makes the model slower or bigger than Glass, never faster):
//! - `Rc` carries a strong *and* a weak count (16 bytes); Glass needs one 8-byte count.
//! - Slices always copy. §9.1 lets a slice share its parent's buffer unless it is much
//!   smaller than the parent; every slice in the spike programs is tiny (k-mers, CSV fields,
//!   lines), so §9.1 would copy them too. The share path is therefore not modeled.
//! - Non-ASCII `slice` scans from the start instead of using the sparse 1-per-64-chars
//!   index. No spike program slices non-ASCII text.
//!
//! The `sso` cargo feature swaps in a small-string-optimized representation for a
//! sensitivity experiment; the main results never use it.

use crate::glist::GList;
use crate::hash::hash_bytes;
use crate::gmap::{GKey, KeyBytes};
use std::cell::RefCell;
use std::cmp::Ordering;
use std::fmt;
use std::rc::Rc;

const HDR: usize = 8;
const ASCII_BIT: u64 = 1 << 63;

#[cfg(not(feature = "sso"))]
#[derive(Clone)]
pub struct GStr {
    buf: Rc<[u8]>,
}

/// SENSITIVITY EXPERIMENT ONLY (cargo feature `sso`, not in §9.1): small-string optimization.
/// Strings of up to 22 bytes live inside the 24-byte value with no heap object and no count;
/// longer strings are the same heap object as above.
#[cfg(feature = "sso")]
#[derive(Clone)]
pub struct GStr(Repr);

#[cfg(feature = "sso")]
const INLINE_CAP: usize = 22;

#[cfg(feature = "sso")]
#[derive(Clone)]
enum Repr {
    /// `meta`: byte length in the low 5 bits, bit 7 = all ASCII. Unused bytes are zero.
    Inline { meta: u8, bytes: [u8; INLINE_CAP] },
    Heap(Rc<[u8]>),
}

#[cfg(feature = "sso")]
const _: () = assert!(std::mem::size_of::<GStr>() == 24);
#[cfg(not(feature = "sso"))]
const _: () = assert!(std::mem::size_of::<GStr>() == 16);

thread_local! {
    /// Scratch buffer for string interpolation: the runtime formats into it, then allocates
    /// the string object once at its exact size.
    static SCRATCH: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
}

impl GStr {
    /// Allocate a string object (one allocation) from bytes already known to be valid UTF-8.
    #[inline]
    fn alloc(bytes: &[u8], clen: usize, ascii: bool) -> GStr {
        #[cfg(feature = "sso")]
        if bytes.len() <= INLINE_CAP {
            let mut b = [0u8; INLINE_CAP];
            b[..bytes.len()].copy_from_slice(bytes);
            return GStr(Repr::Inline { meta: bytes.len() as u8 | if ascii { 0x80 } else { 0 }, bytes: b });
        }
        let total = HDR + bytes.len();
        let mut rc = Rc::<[u8]>::new_uninit_slice(total);
        let dst = Rc::get_mut(&mut rc).unwrap();
        let word = (clen as u64) | if ascii { ASCII_BIT } else { 0 };
        // SAFETY: we write all `total` bytes before `assume_init`.
        unsafe {
            let p = dst.as_mut_ptr() as *mut u8;
            std::ptr::copy_nonoverlapping(word.to_le_bytes().as_ptr(), p, HDR);
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), p.add(HDR), bytes.len());
            Self::from_heap(rc.assume_init())
        }
    }

    #[inline(always)]
    fn from_heap(buf: Rc<[u8]>) -> GStr {
        #[cfg(not(feature = "sso"))]
        return GStr { buf };
        #[cfg(feature = "sso")]
        return GStr(Repr::Heap(buf));
    }

    #[inline(always)]
    fn heap(&self) -> Option<&Rc<[u8]>> {
        #[cfg(not(feature = "sso"))]
        return Some(&self.buf);
        #[cfg(feature = "sso")]
        return match &self.0 {
            Repr::Heap(b) => Some(b),
            Repr::Inline { .. } => None,
        };
    }

    /// From a Rust `&str` (literals, interpolation results). Computes the header.
    pub fn from_str(s: &str) -> GStr {
        let b = s.as_bytes();
        if b.is_ascii() {
            Self::alloc(b, b.len(), true)
        } else {
            Self::alloc(b, s.chars().count(), false)
        }
    }

    /// `fs.read_text` / `Bytes.decode_utf8`: validate, count, allocate.
    pub fn from_utf8(b: &[u8]) -> Option<GStr> {
        std::str::from_utf8(b).ok().map(Self::from_str)
    }

    /// `fs.read_text(path)`: read the file straight into a new string object (one buffer),
    /// then validate UTF-8 and fill in the header.
    pub fn read_file(path: &str) -> std::io::Result<GStr> {
        use std::io::Read;
        let mut f = std::fs::File::open(path)?;
        let len = f.metadata()?.len() as usize;
        let mut rc = Rc::<[u8]>::new_uninit_slice(HDR + len);
        // SAFETY: zero-fill every byte before `assume_init`.
        let mut rc = unsafe {
            let dst = Rc::get_mut(&mut rc).unwrap();
            std::ptr::write_bytes(dst.as_mut_ptr() as *mut u8, 0, HDR + len);
            rc.assume_init()
        };
        let buf = Rc::get_mut(&mut rc).unwrap();
        f.read_exact(&mut buf[HDR..])?;
        let text = std::str::from_utf8(&buf[HDR..])
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
        let ascii = text.is_ascii();
        let clen = if ascii { len } else { text.chars().count() };
        let word = (clen as u64) | if ascii { ASCII_BIT } else { 0 };
        buf[..HDR].copy_from_slice(&word.to_le_bytes());
        Ok(Self::from_heap(rc))
    }

    /// Bytes cut out of an already-validated parent string. If the parent is ASCII, so is the
    /// piece and no scan is needed; otherwise count characters.
    #[inline]
    pub fn from_piece(b: &[u8], parent_ascii: bool) -> GStr {
        if parent_ascii {
            Self::alloc(b, b.len(), true)
        } else {
            // SAFETY: callers cut `b` at character boundaries of a valid UTF-8 parent.
            Self::from_str(unsafe { std::str::from_utf8_unchecked(b) })
        }
    }

    /// From bytes the caller has scanned: valid UTF-8 with a known character count.
    #[inline]
    pub fn from_scanned(b: &[u8], clen: usize) -> GStr {
        Self::alloc(b, clen, clen == b.len())
    }

    /// String interpolation `"...${x}..."`: format into scratch space, allocate once.
    pub fn format(args: fmt::Arguments) -> GStr {
        use std::io::Write;
        SCRATCH.with(|s| {
            let mut s = s.borrow_mut();
            s.clear();
            s.write_fmt(args).unwrap();
            // SAFETY: fmt output is UTF-8.
            Self::from_str(unsafe { std::str::from_utf8_unchecked(&s) })
        })
    }

    #[cfg(not(feature = "sso"))]
    #[inline(always)]
    fn word(&self) -> u64 {
        u64::from_le_bytes(self.buf[..HDR].try_into().unwrap())
    }

    /// Character count, O(1).
    #[cfg(not(feature = "sso"))]
    #[inline]
    pub fn len(&self) -> i64 {
        (self.word() & !ASCII_BIT) as i64
    }

    #[cfg(not(feature = "sso"))]
    #[inline]
    pub fn is_ascii(&self) -> bool {
        self.word() & ASCII_BIT != 0
    }

    #[cfg(not(feature = "sso"))]
    #[inline(always)]
    pub fn byte_len(&self) -> usize {
        self.buf.len() - HDR
    }

    #[cfg(not(feature = "sso"))]
    #[inline(always)]
    pub fn as_bytes(&self) -> &[u8] {
        &self.buf[HDR..]
    }

    #[cfg(feature = "sso")]
    #[inline]
    pub fn len(&self) -> i64 {
        match &self.0 {
            Repr::Inline { meta, bytes } => {
                let n = (meta & 0x1f) as usize;
                if meta & 0x80 != 0 {
                    n as i64
                } else {
                    bytes[..n].iter().filter(|&&c| (c as i8) >= -0x40).count() as i64
                }
            }
            Repr::Heap(b) => (u64::from_le_bytes(b[..HDR].try_into().unwrap()) & !ASCII_BIT) as i64,
        }
    }

    #[cfg(feature = "sso")]
    #[inline]
    pub fn is_ascii(&self) -> bool {
        match &self.0 {
            Repr::Inline { meta, .. } => meta & 0x80 != 0,
            Repr::Heap(b) => u64::from_le_bytes(b[..HDR].try_into().unwrap()) & ASCII_BIT != 0,
        }
    }

    #[cfg(feature = "sso")]
    #[inline(always)]
    pub fn byte_len(&self) -> usize {
        match &self.0 {
            Repr::Inline { meta, .. } => (meta & 0x1f) as usize,
            Repr::Heap(b) => b.len() - HDR,
        }
    }

    #[cfg(feature = "sso")]
    #[inline(always)]
    pub fn as_bytes(&self) -> &[u8] {
        match &self.0 {
            Repr::Inline { meta, bytes } => &bytes[..(meta & 0x1f) as usize],
            Repr::Heap(b) => &b[HDR..],
        }
    }

    #[inline]
    pub fn is_empty(&self) -> bool {
        self.byte_len() == 0
    }

    #[inline(always)]
    pub fn as_str(&self) -> &str {
        // SAFETY: every constructor guarantees valid UTF-8.
        unsafe { std::str::from_utf8_unchecked(self.as_bytes()) }
    }

    /// `s.slice(start: a, end: b)`, character indices, end excluded, panics out of range.
    #[inline]
    pub fn slice(&self, start: i64, end: i64) -> GStr {
        let n = self.len();
        if start < 0 || end < start || end > n {
            panic!("slice(start: {start}, end: {end}) out of range for a String of length {n}");
        }
        if start == 0 && end == n {
            return self.clone();
        }
        if self.is_ascii() {
            Self::alloc(&self.as_bytes()[start as usize..end as usize], (end - start) as usize, true)
        } else {
            // MODEL GAP: linear scan instead of the sparse character index.
            let s = self.as_str();
            let mut b0 = s.len();
            let mut b1 = s.len();
            for (ci, (bi, _)) in s.char_indices().enumerate() {
                if ci as i64 == start {
                    b0 = bi;
                }
                if ci as i64 == end {
                    b1 = bi;
                    break;
                }
            }
            Self::from_str(&s[b0..b1])
        }
    }

    pub fn starts_with(&self, prefix: &str) -> bool {
        self.as_bytes().starts_with(prefix.as_bytes())
    }

    /// `s.lines()`: splits on `\n`, drops a trailing `\r`. Each line is a new string.
    pub fn lines(&self) -> GList<GStr> {
        let ascii = self.is_ascii();
        let mut out = Vec::new();
        let bytes = self.as_bytes();
        let mut start = 0;
        while start < bytes.len() {
            let end = match bytes[start..].iter().position(|&c| c == b'\n') {
                Some(p) => start + p,
                None => bytes.len(),
            };
            let mut line = &bytes[start..end];
            if line.last() == Some(&b'\r') {
                line = &line[..line.len() - 1];
            }
            out.push(GStr::from_piece(line, ascii));
            start = end + 1;
        }
        GList::from_vec(out)
    }

    /// `parts.join(sep)` for a `List[String]`: one exact-size allocation.
    pub fn join(parts: &GList<GStr>, sep: &str) -> GStr {
        let n = parts.as_slice().len();
        let mut total = 0usize;
        let mut clen = 0usize;
        for p in parts.iter() {
            total += p.byte_len();
            clen += p.len() as usize;
        }
        if n > 1 {
            total += sep.len() * (n - 1);
            clen += sep.chars().count() * (n - 1);
        }
        let mut v = Vec::with_capacity(total);
        for (i, p) in parts.iter().enumerate() {
            if i > 0 {
                v.extend_from_slice(sep.as_bytes());
            }
            v.extend_from_slice(p.as_bytes());
        }
        Self::alloc(&v, clen, clen == total)
    }

    pub fn to_upper(&self) -> GStr {
        if self.is_ascii() {
            let v: Vec<u8> = self.as_bytes().iter().map(|c| c.to_ascii_uppercase()).collect();
            Self::alloc(&v, v.len(), true)
        } else {
            Self::from_str(&self.as_str().to_uppercase())
        }
    }

    /// `s.parse_int()`: optional sign and decimal digits; `None` on junk or overflow.
    pub fn parse_int(&self) -> Option<i64> {
        parse_int_bytes(self.as_bytes())
    }

    // ---- hooks used only by the Lean-style comparison in par_read.rs ----

    /// Address of this object's strong count. `RcInner` is `#[repr(C)]` with the strong
    /// count first and the weak count second, so the count sits 16 bytes before the data.
    /// `par_read` checks this at startup before relying on it.
    pub fn strong_count_ptr(&self) -> *mut usize {
        let b = self.heap().expect("Lean-style mode needs heap strings (build without `sso`)");
        unsafe { (Rc::as_ptr(b) as *const u8).sub(16) as *mut usize }
    }
    pub fn strong_count(&self) -> usize {
        Rc::strong_count(self.heap().expect("heap string"))
    }
}

pub fn parse_int_bytes(b: &[u8]) -> Option<i64> {
    let (neg, digits) = match b.first() {
        Some(b'-') => (true, &b[1..]),
        Some(b'+') => (false, &b[1..]),
        _ => (false, b),
    };
    if digits.is_empty() {
        return None;
    }
    let mut v: i64 = 0;
    for &c in digits {
        if !c.is_ascii_digit() {
            return None;
        }
        let d = (c - b'0') as i64;
        v = v.checked_mul(10)?;
        v = if neg { v.checked_sub(d)? } else { v.checked_add(d)? };
    }
    Some(v)
}

impl GKey for GStr {
    #[inline]
    fn ghash(&self) -> u64 {
        hash_bytes(self.as_bytes())
    }
    #[cfg(not(feature = "sso"))]
    #[inline]
    fn geq(&self, other: &Self) -> bool {
        self.buf.len() == other.buf.len() && self.as_bytes() == other.as_bytes()
    }
    #[cfg(feature = "sso")]
    #[inline]
    fn geq(&self, other: &Self) -> bool {
        match (&self.0, &other.0) {
            (Repr::Inline { meta: a, bytes: x }, Repr::Inline { meta: b, bytes: y }) => a == b && x == y,
            (Repr::Heap(x), Repr::Heap(y)) => x.len() == y.len() && x[HDR..] == y[HDR..],
            _ => false,
        }
    }
}

impl KeyBytes for GStr {
    #[inline(always)]
    fn key_bytes(&self) -> &[u8] {
        self.as_bytes()
    }
}

impl PartialEq for GStr {
    fn eq(&self, other: &Self) -> bool {
        self.geq(other)
    }
}
impl Eq for GStr {}

impl PartialOrd for GStr {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for GStr {
    fn cmp(&self, other: &Self) -> Ordering {
        self.as_bytes().cmp(other.as_bytes())
    }
}

impl fmt::Display for GStr {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl fmt::Debug for GStr {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:?}", self.as_str())
    }
}

/// `"...${x}..."`
#[macro_export]
macro_rules! gfmt {
    ($($t:tt)*) => { $crate::gstr::GStr::format(format_args!($($t)*)) };
}
