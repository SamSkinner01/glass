//! Glass `Bytes` (STDLIB.md "impl Bytes"): an immutable byte string with copy-on-write
//! `push` and a unique-buffer fast path for `+`.

use crate::panic::{Panic, RtResult};
use crate::str::GlassStr;
use std::rc::Rc;

/// Glass `Bytes`. Cloning is O(1).
#[derive(Clone, Default, PartialEq, Eq, Hash)]
pub struct GlassBytes {
    buf: Rc<Vec<u8>>,
}

fn check_byte(v: i64, what: &str) -> RtResult<u8> {
    u8::try_from(v).map_err(|_| Panic::invalid_arg(format!("{what}: {v} is outside 0..=255")))
}

impl GlassBytes {
    pub fn new() -> GlassBytes {
        GlassBytes::default()
    }

    /// Takes ownership of `v` without copying.
    pub fn from_vec(v: Vec<u8>) -> GlassBytes {
        GlassBytes { buf: Rc::new(v) }
    }

    /// `Bytes.from(list)`. Panics (R0013) on a value outside 0..=255.
    pub fn from_list(list: &[i64]) -> RtResult<GlassBytes> {
        let v = list.iter().map(|&x| check_byte(x, "Bytes.from")).collect::<RtResult<Vec<u8>>>()?;
        Ok(GlassBytes::from_vec(v))
    }

    pub fn as_slice(&self) -> &[u8] {
        &self.buf
    }

    /// The bytes as a `Vec`, without copying when this is the only reference.
    pub fn into_vec(self) -> Vec<u8> {
        Rc::try_unwrap(self.buf).unwrap_or_else(|rc| (*rc).clone())
    }

    /// `b.len()`.
    pub fn len(&self) -> i64 {
        self.buf.len() as i64
    }

    /// `b.is_empty()`.
    pub fn is_empty(&self) -> bool {
        self.buf.is_empty()
    }

    /// `b.get(i)`: `None` out of range.
    pub fn get(&self, i: i64) -> Option<i64> {
        usize::try_from(i).ok().and_then(|i| self.buf.get(i)).map(|&b| b as i64)
    }

    /// `b[i]`: panics (R0003) out of range.
    pub fn index(&self, i: i64) -> RtResult<i64> {
        self.get(i).ok_or_else(|| {
            Panic::index(format!("index {i} is out of range for Bytes of length {}", self.buf.len()))
        })
    }

    /// `b.slice(start:, end:)`: end excluded; panics (R0003) out of range or when
    /// `start > end`.
    pub fn slice(&self, start: i64, end: i64) -> RtResult<GlassBytes> {
        let n = self.buf.len() as i64;
        if start < 0 || end > n || start > end {
            return Err(Panic::index(format!(
                "slice(start: {start}, end: {end}) is out of range for Bytes of length {n}"
            )));
        }
        if start == 0 && end == n {
            return Ok(self.clone());
        }
        Ok(GlassBytes::from_vec(self.buf[start as usize..end as usize].to_vec()))
    }

    /// `b.to_list()`.
    pub fn to_list(&self) -> Vec<i64> {
        self.buf.iter().map(|&b| b as i64).collect()
    }

    /// `b.decode_utf8()`: `None` if the bytes aren't valid UTF-8.
    pub fn decode_utf8(&self) -> Option<GlassStr> {
        std::str::from_utf8(&self.buf).ok().map(GlassStr::from)
    }

    /// `b.push(byte)` on a `var` place. Panics (R0013) outside 0..=255. Copies the buffer
    /// first only if it is shared.
    pub fn push(&mut self, byte: i64) -> RtResult<()> {
        let b = check_byte(byte, "push")?;
        Rc::make_mut(&mut self.buf).push(b);
        Ok(())
    }

    /// `b[i] = byte` on a `var` place. Panics (R0003) out of range and (R0013) outside
    /// 0..=255. Copies the buffer first only if it is shared.
    pub fn set(&mut self, i: i64, byte: i64) -> RtResult<()> {
        let n = self.buf.len();
        if i < 0 || i as usize >= n {
            return Err(Panic::index(format!("index {i} is out of range for Bytes of length {n}")));
        }
        let b = check_byte(byte, &format!("b[{i}] = {byte}"))?;
        Rc::make_mut(&mut self.buf)[i as usize] = b;
        Ok(())
    }

    /// `a + b`. Takes `self` by value so a uniquely held left side is extended in place.
    pub fn concat(mut self, other: &[u8]) -> GlassBytes {
        Rc::make_mut(&mut self.buf).extend_from_slice(other);
        self
    }
}

impl From<Vec<u8>> for GlassBytes {
    fn from(v: Vec<u8>) -> Self {
        GlassBytes::from_vec(v)
    }
}

impl std::fmt::Debug for GlassBytes {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Bytes{:?}", self.buf)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn from_list_checks_range() {
        let b = GlassBytes::from_list(&[0, 127, 255]).unwrap();
        assert_eq!(b.to_list(), vec![0, 127, 255]);
        assert_eq!(GlassBytes::from_list(&[256]).unwrap_err().code, "R0013");
        assert_eq!(GlassBytes::from_list(&[-1]).unwrap_err().code, "R0013");
    }

    #[test]
    fn get_index_slice() {
        let b = GlassBytes::from_vec(vec![1, 2, 3]);
        assert_eq!(b.get(1), Some(2));
        assert_eq!(b.get(3), None);
        assert_eq!(b.get(-1), None);
        assert_eq!(b.index(2).unwrap(), 3);
        assert_eq!(b.index(3).unwrap_err().code, "R0003");
        assert_eq!(b.slice(1, 3).unwrap().as_slice(), &[2, 3]);
        assert_eq!(b.slice(2, 1).unwrap_err().code, "R0003");
        assert_eq!(b.slice(0, 4).unwrap_err().code, "R0003");
        assert_eq!(b.len(), 3);
        assert!(!b.is_empty());
    }

    #[test]
    fn push_is_copy_on_write() {
        let a = GlassBytes::from_vec(vec![1]);
        let mut b = a.clone();
        b.push(2).unwrap();
        assert_eq!(a.as_slice(), &[1]);
        assert_eq!(b.as_slice(), &[1, 2]);
        assert_eq!(b.push(300).unwrap_err().code, "R0013");
        let c = b.concat(&[3, 4]);
        assert_eq!(c.as_slice(), &[1, 2, 3, 4]);
    }

    #[test]
    fn decode() {
        assert_eq!(GlassBytes::from_vec("é".as_bytes().to_vec()).decode_utf8().unwrap(), "é");
        assert!(GlassBytes::from_vec(vec![0xff]).decode_utf8().is_none());
    }
}
