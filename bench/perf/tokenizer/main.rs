#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Ident,
    Keyword,
    Int,
    Float,
    Str,
    Op,
    Punct,
    Comment,
    Unknown,
}

const KIND_NAMES: [&str; 9] = ["ident", "keyword", "int", "float", "string", "op", "punct", "comment", "unknown"];
const KEYWORDS: [&str; 13] = ["fn", "let", "var", "if", "else", "for", "in", "while", "return", "match", "struct", "true", "false"];
const TWO_CHAR_OPS: [&[u8]; 11] = [b"==", b"!=", b"<=", b">=", b"=>", b"->", b"&&", b"||", b"+=", b"-=", b".."];

struct Token<'a> {
    kind: Kind,
    text: &'a str,
    line: usize,
}

fn tokenize(src: &str) -> Vec<Token<'_>> {
    let b = src.as_bytes();
    let n = b.len();
    let mut tokens = Vec::new();
    let mut line = 1;
    let mut i = 0;
    while i < n {
        let start = i;
        let kind = match b[i] {
            b'\n' => {
                line += 1;
                i += 1;
                continue;
            }
            b' ' | b'\t' | b'\r' => {
                i += 1;
                continue;
            }
            b'/' if b.get(i + 1) == Some(&b'/') => {
                while i < n && b[i] != b'\n' {
                    i += 1;
                }
                Kind::Comment
            }
            b'a'..=b'z' | b'A'..=b'Z' | b'_' => {
                while i < n && (b[i].is_ascii_alphanumeric() || b[i] == b'_') {
                    i += 1;
                }
                if KEYWORDS.contains(&&src[start..i]) {
                    Kind::Keyword
                } else {
                    Kind::Ident
                }
            }
            b'0'..=b'9' => {
                while i < n && b[i].is_ascii_digit() {
                    i += 1;
                }
                if i + 1 < n && b[i] == b'.' && b[i + 1].is_ascii_digit() {
                    i += 1;
                    while i < n && b[i].is_ascii_digit() {
                        i += 1;
                    }
                    Kind::Float
                } else {
                    Kind::Int
                }
            }
            b'"' => {
                i += 1;
                while i < n && b[i] != b'\n' {
                    let d = b[i];
                    i += if d == b'\\' { 2 } else { 1 };
                    if d == b'"' {
                        break;
                    }
                }
                i = i.min(n);
                Kind::Str
            }
            _ if i + 1 < n && TWO_CHAR_OPS.contains(&&b[i..i + 2]) => {
                i += 2;
                Kind::Op
            }
            b'+' | b'-' | b'*' | b'/' | b'%' | b'=' | b'<' | b'>' | b'!' | b'&' | b'|' | b'.' => {
                i += 1;
                Kind::Op
            }
            b'(' | b')' | b'{' | b'}' | b'[' | b']' | b',' | b';' | b':' => {
                i += 1;
                Kind::Punct
            }
            _ => {
                i += src[i..].chars().next().map_or(1, char::len_utf8);
                Kind::Unknown
            }
        };
        tokens.push(Token { kind, text: &src[start..i], line });
    }
    tokens
}

fn main() {
    let src = std::io::read_to_string(std::io::stdin()).expect("read stdin");
    let tokens = tokenize(&src);
    let mut by_kind = [0usize; 9];
    let mut by_keyword = [0usize; KEYWORDS.len()];
    let mut int_sum: i64 = 0;
    let mut longest: (&str, usize) = ("", 0);
    for t in &tokens {
        by_kind[t.kind as usize] += 1;
        match t.kind {
            Kind::Keyword => by_keyword[KEYWORDS.iter().position(|k| *k == t.text).unwrap()] += 1,
            Kind::Int => int_sum += t.text.parse::<i64>().expect("an Int token is digits"),
            Kind::Ident if t.text.len() > longest.0.len() => longest = (t.text, t.line),
            _ => {}
        }
    }
    println!("{} lines, {} tokens", src.matches('\n').count() + 1, tokens.len());
    for (name, n) in KIND_NAMES.iter().zip(by_kind) {
        println!("{name} {n}");
    }
    println!("int literal sum {int_sum}");
    let counts: Vec<String> = KEYWORDS.iter().zip(by_keyword).map(|(k, n)| format!("{k} {n}")).collect();
    println!("{}", counts.join(", "));
    println!("longest identifier {} at line {}", longest.0, longest.1);
}
