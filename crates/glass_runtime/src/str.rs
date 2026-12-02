//! Glass `String` (PROMPT.md §4.2, §9.1 item 7; STDLIB.md "String").
//!
//! # Representation
//!
//! A [`GlassStr`] is a *view* into a reference-counted UTF-8 buffer:
//!
//! * header: byte length, character count, and the character offset of the view inside its
//!   buffer. "All ASCII" is derived for free: a view is ASCII exactly when its byte length
//!   equals its character count (every non-ASCII character takes at least two bytes).
//! * `len()` is O(1). On ASCII views, character positions are byte positions.
//! * Non-ASCII buffers get a **sparse character index**, built lazily the first time a
//!   position past the first 64 characters is needed: entry `k` is the byte offset of buffer
//!   character `64 * k`. A lookup is one index read plus a walk of at most 63 characters, so
//!   `slice(start:, end:)` is O(1) amortized. The index lives in the buffer, so every view
//!   of the buffer shares it.
//! * **Slices share** their parent's buffer, except when the slice is much smaller than the
//!   buffer: a slice under 1/4 of the buffer's capacity that would leave more than
//!   [`SHARE_WASTE_LIMIT`] bytes unused is copied instead, so a small slice never keeps a
//!   large buffer alive.
//! * **Unique append**: [`GlassStr::push_str`] and [`GlassStr::concat`] append in place when
//!   the view holds the only reference to its buffer (`Rc::get_mut`), so `s = s + piece` in
//!   a loop is linear, as in CPython.
//!
//! # Conventions for the VM
//!
//! * Character positions and lengths are `i64` (Glass `Int`) in the public API.
//! * Operations that panic in Glass return [`RtResult`]; nothing here calls `panic!` for a
//!   Glass-level error.
//! * Arguments that are other strings are taken as `&str`; use [`GlassStr::as_str`].
//! * `GlassStr` is `!Send` (it uses `Rc`, per §4.12 non-atomic counts). Copy the text with
//!   [`GlassStr::as_str`] when a value must cross threads.

use crate::bytes::GlassBytes;
use crate::panic::{Panic, RtResult};
use std::cell::RefCell;
use std::cmp::Ordering;
use std::fmt;
use std::hash::{Hash, Hasher};
use std::rc::Rc;

/// One index entry per this many characters.
pub const INDEX_STRIDE: usize = 64;

/// A slice under 1/4 of its buffer is copied when sharing would leave more than this many
/// bytes of the buffer unused.
pub const SHARE_WASTE_LIMIT: usize = 64;

struct Buf {
    data: String,
    /// Sparse index over `data`: entry `k` is the byte offset of character `64 * k`. Covers a
    /// prefix of the buffer and is extended on demand. Empty until first needed.
    index: RefCell<Vec<usize>>,
}

impl Buf {
    fn new(data: String) -> Rc<Buf> {
        Rc::new(Buf { data, index: RefCell::new(Vec::new()) })
    }

    /// Byte offset of buffer character `p`. `p` must be at most the buffer's character count.
    fn byte_of_char(&self, p: usize) -> usize {
        let bytes = self.data.as_bytes();
        let mut idx = self.index.borrow_mut();
        if idx.is_empty() {
            idx.push(0);
        }
        let k = p / INDEX_STRIDE;
        while idx.len() <= k {
            let last = *idx.last().expect("index has an entry");
            idx.push(advance(bytes, last, INDEX_STRIDE));
        }
        advance(bytes, idx[k], p % INDEX_STRIDE)
    }
}

/// Number of characters in valid UTF-8: every byte that isn't a continuation byte.
#[inline]
/// How many parts `text.split(sep)` has, for a non-empty `sep`: one more than the number of
/// non-overlapping matches, found left to right as `split` finds them.
pub fn count_split_parts(text: &str, sep: &str) -> usize {
    debug_assert!(!sep.is_empty());
    match sep.as_bytes() {
        // One byte is one ASCII character; counting bytes is a simple vectorized loop.
        [b] => text.as_bytes().iter().filter(|&&c| c == *b).count() + 1,
        _ => text.matches(sep).count() + 1,
    }
}

pub(crate) fn count_chars(b: &[u8]) -> usize {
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

/// Walk `n` characters forward from byte offset `at`.
#[inline]
fn advance(bytes: &[u8], mut at: usize, n: usize) -> usize {
    for _ in 0..n {
        at += utf8_width(bytes[at]);
    }
    at
}

/// An immutable Glass string. Cloning is O(1) (a reference-count increment).
#[derive(Clone)]
pub struct GlassStr {
    buf: Rc<Buf>,
    /// Byte offset of the view in the buffer.
    start: usize,
    /// Byte length of the view.
    len: usize,
    /// Character count of the view.
    chars: usize,
    /// Character offset of the view in the buffer (for the shared index).
    char_off: usize,
}

impl GlassStr {
    /// The empty string.
    pub fn new() -> GlassStr {
        GlassStr::from_string(String::new())
    }

    /// Takes ownership of `s` without copying it. Counts its characters (O(n), once).
    pub fn from_string(s: String) -> GlassStr {
        let chars = count_chars(s.as_bytes());
        GlassStr::from_counted(s, chars)
    }

    fn from_counted(s: String, chars: usize) -> GlassStr {
        let len = s.len();
        GlassStr { buf: Buf::new(s), start: 0, len, chars, char_off: 0 }
    }

    /// Validates UTF-8 (`Bytes.decode_utf8`, `fs.read_text`). `None` if invalid.
    pub fn from_utf8(bytes: Vec<u8>) -> Option<GlassStr> {
        String::from_utf8(bytes).ok().map(GlassStr::from_string)
    }

    /// A one-character string.
    pub fn from_char(c: char) -> GlassStr {
        GlassStr::from_counted(c.to_string(), 1)
    }

    /// The text of this view.
    #[inline]
    pub fn as_str(&self) -> &str {
        &self.buf.data[self.start..self.start + self.len]
    }

    #[inline]
    pub fn as_bytes(&self) -> &[u8] {
        self.as_str().as_bytes()
    }

    /// Copies the text out (for crossing threads or building a Rust `String`).
    pub fn to_string_lossless(&self) -> String {
        self.as_str().to_owned()
    }

    /// `s.len()`: the number of characters. O(1).
    #[inline]
    pub fn len(&self) -> i64 {
        self.chars as i64
    }

    /// The number of characters as `usize`.
    #[inline]
    pub fn char_count(&self) -> usize {
        self.chars
    }

    /// The number of UTF-8 bytes.
    #[inline]
    pub fn byte_len(&self) -> usize {
        self.len
    }

    /// `s.is_empty()`.
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// True when every character is ASCII (then positions are byte offsets).
    #[inline]
    pub fn is_ascii(&self) -> bool {
        self.len == self.chars
    }

    /// True when both strings are views of the same buffer (for tests and diagnostics).
    pub fn shares_buffer_with(&self, other: &GlassStr) -> bool {
        Rc::ptr_eq(&self.buf, &other.buf)
    }

    /// Byte offset (within this view) of character `i`, for `0 <= i <= len`.
    pub fn byte_offset(&self, i: usize) -> usize {
        debug_assert!(i <= self.chars);
        if self.is_ascii() {
            return i;
        }
        if i == self.chars {
            return self.len;
        }
        if i < INDEX_STRIDE {
            return advance(self.as_bytes(), 0, i);
        }
        self.buf.byte_of_char(self.char_off + i) - self.start
    }

    /// Character position of byte offset `b` within this view. `b` must be a character
    /// boundary. O(b) for non-ASCII text.
    pub fn char_position(&self, b: usize) -> usize {
        if self.is_ascii() {
            b
        } else {
            count_chars(&self.as_bytes()[..b])
        }
    }

    /// A substring of this view: bytes `bs..be` (relative to the view), holding `chars`
    /// characters and starting at view character `cs`. Shares or copies per the policy in
    /// the module docs.
    fn sub(&self, bs: usize, be: usize, chars: usize, cs: usize) -> GlassStr {
        let len = be - bs;
        if len == self.len {
            return self.clone();
        }
        if len == 0 {
            return GlassStr::new();
        }
        let cap = self.buf.data.capacity().max(self.buf.data.len());
        if len * 4 < cap && cap - len > SHARE_WASTE_LIMIT {
            return GlassStr::from_counted(self.as_str()[bs..be].to_owned(), chars);
        }
        GlassStr {
            buf: self.buf.clone(),
            start: self.start + bs,
            len,
            chars,
            char_off: self.char_off + cs,
        }
    }

    // ---- building ----

    /// Appends in place. When this view holds the only reference to its buffer, the bytes
    /// are pushed onto the buffer (amortized O(len(other))); otherwise the text is copied
    /// into a new buffer, which then is unique, so the next append is in place.
    pub fn push_str(&mut self, other: &str) {
        if other.is_empty() {
            return;
        }
        let ochars = count_chars(other.as_bytes());
        if let Some(buf) = Rc::get_mut(&mut self.buf) {
            let end = self.start + self.len;
            buf.data.truncate(end);
            let idx = buf.index.get_mut();
            if self.start > 0 {
                buf.data.drain(..self.start);
                idx.clear();
                self.start = 0;
                self.char_off = 0;
            } else {
                while idx.last().is_some_and(|&b| b > end) {
                    idx.pop();
                }
            }
            buf.data.push_str(other);
            self.len += other.len();
            self.chars += ochars;
            return;
        }
        let mut s = String::with_capacity(self.len + other.len());
        s.push_str(self.as_str());
        s.push_str(other);
        *self = GlassStr::from_counted(s, self.chars + ochars);
    }

    /// `s + t`. Takes `self` by value so a uniquely held left side is extended in place.
    pub fn concat(mut self, other: &str) -> GlassStr {
        self.push_str(other);
        self
    }

    /// `parts.join(sep)` for a `List[String]`, with one exact-size allocation.
    pub fn join(parts: &[GlassStr], sep: &str) -> GlassStr {
        if parts.is_empty() {
            return GlassStr::new();
        }
        let sep_chars = count_chars(sep.as_bytes());
        let n = parts.len();
        let bytes: usize = parts.iter().map(|p| p.len).sum::<usize>() + sep.len() * (n - 1);
        let chars: usize = parts.iter().map(|p| p.chars).sum::<usize>() + sep_chars * (n - 1);
        let mut s = String::with_capacity(bytes);
        for (i, p) in parts.iter().enumerate() {
            if i > 0 {
                s.push_str(sep);
            }
            s.push_str(p.as_str());
        }
        GlassStr::from_counted(s, chars)
    }

    // ---- STDLIB.md: impl String ----

    /// `s.chars()`.
    pub fn chars(&self) -> Vec<char> {
        self.as_str().chars().collect()
    }

    /// `s.bytes()`: the UTF-8 encoding.
    pub fn bytes(&self) -> GlassBytes {
        GlassBytes::from_vec(self.as_bytes().to_vec())
    }

    /// `s.slice(start:, end:)`: characters `start..end`, end excluded. Panics (R0003) when
    /// `start < 0`, `end > len` or `start > end`. O(1) amortized.
    pub fn slice(&self, start: i64, end: i64) -> RtResult<GlassStr> {
        let n = self.chars as i64;
        if start < 0 || end > n || start > end {
            return Err(Panic::index(format!(
                "slice(start: {start}, end: {end}) is out of range for a String of length {n}"
            )));
        }
        let (s, e) = (start as usize, end as usize);
        let bs = self.byte_offset(s);
        let be = if e - s < INDEX_STRIDE { advance(self.as_bytes(), bs, e - s) } else { self.byte_offset(e) };
        Ok(self.sub(bs, be, e - s, s))
    }

    /// `s.contains(part)`. Every string contains `""`.
    pub fn contains(&self, part: &str) -> bool {
        self.as_str().contains(part)
    }

    /// `s.starts_with(prefix)`.
    pub fn starts_with(&self, prefix: &str) -> bool {
        self.as_str().starts_with(prefix)
    }

    /// `s.ends_with(suffix)`.
    pub fn ends_with(&self, suffix: &str) -> bool {
        self.as_str().ends_with(suffix)
    }

    /// `s.index_of(part)`: the character position of the first occurrence. `""` is found
    /// at 0.
    pub fn index_of(&self, part: &str) -> Option<i64> {
        self.as_str().find(part).map(|b| self.char_position(b) as i64)
    }

    /// `s.split(sep)`. `"".split(",")` is `[""]`, and `"a,".split(",")` is `["a", ""]`
    /// (Python, Rust and JS agree). An empty `sep` splits into single characters, as in JS:
    /// `"abc".split("")` is `["a", "b", "c"]`, and `"".split("")` is `[]`.
    pub fn split(&self, sep: &str) -> Vec<GlassStr> {
        if sep.is_empty() {
            return self.char_strings();
        }
        let ascii = self.is_ascii();
        let bytes = self.as_bytes();
        let sep_chars = count_chars(sep.as_bytes());
        let mut out = Vec::new();
        let (mut last, mut last_c) = (0usize, 0usize);
        for (b, _) in self.as_str().match_indices(sep) {
            let pc = if ascii { b - last } else { count_chars(&bytes[last..b]) };
            out.push(self.sub(last, b, pc, last_c));
            last_c += pc + sep_chars;
            last = b + sep.len();
        }
        out.push(self.sub(last, self.len, self.chars - last_c, last_c));
        out
    }

    /// `self.split(sep).len()`, without building the parts.
    pub fn split_count(&self, sep: &str) -> usize {
        if sep.is_empty() {
            return self.chars;
        }
        count_split_parts(self.as_str(), sep)
    }

    fn char_strings(&self) -> Vec<GlassStr> {
        let mut out = Vec::with_capacity(self.chars);
        for (ci, (b, c)) in self.as_str().char_indices().enumerate() {
            out.push(self.sub(b, b + c.len_utf8(), 1, ci));
        }
        out
    }

    /// `s.split_whitespace()`: the runs of non-whitespace characters (Unicode White_Space,
    /// as [`crate::chars::is_whitespace`]). Never yields empty strings.
    pub fn split_whitespace(&self) -> Vec<GlassStr> {
        let mut out = Vec::new();
        let mut word: Option<(usize, usize)> = None;
        let mut ci = 0usize;
        for (b, c) in self.as_str().char_indices() {
            if c.is_whitespace() {
                if let Some((wb, wc)) = word.take() {
                    out.push(self.sub(wb, b, ci - wc, wc));
                }
            } else if word.is_none() {
                word = Some((b, ci));
            }
            ci += 1;
        }
        if let Some((wb, wc)) = word {
            out.push(self.sub(wb, self.len, ci - wc, wc));
        }
        out
    }

    /// `s.lines()`: splits on `\n` and drops one trailing `\r` from each line. A final
    /// newline doesn't start another line: `"a\nb\n"` gives `["a", "b"]`, `""` gives `[]`,
    /// `"\n"` gives `[""]`.
    pub fn lines(&self) -> Vec<GlassStr> {
        let bytes = self.as_bytes();
        let ascii = self.is_ascii();
        let count = |r: &[u8]| if ascii { r.len() } else { count_chars(r) };
        let mut out = Vec::new();
        let (mut start, mut cstart) = (0usize, 0usize);
        while start < bytes.len() {
            let end = match bytes[start..].iter().position(|&c| c == b'\n') {
                Some(p) => start + p,
                None => bytes.len(),
            };
            let mut e = end;
            if e > start && bytes[e - 1] == b'\r' {
                e -= 1;
            }
            let line_chars = count(&bytes[start..e]);
            out.push(self.sub(start, e, line_chars, cstart));
            cstart += count(&bytes[start..end]) + 1;
            start = end + 1;
        }
        out
    }

    fn trimmed(&self, front: bool, back: bool) -> GlassStr {
        let s = self.as_str();
        let t = if front { s.trim_start() } else { s };
        let lead = s.len() - t.len();
        let u = if back { t.trim_end() } else { t };
        let trail = t.len() - u.len();
        if lead == 0 && trail == 0 {
            return self.clone();
        }
        let lead_c = self.char_position(lead);
        let trail_c = if self.is_ascii() { trail } else { count_chars(&t.as_bytes()[u.len()..]) };
        self.sub(lead, lead + u.len(), self.chars - lead_c - trail_c, lead_c)
    }

    /// `s.trim()`: removes leading and trailing Unicode whitespace.
    pub fn trim(&self) -> GlassStr {
        self.trimmed(true, true)
    }

    /// `s.trim_start()`.
    pub fn trim_start(&self) -> GlassStr {
        self.trimmed(true, false)
    }

    /// `s.trim_end()`.
    pub fn trim_end(&self) -> GlassStr {
        self.trimmed(false, true)
    }

    /// `s.to_upper()`: full Unicode case mapping, so `"ß"` becomes `"SS"` and the length
    /// can change.
    pub fn to_upper(&self) -> GlassStr {
        if self.is_ascii() {
            if !self.as_bytes().iter().any(u8::is_ascii_lowercase) {
                return self.clone();
            }
            return GlassStr::from_counted(self.as_str().to_ascii_uppercase(), self.chars);
        }
        GlassStr::from_string(self.as_str().to_uppercase())
    }

    /// `s.to_lower()`: full Unicode case mapping.
    pub fn to_lower(&self) -> GlassStr {
        if self.is_ascii() {
            if !self.as_bytes().iter().any(u8::is_ascii_uppercase) {
                return self.clone();
            }
            return GlassStr::from_counted(self.as_str().to_ascii_lowercase(), self.chars);
        }
        GlassStr::from_string(self.as_str().to_lowercase())
    }

    /// `s.replace(old:, new:)`: every non-overlapping occurrence, left to right. An empty
    /// `old` matches between every pair of characters and at both ends:
    /// `"ab".replace(old: "", new: "-")` is `"-a-b-"` (Python, Rust and JS agree).
    pub fn replace(&self, old: &str, new: &str) -> GlassStr {
        if !old.is_empty() && !self.as_str().contains(old) {
            return self.clone();
        }
        GlassStr::from_string(self.as_str().replace(old, new))
    }

    /// `s.repeat(times)`. Panics (R0013) on a negative count or a result too large to
    /// allocate.
    pub fn repeat(&self, times: i64) -> RtResult<GlassStr> {
        if times < 0 {
            return Err(Panic::invalid_arg(format!("repeat(times: {times}): times must not be negative")));
        }
        if times == 1 {
            return Ok(self.clone());
        }
        let total = (self.len as u128) * (times as u128);
        if total > isize::MAX as u128 / 2 {
            return Err(Panic::invalid_arg(format!(
                "repeat(times: {times}): the result would be {total} bytes, too large"
            )));
        }
        Ok(GlassStr::from_counted(self.as_str().repeat(times as usize), self.chars * times as usize))
    }

    fn pad(&self, width: i64, fill: char, left: bool) -> GlassStr {
        if width <= self.chars as i64 {
            return self.clone();
        }
        let n = width as usize - self.chars;
        let mut s = String::with_capacity(self.len + n * fill.len_utf8());
        if !left {
            s.push_str(self.as_str());
        }
        s.extend(std::iter::repeat_n(fill, n));
        if left {
            s.push_str(self.as_str());
        }
        GlassStr::from_counted(s, width as usize)
    }

    /// `s.pad_left(width, fill: ' ')`: prepends `fill` until the string is `width`
    /// characters long. Unchanged when it is already that long or longer (or `width` is
    /// negative).
    pub fn pad_left(&self, width: i64, fill: char) -> GlassStr {
        self.pad(width, fill, true)
    }

    /// `s.pad_right(width, fill: ' ')`.
    pub fn pad_right(&self, width: i64, fill: char) -> GlassStr {
        self.pad(width, fill, false)
    }

    /// `s.parse_int()`: see [`parse_int`].
    pub fn parse_int(&self) -> Option<i64> {
        parse_int(self.as_str())
    }

    /// `s.parse_float()`: see [`parse_float`].
    pub fn parse_float(&self) -> Option<f64> {
        parse_float(self.as_str())
    }
}

/// `String.parse_int`: an optional `+` or `-`, then one or more ASCII digits. No whitespace,
/// underscores, or radix prefixes. `None` on anything else, and on overflow; `"-9223372036854775808"`
/// is `Int.MIN`. Leading zeros are fine (`"007"` is 7).
pub fn parse_int(s: &str) -> Option<i64> {
    let b = s.as_bytes();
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

/// `String.parse_float`: an optional `+` or `-`, then digits with an optional fraction and
/// exponent: `1`, `-2.5`, `.5`, `5.`, `1e10`, `6.02E+23`. No whitespace, no `inf` or `nan`.
/// `None` when the value is out of range (it would round to infinity); values too small to
/// represent round to `0.0`. Correctly rounded.
pub fn parse_float(s: &str) -> Option<f64> {
    if s.is_empty() || !s.bytes().all(|c| c.is_ascii_digit() || matches!(c, b'+' | b'-' | b'.' | b'e' | b'E')) {
        return None;
    }
    let v: f64 = s.parse().ok()?;
    v.is_finite().then_some(v)
}

impl Default for GlassStr {
    fn default() -> Self {
        GlassStr::new()
    }
}

impl From<&str> for GlassStr {
    fn from(s: &str) -> Self {
        GlassStr::from_string(s.to_owned())
    }
}

impl From<String> for GlassStr {
    fn from(s: String) -> Self {
        GlassStr::from_string(s)
    }
}

impl From<char> for GlassStr {
    fn from(c: char) -> Self {
        GlassStr::from_char(c)
    }
}

impl AsRef<str> for GlassStr {
    fn as_ref(&self) -> &str {
        self.as_str()
    }
}

impl PartialEq for GlassStr {
    fn eq(&self, other: &Self) -> bool {
        self.as_bytes() == other.as_bytes()
    }
}
impl Eq for GlassStr {}

impl PartialEq<str> for GlassStr {
    fn eq(&self, other: &str) -> bool {
        self.as_str() == other
    }
}

impl PartialEq<&str> for GlassStr {
    fn eq(&self, other: &&str) -> bool {
        self.as_str() == *other
    }
}

/// Byte order of UTF-8, which is the same as code point order.
impl Ord for GlassStr {
    fn cmp(&self, other: &Self) -> Ordering {
        self.as_bytes().cmp(other.as_bytes())
    }
}
impl PartialOrd for GlassStr {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Hash for GlassStr {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.as_str().hash(state)
    }
}

/// Writes the text itself (top-level `Show`).
impl fmt::Display for GlassStr {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl fmt::Debug for GlassStr {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:?}", self.as_str())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn g(s: &str) -> GlassStr {
        GlassStr::from(s)
    }

    fn strs(v: &[GlassStr]) -> Vec<&str> {
        v.iter().map(|s| s.as_str()).collect()
    }

    #[test]
    fn header_counts_characters() {
        let s = g("héllo, 世界 🎉");
        assert_eq!(s.len(), 11);
        assert_eq!(s.byte_len(), "héllo, 世界 🎉".len());
        assert!(!s.is_ascii());
        assert!(g("plain").is_ascii());
        assert!(g("").is_empty());
        assert_eq!(g("").len(), 0);
    }

    #[test]
    fn slice_ascii_and_unicode() {
        let s = g("hello world");
        assert_eq!(s.slice(0, 5).unwrap(), "hello");
        assert_eq!(s.slice(6, 11).unwrap(), "world");
        assert_eq!(s.slice(3, 3).unwrap(), "");
        let u = g("aé世🎉b");
        assert_eq!(u.slice(1, 2).unwrap(), "é");
        assert_eq!(u.slice(2, 4).unwrap(), "世🎉");
        assert_eq!(u.slice(0, 5).unwrap(), "aé世🎉b");
        assert_eq!(u.slice(4, 5).unwrap(), "b");
    }

    #[test]
    fn slice_out_of_range_panics() {
        let s = g("abc");
        for (a, b) in [(-1, 2), (0, 4), (2, 1), (4, 4)] {
            let e = s.slice(a, b).unwrap_err();
            assert_eq!(e.code, "R0003");
            assert!(e.message.contains("length 3"), "{}", e.message);
        }
        assert_eq!(s.slice(3, 3).unwrap(), "");
    }

    #[test]
    fn sparse_index_matches_naive_positions() {
        // A long non-ASCII string; check every position against a naive walk.
        let text: String = (0..1000).map(|i| ['a', 'é', '世', '🎉'][i % 4]).collect();
        let s = g(&text);
        let naive: Vec<usize> = text.char_indices().map(|(b, _)| b).chain([text.len()]).collect();
        for i in (0..=1000).rev() {
            assert_eq!(s.byte_offset(i), naive[i], "position {i}");
        }
        for i in 0..1000 {
            let one = s.slice(i as i64, i as i64 + 1).unwrap();
            assert_eq!(one.as_str(), &text[naive[i]..naive[i + 1]]);
        }
        // Slices of slices use the shared index with their character offset.
        let mid = s.slice(300, 900).unwrap();
        assert!(mid.shares_buffer_with(&s));
        let inner = mid.slice(100, 500).unwrap();
        assert_eq!(inner.as_str(), &text[naive[400]..naive[800]]);
        assert_eq!(inner.len(), 400);
    }

    #[test]
    fn small_slices_of_big_buffers_copy() {
        let big = g(&"x".repeat(10_000));
        let small = big.slice(10, 20).unwrap();
        assert!(!small.shares_buffer_with(&big));
        let large = big.slice(0, 9_000).unwrap();
        assert!(large.shares_buffer_with(&big));
        // Small strings share: copying would save little.
        let tiny = g("hello world, this is short");
        assert!(tiny.slice(0, 5).unwrap().shares_buffer_with(&tiny));
    }

    #[test]
    fn unique_append_is_in_place() {
        let mut s = GlassStr::from("start");
        s.push_str("!");
        // The buffer object stays the same: appends go into it (its bytes may move when
        // the String doubles, which keeps the loop linear).
        let buf = Rc::as_ptr(&s.buf);
        for i in 0..10_000 {
            s = s.concat("é");
            assert_eq!(Rc::as_ptr(&s.buf), buf);
            assert_eq!(s.len(), 6 + i + 1);
        }
        assert_eq!(s.len(), 10_006);
        assert_eq!(s.slice(5, 7).unwrap(), "!é");
        assert_eq!(s.slice(10_005, 10_006).unwrap(), "é");
    }

    #[test]
    fn shared_append_copies_and_leaves_original() {
        let a = g("abc");
        let b = a.clone();
        let c = b.concat("def");
        assert_eq!(a, "abc");
        assert_eq!(c, "abcdef");
        assert!(!a.shares_buffer_with(&c));
    }

    #[test]
    fn append_to_unique_slice_drops_the_rest() {
        let parent = g("hello world, and more text here");
        let mut head = parent.slice(6, 11).unwrap(); // "world", shares
        assert!(head.shares_buffer_with(&parent));
        drop(parent);
        head.push_str("!");
        assert_eq!(head, "world!");
        assert_eq!(head.len(), 6);
        // Unicode after compaction keeps indexing right.
        let p2 = g(&"é".repeat(200));
        let mut tail = p2.slice(100, 200).unwrap();
        drop(p2);
        tail.push_str("x");
        assert_eq!(tail.len(), 101);
        assert_eq!(tail.slice(99, 101).unwrap(), "éx");
        assert_eq!(tail.slice(70, 72).unwrap(), "éé");
    }

    #[test]
    fn index_survives_append_after_use() {
        let mut s = g(&"é".repeat(130));
        assert_eq!(s.slice(128, 130).unwrap(), "éé"); // builds index to 128
        s.push_str(&"世".repeat(100));
        assert_eq!(s.slice(129, 131).unwrap(), "é世");
        assert_eq!(s.slice(229, 230).unwrap(), "世");
    }

    #[test]
    fn contains_starts_ends_index_of() {
        let s = g("naïve café");
        assert!(s.contains("café"));
        assert!(s.contains(""));
        assert!(s.starts_with("naï"));
        assert!(s.ends_with("fé"));
        assert_eq!(s.index_of("café"), Some(6));
        assert_eq!(s.index_of(""), Some(0));
        assert_eq!(s.index_of("tea"), None);
    }

    #[test]
    fn split_semantics() {
        assert_eq!(strs(&g("a,b,,c").split(",")), ["a", "b", "", "c"]);
        assert_eq!(strs(&g("").split(",")), [""]);
        assert_eq!(strs(&g("a,").split(",")), ["a", ""]);
        assert_eq!(strs(&g("abc").split("")), ["a", "b", "c"]);
        assert!(g("").split("").is_empty());
        assert_eq!(strs(&g("x::y::z").split("::")), ["x", "y", "z"]);
        let parts = g("é,世,🎉").split(",");
        assert_eq!(strs(&parts), ["é", "世", "🎉"]);
        assert_eq!(parts[2].len(), 1);
    }

    #[test]
    fn split_pieces_index_correctly() {
        // Pieces that share the buffer must carry the right char offset for the index.
        let text = format!("{},{}", "é".repeat(100), "世".repeat(100));
        let parts = g(&text).split(",");
        assert_eq!(parts[1].len(), 100);
        assert_eq!(parts[1].slice(70, 71).unwrap(), "世");
        assert_eq!(parts[0].slice(99, 100).unwrap(), "é");
    }

    #[test]
    fn split_whitespace_and_lines() {
        assert_eq!(strs(&g("  a \t b\n\nc  ").split_whitespace()), ["a", "b", "c"]);
        assert!(g("   ").split_whitespace().is_empty());
        assert_eq!(strs(&g("a\u{3000}b").split_whitespace()), ["a", "b"]);
        assert_eq!(strs(&g("a\nb\r\nc").lines()), ["a", "b", "c"]);
        assert_eq!(strs(&g("a\nb\n").lines()), ["a", "b"]);
        assert_eq!(strs(&g("\n").lines()), [""]);
        assert!(g("").lines().is_empty());
        assert_eq!(strs(&g("a\n\nb").lines()), ["a", "", "b"]);
        assert_eq!(strs(&g("a\r").lines()), ["a"]);
        let ls = g("é\n世界\n").lines();
        assert_eq!(ls[1].len(), 2);
    }

    #[test]
    fn trimming() {
        assert_eq!(g("  hi  ").trim(), "hi");
        assert_eq!(g("  hi  ").trim_start(), "hi  ");
        assert_eq!(g("  hi  ").trim_end(), "  hi");
        assert_eq!(g("\u{3000}é\u{3000}").trim(), "é");
        assert_eq!(g("\u{3000}é\u{3000}").trim().len(), 1);
        assert_eq!(g("   ").trim(), "");
    }

    #[test]
    fn case_mapping() {
        assert_eq!(g("Hello").to_upper(), "HELLO");
        assert_eq!(g("Hello").to_lower(), "hello");
        assert_eq!(g("straße").to_upper(), "STRASSE");
        assert_eq!(g("ÉCOLE").to_lower(), "école");
        assert_eq!(g("ÉCOLE").to_lower().len(), 5);
    }

    #[test]
    fn replace_and_repeat() {
        assert_eq!(g("a-b-c").replace("-", "+"), "a+b+c");
        assert_eq!(g("aaa").replace("aa", "b"), "ba");
        assert_eq!(g("ab").replace("", "-"), "-a-b-");
        assert_eq!(g("abc").replace("x", "y"), "abc");
        assert_eq!(g("ab").repeat(3).unwrap(), "ababab");
        assert_eq!(g("é").repeat(3).unwrap().len(), 3);
        assert_eq!(g("ab").repeat(0).unwrap(), "");
        assert_eq!(g("ab").repeat(-1).unwrap_err().code, "R0013");
        assert_eq!(g("ab").repeat(i64::MAX).unwrap_err().code, "R0013");
    }

    #[test]
    fn padding() {
        assert_eq!(g("7").pad_left(3, '0'), "007");
        assert_eq!(g("ab").pad_right(4, '.'), "ab..");
        assert_eq!(g("abcd").pad_left(2, ' '), "abcd");
        assert_eq!(g("é").pad_left(3, '·'), "··é");
        assert_eq!(g("é").pad_left(3, '·').len(), 3);
        assert_eq!(g("x").pad_left(-5, ' '), "x");
    }

    #[test]
    fn parse_int_rules() {
        assert_eq!(parse_int("42"), Some(42));
        assert_eq!(parse_int("-42"), Some(-42));
        assert_eq!(parse_int("+42"), Some(42));
        assert_eq!(parse_int("007"), Some(7));
        assert_eq!(parse_int("-0"), Some(0));
        assert_eq!(parse_int("9223372036854775807"), Some(i64::MAX));
        assert_eq!(parse_int("-9223372036854775808"), Some(i64::MIN));
        assert_eq!(parse_int("9223372036854775808"), None);
        assert_eq!(parse_int("-9223372036854775809"), None);
        for bad in ["", "+", "-", " 1", "1 ", "1_000", "0x10", "1.0", "١٢", "--1", "+-1"] {
            assert_eq!(parse_int(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn parse_float_rules() {
        assert_eq!(parse_float("1.5"), Some(1.5));
        assert_eq!(parse_float("-2"), Some(-2.0));
        assert_eq!(parse_float("+.5"), Some(0.5));
        assert_eq!(parse_float("5."), Some(5.0));
        assert_eq!(parse_float("6.02E+23"), Some(6.02e23));
        assert_eq!(parse_float("1e-400"), Some(0.0));
        assert_eq!(parse_float("0.1"), Some(0.1));
        for bad in ["", "1e400", "-1e400", "inf", "NaN", "infinity", " 1", "1 ", "1_0", "0x1", ".", "e5", "1e", "--1"] {
            assert_eq!(parse_float(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn chars_bytes_ordering_and_join() {
        assert_eq!(g("aé").chars(), vec!['a', 'é']);
        assert_eq!(g("aé").bytes().as_slice(), "aé".as_bytes());
        assert!(g("apple") < g("banana"));
        assert!(g("z") < g("é"));
        let parts = [g("a"), g("é"), g("c")];
        let j = GlassStr::join(&parts, ", ");
        assert_eq!(j, "a, é, c");
        assert_eq!(j.len(), 7);
        assert_eq!(GlassStr::join(&[], ","), "");
    }
}
