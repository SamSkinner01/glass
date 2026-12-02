//! String, Char and Float methods for native code. The semantics come from
//! `glass_runtime` (the VM uses the same functions), so both engines agree.

use crate::list::{self, ListObj};
use crate::panic::{panic_rt, Site};
use crate::string::{self, from_bytes_counted, from_str, list_of_strs, sub, GStr};
use glass_runtime::chars;
use glass_runtime::num::float;

fn count_chars(b: &[u8]) -> usize {
    b.iter().filter(|&&c| (c as i8) >= -0x40).count()
}

#[no_mangle]
pub extern "C" fn glass_rt_str_contains(s: GStr, part: GStr) -> bool {
    s.as_str().contains(part.as_str())
}

#[no_mangle]
pub extern "C" fn glass_rt_str_starts_with(s: GStr, part: GStr) -> bool {
    s.bytes().starts_with(part.bytes())
}

#[no_mangle]
pub extern "C" fn glass_rt_str_ends_with(s: GStr, part: GStr) -> bool {
    s.bytes().ends_with(part.bytes())
}

/// The character position of the first occurrence, or -1.
#[no_mangle]
pub extern "C" fn glass_rt_str_index_of(s: GStr, part: GStr) -> i64 {
    match s.as_str().find(part.as_str()) {
        Some(b) => {
            if s.is_ascii() {
                b as i64
            } else {
                count_chars(&s.bytes()[..b]) as i64
            }
        }
        None => -1,
    }
}

/// `s.split(sep)` (see `glass_runtime::str::GlassStr::split` for the edge cases).
#[no_mangle]
pub unsafe extern "C" fn glass_rt_str_split(s: GStr, sep: GStr) -> *mut ListObj {
    let text = s.as_str();
    let sp = sep.as_str();
    if sp.is_empty() {
        let parts: Vec<GStr> = text.char_indices().map(|(b, c)| sub(&s, b, b + c.len_utf8(), 1)).collect();
        return list_of_strs(parts.into_iter());
    }
    let ascii = s.is_ascii();
    let mut out = Vec::new();
    let mut last = 0usize;
    for (b, _) in text.match_indices(sp) {
        let chars = if ascii { b - last } else { count_chars(&s.bytes()[last..b]) };
        out.push(sub(&s, last, b, chars));
        last = b + sp.len();
    }
    let n = text.len();
    let chars = if ascii { n - last } else { count_chars(&s.bytes()[last..]) };
    out.push(sub(&s, last, n, chars));
    list_of_strs(out.into_iter())
}

/// `s.split(sep).len()`, without building the parts (`Intrinsic::StrSplitCount`).
#[no_mangle]
pub unsafe extern "C" fn glass_rt_str_split_count(s: GStr, sep: GStr) -> i64 {
    let sp = sep.as_str();
    if sp.is_empty() {
        return s.char_len() as i64;
    }
    glass_runtime::str::count_split_parts(s.as_str(), sp) as i64
}

/// `s.split_whitespace()`.
#[no_mangle]
pub unsafe extern "C" fn glass_rt_str_split_whitespace(s: GStr) -> *mut ListObj {
    let text = s.as_str();
    let mut out = Vec::new();
    let mut word: Option<(usize, usize)> = None;
    let mut ci = 0usize;
    for (b, c) in text.char_indices() {
        if c.is_whitespace() {
            if let Some((wb, wc)) = word.take() {
                out.push(sub(&s, wb, b, ci - wc));
            }
        } else if word.is_none() {
            word = Some((b, ci));
        }
        ci += 1;
    }
    if let Some((wb, wc)) = word {
        out.push(sub(&s, wb, text.len(), ci - wc));
    }
    list_of_strs(out.into_iter())
}

/// `s.lines()`.
#[no_mangle]
pub unsafe extern "C" fn glass_rt_str_lines(s: GStr) -> *mut ListObj {
    let bytes = s.bytes();
    let ascii = s.is_ascii();
    let count = |r: &[u8]| if ascii { r.len() } else { count_chars(r) };
    let mut out = Vec::new();
    let mut start = 0usize;
    while start < bytes.len() {
        let end = match bytes[start..].iter().position(|&c| c == b'\n') {
            Some(p) => start + p,
            None => bytes.len(),
        };
        let mut e = end;
        if e > start && bytes[e - 1] == b'\r' {
            e -= 1;
        }
        out.push(sub(&s, start, e, count(&bytes[start..e])));
        start = end + 1;
    }
    list_of_strs(out.into_iter())
}

/// `trim` (`which` 0), `trim_start` (1), `trim_end` (2).
#[no_mangle]
pub unsafe extern "C" fn glass_rt_str_trim(s: GStr, which: i32) -> GStr {
    let text = s.as_str();
    let t = if which != 2 { text.trim_start() } else { text };
    let lead = text.len() - t.len();
    let u = if which != 1 { t.trim_end() } else { t };
    let (a, b) = (lead, lead + u.len());
    let chars = if s.is_ascii() { b - a } else { count_chars(u.as_bytes()) };
    sub(&s, a, b, chars)
}

#[no_mangle]
pub unsafe extern "C" fn glass_rt_str_to_upper(s: GStr) -> GStr {
    if s.is_ascii() && !s.bytes().iter().any(u8::is_ascii_lowercase) {
        return s.dup();
    }
    from_str(&s.as_str().to_uppercase())
}

#[no_mangle]
pub unsafe extern "C" fn glass_rt_str_to_lower(s: GStr) -> GStr {
    if s.is_ascii() && !s.bytes().iter().any(u8::is_ascii_uppercase) {
        return s.dup();
    }
    from_str(&s.as_str().to_lowercase())
}

#[no_mangle]
pub unsafe extern "C" fn glass_rt_str_replace(s: GStr, old: GStr, new: GStr) -> GStr {
    let (o, n) = (old.as_str(), new.as_str());
    if !o.is_empty() && !s.as_str().contains(o) {
        return s.dup();
    }
    from_str(&s.as_str().replace(o, n))
}

#[no_mangle]
pub unsafe extern "C" fn glass_rt_str_repeat(s: GStr, times: i64, site: *const Site) -> GStr {
    let g = glass_runtime::GlassStr::from_string(s.as_str().to_string());
    match g.repeat(times) {
        Ok(r) => from_bytes_counted(r.as_bytes(), r.char_count()),
        Err(p) => panic_rt(p, site),
    }
}

/// `pad_left` (`left` true) and `pad_right`.
#[no_mangle]
pub unsafe extern "C" fn glass_rt_str_pad(s: GStr, width: i64, fill: u32, left: bool) -> GStr {
    let n = s.char_len() as i64;
    if width <= n {
        return s.dup();
    }
    let fill = char::from_u32(fill).unwrap_or(' ');
    let pad: String = std::iter::repeat_n(fill, (width - n) as usize).collect();
    let mut out = String::with_capacity(pad.len() + s.byte_len());
    if left {
        out.push_str(&pad);
        out.push_str(s.as_str());
    } else {
        out.push_str(s.as_str());
        out.push_str(&pad);
    }
    from_bytes_counted(out.as_bytes(), width as usize)
}

#[no_mangle]
pub unsafe extern "C" fn glass_rt_str_parse_int(s: GStr, out: *mut i64) -> bool {
    match glass_runtime::str::parse_int(s.as_str()) {
        Some(v) => {
            *out = v;
            true
        }
        None => false,
    }
}

#[no_mangle]
pub unsafe extern "C" fn glass_rt_str_parse_float(s: GStr, out: *mut f64) -> bool {
    match glass_runtime::str::parse_float(s.as_str()) {
        Some(v) => {
            *out = v;
            true
        }
        None => false,
    }
}

/// `s.chars()`: a `List[Char]`.
#[no_mangle]
pub unsafe extern "C" fn glass_rt_str_chars(s: GStr) -> *mut ListObj {
    let n = s.char_len();
    let l = list::alloc_list(n, 4);
    let p = list::data(l) as *mut u32;
    for (i, c) in s.as_str().chars().enumerate() {
        p.add(i).write(c as u32);
    }
    if n > 0 {
        (*l).len = n as i64;
    }
    l
}

/// `parts.join(sep)` on a `List[String]`.
#[no_mangle]
pub unsafe extern "C" fn glass_rt_str_join(l: *mut ListObj, sep: GStr) -> GStr {
    let n = (*l).len as usize;
    let p = list::data(l) as *const GStr;
    if n == 1 {
        return (*p).dup();
    }
    let mut out: Vec<u8> = Vec::new();
    let mut chars = 0usize;
    for i in 0..n {
        if i > 0 {
            out.extend_from_slice(sep.bytes());
            chars += sep.char_len();
        }
        let s = &*p.add(i);
        out.extend_from_slice(s.bytes());
        chars += s.char_len();
    }
    from_bytes_counted(&out, chars)
}

/// A one-character string.
#[no_mangle]
pub extern "C" fn glass_rt_str_from_char(c: u32) -> GStr {
    let ch = char::from_u32(c).unwrap_or('\u{FFFD}');
    let mut b = [0u8; 4];
    from_bytes_counted(ch.encode_utf8(&mut b).as_bytes(), 1)
}

/// `s.is_empty()`.
#[no_mangle]
pub extern "C" fn glass_rt_str_is_empty(s: GStr) -> bool {
    s.byte_len() == 0
}

// ---- Char ----

fn ch(c: u32) -> char {
    char::from_u32(c).unwrap_or('\u{FFFD}')
}

/// Char predicates: 0 digit, 1 alpha, 2 alphanumeric, 3 whitespace, 4 upper, 5 lower.
#[no_mangle]
pub extern "C" fn glass_rt_char_is(c: u32, which: i32) -> bool {
    let c = ch(c);
    match which {
        0 => chars::is_digit(c),
        1 => chars::is_alpha(c),
        2 => chars::is_alphanumeric(c),
        3 => chars::is_whitespace(c),
        4 => chars::is_upper(c),
        _ => chars::is_lower(c),
    }
}

#[no_mangle]
pub extern "C" fn glass_rt_char_to_upper(c: u32) -> u32 {
    chars::to_upper(ch(c)) as u32
}

#[no_mangle]
pub extern "C" fn glass_rt_char_to_lower(c: u32) -> u32 {
    chars::to_lower(ch(c)) as u32
}

/// The digit value, or -1.
#[no_mangle]
pub extern "C" fn glass_rt_char_to_digit(c: u32) -> i64 {
    chars::to_digit(ch(c)).unwrap_or(-1)
}

/// `Char.from_code(n)`: the char, or -1 when `n` isn't a scalar value.
#[no_mangle]
pub extern "C" fn glass_rt_char_from_code(n: i64) -> i64 {
    chars::from_code(n).map_or(-1, |c| c as i64)
}

// ---- Float ----

#[no_mangle]
pub extern "C" fn glass_rt_float_to_int(a: f64, site: *const Site) -> i64 {
    match float::to_int(a) {
        Ok(v) => v,
        Err(p) => panic_rt(p, site),
    }
}

#[no_mangle]
pub extern "C" fn glass_rt_float_to_fixed(a: f64, digits: i64, site: *const Site) -> GStr {
    match float::to_fixed(a, digits) {
        Ok(s) => string::from_str(&s),
        Err(p) => panic_rt(p, site),
    }
}

#[no_mangle]
pub extern "C" fn glass_rt_float_clamp(a: f64, lo: f64, hi: f64, site: *const Site) -> f64 {
    match float::clamp(a, lo, hi) {
        Ok(v) => v,
        Err(p) => panic_rt(p, site),
    }
}

#[no_mangle]
pub extern "C" fn glass_rt_float_min(a: f64, b: f64) -> f64 {
    float::min(a, b)
}

#[no_mangle]
pub extern "C" fn glass_rt_float_max(a: f64, b: f64) -> f64 {
    float::max(a, b)
}

/// IEEE total order (NaN last), as `sorted` uses: -1, 0, 1.
#[no_mangle]
pub extern "C" fn glass_rt_float_total_cmp(a: f64, b: f64) -> i32 {
    float::total_cmp(a, b) as i32
}

#[no_mangle]
pub extern "C" fn glass_rt_float_pow(a: f64, b: f64) -> f64 {
    float::pow(a, b)
}

/// Unary float functions: 0 sin, 1 cos, 2 tan, 3 exp, 4 ln, 5 log10.
#[no_mangle]
pub extern "C" fn glass_rt_float_fn(which: i32, a: f64) -> f64 {
    match which {
        0 => float::sin(a),
        1 => float::cos(a),
        2 => float::tan(a),
        3 => float::exp(a),
        4 => float::ln(a),
        _ => float::log10(a),
    }
}

#[no_mangle]
pub extern "C" fn glass_rt_float_atan2(y: f64, x: f64) -> f64 {
    float::atan2(y, x)
}

#[no_mangle]
pub extern "C" fn glass_rt_float_rem(a: f64, b: f64) -> f64 {
    float::rem(a, b)
}
