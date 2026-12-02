//! `Bytes` in native code: a list of bytes, `{i64 rc, i64 len, i64 cap, u8 data[cap]}`
//! (the [`ListObj`] layout with 1-byte items), so growth and copy-on-write are the list's.
//! Errors and Show match the VM (`glass_runtime::bytes`).

use crate::list::{self, ListObj};
use crate::panic::{panic_with, Site};
use crate::show::Sb;
use crate::string::{self, hash_bytes, GStr};
use crate::TypeInfo;
use glass_runtime::{GlassBytes, Panic};
use std::ptr;

/// The item type of a byte list: one byte, nothing to count.
#[no_mangle]
pub static glass_rt_byte_info: TypeInfo =
    TypeInfo { size: 1, align: 1, kind: 0, dup: None, drop: None, eq: None, hash: None, cmp: None, show: None };

pub unsafe fn slice<'a>(b: *mut ListObj) -> &'a [u8] {
    std::slice::from_raw_parts(list::data(b), (*b).len as usize)
}

/// A new byte list holding `s`.
pub unsafe fn from_slice(s: &[u8]) -> *mut ListObj {
    let l = list::alloc_list(s.len(), 1);
    if !s.is_empty() {
        ptr::copy_nonoverlapping(s.as_ptr(), list::data(l), s.len());
        (*l).len = s.len() as i64;
    }
    l
}

fn raise(p: Panic, site: *const Site) -> ! {
    panic_with(p.code, p.message, Vec::new(), site)
}

/// `Bytes.from(list)`: panics (R0013) on an item outside 0..=255.
#[no_mangle]
pub unsafe extern "C" fn glass_rt_bytes_from_list(l: *mut ListObj, site: *const Site) -> *mut ListObj {
    let items = std::slice::from_raw_parts(list::data(l) as *const i64, (*l).len as usize);
    match GlassBytes::from_list(items) {
        Ok(b) => from_slice(b.as_slice()),
        Err(p) => raise(p, site),
    }
}

/// `s.bytes()`.
#[no_mangle]
pub unsafe extern "C" fn glass_rt_str_bytes(s: GStr) -> *mut ListObj {
    from_slice(s.bytes())
}

/// `b.to_list()`.
#[no_mangle]
pub unsafe extern "C" fn glass_rt_bytes_to_list(b: *mut ListObj) -> *mut ListObj {
    let s = slice(b);
    let l = list::alloc_list(s.len(), 8);
    let d = list::data(l) as *mut i64;
    for (i, x) in s.iter().enumerate() {
        *d.add(i) = *x as i64;
    }
    if !s.is_empty() {
        (*l).len = s.len() as i64;
    }
    l
}

/// `b[i]`: panics (R0003) out of range.
#[no_mangle]
pub unsafe extern "C" fn glass_rt_bytes_index(b: *mut ListObj, i: i64, site: *const Site) -> i64 {
    if i >= 0 && i < (*b).len {
        return *list::data(b).add(i as usize) as i64;
    }
    match GlassBytes::from_vec(slice(b).to_vec()).index(i) {
        Ok(v) => v,
        Err(p) => raise(p, site),
    }
}

/// `b.slice(start, end)`: panics (R0003) out of range.
#[no_mangle]
pub unsafe extern "C" fn glass_rt_bytes_slice(b: *mut ListObj, start: i64, end: i64, site: *const Site) -> *mut ListObj {
    let len = (*b).len;
    if start >= 0 && start <= end && end <= len {
        return from_slice(&slice(b)[start as usize..end as usize]);
    }
    match GlassBytes::from_vec(slice(b).to_vec()).slice(start, end) {
        Ok(s) => from_slice(s.as_slice()),
        Err(p) => raise(p, site),
    }
}

/// `b.decode_utf8()`: writes the string and returns true, or returns false.
#[no_mangle]
pub unsafe extern "C" fn glass_rt_bytes_decode_utf8(b: *mut ListObj, out: *mut GStr) -> bool {
    match std::str::from_utf8(slice(b)) {
        Ok(s) => {
            *out = string::from_str(s);
            true
        }
        Err(_) => false,
    }
}

/// Checks a byte value (R0013 outside 0..=255), like `GlassBytes::push`.
unsafe fn check_byte(byte: i64, site: *const Site) -> u8 {
    let mut probe = GlassBytes::new();
    match probe.push(byte) {
        Ok(()) => byte as u8,
        Err(p) => raise(p, site),
    }
}

/// `b.push(byte)` on a place: `*slot` is made unique first.
#[no_mangle]
pub unsafe extern "C" fn glass_rt_bytes_push(slot: *mut *mut ListObj, byte: i64, site: *const Site) {
    let v = if (0..=255).contains(&byte) { byte as u8 } else { check_byte(byte, site) };
    list::glass_rt_list_reserve(slot, 1, &glass_rt_byte_info);
    let l = *slot;
    *list::data(l).add((*l).len as usize) = v;
    (*l).len += 1;
}

/// `b[i] = byte` on a place: panics out of range (R0003) or outside 0..=255 (R0013).
#[no_mangle]
pub unsafe extern "C" fn glass_rt_bytes_set(slot: *mut *mut ListObj, i: i64, byte: i64, site: *const Site) {
    let len = (**slot).len;
    if i < 0 || i >= len || !(0..=255).contains(&byte) {
        let mut g = GlassBytes::from_vec(slice(*slot).to_vec());
        if let Err(p) = g.set(i, byte) {
            raise(p, site);
        }
    }
    list::glass_rt_list_unique(slot, &glass_rt_byte_info);
    *list::data(*slot).add(i as usize) = byte as u8;
}

/// `a + b` (both borrowed).
#[no_mangle]
pub unsafe extern "C" fn glass_rt_bytes_concat(a: *mut ListObj, b: *mut ListObj) -> *mut ListObj {
    let (x, y) = (slice(a), slice(b));
    let l = list::alloc_list(x.len() + y.len(), 1);
    if x.len() + y.len() > 0 {
        ptr::copy_nonoverlapping(x.as_ptr(), list::data(l), x.len());
        ptr::copy_nonoverlapping(y.as_ptr(), list::data(l).add(x.len()), y.len());
        (*l).len = (x.len() + y.len()) as i64;
    }
    l
}

#[no_mangle]
pub unsafe extern "C" fn glass_rt_bytes_eq(a: *mut ListObj, b: *mut ListObj) -> bool {
    slice(a) == slice(b)
}

#[no_mangle]
pub unsafe extern "C" fn glass_rt_bytes_hash(a: *mut ListObj) -> u64 {
    hash_bytes(slice(a))
}

#[no_mangle]
pub unsafe extern "C" fn glass_rt_bytes_cmp(a: *mut ListObj, b: *mut ListObj) -> i32 {
    slice(a).cmp(slice(b)) as i32
}

/// Show: `Bytes.from([1, 2, 3])`, as on the VM.
#[no_mangle]
pub unsafe extern "C" fn glass_rt_show_bytes(sb: *mut Sb, b: *mut ListObj) {
    let sb = &mut *sb;
    sb.push(b"Bytes.from([");
    for (i, x) in slice(b).iter().enumerate() {
        if i > 0 {
            sb.push(b", ");
        }
        sb.push(x.to_string().as_bytes());
    }
    sb.push(b"])");
}
