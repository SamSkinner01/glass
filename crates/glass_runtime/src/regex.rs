//! `std.regex` (STDLIB.md): RE2 syntax with linear-time matching, through the `regex` crate.
//!
//! Positions in [`Match`] are character positions, like every Glass string position.
//! `replace_all` uses Glass's replacement syntax (see [`Regex::replace_all`]), not the
//! `regex` crate's, so `"$1a"` means group 1 followed by `a`.

use crate::show;
use std::fmt;

/// Mirrors Glass `regex.RegexError`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RegexError {
    Invalid { pattern: String, detail: String },
}

impl fmt::Display for RegexError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        use show::Field::Str;
        let RegexError::Invalid { pattern, detail } = self;
        show::fmt_variant(f, "RegexError", "Invalid", &[("pattern", Str(pattern)), ("detail", Str(detail))])
    }
}

impl std::error::Error for RegexError {}

/// Mirrors Glass `regex.Match`: the matched text and its character positions (end excluded).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Match {
    pub text: String,
    pub start: i64,
    pub end: i64,
}

/// A compiled pattern. Cheap to clone (shares the compiled program).
#[derive(Debug, Clone)]
pub struct Regex {
    re: ::regex::Regex,
}

fn char_pos(text: &str, byte: usize) -> i64 {
    if text.is_ascii() {
        byte as i64
    } else {
        text[..byte].chars().count() as i64
    }
}

impl Regex {
    /// `regex.new(pattern)`. The error detail is the parser's explanation.
    pub fn new(pattern: &str) -> Result<Regex, RegexError> {
        ::regex::Regex::new(pattern).map(|re| Regex { re }).map_err(|e| RegexError::Invalid {
            pattern: pattern.to_owned(),
            detail: match e {
                ::regex::Error::Syntax(s) => s,
                ::regex::Error::CompiledTooBig(n) => format!("the compiled pattern is larger than {n} bytes"),
                other => other.to_string(),
            },
        })
    }

    /// The pattern text.
    pub fn as_str(&self) -> &str {
        self.re.as_str()
    }

    /// `r.is_match(text)`: anywhere in `text` (anchor with `^...$` for a whole match).
    pub fn is_match(&self, text: &str) -> bool {
        self.re.is_match(text)
    }

    /// `r.find(text)`: the leftmost match.
    pub fn find(&self, text: &str) -> Option<Match> {
        self.re.find(text).map(|m| {
            let start = char_pos(text, m.start());
            Match { text: m.as_str().to_owned(), start, end: start + m.as_str().chars().count() as i64 }
        })
    }

    /// `r.find_all(text)`: the texts of all non-overlapping matches, left to right.
    pub fn find_all(&self, text: &str) -> Vec<String> {
        self.re.find_iter(text).map(|m| m.as_str().to_owned()).collect()
    }

    /// `r.captures(text)`: for the leftmost match, `[whole, group1, group2, ...]`, with `""`
    /// for a group that didn't take part in the match.
    pub fn captures(&self, text: &str) -> Option<Vec<String>> {
        self.re
            .captures(text)
            .map(|c| c.iter().map(|g| g.map_or_else(String::new, |m| m.as_str().to_owned())).collect())
    }

    /// `r.replace_all(text, with:)`. In `with`:
    ///
    /// * `$1` .. `$99` is a numbered group: the longest number (one or two digits) that names
    ///   an existing group, as in JavaScript (`"$1a"` is group 1 then `a`; with fewer than 12
    ///   groups `"$12"` is group 1 then `2`);
    /// * `${name}` or `${12}` is a named or numbered group;
    /// * `$$` is a literal `$`;
    /// * any other `$` is literal, including `$5` when there is no group 5 (`"costs $5"`
    ///   survives).
    ///
    /// A group that didn't take part in the match, or a `${name}` that doesn't exist, is
    /// replaced by `""`.
    pub fn replace_all(&self, text: &str, with: &str) -> String {
        let groups = self.re.captures_len();
        let mut out = String::with_capacity(text.len());
        let mut last = 0;
        for caps in self.re.captures_iter(text) {
            let whole = caps.get(0).expect("group 0 always matches");
            out.push_str(&text[last..whole.start()]);
            expand(&caps, &self.re, groups, with, &mut out);
            last = whole.end();
        }
        out.push_str(&text[last..]);
        out
    }

    /// `r.split(text)`: the pieces between matches. `""` gives `[""]`.
    pub fn split(&self, text: &str) -> Vec<String> {
        self.re.split(text).map(str::to_owned).collect()
    }
}

fn expand(caps: &::regex::Captures, re: &::regex::Regex, groups: usize, with: &str, out: &mut String) {
    let b = with.as_bytes();
    let mut i = 0;
    let mut run = 0;
    let push_group = |out: &mut String, g: Option<::regex::Match>| {
        if let Some(m) = g {
            out.push_str(m.as_str());
        }
    };
    while i < b.len() {
        if b[i] != b'$' {
            i += 1;
            continue;
        }
        out.push_str(&with[run..i]);
        let rest = &b[i + 1..];
        if rest.first() == Some(&b'$') {
            out.push('$');
            i += 2;
        } else if rest.first() == Some(&b'{') {
            match with[i + 2..].find('}') {
                Some(close) => {
                    let name = &with[i + 2..i + 2 + close];
                    let g = match name.parse::<usize>() {
                        Ok(n) => caps.get(n),
                        Err(_) => re.capture_names().position(|n| n == Some(name)).and_then(|idx| caps.get(idx)),
                    };
                    push_group(out, g);
                    i += 3 + close;
                }
                None => {
                    out.push('$');
                    i += 1;
                }
            }
        } else if rest.first().is_some_and(u8::is_ascii_digit) {
            let two = rest.len() >= 2 && rest[1].is_ascii_digit();
            let n1 = (rest[0] - b'0') as usize;
            let n2 = if two { n1 * 10 + (rest[1] - b'0') as usize } else { usize::MAX };
            if two && n2 < groups {
                push_group(out, caps.get(n2));
                i += 3;
            } else if n1 < groups {
                push_group(out, caps.get(n1));
                i += 2;
            } else {
                out.push('$');
                i += 1;
            }
        } else {
            out.push('$');
            i += 1;
        }
        run = i;
    }
    out.push_str(&with[run..]);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn invalid_patterns() {
        let e = Regex::new("(unclosed").unwrap_err();
        let RegexError::Invalid { pattern, detail } = &e;
        assert_eq!(pattern, "(unclosed");
        assert!(detail.contains("unclosed"), "{detail}");
        assert!(e.to_string().starts_with("RegexError.Invalid(pattern: \"(unclosed\""));
        // RE2: no backreferences or lookaround.
        assert!(Regex::new(r"(a)\1").is_err());
        assert!(Regex::new(r"a(?=b)").is_err());
    }

    #[test]
    fn find_uses_character_positions() {
        let r = Regex::new(r"\d+").unwrap();
        assert!(r.is_match("a1"));
        assert!(!r.is_match("abc"));
        assert_eq!(r.find("héllo 42 wörld 7"), Some(Match { text: "42".into(), start: 6, end: 8 }));
        assert_eq!(r.find("none"), None);
        assert_eq!(r.find_all("a1 b22 c333"), ["1", "22", "333"]);
        let w = Regex::new(r"\w+").unwrap();
        assert_eq!(w.find("  日本語 x"), Some(Match { text: "日本語".into(), start: 2, end: 5 }));
    }

    #[test]
    fn captures_fill_unmatched_groups_with_empty() {
        let r = Regex::new(r"(\w+)@(\w+)(\.com)?").unwrap();
        assert_eq!(r.captures("mail bob@example now").unwrap(), ["bob@example", "bob", "example", ""]);
        assert_eq!(r.captures("ann@site.com").unwrap(), ["ann@site.com", "ann", "site", ".com"]);
        assert_eq!(r.captures("nobody"), None);
        let alt = Regex::new(r"(a)|(b)").unwrap();
        assert_eq!(alt.captures("b").unwrap(), ["b", "", "b"]);
    }

    #[test]
    fn replace_all_syntax() {
        let r = Regex::new(r"(\w+)=(\w+)").unwrap();
        assert_eq!(r.replace_all("a=1, b=2", "$2=$1"), "1=a, 2=b");
        assert_eq!(r.replace_all("a=1", "$1a"), "aa");
        assert_eq!(r.replace_all("a=1", "${1}x${2}"), "ax1");
        assert_eq!(r.replace_all("a=1", "$$1 costs $5"), "$1 costs $5");
        assert_eq!(r.replace_all("a=1", "[$0]"), "[a=1]");
        assert_eq!(r.replace_all("a=1", "$12"), "a2");
        assert_eq!(r.replace_all("a=1", "$ and $x"), "$ and $x");
        assert_eq!(r.replace_all("a=1", "${unclosed"), "${unclosed");
        let named = Regex::new(r"(?P<key>\w+)=(?P<val>\w+)").unwrap();
        assert_eq!(named.replace_all("k=v", "${val}:${key}:${nope}"), "v:k:");
        let many = Regex::new(r"(a)(b)(c)(d)(e)(f)(g)(h)(i)(j)(k)(l)").unwrap();
        assert_eq!(many.replace_all("abcdefghijkl", "$12-$1"), "l-a");
        assert_eq!(Regex::new("x").unwrap().replace_all("axbxc", "-"), "a-b-c");
        assert_eq!(Regex::new("x").unwrap().replace_all("abc", "-"), "abc");
    }

    #[test]
    fn split_pieces() {
        let r = Regex::new(r"\s*,\s*").unwrap();
        assert_eq!(r.split("a , b,c"), ["a", "b", "c"]);
        assert_eq!(r.split(""), [""]);
        assert_eq!(r.split("a,"), ["a", ""]);
    }
}
