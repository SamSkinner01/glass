//! Glass `Char` methods (STDLIB.md "impl Char"). A `Char` is a Unicode scalar value, so it
//! maps to Rust's `char` directly.
//!
//! Classification follows Unicode, except that digits are ASCII only (D14): `is_digit` and
//! `to_digit` accept `'0'..='9'` and nothing else, and `is_alphanumeric` is
//! `is_alpha() || is_digit()`.

/// `c.is_digit()`: ASCII `0`–`9` only.
pub fn is_digit(c: char) -> bool {
    c.is_ascii_digit()
}

/// `c.is_alpha()`: Unicode Alphabetic.
pub fn is_alpha(c: char) -> bool {
    c.is_alphabetic()
}

/// `c.is_alphanumeric()`: `is_alpha(c) || is_digit(c)`.
pub fn is_alphanumeric(c: char) -> bool {
    c.is_alphabetic() || c.is_ascii_digit()
}

/// `c.is_whitespace()`: Unicode White_Space (the same set `trim` and `split_whitespace` use).
pub fn is_whitespace(c: char) -> bool {
    c.is_whitespace()
}

/// `c.is_upper()`: Unicode Uppercase.
pub fn is_upper(c: char) -> bool {
    c.is_uppercase()
}

/// `c.is_lower()`: Unicode Lowercase.
pub fn is_lower(c: char) -> bool {
    c.is_lowercase()
}

/// `c.to_upper()`: the uppercase character when the mapping is a single character;
/// otherwise `c` unchanged (`'ß'` stays `'ß'`; use `String.to_upper` for full mappings).
pub fn to_upper(c: char) -> char {
    single(c.to_uppercase()).unwrap_or(c)
}

/// `c.to_lower()`: the lowercase character when the mapping is a single character;
/// otherwise `c` unchanged.
pub fn to_lower(c: char) -> char {
    single(c.to_lowercase()).unwrap_or(c)
}

fn single(mut it: impl Iterator<Item = char>) -> Option<char> {
    let first = it.next()?;
    it.next().is_none().then_some(first)
}

/// `c.to_digit()`: `Some(0..=9)` for ASCII digits, `None` otherwise.
pub fn to_digit(c: char) -> Option<i64> {
    c.is_ascii_digit().then(|| (c as u8 - b'0') as i64)
}

/// `c.code()`: the scalar value.
pub fn code(c: char) -> i64 {
    c as i64
}

/// `Char.from_code(code)`: `None` for negatives, surrogates (`0xD800..=0xDFFF`) and values
/// above `0x10FFFF`.
pub fn from_code(code: i64) -> Option<char> {
    u32::try_from(code).ok().and_then(char::from_u32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn digits_are_ascii_only() {
        assert!(is_digit('7'));
        assert!(!is_digit('٧')); // Arabic-Indic seven
        assert!(!is_digit('７')); // fullwidth seven
        assert_eq!(to_digit('7'), Some(7));
        assert_eq!(to_digit('٧'), None);
        assert_eq!(to_digit('a'), None);
        assert!(is_alphanumeric('é'));
        assert!(is_alphanumeric('3'));
        assert!(!is_alphanumeric('٣'));
        assert!(!is_alphanumeric('_'));
    }

    #[test]
    fn classification() {
        assert!(is_alpha('é') && is_alpha('世') && !is_alpha('1'));
        assert!(is_whitespace(' ') && is_whitespace('\u{3000}') && is_whitespace('\n'));
        assert!(!is_whitespace('x'));
        assert!(is_upper('É') && !is_upper('é'));
        assert!(is_lower('é') && !is_lower('1'));
    }

    #[test]
    fn case_mapping_single_chars() {
        assert_eq!(to_upper('a'), 'A');
        assert_eq!(to_upper('é'), 'É');
        assert_eq!(to_upper('ß'), 'ß'); // maps to "SS"
        assert_eq!(to_lower('Σ'), 'σ');
        assert_eq!(to_lower('İ'), 'İ'); // maps to "i̇"
        assert_eq!(to_upper('1'), '1');
    }

    #[test]
    fn codes() {
        assert_eq!(code('A'), 65);
        assert_eq!(from_code(65), Some('A'));
        assert_eq!(from_code(0x1F600), Some('😀'));
        assert_eq!(from_code(-1), None);
        assert_eq!(from_code(0xD800), None);
        assert_eq!(from_code(0x110000), None);
        assert_eq!(from_code(i64::MAX), None);
    }
}
