//! Show prints strings and chars the way they are written in Glass (PROMPT.md §4.2,
//! ADR-203): every quoted string or char lexes back, with `glass_syntax`, to the same value.

mod common;
use common::*;
use glass_diag::SourceFile;
use glass_runtime::show::{quote_char, quote_str};
use glass_syntax::lexer::lex;
use glass_syntax::token::{StrTokPart, TokenKind, TokenValue};

/// Characters that need care: control characters (C0, DEL, C1), quotes, backslash, the
/// interpolation characters, and non-ASCII (combining, invisible, line separator, BOM,
/// right-to-left override, astral, the last scalar value).
const ALPHABET: &[char] = &[
    '\0', '\u{1}', '\u{7}', '\u{8}', '\u{b}', '\u{c}', '\u{1b}', '\u{1f}', '\u{7f}', '\u{80}', '\u{85}', '\u{9f}', '\n', '\r', '\t',
    '"', '\'', '\\', '$', '{', '}', 'a', 'x', 'u', '0', ' ', 'é', '中', '😀', '\u{301}', '\u{200b}', '\u{2028}', '\u{feff}',
    '\u{202e}', '\u{fffd}', '\u{10ffff}',
];

/// Fragments that could read as escapes, interpolation or a `"""` string once printed.
const FRAGMENTS: &[&str] = &["${", "$${x}", "\\${", "{x}", "$name", "\\u{41}", "\\0", "\"\"\"", "\\\\", "'\\''", "\r\n"];

/// A small deterministic generator (xorshift64).
struct Gen(u64);

impl Gen {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }

    fn string(&mut self) -> String {
        let mut s = String::new();
        for _ in 0..self.below(12) {
            if self.below(5) == 0 {
                s.push_str(FRAGMENTS[self.below(FRAGMENTS.len())]);
            } else {
                s.push(ALPHABET[self.below(ALPHABET.len())]);
            }
        }
        s
    }
}

fn cases() -> Vec<String> {
    let mut g = Gen(0x9E37_79B9_7F4A_7C15);
    let mut out: Vec<String> = vec![String::new(), "a\u{0}b".into(), "'".into(), "\"".into()];
    out.extend(ALPHABET.iter().map(|c| c.to_string()));
    out.extend(FRAGMENTS.iter().map(|f| f.to_string()));
    out.extend((0..3000).map(|_| g.string()));
    out
}

/// Lexes `src`, which must be exactly one string literal, and returns its value.
fn lex_string(src: &str) -> String {
    let lexed = lex(&SourceFile::new("shown.gls", src));
    let diags: Vec<String> = lexed.diags.iter().map(|d| format!("{} {}", d.code, d.message)).collect();
    assert!(diags.is_empty(), "{src} doesn't lex: {diags:?}");
    assert_eq!(lexed.tokens.len(), 2, "{src} isn't one token: {:?}", lexed.tokens.iter().map(|t| t.kind).collect::<Vec<_>>());
    let TokenValue::Str(st) = &lexed.tokens[0].value else { panic!("{src} isn't a string literal") };
    let mut value = String::new();
    for part in &st.parts {
        match part {
            StrTokPart::Text { value: v, .. } => value.push_str(v),
            StrTokPart::Interp { .. } => panic!("{src} reads as an interpolation"),
        }
    }
    value
}

/// Lexes `src`, which must be exactly one char literal, and returns its value.
fn lex_char(src: &str) -> char {
    let lexed = lex(&SourceFile::new("shown.gls", src));
    let diags: Vec<String> = lexed.diags.iter().map(|d| format!("{} {}", d.code, d.message)).collect();
    assert!(diags.is_empty(), "{src} doesn't lex: {diags:?}");
    assert_eq!(lexed.tokens.len(), 2, "{src} isn't one token");
    assert_eq!(lexed.tokens[0].kind, TokenKind::Char, "{src}");
    let TokenValue::Char(c) = lexed.tokens[0].value else { panic!("{src} has no char value") };
    c
}

#[test]
fn quoted_strings_lex_back_to_the_same_value() {
    for s in cases() {
        let shown = quote_str(&s);
        assert_eq!(lex_string(&shown), s, "{s:?} shows as {shown}");
    }
}

#[test]
fn quoted_chars_lex_back_to_the_same_value() {
    let mut chars: Vec<char> = ALPHABET.to_vec();
    chars.extend((0u32..0x300).filter_map(char::from_u32));
    for c in chars {
        let shown = quote_char(c);
        assert_eq!(lex_char(&shown), c, "{c:?} shows as {shown}");
    }
}

#[test]
fn adr_203_escapes() {
    assert_eq!(quote_char('\''), r"'\''");
    assert_eq!(quote_str("a\u{0}b"), r#""a\u{0}b""#);
    assert_eq!(quote_char('\0'), r"'\u{0}'");
}

/// The VM prints nested strings and chars (in a list, an `Option`, a struct) with the same
/// escapes, and its output lexes back to the values the program held.
#[test]
fn printed_values_lex_back() {
    let strings: Vec<String> = cases().into_iter().take(400).collect();
    let literals: Vec<String> = strings.iter().map(|s| quote_str(s)).collect();
    let chars = ['\'', '\0', '"', '\\', '$', '{', '\u{1b}', 'é', '😀'];
    let char_literals: Vec<String> = chars.iter().map(|c| quote_char(*c)).collect();
    let src = format!(
        "struct Holder {{\n    s: String,\n    c: Char,\n}}\n\nfn main() uses io {{\n    print([{}])\n    print([{}])\n    print(Some(\"a\\u{{0}}b\"))\n    print(Holder {{ s: \"'\", c: '\\'' }})\n}}\n",
        literals.join(", "),
        char_literals.join(", ")
    );
    let out = output(&src);
    let lines: Vec<&str> = out.lines().collect();
    assert_eq!(lines.len(), 4, "{out}");
    // Line 1: the list of strings. Lex it and collect the string tokens.
    let lexed = lex(&SourceFile::new("out.gls", lines[0]));
    assert!(lexed.diags.is_empty(), "{}", lines[0]);
    let mut got = Vec::new();
    for t in &lexed.tokens {
        if let TokenValue::Str(st) = &t.value {
            let mut v = String::new();
            for p in &st.parts {
                match p {
                    StrTokPart::Text { value, .. } => v.push_str(value),
                    StrTokPart::Interp { .. } => panic!("interpolation in {}", lines[0]),
                }
            }
            got.push(v);
        }
    }
    assert_eq!(got, strings);
    // Line 2: the list of chars.
    let lexed = lex(&SourceFile::new("out.gls", lines[1]));
    assert!(lexed.diags.is_empty(), "{}", lines[1]);
    let got: Vec<char> = lexed.tokens.iter().filter_map(|t| if let TokenValue::Char(c) = t.value { Some(c) } else { None }).collect();
    assert_eq!(got, chars);
    assert_eq!(lines[2], r#"Some("a\u{0}b")"#);
    assert_eq!(lines[3], r#"Holder { s: "'", c: '\'' }"#);
}
