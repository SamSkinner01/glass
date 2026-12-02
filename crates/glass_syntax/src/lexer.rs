//! The lexer: source text to tokens, comments and lexical diagnostics.
//!
//! String interpolation is handled here: `${` starts a nested run of tokens
//! that ends at the matching `}`, so nested braces and nested strings work.
//! The parser later parses each interpolation's tokens as an expression.

use crate::ast::{Comment, CommentKind, Suspect, SuspectKind};
use crate::token::*;
use glass_diag::{Diagnostic, Edit, Fix, SourceFile, Span};
use std::sync::Arc;

/// Everything the lexer produces.
pub struct Lexed {
    /// Tokens, ending with one `Eof` token.
    pub tokens: Vec<Token>,
    /// Every comment, in source order.
    pub comments: Vec<Comment>,
    /// Lexical errors (E0001-E0004, E0008 for block comments, E0010, E0015).
    pub diags: Vec<Diagnostic>,
}

/// Lexes a whole file.
pub fn lex(file: &Arc<SourceFile>) -> Lexed {
    let mut lx = Lexer { file, src: &file.text, b: file.text.as_bytes(), pos: 0, diags: Vec::new(), comments: Vec::new(), prev: None };
    let mut tokens = Vec::new();
    loop {
        let t = lx.next_token(false).expect("top-level lexing never stops at newlines");
        let eof = t.kind == TokenKind::Eof;
        tokens.push(t);
        if eof {
            break;
        }
    }
    Lexed { tokens, comments: lx.comments, diags: lx.diags }
}

struct Lexer<'a> {
    file: &'a Arc<SourceFile>,
    src: &'a str,
    b: &'a [u8],
    pos: usize,
    diags: Vec<Diagnostic>,
    comments: Vec<Comment>,
    prev: Option<TokenKind>,
}

fn is_ident_start(c: u8) -> bool {
    c.is_ascii_alphabetic() || c == b'_'
}

fn is_ident_char(c: u8) -> bool {
    c.is_ascii_alphanumeric() || c == b'_'
}

enum Seg {
    /// Raw source bytes `[start, end)` of string content.
    Raw(usize, usize),
    Interp(Vec<Token>, Span),
}

impl<'a> Lexer<'a> {
    fn peek_at(&self, off: usize) -> u8 {
        *self.b.get(self.pos + off).unwrap_or(&0)
    }

    fn err(&mut self, code: &'static str, msg: impl Into<String>, span: Span) -> &mut Diagnostic {
        self.diags.push(Diagnostic::new(code, msg).at(self.file, span));
        self.diags.last_mut().unwrap()
    }

    fn char_at(&self, pos: usize) -> char {
        self.src[pos..].chars().next().unwrap_or('\0')
    }

    /// Skips whitespace and comments. Returns `(saw_newline, stopped)`;
    /// `stopped` is true when `stop_at_nl` is set and a newline was reached
    /// (used inside single-line string interpolations).
    fn skip_trivia(&mut self, stop_at_nl: bool) -> (bool, bool) {
        let mut nl = false;
        loop {
            let c = self.peek_at(0);
            match c {
                b'\n' => {
                    if stop_at_nl {
                        return (nl, true);
                    }
                    nl = true;
                    self.pos += 1;
                }
                b' ' | b'\t' | b'\r' => self.pos += 1,
                b'/' if self.peek_at(1) == b'/' => {
                    let start = self.pos;
                    while self.pos < self.b.len() && self.b[self.pos] != b'\n' {
                        self.pos += 1;
                    }
                    let mut end = self.pos;
                    while end > start && (self.b[end - 1] == b'\r' || self.b[end - 1] == b' ' || self.b[end - 1] == b'\t') {
                        end -= 1;
                    }
                    let text = &self.src[start..end];
                    let kind = if text.starts_with("///") && !text.starts_with("////") { CommentKind::Doc } else { CommentKind::Line };
                    self.comments.push(Comment { kind, span: Span::new(start, end), text: text.to_string() });
                }
                b'/' if self.peek_at(1) == b'*' => {
                    self.block_comment();
                }
                _ => return (nl, false),
            }
        }
    }

    /// `/* ... */` isn't Glass. Report it with a fix that rewrites it as `//`
    /// lines, and treat it as a comment.
    fn block_comment(&mut self) {
        let start = self.pos;
        let close = self.src[start + 2..].find("*/").map(|i| start + 2 + i + 2);
        let end = close.unwrap_or(self.b.len());
        self.pos = end;
        let inner = &self.src[start + 2..if close.is_some() { end - 2 } else { end }];
        let mut lines: Vec<String> = Vec::new();
        for line in inner.lines() {
            let t = line.trim();
            let t = t.strip_prefix('*').map(|s| s.trim_start()).unwrap_or(t);
            lines.push(t.to_string());
        }
        while lines.first().is_some_and(|l| l.is_empty()) {
            lines.remove(0);
        }
        while lines.last().is_some_and(|l| l.is_empty()) {
            lines.pop();
        }
        let line_start = self.src[..start].rfind('\n').map(|i| i + 1).unwrap_or(0);
        let indent: String = self.src[line_start..start].chars().take_while(|c| *c == ' ' || *c == '\t').collect();
        let own_line = self.src[line_start..start].trim().is_empty();
        let rest_of_line = self.src[end..].split('\n').next().unwrap_or("");
        let replacement = lines
            .iter()
            .enumerate()
            .map(|(i, l)| {
                let prefix = if i == 0 { String::new() } else { indent.clone() };
                if l.is_empty() {
                    format!("{prefix}//")
                } else {
                    format!("{prefix}// {l}")
                }
            })
            .collect::<Vec<_>>()
            .join("\n");
        let replacement = if replacement.is_empty() { "//".to_string() } else { replacement };
        let span = Span::new(start, end);
        let edits = vec![Edit { span, replacement }];
        let fix = if rest_of_line.trim().is_empty() && (own_line || lines.len() <= 1) {
            Fix::certain("use `//` comments", edits)
        } else {
            Fix::maybe("use `//` comments", edits)
        };
        self.err("E0008", "Glass has no block comments; use `//` on each line", span).fixes.push(fix);
        self.comments.push(Comment { kind: CommentKind::Line, span, text: self.src[start..end].to_string() });
    }

    fn tok(&mut self, kind: TokenKind, start: usize, nl: bool, value: TokenValue) -> Token {
        self.prev = Some(kind);
        Token { kind, span: Span::new(start, self.pos), nl_before: nl, value }
    }

    /// Lexes the next token. Returns `None` only when `stop_at_nl` is set and
    /// a newline comes first.
    fn next_token(&mut self, stop_at_nl: bool) -> Option<Token> {
        let (nl, stopped) = self.skip_trivia(stop_at_nl);
        if stopped {
            return None;
        }
        let start = self.pos;
        if self.pos >= self.b.len() {
            return Some(self.tok(TokenKind::Eof, start, nl, TokenValue::None));
        }
        let c = self.b[self.pos];
        use TokenKind::*;
        if is_ident_start(c) {
            if c == b'r' && self.peek_at(1) == b'"' {
                self.pos += 1;
                let v = self.lex_string(start, true);
                return Some(self.tok(Str, start, nl, v));
            }
            while self.pos < self.b.len() && is_ident_char(self.b[self.pos]) {
                self.pos += 1;
            }
            let text = &self.src[start..self.pos];
            let kind = keyword(text).unwrap_or(Ident);
            return Some(self.tok(kind, start, nl, TokenValue::None));
        }
        if c.is_ascii_digit() {
            return Some(self.lex_number(start, nl));
        }
        if c == b'"' {
            let v = self.lex_string(start, false);
            return Some(self.tok(Str, start, nl, v));
        }
        if c == b'\'' {
            let v = self.lex_char(start);
            return Some(self.tok(TokenKind::Char, start, nl, v));
        }
        let two = |a: u8| self.peek_at(1) == a;
        let (kind, len) = match c {
            b'(' => (LParen, 1),
            b')' => (RParen, 1),
            b'[' => (LBracket, 1),
            b']' => (RBracket, 1),
            b'{' => (LBrace, 1),
            b'}' => (RBrace, 1),
            b',' => (Comma, 1),
            b';' => (Semi, 1),
            b'?' => (Question, 1),
            b'~' => (Tilde, 1),
            b'.' => {
                if two(b'.') {
                    if self.peek_at(2) == b'=' {
                        (DotDotEq, 3)
                    } else {
                        (DotDot, 2)
                    }
                } else if self.peek_at(1).is_ascii_digit() && !self.prev_ends_operand() {
                    return Some(self.leading_dot_float(start, nl));
                } else {
                    (Dot, 1)
                }
            }
            b':' => {
                if two(b':') {
                    (ColonColon, 2)
                } else {
                    (Colon, 1)
                }
            }
            b'-' => {
                if two(b'>') {
                    (Arrow, 2)
                } else if two(b'=') {
                    (MinusEq, 2)
                } else {
                    (Minus, 1)
                }
            }
            b'=' => {
                if two(b'>') {
                    (FatArrow, 2)
                } else if two(b'=') {
                    (EqEq, 2)
                } else {
                    (Eq, 1)
                }
            }
            b'!' => {
                if two(b'=') {
                    (Ne, 2)
                } else {
                    (Bang, 1)
                }
            }
            b'<' => {
                if two(b'<') {
                    if self.peek_at(2) == b'=' {
                        (ShlEq, 3)
                    } else {
                        (Shl, 2)
                    }
                } else if two(b'=') {
                    (Le, 2)
                } else {
                    (Lt, 1)
                }
            }
            b'>' => {
                if two(b'>') {
                    if self.peek_at(2) == b'=' {
                        (ShrEq, 3)
                    } else {
                        (Shr, 2)
                    }
                } else if two(b'=') {
                    (Ge, 2)
                } else {
                    (Gt, 1)
                }
            }
            b'+' => {
                if two(b'=') {
                    (PlusEq, 2)
                } else {
                    (Plus, 1)
                }
            }
            b'*' => {
                if two(b'=') {
                    (StarEq, 2)
                } else {
                    (Star, 1)
                }
            }
            b'/' => {
                if two(b'=') {
                    (SlashEq, 2)
                } else {
                    (Slash, 1)
                }
            }
            b'%' => {
                if two(b'=') {
                    (PercentEq, 2)
                } else {
                    (Percent, 1)
                }
            }
            b'&' => {
                if two(b'&') {
                    (AmpAmp, 2)
                } else if two(b'=') {
                    (AmpEq, 2)
                } else {
                    (Amp, 1)
                }
            }
            b'|' => {
                if two(b'|') {
                    (PipePipe, 2)
                } else if two(b'=') {
                    (PipeEq, 2)
                } else {
                    (Pipe, 1)
                }
            }
            b'^' => {
                if two(b'=') {
                    (CaretEq, 2)
                } else {
                    (Caret, 1)
                }
            }
            _ => {
                let ch = self.char_at(self.pos);
                self.pos += ch.len_utf8();
                let span = Span::new(start, self.pos);
                let msg = if ch.is_alphabetic() {
                    format!("unexpected character `{ch}`: identifiers are ASCII (`[A-Za-z_][A-Za-z0-9_]*`)")
                } else {
                    format!("unexpected character `{}`", ch.escape_default())
                };
                self.err("E0001", msg, span);
                return Some(self.tok(Error, start, nl, TokenValue::None));
            }
        };
        self.pos += len;
        Some(self.tok(kind, start, nl, TokenValue::None))
    }

    /// True when the previous token ends an operand, so `.` followed by a
    /// digit is a tuple index (`pair.0`) rather than a float like `.5`.
    fn prev_ends_operand(&self) -> bool {
        use TokenKind::*;
        matches!(self.prev, Some(Ident | Int | Float | Str | Char | RParen | RBracket | RBrace | KwSelf | Question | KwTrue | KwFalse))
    }

    /// `.5`: report and lex as a float.
    fn leading_dot_float(&mut self, start: usize, nl: bool) -> Token {
        self.pos += 1;
        while self.pos < self.b.len() && (self.b[self.pos].is_ascii_digit() || self.b[self.pos] == b'_') {
            self.pos += 1;
        }
        let text = self.src[start..self.pos].replace('_', "");
        let value: f64 = format!("0{text}").parse().unwrap_or(0.0);
        let span = Span::new(start, self.pos);
        let fixed = format!("0{}", &self.src[start..self.pos]);
        self.err("E0004", "a float literal needs digits before the `.`", span)
            .fixes
            .push(Fix::replace(format!("write `{fixed}`"), span, fixed.clone()));
        self.tok(TokenKind::Float, start, nl, TokenValue::Float(value))
    }

    fn lex_number(&mut self, start: usize, nl: bool) -> Token {
        // A tuple index after `.`: digits only, never a float.
        if self.prev == Some(TokenKind::Dot) {
            while self.pos < self.b.len() && self.b[self.pos].is_ascii_digit() {
                self.pos += 1;
            }
            let v = self.src[start..self.pos].parse::<u64>().ok();
            return self.tok(TokenKind::Int, start, nl, TokenValue::Int(v));
        }
        let radix = if self.b[self.pos] == b'0' {
            match self.peek_at(1) {
                b'x' | b'X' => 16,
                b'o' | b'O' => 8,
                b'b' | b'B' => 2,
                _ => 10,
            }
        } else {
            10
        };
        if radix != 10 {
            self.pos += 2;
            let ds = self.pos;
            while self.pos < self.b.len() && (self.b[self.pos].is_ascii_alphanumeric() || self.b[self.pos] == b'_') {
                self.pos += 1;
            }
            let digits: String = self.src[ds..self.pos].chars().filter(|c| *c != '_').collect();
            let span = Span::new(start, self.pos);
            let value = if digits.is_empty() || !digits.chars().all(|c| c.is_digit(radix)) {
                let name = match radix {
                    16 => "hexadecimal",
                    8 => "octal",
                    _ => "binary",
                };
                self.err("E0004", format!("invalid {name} literal `{}`", &self.src[start..self.pos]), span);
                Some(0)
            } else {
                u64::from_str_radix(&digits, radix).ok()
            };
            return self.tok(TokenKind::Int, start, nl, TokenValue::Int(value));
        }
        self.digits();
        let mut is_float = false;
        if self.peek_at(0) == b'.' && self.peek_at(1).is_ascii_digit() {
            self.pos += 1;
            self.digits();
            is_float = true;
        } else if self.peek_at(0) == b'.' && self.peek_at(1) != b'.' && !is_ident_start(self.peek_at(1)) {
            // `1.` with nothing after the dot.
            self.pos += 1;
            let span = Span::new(start, self.pos);
            let fixed = format!("{}0", &self.src[start..self.pos]);
            self.err("E0004", "a float literal needs digits after the `.`", span)
                .fixes
                .push(Fix::replace(format!("write `{fixed}`"), span, fixed.clone()));
            let v = self.src[start..self.pos - 1].replace('_', "").parse::<f64>().unwrap_or(0.0);
            return self.tok(TokenKind::Float, start, nl, TokenValue::Float(v));
        }
        let e = self.peek_at(0);
        if (e == b'e' || e == b'E')
            && (self.peek_at(1).is_ascii_digit() || ((self.peek_at(1) == b'+' || self.peek_at(1) == b'-') && self.peek_at(2).is_ascii_digit()))
        {
            self.pos += 2;
            self.digits();
            is_float = true;
        }
        let num_end = self.pos;
        if self.pos < self.b.len() && is_ident_char(self.b[self.pos]) {
            while self.pos < self.b.len() && is_ident_char(self.b[self.pos]) {
                self.pos += 1;
            }
            let span = Span::new(start, self.pos);
            self.err("E0004", format!("invalid number literal `{}`: numbers have no suffixes", &self.src[start..self.pos]), span);
        }
        let text: String = self.src[start..num_end].chars().filter(|c| *c != '_').collect();
        if is_float {
            let v = text.parse::<f64>().unwrap_or(0.0);
            self.tok(TokenKind::Float, start, nl, TokenValue::Float(v))
        } else {
            let v = text.parse::<u64>().ok();
            self.tok(TokenKind::Int, start, nl, TokenValue::Int(v))
        }
    }

    fn digits(&mut self) {
        while self.pos < self.b.len() && (self.b[self.pos].is_ascii_digit() || self.b[self.pos] == b'_') {
            self.pos += 1;
        }
    }

    fn lex_char(&mut self, start: usize) -> TokenValue {
        self.pos += 1;
        let mut chars: Vec<char> = Vec::new();
        let mut closed = false;
        while self.pos < self.b.len() {
            let c = self.b[self.pos];
            if c == b'\n' {
                break;
            }
            if c == b'\'' {
                self.pos += 1;
                closed = true;
                break;
            }
            if c == b'\\' {
                if let Some(ch) = self.escape(true) {
                    chars.push(ch);
                }
                continue;
            }
            let ch = self.char_at(self.pos);
            self.pos += ch.len_utf8();
            chars.push(ch);
        }
        let span = Span::new(start, self.pos);
        if !closed {
            self.err("E0010", "unterminated character literal", span);
            return TokenValue::Char(chars.first().copied().unwrap_or('\0'));
        }
        if chars.len() != 1 {
            let text = &self.src[start + 1..self.pos - 1];
            let d = self.err("E0010", "a character literal holds exactly one character", span);
            if chars.len() > 1 {
                d.notes.push("strings use double quotes".to_string());
                d.fixes.push(Fix::maybe("use a string", vec![Edit { span, replacement: format!("\"{}\"", text.replace('"', "\\\"")) }]));
            }
        }
        TokenValue::Char(chars.first().copied().unwrap_or('\0'))
    }

    /// Processes one escape at `self.pos` (which is at the backslash).
    /// Reports E0003 for unknown escapes and returns the character to use.
    fn escape(&mut self, in_char: bool) -> Option<char> {
        let start = self.pos;
        self.pos += 1;
        if self.pos >= self.b.len() || self.b[self.pos] == b'\n' {
            self.err("E0003", "a `\\` at the end of a line isn't an escape", Span::new(start, self.pos));
            return None;
        }
        let c = self.char_at(self.pos);
        self.pos += c.len_utf8();
        let out = match c {
            'n' => '\n',
            't' => '\t',
            'r' => '\r',
            '\\' => '\\',
            '"' => '"',
            '\'' => '\'',
            '$' => '$',
            '{' => '{',
            'u' => {
                if self.peek_at(0) != b'{' {
                    self.err("E0003", "a Unicode escape looks like `\\u{1F600}`", Span::new(start, self.pos));
                    return Some('u');
                }
                let hs = self.pos + 1;
                let mut he = hs;
                while he < self.b.len() && self.b[he].is_ascii_hexdigit() {
                    he += 1;
                }
                if he < self.b.len() && self.b[he] == b'}' && he > hs && he - hs <= 6 {
                    self.pos = he + 1;
                    match u32::from_str_radix(&self.src[hs..he], 16).ok().and_then(char::from_u32) {
                        Some(ch) => ch,
                        None => {
                            self.err("E0003", "this isn't a Unicode scalar value", Span::new(start, self.pos));
                            '\u{FFFD}'
                        }
                    }
                } else {
                    self.err("E0003", "a Unicode escape looks like `\\u{1F600}` (1 to 6 hex digits)", Span::new(start, self.pos));
                    return Some('u');
                }
            }
            other => {
                let span = Span::new(start, self.pos);
                let what = if in_char { "character" } else { "string" };
                let digit_follows = self.peek_at(0).is_ascii_digit();
                let d = self.err("E0003", format!("unknown escape `\\{}` in a {what}", other.escape_default()), span);
                if other == '}' {
                    d.notes.push("only `{` needs escaping: write `}` as is".to_string());
                    d.fixes.push(Fix::replace("remove the backslash", span, "}"));
                } else if other == '0' && !digit_follows {
                    d.notes.push("Glass has no `\\0`; write the NUL character as `\\u{0}`".to_string());
                    d.fixes.push(Fix::replace("write `\\u{0}`", span, "\\u{0}"));
                } else {
                    d.notes.push("valid escapes: \\n \\r \\t \\\\ \\\" \\' \\$ \\{ \\u{HEX}".to_string());
                }
                other
            }
        };
        Some(out)
    }

    /// Lexes a string literal starting at `start` (`self.pos` is at the
    /// opening quote; for a raw string, `start` is at the `r`).
    fn lex_string(&mut self, start: usize, raw: bool) -> TokenValue {
        if !raw && self.src[self.pos..].starts_with("\"\"\"") {
            return self.lex_multiline(start);
        }
        self.pos += 1;
        let mut segs: Vec<Seg> = Vec::new();
        let mut seg_start = self.pos;
        loop {
            if self.pos >= self.b.len() || self.b[self.pos] == b'\n' {
                segs.push(Seg::Raw(seg_start, self.pos));
                let span = Span::new(start, self.pos);
                let d = self.err("E0002", "unterminated string", span);
                d.notes.push("strings can't span lines: use `\\n`, or a `\"\"\"` string".to_string());
                break;
            }
            let c = self.b[self.pos];
            if c == b'"' {
                segs.push(Seg::Raw(seg_start, self.pos));
                self.pos += 1;
                break;
            }
            if raw {
                self.pos += 1;
                continue;
            }
            if c == b'\\' {
                self.pos += 1;
                if self.pos < self.b.len() && self.b[self.pos] != b'\n' {
                    self.pos += self.char_at(self.pos).len_utf8();
                }
                continue;
            }
            if c == b'$' && self.peek_at(1) == b'{' {
                segs.push(Seg::Raw(seg_start, self.pos));
                let (tokens, span) = self.lex_interp(true);
                segs.push(Seg::Interp(tokens, span));
                seg_start = self.pos;
                continue;
            }
            self.pos += 1;
        }
        let kind = if raw { StrKind::Raw } else { StrKind::Plain };
        self.cook(kind, segs)
    }

    /// Lexes `${ ... }` starting at `self.pos` (at the `$`). Returns the inner
    /// tokens (ending with `Eof` at the closing brace) and the span of the
    /// whole interpolation.
    fn lex_interp(&mut self, single_line: bool) -> (Vec<Token>, Span) {
        let start = self.pos;
        self.pos += 2;
        let saved_prev = self.prev;
        self.prev = Some(TokenKind::LBrace);
        let mut tokens = Vec::new();
        let mut depth = 0usize;
        loop {
            match self.next_token(single_line) {
                None => {
                    // Newline inside a single-line string's interpolation.
                    let span = Span::new(start, self.pos);
                    self.err("E0002", "unterminated interpolation: `${` needs a closing `}` on the same line", span);
                    tokens.push(Token { kind: TokenKind::Eof, span: Span::empty(self.pos), nl_before: false, value: TokenValue::None });
                    break;
                }
                Some(t) => match t.kind {
                    TokenKind::LBrace => {
                        depth += 1;
                        tokens.push(t);
                    }
                    TokenKind::RBrace if depth == 0 => {
                        tokens.push(Token { kind: TokenKind::Eof, span: t.span, nl_before: t.nl_before, value: TokenValue::None });
                        break;
                    }
                    TokenKind::RBrace => {
                        depth -= 1;
                        tokens.push(t);
                    }
                    TokenKind::Eof => {
                        let span = Span::new(start, self.pos);
                        self.err("E0002", "unterminated interpolation: `${` needs a closing `}`", span);
                        tokens.push(t);
                        break;
                    }
                    _ => tokens.push(t),
                },
            }
        }
        self.prev = saved_prev;
        (tokens, Span::new(start, self.pos))
    }

    /// `"""` strings: content starts on the line after the opening quotes,
    /// and the indentation of the closing quotes' line is removed from every
    /// line. The newline before the closing line isn't part of the value.
    fn lex_multiline(&mut self, start: usize) -> TokenValue {
        self.pos += 3;
        let line_end = self.src[self.pos..].find('\n').map(|i| self.pos + i).unwrap_or(self.b.len());
        let rest = &self.src[self.pos..line_end];
        // `"""text"""` on one line (Python's habit) is read as a one-line string, so the
        // rest of the file isn't swallowed; it is reported, with a fix, once its end is known.
        let one_line = !rest.trim().is_empty() && rest.contains("\"\"\"");
        if !one_line && !rest.trim().is_empty() {
            let span = Span::new(self.pos, line_end);
            let d = self.err("E0015", "a `\"\"\"` string starts on the line after the opening `\"\"\"`", span);
            d.notes.push("for a one-line string, use `\"...\"`".to_string());
        }
        if !one_line && line_end >= self.b.len() {
            self.pos = self.b.len();
            self.err("E0002", "unterminated `\"\"\"` string", Span::new(start, self.pos));
            return TokenValue::Str(Box::new(StrToken { kind: StrKind::Multiline, parts: Vec::new(), suspects: Vec::new() }));
        }
        if !one_line {
            self.pos = line_end + 1;
        }
        let content_start = self.pos;
        let mut segs: Vec<Seg> = Vec::new();
        let mut seg_start = self.pos;
        let mut close: Option<usize> = None;
        loop {
            if self.pos >= self.b.len() {
                segs.push(Seg::Raw(seg_start, self.pos));
                self.err("E0002", "unterminated `\"\"\"` string", Span::new(start, self.pos));
                break;
            }
            if self.b[self.pos..].starts_with(b"\"\"\"") {
                segs.push(Seg::Raw(seg_start, self.pos));
                close = Some(self.pos);
                self.pos += 3;
                break;
            }
            let c = self.b[self.pos];
            if c == b'\\' {
                self.pos += 1;
                if self.pos < self.b.len() && self.b[self.pos] != b'\n' {
                    self.pos += self.char_at(self.pos).len_utf8();
                }
                continue;
            }
            if c == b'$' && self.peek_at(1) == b'{' {
                segs.push(Seg::Raw(seg_start, self.pos));
                let (tokens, span) = self.lex_interp(false);
                segs.push(Seg::Interp(tokens, span));
                seg_start = self.pos;
                continue;
            }
            self.pos += 1;
        }
        let close_pos = close.unwrap_or(self.b.len());
        if one_line {
            let end = (close_pos + 3).min(self.b.len());
            let fixed = self.one_line_str(&segs);
            let d = self.err("E0015", "a `\"\"\"` string starts on the line after the opening `\"\"\"`", Span::new(start, end));
            d.notes.push("for a one-line string, use `\"...\"`".to_string());
            d.fixes.push(Fix::replace("use `\"...\"`", Span::new(start, end), fixed));
            return self.cook(StrKind::Multiline, segs);
        }
        // The closing line and its indentation.
        let close_line_start = self.src[content_start..close_pos].rfind('\n').map(|i| content_start + i + 1).unwrap_or(content_start);
        let before_close = &self.src[close_line_start..close_pos];
        let (indent, content_end) = if before_close.chars().all(|c| c == ' ' || c == '\t') {
            let end = if close_line_start > content_start { close_line_start - 1 } else { content_start };
            (before_close.to_string(), end)
        } else {
            if close.is_some() {
                let span = Span::new(close_pos, close_pos + 3);
                self.err("E0015", "the closing `\"\"\"` goes on its own line", span);
            }
            (String::new(), close_pos)
        };
        // Interpolation spans: lines starting inside them aren't string lines.
        let interp_spans: Vec<Span> = segs.iter().filter_map(|s| if let Seg::Interp(_, sp) = s { Some(*sp) } else { None }).collect();
        let in_interp = |p: usize| interp_spans.iter().any(|s| p > s.start as usize && p < s.end as usize);
        let mut skips: Vec<(usize, usize)> = Vec::new();
        let mut ls = content_start;
        while ls < content_end {
            let le = self.src[ls..content_end].find('\n').map(|i| ls + i).unwrap_or(content_end);
            if !in_interp(ls) {
                let line = &self.src[ls..le];
                let ws = line.len() - line.trim_start_matches([' ', '\t', '\r']).len();
                if ws == line.len() {
                    skips.push((ls, le));
                } else if line.starts_with(&indent) {
                    skips.push((ls, ls + indent.len()));
                } else {
                    let span = Span::new(ls, ls + ws);
                    let d = self.err("E0015", "this line is indented less than the closing `\"\"\"`", span);
                    d.notes.push("every line of a `\"\"\"` string starts with the closing delimiter's indentation".to_string());
                    skips.push((ls, ls + ws));
                }
            }
            ls = le + 1;
        }
        // Clip raw segments to the content and remove the skipped ranges.
        let mut clipped: Vec<Seg> = Vec::new();
        for seg in segs {
            match seg {
                Seg::Raw(s, e) => {
                    let (s, e) = (s.max(content_start), e.min(content_end));
                    let mut cur = s;
                    for &(a, b) in &skips {
                        if b <= cur || a >= e {
                            continue;
                        }
                        if a > cur {
                            clipped.push(Seg::Raw(cur, a));
                        }
                        cur = cur.max(b);
                    }
                    if cur < e {
                        clipped.push(Seg::Raw(cur, e));
                    }
                }
                interp => clipped.push(interp),
            }
        }
        self.cook(StrKind::Multiline, clipped)
    }

    /// The `"..."` literal with the value of a one-line `"""` string: `"` gets a backslash
    /// outside interpolations. Escapes mean the same in both.
    fn one_line_str(&self, segs: &[Seg]) -> String {
        let mut out = String::from("\"");
        for seg in segs {
            match seg {
                Seg::Raw(s, e) => {
                    let mut cs = self.src[*s..*e].chars();
                    while let Some(c) = cs.next() {
                        match c {
                            '\\' => {
                                out.push(c);
                                if let Some(n) = cs.next() {
                                    out.push(n);
                                }
                            }
                            '"' => out.push_str("\\\""),
                            c => out.push(c),
                        }
                    }
                }
                Seg::Interp(_, sp) => out.push_str(&self.src[sp.start as usize..sp.end as usize]),
            }
        }
        out.push('"');
        out
    }

    /// Turns raw segments into string parts: processes escapes, merges text,
    /// and records mistaken-interpolation suspects.
    fn cook(&mut self, kind: StrKind, segs: Vec<Seg>) -> TokenValue {
        let mut parts: Vec<StrTokPart> = Vec::new();
        let mut suspects: Vec<Suspect> = Vec::new();
        let mut buf = String::new();
        let mut buf_span: Option<Span> = None;
        let saved = self.pos;
        for seg in segs {
            match seg {
                Seg::Raw(s, e) => {
                    if s >= e {
                        continue;
                    }
                    buf_span = Some(match buf_span {
                        Some(sp) => sp.to(Span::new(s, e)),
                        None => Span::new(s, e),
                    });
                    if kind == StrKind::Raw {
                        buf.push_str(&self.src[s..e]);
                        continue;
                    }
                    self.pos = s;
                    while self.pos < e {
                        let c = self.b[self.pos];
                        if c == b'\\' {
                            if let Some(ch) = self.escape(false) {
                                buf.push(ch);
                            }
                            continue;
                        }
                        if c == b'{' && (self.pos == 0 || !matches!(self.b[self.pos - 1], b'{' | b'$')) {
                            if let Some((path, end)) = self.suspect_path(self.pos + 1, e) {
                                if end < e && self.b[end] == b'}' && self.b.get(end + 1) != Some(&b'}') {
                                    suspects.push(Suspect { kind: SuspectKind::Brace, path, span: Span::new(self.pos, end + 1), spec: None });
                                } else if end < e && self.b[end] == b':' {
                                    // `{x:.2f}`, `{n:>4}`, `{x:?}`: a format spec from Python, Rust or C#.
                                    let close = (end + 1..e.min(end + 18)).find(|&i| matches!(self.b[i], b'}' | b'{' | b'"' | b'\\' | b'\n'));
                                    if let Some(close) = close.filter(|&i| self.b[i] == b'}' && i > end + 1) {
                                        let spec = self.src[end + 1..close].to_string();
                                        suspects.push(Suspect { kind: SuspectKind::Brace, path, span: Span::new(self.pos, close + 1), spec: Some(spec) });
                                    }
                                }
                            }
                        }
                        if c == b'$' {
                            if let Some((path, _)) = self.suspect_path(self.pos + 1, e) {
                                let first = path.split('.').next().unwrap_or("").to_string();
                                let end = self.pos + 1 + first.len();
                                suspects.push(Suspect { kind: SuspectKind::Dollar, path: first, span: Span::new(self.pos, end), spec: None });
                            }
                        }
                        let ch = self.char_at(self.pos);
                        self.pos += ch.len_utf8();
                        buf.push(ch);
                    }
                }
                Seg::Interp(tokens, span) => {
                    if let Some(sp) = buf_span.take() {
                        parts.push(StrTokPart::Text { value: std::mem::take(&mut buf), span: sp });
                    }
                    parts.push(StrTokPart::Interp { tokens, span });
                }
            }
        }
        if let Some(sp) = buf_span {
            parts.push(StrTokPart::Text { value: buf, span: sp });
        }
        self.pos = saved;
        TokenValue::Str(Box::new(StrToken { kind, parts, suspects }))
    }

    /// Reads `ident(.ident)*` starting at `at` (not past `limit`).
    fn suspect_path(&self, at: usize, limit: usize) -> Option<(String, usize)> {
        let mut p = at;
        if p >= limit || !is_ident_start(self.b[p]) {
            return None;
        }
        loop {
            if p >= limit || !is_ident_start(self.b[p]) {
                return None;
            }
            while p < limit && is_ident_char(self.b[p]) {
                p += 1;
            }
            if p < limit && self.b[p] == b'.' && p + 1 < limit && is_ident_start(self.b[p + 1]) {
                p += 1;
                continue;
            }
            break;
        }
        Some((self.src[at..p].to_string(), p))
    }
}
