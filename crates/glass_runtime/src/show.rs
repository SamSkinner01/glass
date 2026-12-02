//! `Show`: how values print (LANGUAGE.md §3 "Printing", decision D2).
//!
//! * A **top-level** `String` or `Char` prints as itself (in `print` and `"${...}"`).
//! * Every other value prints **as written in Glass**, and strings and chars *inside* it are
//!   quoted with Glass escapes ([`write_quoted_str`], [`write_quoted_char`]).
//!
//! The VM walks its own values (iteratively, §9.1 item 13) and uses these primitives plus the
//! composite layout below, so the VM and native code print identically:
//!
//! | Value | Prints as |
//! |---|---|
//! | `Int` | `-42` |
//! | `Float` | [`write_float`]: `0.1`, `2.0`, `1.0e16`, `1.5e-7`, `NaN`, `inf`, `-inf`, `-0.0` |
//! | `Bool` | `true` |
//! | unit | `()` |
//! | `List` | `[1, 2]`, empty `[]` |
//! | `Map` | `["a": 1, "b": 2]` in insertion order, empty `[:]` |
//! | `Set` | `Set.from([1, 2])` in insertion order, empty `Set.from([])` |
//! | tuple | `(1, "a")` |
//! | struct | `Point { x: 1.0, y: 2.0 }`; no fields: `Marker {}` |
//! | enum | `Shape.Circle(radius: 1.0)`; no payload: `Shape.Empty` |
//! | prelude | `Some("hi")`, `None`, `Ok(1)`, `Err(FsError.NotFound(path: "a.csv"))` |
//! | `Bytes` | `Bytes.from([104, 105])` |
//! | `Entry` | `Entry { key: "a", value: 1 }` |
//!
//! Separators are `", "`; a map entry is `key: value`. Error enums from this crate implement
//! `Display` in exactly this form.

use crate::panic::{Panic, RtResult};
use std::fmt::{self, Write as _};

/// Largest `digits` accepted by [`to_fixed`].
pub const MAX_FIXED_DIGITS: i64 = 100;

/// `Int` as decimal.
pub fn int(v: i64) -> String {
    v.to_string()
}

/// `Bool`.
pub fn bool(b: bool) -> &'static str {
    if b {
        "true"
    } else {
        "false"
    }
}

/// `Float`, shortest form that reads back exactly (see [`write_float`]).
pub fn float(v: f64) -> String {
    let mut s = String::new();
    write_float(&mut s, v);
    s
}

/// Shortest round-trip digits of a finite, positive `v`: the digit string `d1 d2 ... dn`
/// (no leading or trailing zeros) and the decimal exponent of `d1`, so
/// `v == d1.d2...dn × 10^exp`.
pub(crate) fn shortest_digits(v: f64) -> (Vec<u8>, i32) {
    debug_assert!(v.is_finite() && v > 0.0);
    // `{:e}` without a precision is Rust's shortest round-trip form, e.g. "1.2345e3".
    let s = format!("{v:e}");
    let (mant, exp) = s.split_once('e').expect("LowerExp output has an exponent");
    let digits = mant.bytes().filter(|&b| b != b'.').collect();
    (digits, exp.parse().expect("LowerExp exponent is an integer"))
}

/// Writes a `Float` the way Glass prints it:
///
/// * the shortest digits that read back to the same value;
/// * plain notation when `1e-4 <= |v| < 1e16` (Python's `repr` thresholds), always with a
///   fractional part: `2.0`, `0.0001`, `123456789.5`;
/// * otherwise scientific notation that is also a valid Glass literal: `1.0e16`, `1.5e-7`;
/// * `-0.0` keeps its sign; NaN is `NaN`; infinities are `inf` and `-inf`.
pub fn write_float(out: &mut String, v: f64) {
    if v.is_nan() {
        out.push_str("NaN");
        return;
    }
    if v.is_infinite() {
        out.push_str(if v > 0.0 { "inf" } else { "-inf" });
        return;
    }
    if v == 0.0 {
        out.push_str(if v.is_sign_negative() { "-0.0" } else { "0.0" });
        return;
    }
    if v < 0.0 {
        out.push('-');
    }
    let (digits, exp) = shortest_digits(v.abs());
    let n = digits.len() as i32;
    let push = |out: &mut String, ds: &[u8]| out.extend(ds.iter().map(|&b| b as char));
    if !(-4..16).contains(&exp) {
        out.push(digits[0] as char);
        out.push('.');
        if n > 1 {
            push(out, &digits[1..]);
        } else {
            out.push('0');
        }
        let _ = write!(out, "e{exp}");
    } else if exp >= 0 {
        let int_len = exp + 1;
        if n <= int_len {
            push(out, &digits);
            out.extend(std::iter::repeat_n('0', (int_len - n) as usize));
            out.push_str(".0");
        } else {
            push(out, &digits[..int_len as usize]);
            out.push('.');
            push(out, &digits[int_len as usize..]);
        }
    } else {
        out.push_str("0.");
        out.extend(std::iter::repeat_n('0', (-exp - 1) as usize));
        push(out, &digits);
    }
}

/// `Float.to_fixed(digits)`: exactly `digits` decimals, rounding **half away from zero**
/// (D14) on the decimal value `print` shows (the shortest round-trip form), so what you see
/// is what gets rounded: `2.675.to_fixed(2)` is `"2.68"`, `0.125.to_fixed(2)` is `"0.13"`,
/// `2.5.to_fixed(0)` is `"3"`, `(-2.5).to_fixed(0)` is `"-3"`.
///
/// A result that rounds to zero has no minus sign (`(-0.001).to_fixed(2)` is `"0.00"`).
/// NaN and infinities print as in [`write_float`]. Panics (R0013) unless
/// `0 <= digits <= 100`.
pub fn to_fixed(v: f64, digits: i64) -> RtResult<String> {
    if !(0..=MAX_FIXED_DIGITS).contains(&digits) {
        return Err(Panic::invalid_arg(format!(
            "to_fixed(digits: {digits}): digits must be from 0 to {MAX_FIXED_DIGITS}"
        )));
    }
    if !v.is_finite() {
        return Ok(float(v));
    }
    let d = digits as usize;
    // `n` is |v| × 10^d, rounded, as decimal digits.
    let mut n: Vec<u8> = if v == 0.0 {
        vec![b'0']
    } else {
        let (ds, exp) = shortest_digits(v.abs());
        let keep = exp + 1 + d as i32; // digits of the integer part of |v| × 10^d
        if keep < 0 {
            vec![b'0']
        } else if keep as usize >= ds.len() {
            let mut n = ds;
            n.resize(keep as usize, b'0');
            n
        } else {
            let keep = keep as usize;
            let mut n = ds[..keep].to_vec();
            if ds[keep] >= b'5' {
                round_up(&mut n);
            }
            if n.is_empty() {
                n.push(b'0');
            }
            n
        }
    };
    let is_zero = n.iter().all(|&b| b == b'0');
    if n.len() < d + 1 {
        let mut padded = vec![b'0'; d + 1 - n.len()];
        padded.extend_from_slice(&n);
        n = padded;
    }
    let mut out = String::with_capacity(n.len() + 2);
    if v < 0.0 && !is_zero {
        out.push('-');
    }
    let split = n.len() - d;
    out.extend(n[..split].iter().map(|&b| b as char));
    if d > 0 {
        out.push('.');
        out.extend(n[split..].iter().map(|&b| b as char));
    }
    Ok(out)
}

/// Adds one unit in the last place of a decimal digit string (`"199"` → `"200"`,
/// `"99"` → `"100"`, `""` → `"1"`).
fn round_up(n: &mut Vec<u8>) {
    for i in (0..n.len()).rev() {
        if n[i] == b'9' {
            n[i] = b'0';
        } else {
            n[i] += 1;
            return;
        }
    }
    n.insert(0, b'1');
}

/// Writes a `String` nested inside another value: double-quoted, with the Glass escapes
/// (ADR-203) `\" \\ \n \t \r`, `\$` before `{` (so the text can't read as interpolation),
/// and `\u{HEX}` for other control characters, NUL included (Glass has no `\0`). Everything
/// else, non-ASCII included, is literal, so the output lexes back to the same string.
pub fn write_quoted_str(out: &mut String, s: &str) {
    out.push('"');
    let mut it = s.chars().peekable();
    while let Some(c) = it.next() {
        match c {
            '"' => out.push_str("\\\""),
            '$' if it.peek() == Some(&'{') => out.push_str("\\$"),
            c => escape_common(out, c),
        }
    }
    out.push('"');
}

/// Writes a `Char` nested inside another value: `'a'`, `'\n'`, `'\\'`, `'\''`.
pub fn write_quoted_char(out: &mut String, c: char) {
    out.push('\'');
    match c {
        '\'' => out.push_str("\\'"),
        c => escape_common(out, c),
    }
    out.push('\'');
}

fn escape_common(out: &mut String, c: char) {
    match c {
        '\\' => out.push_str("\\\\"),
        '\n' => out.push_str("\\n"),
        '\t' => out.push_str("\\t"),
        '\r' => out.push_str("\\r"),
        c if c.is_control() => {
            let _ = write!(out, "\\u{{{:X}}}", c as u32);
        }
        c => out.push(c),
    }
}

/// [`write_quoted_str`] into a new `String`.
pub fn quote_str(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    write_quoted_str(&mut out, s);
    out
}

/// [`write_quoted_char`] into a new `String`.
pub fn quote_char(c: char) -> String {
    let mut out = String::new();
    write_quoted_char(&mut out, c);
    out
}

/// A payload field value, for [`fmt_variant`].
pub(crate) enum Field<'a> {
    Str(&'a str),
    Int(i64),
}

/// Formats `Type.Variant(name: value, ...)`, or `Type.Variant` with no fields. Used by the
/// `Display` impls of the runtime's error enums (D2).
pub(crate) fn fmt_variant(f: &mut fmt::Formatter<'_>, ty: &str, variant: &str, fields: &[(&str, Field)]) -> fmt::Result {
    let mut s = format!("{ty}.{variant}");
    if !fields.is_empty() {
        s.push('(');
        for (i, (name, value)) in fields.iter().enumerate() {
            if i > 0 {
                s.push_str(", ");
            }
            s.push_str(name);
            s.push_str(": ");
            match value {
                Field::Str(v) => write_quoted_str(&mut s, v),
                Field::Int(v) => {
                    let _ = write!(s, "{v}");
                }
            }
        }
        s.push(')');
    }
    f.write_str(&s)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn floats_shortest_round_trip() {
        let cases: &[(f64, &str)] = &[
            (0.1, "0.1"),
            (2.0, "2.0"),
            (-2.0, "-2.0"),
            (0.0, "0.0"),
            (-0.0, "-0.0"),
            (1.5, "1.5"),
            (0.1 + 0.2, "0.30000000000000004"),
            (100.0, "100.0"),
            (123456789.5, "123456789.5"),
            (1e15, "1000000000000000.0"),
            (9007199254740992.0, "9007199254740992.0"),
            (1e16, "1.0e16"),
            (1.5e16, "1.5e16"),
            (0.0001, "0.0001"),
            (0.00001, "1.0e-5"),
            (1.5e-7, "1.5e-7"),
            (f64::MAX, "1.7976931348623157e308"),
            (f64::MIN_POSITIVE, "2.2250738585072014e-308"),
            (5e-324, "5.0e-324"),
            (f64::NAN, "NaN"),
            (f64::INFINITY, "inf"),
            (f64::NEG_INFINITY, "-inf"),
            (std::f64::consts::PI, "3.141592653589793"),
        ];
        for &(v, want) in cases {
            assert_eq!(float(v), want, "{v:e}");
            if v.is_finite() {
                let back: f64 = want.parse().unwrap();
                assert_eq!(back.to_bits(), v.to_bits(), "{want} reads back");
            }
        }
    }

    #[test]
    #[allow(clippy::approx_constant)] // 3.14159 is STDLIB.md's own example
    fn to_fixed_rounds_half_away_from_zero() {
        let cases: &[(f64, i64, &str)] = &[
            (3.14159, 2, "3.14"),
            (2.675, 2, "2.68"),
            (1.005, 2, "1.01"),
            (0.125, 2, "0.13"),
            (-0.125, 2, "-0.13"),
            (2.5, 0, "3"),
            (-2.5, 0, "-3"),
            (0.5, 0, "1"),
            (0.4, 0, "0"),
            (9.995, 2, "10.00"),
            (99.5, 0, "100"),
            (0.0, 2, "0.00"),
            (-0.0, 1, "0.0"),
            (-0.001, 2, "0.00"),
            (0.005, 2, "0.01"),
            (0.0049, 2, "0.00"),
            (0.0001, 2, "0.00"),
            (1.0, 3, "1.000"),
            (1e20, 1, "100000000000000000000.0"),
            (123.456, 0, "123"),
            (0.1, 20, "0.10000000000000000000"),
            (f64::NAN, 2, "NaN"),
            (f64::NEG_INFINITY, 2, "-inf"),
        ];
        for &(v, d, want) in cases {
            assert_eq!(to_fixed(v, d).unwrap(), want, "{v}.to_fixed({d})");
        }
        assert_eq!(to_fixed(1.0, -1).unwrap_err().code, "R0013");
        assert_eq!(to_fixed(1.0, 101).unwrap_err().code, "R0013");
    }

    #[test]
    fn quoting() {
        assert_eq!(quote_str("hi"), "\"hi\"");
        assert_eq!(quote_str("a\"b\\c\n\t\r\0"), "\"a\\\"b\\\\c\\n\\t\\r\\u{0}\"");
        assert_eq!(quote_str("${x} costs $5"), "\"\\${x} costs $5\"");
        assert_eq!(quote_str("\u{1b}[0m é"), "\"\\u{1B}[0m é\"");
        assert_eq!(quote_char('a'), "'a'");
        assert_eq!(quote_char('\''), "'\\''");
        assert_eq!(quote_char('\0'), "'\\u{0}'");
        assert_eq!(quote_char('"'), "'\"'");
        assert_eq!(quote_char('\n'), "'\\n'");
        assert_eq!(quote_char('\\'), "'\\\\'");
    }

    #[test]
    fn ints_and_bools() {
        assert_eq!(int(i64::MIN), "-9223372036854775808");
        assert_eq!(bool(true), "true");
    }
}
