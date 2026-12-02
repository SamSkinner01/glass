//! `std.json`: a value tree, a strict RFC 8259 parser, a streaming writer, and the helpers the
//! VM's typed `decode` needs (STDLIB.md "std.json", decisions D14 and D15).
//!
//! # Decoding into typed values
//!
//! [`parse`] produces a [`JsonValue`] tree; the VM walks it with its type metadata, tracking a
//! [`JsonPath`], and reports mismatches with [`JsonError::shape`] (e.g.
//! `JsonError.Shape(path: "$.items[3].name", expected: "String", found: "number 3")`).
//! [`JsonValue::as_int`] implements D14: a number decodes into an `Int` only if it is
//! integral and in range (`8` and `8.0` work, `8.5` doesn't).
//!
//! # Encoding
//!
//! The VM drives a [`JsonWriter`] directly from its values, so encoding needs no
//! intermediate tree and no recursion. [`encode`] and [`encode_pretty`] encode a tree with the
//! same writer. Output is compact (no spaces) or pretty (2-space indent); keys come in the
//! order they are written (struct field order, map insertion order).
//!
//! Integers are kept apart from floats ([`JsonValue::Int`]) so 64-bit IDs survive a round
//! trip. The Glass `json.Value` has a single `Number(Float)`; the VM converts `Int(n)` to
//! `Number(n as f64)` there.

use crate::show;
use indexmap::IndexMap;
use std::fmt::{self, Write as _};

/// Parser nesting limit. Deeper input is a `Syntax` error rather than a stack overflow.
pub const MAX_DEPTH: usize = 1000;

/// A JSON value. `Object` keeps keys in insertion order; equality ignores key order (D3) and
/// compares numbers by value (`Int(1) == Float(1.0)`).
#[derive(Debug, Clone)]
pub enum JsonValue {
    Null,
    Bool(bool),
    /// An integer literal (no fraction or exponent) that fits in `i64`.
    Int(i64),
    /// Any other number. Never NaN or infinite when produced by [`parse`].
    Float(f64),
    String(String),
    Array(Vec<JsonValue>),
    Object(IndexMap<String, JsonValue>),
}

impl PartialEq for JsonValue {
    fn eq(&self, other: &Self) -> bool {
        use JsonValue::*;
        match (self, other) {
            (Null, Null) => true,
            (Bool(a), Bool(b)) => a == b,
            (Int(a), Int(b)) => a == b,
            (Float(a), Float(b)) => a == b,
            (Int(a), Float(b)) | (Float(b), Int(a)) => float_as_int(*b) == Some(*a),
            (String(a), String(b)) => a == b,
            (Array(a), Array(b)) => a == b,
            (Object(a), Object(b)) => a == b,
            _ => false,
        }
    }
}

/// `f` as an `Int` if it is integral and in range (D14).
fn float_as_int(f: f64) -> Option<i64> {
    const LIMIT: f64 = 9_223_372_036_854_775_808.0;
    (f.fract() == 0.0 && (-LIMIT..LIMIT).contains(&f)).then_some(f as i64)
}

impl JsonValue {
    /// The value as an `Int`, per D14: an `Int`, or a `Float` that is integral and in range.
    pub fn as_int(&self) -> Option<i64> {
        match self {
            JsonValue::Int(n) => Some(*n),
            JsonValue::Float(f) => float_as_int(*f),
            _ => None,
        }
    }

    /// The value as a `Float`: any number.
    pub fn as_float(&self) -> Option<f64> {
        match self {
            JsonValue::Int(n) => Some(*n as f64),
            JsonValue::Float(f) => Some(*f),
            _ => None,
        }
    }

    pub fn as_bool(&self) -> Option<bool> {
        match self {
            JsonValue::Bool(b) => Some(*b),
            _ => None,
        }
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            JsonValue::String(s) => Some(s),
            _ => None,
        }
    }

    pub fn as_array(&self) -> Option<&[JsonValue]> {
        match self {
            JsonValue::Array(a) => Some(a),
            _ => None,
        }
    }

    pub fn as_object(&self) -> Option<&IndexMap<String, JsonValue>> {
        match self {
            JsonValue::Object(o) => Some(o),
            _ => None,
        }
    }

    pub fn is_null(&self) -> bool {
        matches!(self, JsonValue::Null)
    }

    /// `obj[key]` for objects; `None` for a missing key or a non-object.
    pub fn get(&self, key: &str) -> Option<&JsonValue> {
        self.as_object().and_then(|o| o.get(key))
    }

    /// A short description for `JsonError.Shape`'s `found`: `null`, `bool true`, `number 8.5`,
    /// `string "abc"` (truncated), `array of 3 items`, `object`.
    pub fn describe(&self) -> String {
        match self {
            JsonValue::Null => "null".into(),
            JsonValue::Bool(b) => format!("bool {b}"),
            JsonValue::Int(n) => format!("number {n}"),
            JsonValue::Float(f) => format!("number {}", show::float(*f)),
            JsonValue::String(s) => {
                const MAX: usize = 40;
                let mut t: String = s.chars().take(MAX).collect();
                let cut = t.len() < s.len();
                let mut out = String::from("string ");
                if cut {
                    t.push_str("...");
                }
                write_json_string(&mut out, &t);
                out
            }
            JsonValue::Array(a) => match a.len() {
                1 => "array of 1 item".into(),
                n => format!("array of {n} items"),
            },
            JsonValue::Object(_) => "object".into(),
        }
    }
}

// ---------------------------------------------------------------------------------------
// Errors and paths

/// Mirrors Glass `json.JsonError`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum JsonError {
    /// The text isn't JSON. `line` and `col` are 1-based; `col` counts characters.
    Syntax { line: i64, col: i64, detail: String },
    /// Valid JSON of the wrong shape for the target type.
    Shape { path: String, expected: String, found: String },
    /// The decoded value broke a struct invariant.
    Invariant { path: String, detail: String },
}

impl JsonError {
    /// A shape error at `path`. `found` is `None` for a missing key.
    pub fn shape(path: &JsonPath, expected: impl Into<String>, found: Option<&JsonValue>) -> JsonError {
        JsonError::Shape {
            path: path.to_string(),
            expected: expected.into(),
            found: found.map_or_else(|| "missing".to_string(), JsonValue::describe),
        }
    }

    /// An invariant failure at `path`; `detail` names the failed clause.
    pub fn invariant(path: &JsonPath, detail: impl Into<String>) -> JsonError {
        JsonError::Invariant { path: path.to_string(), detail: detail.into() }
    }
}

impl fmt::Display for JsonError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        use show::Field::*;
        match self {
            JsonError::Syntax { line, col, detail } => show::fmt_variant(
                f,
                "JsonError",
                "Syntax",
                &[("line", Int(*line)), ("col", Int(*col)), ("detail", Str(detail))],
            ),
            JsonError::Shape { path, expected, found } => show::fmt_variant(
                f,
                "JsonError",
                "Shape",
                &[("path", Str(path)), ("expected", Str(expected)), ("found", Str(found))],
            ),
            JsonError::Invariant { path, detail } => {
                show::fmt_variant(f, "JsonError", "Invariant", &[("path", Str(path)), ("detail", Str(detail))])
            }
        }
    }
}

impl std::error::Error for JsonError {}

/// One step of a [`JsonPath`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PathSeg {
    Key(String),
    Index(usize),
}

/// The location of a value inside a document, rendered like `$.repos[2].name`. Keys that
/// aren't identifiers use brackets: `$["first name"]`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct JsonPath {
    segs: Vec<PathSeg>,
}

impl JsonPath {
    /// `$`.
    pub fn root() -> JsonPath {
        JsonPath::default()
    }

    pub fn push_key(&mut self, key: &str) {
        self.segs.push(PathSeg::Key(key.to_owned()));
    }

    pub fn push_index(&mut self, i: usize) {
        self.segs.push(PathSeg::Index(i));
    }

    pub fn pop(&mut self) {
        self.segs.pop();
    }

    pub fn segments(&self) -> &[PathSeg] {
        &self.segs
    }
}

fn is_identifier(s: &str) -> bool {
    let mut b = s.bytes();
    matches!(b.next(), Some(c) if c.is_ascii_alphabetic() || c == b'_') && b.all(|c| c.is_ascii_alphanumeric() || c == b'_')
}

impl fmt::Display for JsonPath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut out = String::from("$");
        for seg in &self.segs {
            match seg {
                PathSeg::Key(k) if is_identifier(k) => {
                    out.push('.');
                    out.push_str(k);
                }
                PathSeg::Key(k) => {
                    out.push('[');
                    write_json_string(&mut out, k);
                    out.push(']');
                }
                PathSeg::Index(i) => {
                    let _ = write!(out, "[{i}]");
                }
            }
        }
        f.write_str(&out)
    }
}

// ---------------------------------------------------------------------------------------
// Parser

/// Parses `text` as one JSON value (RFC 8259, strict): no comments, trailing commas, single
/// quotes, `NaN`, leading zeros or unescaped control characters. Surrounding whitespace
/// (space, tab, LF, CR) is allowed. Duplicate keys: the last value wins, at the first key's
/// position. Lone surrogate escapes (`"\uD800"`) and numbers that overflow `f64` are
/// errors. Nesting is limited to [`MAX_DEPTH`].
pub fn parse(text: &str) -> Result<JsonValue, JsonError> {
    let mut p = Parser { src: text, b: text.as_bytes(), pos: 0 };
    p.ws();
    let v = p.value()?;
    p.ws();
    if p.pos < p.b.len() {
        return Err(p.err(format!("unexpected {} after the JSON value", p.found())));
    }
    Ok(v)
}

struct Parser<'a> {
    src: &'a str,
    b: &'a [u8],
    pos: usize,
}

impl<'a> Parser<'a> {
    fn err_at(&self, pos: usize, detail: impl Into<String>) -> JsonError {
        let before = &self.src[..pos.min(self.src.len())];
        let line_start = before.rfind('\n').map_or(0, |i| i + 1);
        let line = before.bytes().filter(|&c| c == b'\n').count() as i64 + 1;
        let col = before[line_start..].chars().count() as i64 + 1;
        JsonError::Syntax { line, col, detail: detail.into() }
    }

    fn err(&self, detail: impl Into<String>) -> JsonError {
        self.err_at(self.pos, detail)
    }

    /// The character at the current position, described for an error message.
    fn found(&self) -> String {
        match self.src[self.pos..].chars().next() {
            None => "end of input".into(),
            Some(c) if c.is_control() || c.is_whitespace() => format!("U+{:04X}", c as u32),
            Some(c) => format!("`{c}`"),
        }
    }

    /// "expected {what}, found {x}" (`x` is "end of input" at the end).
    fn expected(&self, what: &str) -> JsonError {
        self.err(format!("expected {what}, found {}", self.found()))
    }

    fn ws(&mut self) {
        while let Some(&c) = self.b.get(self.pos) {
            if matches!(c, b' ' | b'\t' | b'\n' | b'\r') {
                self.pos += 1;
            } else {
                break;
            }
        }
    }

    fn peek(&self) -> Option<u8> {
        self.b.get(self.pos).copied()
    }

    /// Parses one value, iteratively: open containers live on an explicit stack, so nesting
    /// depth never touches the Rust stack.
    fn value(&mut self) -> Result<JsonValue, JsonError> {
        enum Open {
            Arr(Vec<JsonValue>),
            /// The fields so far and the key whose value is being parsed.
            Obj(IndexMap<String, JsonValue>, String),
        }
        let mut stack: Vec<Open> = Vec::new();
        loop {
            // Parse the start of a value; containers with items push a frame and continue.
            self.ws();
            let mut v = match self.peek() {
                Some(c @ (b'[' | b'{')) => {
                    if stack.len() >= MAX_DEPTH {
                        return Err(self.err(format!("nesting is deeper than {MAX_DEPTH} levels")));
                    }
                    self.pos += 1;
                    self.ws();
                    if c == b'[' {
                        if self.peek() == Some(b']') {
                            self.pos += 1;
                            JsonValue::Array(Vec::new())
                        } else {
                            stack.push(Open::Arr(Vec::new()));
                            continue;
                        }
                    } else if self.peek() == Some(b'}') {
                        self.pos += 1;
                        JsonValue::Object(IndexMap::new())
                    } else {
                        let key = self.key()?;
                        stack.push(Open::Obj(IndexMap::new(), key));
                        continue;
                    }
                }
                _ => self.scalar()?,
            };
            // A value is complete: add it to its container, closing containers that end here.
            loop {
                match stack.last_mut() {
                    None => return Ok(v),
                    Some(Open::Arr(items)) => {
                        items.push(v);
                        self.ws();
                        match self.peek() {
                            Some(b',') => {
                                self.pos += 1;
                                self.ws();
                                if self.peek() == Some(b']') {
                                    return Err(self.err("trailing comma before `]`"));
                                }
                                break;
                            }
                            Some(b']') => {
                                self.pos += 1;
                                let Some(Open::Arr(items)) = stack.pop() else { unreachable!() };
                                v = JsonValue::Array(items);
                            }
                            _ => return Err(self.expected("`,` or `]` after an array item")),
                        }
                    }
                    Some(Open::Obj(fields, key)) => {
                        fields.insert(std::mem::take(key), v);
                        self.ws();
                        match self.peek() {
                            Some(b',') => {
                                self.pos += 1;
                                let next = self.key()?;
                                if let Some(Open::Obj(_, key)) = stack.last_mut() {
                                    *key = next;
                                }
                                break;
                            }
                            Some(b'}') => {
                                self.pos += 1;
                                let Some(Open::Obj(fields, _)) = stack.pop() else { unreachable!() };
                                v = JsonValue::Object(fields);
                            }
                            _ => return Err(self.expected("`,` or `}` after an object value")),
                        }
                    }
                }
            }
        }
    }

    /// An object key and its `:`.
    fn key(&mut self) -> Result<String, JsonError> {
        self.ws();
        match self.peek() {
            Some(b'"') => {}
            Some(b'}') => return Err(self.err("trailing comma before `}`")),
            Some(b'\'') => return Err(self.err("JSON strings use double quotes, not single quotes")),
            _ => return Err(self.expected("a key in double quotes")),
        }
        let key = self.string()?;
        self.ws();
        if self.peek() != Some(b':') {
            return Err(self.expected("`:` after an object key"));
        }
        self.pos += 1;
        Ok(key)
    }

    fn scalar(&mut self) -> Result<JsonValue, JsonError> {
        match self.peek() {
            None => Err(self.err("expected a JSON value, found end of input")),
            Some(b'"') => Ok(JsonValue::String(self.string()?)),
            Some(b'-' | b'0'..=b'9') => self.number(),
            Some(b't') => self.literal("true", JsonValue::Bool(true)),
            Some(b'f') => self.literal("false", JsonValue::Bool(false)),
            Some(b'n') => self.literal("null", JsonValue::Null),
            Some(b'/') => Err(self.err("comments aren't allowed in JSON")),
            Some(b'\'') => Err(self.err("JSON strings use double quotes, not single quotes")),
            Some(b'N' | b'I') => Err(self.err("NaN and Infinity aren't JSON values")),
            Some(_) => Err(self.expected("a JSON value")),
        }
    }

    fn literal(&mut self, word: &str, v: JsonValue) -> Result<JsonValue, JsonError> {
        if self.b[self.pos..].starts_with(word.as_bytes()) {
            self.pos += word.len();
            Ok(v)
        } else {
            Err(self.expected("a JSON value"))
        }
    }

    fn string(&mut self) -> Result<String, JsonError> {
        let open = self.pos;
        self.pos += 1; // "
        let mut out = String::new();
        loop {
            let run_start = self.pos;
            while let Some(&c) = self.b.get(self.pos) {
                if c == b'"' || c == b'\\' || c < 0x20 {
                    break;
                }
                self.pos += 1;
            }
            out.push_str(&self.src[run_start..self.pos]);
            match self.peek() {
                None => return Err(self.err_at(open, "unterminated string")),
                Some(b'"') => {
                    self.pos += 1;
                    return Ok(out);
                }
                Some(b'\\') => self.escape(&mut out)?,
                Some(c) => {
                    let hint = match c {
                        b'\n' => " (write it as \\n)",
                        b'\t' => " (write it as \\t)",
                        b'\r' => " (write it as \\r)",
                        _ => "",
                    };
                    return Err(self.err(format!("unescaped control character U+{c:04X} in a string{hint}")));
                }
            }
        }
    }

    fn escape(&mut self, out: &mut String) -> Result<(), JsonError> {
        let at = self.pos;
        self.pos += 1; // backslash
        let c = match self.peek() {
            None => return Err(self.err_at(at, "unterminated string")),
            Some(c) => c,
        };
        self.pos += 1;
        let ch = match c {
            b'"' => '"',
            b'\\' => '\\',
            b'/' => '/',
            b'b' => '\u{8}',
            b'f' => '\u{c}',
            b'n' => '\n',
            b'r' => '\r',
            b't' => '\t',
            b'u' => {
                let hi = self.hex4(at)?;
                if (0xD800..0xDC00).contains(&hi) {
                    if self.b[self.pos..].starts_with(b"\\u") {
                        let at2 = self.pos;
                        self.pos += 2;
                        let lo = self.hex4(at2)?;
                        if (0xDC00..0xE000).contains(&lo) {
                            let cp = 0x10000 + ((hi - 0xD800) << 10) + (lo - 0xDC00);
                            out.push(char::from_u32(cp).expect("valid surrogate pair"));
                            return Ok(());
                        }
                    }
                    return Err(self.err_at(at, format!("lone surrogate \\u{hi:04X}")));
                }
                match char::from_u32(hi) {
                    Some(ch) => ch,
                    None => return Err(self.err_at(at, format!("lone surrogate \\u{hi:04X}"))),
                }
            }
            _ => {
                self.pos = at;
                let shown: String = self.src[at..].chars().take(2).collect();
                return Err(self.err(format!("invalid escape `{shown}`")));
            }
        };
        out.push(ch);
        Ok(())
    }

    fn hex4(&mut self, at: usize) -> Result<u32, JsonError> {
        let digits = self.b.get(self.pos..self.pos + 4).filter(|d| d.iter().all(u8::is_ascii_hexdigit));
        match digits {
            Some(d) => {
                self.pos += 4;
                Ok(u32::from_str_radix(std::str::from_utf8(d).expect("hex digits are ASCII"), 16).expect("4 hex digits"))
            }
            None => Err(self.err_at(at, "`\\u` must be followed by 4 hex digits")),
        }
    }

    fn digits(&mut self) -> usize {
        let start = self.pos;
        while matches!(self.peek(), Some(b'0'..=b'9')) {
            self.pos += 1;
        }
        self.pos - start
    }

    fn number(&mut self) -> Result<JsonValue, JsonError> {
        let start = self.pos;
        if self.peek() == Some(b'-') {
            self.pos += 1;
        }
        let int_start = self.pos;
        match self.digits() {
            0 => return Err(self.expected("a digit")),
            n if n > 1 && self.b[int_start] == b'0' => {
                return Err(self.err_at(int_start, "leading zeros aren't allowed in numbers"))
            }
            _ => {}
        }
        let mut integral = true;
        if self.peek() == Some(b'.') {
            self.pos += 1;
            integral = false;
            if self.digits() == 0 {
                return Err(self.expected("a digit after `.`"));
            }
        }
        if matches!(self.peek(), Some(b'e' | b'E')) {
            self.pos += 1;
            integral = false;
            if matches!(self.peek(), Some(b'+' | b'-')) {
                self.pos += 1;
            }
            if self.digits() == 0 {
                return Err(self.expected("a digit in the exponent"));
            }
        }
        let text = &self.src[start..self.pos];
        if integral {
            if text == "-0" {
                return Ok(JsonValue::Float(-0.0));
            }
            if let Ok(n) = text.parse::<i64>() {
                return Ok(JsonValue::Int(n));
            }
        }
        let f: f64 = text.parse().map_err(|_| self.err_at(start, "invalid number"))?;
        if !f.is_finite() {
            return Err(self.err_at(start, format!("number {text} is out of range")));
        }
        Ok(JsonValue::Float(f))
    }
}

// ---------------------------------------------------------------------------------------
// Writer

/// Writes `s` as a JSON string literal: escapes `"`, `\` and control characters (`\n`, `\t`,
/// ... or `\u00XX`); everything else, non-ASCII included, is written as is.
pub fn write_json_string(out: &mut String, s: &str) {
    out.push('"');
    let mut run = 0;
    for (i, c) in s.char_indices() {
        let esc = match c {
            '"' => "\\\"",
            '\\' => "\\\\",
            '\n' => "\\n",
            '\r' => "\\r",
            '\t' => "\\t",
            '\u{8}' => "\\b",
            '\u{c}' => "\\f",
            c if (c as u32) < 0x20 => "",
            _ => continue,
        };
        out.push_str(&s[run..i]);
        if esc.is_empty() {
            let _ = write!(out, "\\u{:04x}", c as u32);
        } else {
            out.push_str(esc);
        }
        run = i + c.len_utf8();
    }
    out.push_str(&s[run..]);
    out.push('"');
}

/// A streaming JSON encoder. Call the value methods in document order; containers are opened
/// and closed explicitly, and inside an object every value is preceded by [`JsonWriter::key`].
///
/// ```
/// use glass_runtime::json::JsonWriter;
/// let mut w = JsonWriter::compact();
/// w.begin_object();
/// w.key("id");
/// w.int(7);
/// w.key("tags");
/// w.begin_array();
/// w.string("a");
/// w.end_array();
/// w.end_object();
/// assert_eq!(w.finish(), r#"{"id":7,"tags":["a"]}"#);
/// ```
///
/// Floats are written as `print` shows them (`2.0`, `0.1`, `1.0e16`), which is valid JSON;
/// NaN and infinities, which JSON can't represent, are written as `null` (as JavaScript's
/// `JSON.stringify` does).
#[derive(Debug, Default)]
pub struct JsonWriter {
    out: String,
    pretty: bool,
    /// One entry per open container: whether it has an item yet.
    stack: Vec<bool>,
    after_key: bool,
}

impl JsonWriter {
    /// No whitespace at all (`json.encode`, D15).
    pub fn compact() -> JsonWriter {
        JsonWriter::default()
    }

    /// Two-space indentation, one item per line, `"key": value` (`json.encode_pretty`).
    pub fn pretty() -> JsonWriter {
        JsonWriter { pretty: true, ..JsonWriter::default() }
    }

    fn newline(&mut self) {
        self.out.push('\n');
        for _ in 0..self.stack.len() {
            self.out.push_str("  ");
        }
    }

    fn before_value(&mut self) {
        if self.after_key {
            self.after_key = false;
            return;
        }
        if let Some(has_items) = self.stack.last_mut() {
            let first = !*has_items;
            *has_items = true;
            if !first {
                self.out.push(',');
            }
            if self.pretty {
                self.newline();
            }
        }
    }

    pub fn null(&mut self) {
        self.before_value();
        self.out.push_str("null");
    }

    pub fn bool(&mut self, b: bool) {
        self.before_value();
        self.out.push_str(show::bool(b));
    }

    pub fn int(&mut self, n: i64) {
        self.before_value();
        let _ = write!(self.out, "{n}");
    }

    pub fn float(&mut self, f: f64) {
        self.before_value();
        if f.is_finite() {
            show::write_float(&mut self.out, f);
        } else {
            self.out.push_str("null");
        }
    }

    pub fn string(&mut self, s: &str) {
        self.before_value();
        write_json_string(&mut self.out, s);
    }

    pub fn begin_array(&mut self) {
        self.before_value();
        self.out.push('[');
        self.stack.push(false);
    }

    pub fn end_array(&mut self) {
        self.close(']');
    }

    pub fn begin_object(&mut self) {
        self.before_value();
        self.out.push('{');
        self.stack.push(false);
    }

    /// The key of the next object member.
    pub fn key(&mut self, k: &str) {
        self.before_value();
        write_json_string(&mut self.out, k);
        self.out.push(':');
        if self.pretty {
            self.out.push(' ');
        }
        self.after_key = true;
    }

    pub fn end_object(&mut self) {
        self.close('}');
    }

    fn close(&mut self, c: char) {
        let had_items = self.stack.pop().unwrap_or(false);
        if had_items && self.pretty {
            self.newline();
        }
        self.out.push(c);
    }

    /// Writes a whole tree, iteratively (no recursion, whatever the depth).
    pub fn value(&mut self, v: &JsonValue) {
        enum Frame<'a> {
            Arr(std::slice::Iter<'a, JsonValue>),
            Obj(indexmap::map::Iter<'a, String, JsonValue>),
        }
        let mut stack: Vec<Frame> = Vec::new();
        let mut next = Some(v);
        loop {
            if let Some(v) = next.take() {
                match v {
                    JsonValue::Null => self.null(),
                    JsonValue::Bool(b) => self.bool(*b),
                    JsonValue::Int(n) => self.int(*n),
                    JsonValue::Float(f) => self.float(*f),
                    JsonValue::String(s) => self.string(s),
                    JsonValue::Array(items) => {
                        self.begin_array();
                        stack.push(Frame::Arr(items.iter()));
                    }
                    JsonValue::Object(fields) => {
                        self.begin_object();
                        stack.push(Frame::Obj(fields.iter()));
                    }
                }
            }
            match stack.last_mut() {
                None => return,
                Some(Frame::Arr(it)) => match it.next() {
                    Some(item) => next = Some(item),
                    None => {
                        stack.pop();
                        self.end_array();
                    }
                },
                Some(Frame::Obj(it)) => match it.next() {
                    Some((k, item)) => {
                        self.key(k);
                        next = Some(item);
                    }
                    None => {
                        stack.pop();
                        self.end_object();
                    }
                },
            }
        }
    }

    /// The encoded text.
    pub fn finish(self) -> String {
        self.out
    }
}

/// Compact encoding of a tree.
pub fn encode(v: &JsonValue) -> String {
    let mut w = JsonWriter::compact();
    w.value(v);
    w.finish()
}

/// Pretty encoding of a tree (2-space indent).
pub fn encode_pretty(v: &JsonValue) -> String {
    let mut w = JsonWriter::pretty();
    w.value(v);
    w.finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn syntax(text: &str) -> (i64, i64, String) {
        match parse(text).unwrap_err() {
            JsonError::Syntax { line, col, detail } => (line, col, detail),
            e => panic!("not a syntax error: {e:?}"),
        }
    }

    #[test]
    fn parses_values() {
        let v = parse(r#" {"a": [1, -2.5, true, null, "x\n\u00e9\ud83d\ude00"], "b": {}} "#).unwrap();
        let a = v.get("a").unwrap().as_array().unwrap();
        assert_eq!(a[0], JsonValue::Int(1));
        assert_eq!(a[1], JsonValue::Float(-2.5));
        assert_eq!(a[2], JsonValue::Bool(true));
        assert!(a[3].is_null());
        assert_eq!(a[4].as_str(), Some("x\né😀"));
        assert_eq!(v.get("b").unwrap().as_object().unwrap().len(), 0);
        assert_eq!(parse("42").unwrap(), JsonValue::Int(42));
        assert_eq!(parse("\"s\"").unwrap().as_str(), Some("s"));
    }

    #[test]
    fn numbers_keep_ints_exact() {
        assert_eq!(parse("9007199254740993").unwrap(), JsonValue::Int(9007199254740993));
        assert_eq!(parse("-9223372036854775808").unwrap(), JsonValue::Int(i64::MIN));
        assert!(matches!(parse("9223372036854775808").unwrap(), JsonValue::Float(_)));
        assert!(matches!(parse("1e2").unwrap(), JsonValue::Float(f) if f == 100.0));
        assert!(matches!(parse("-0").unwrap(), JsonValue::Float(f) if f == 0.0 && f.is_sign_negative()));
        assert!(matches!(parse("1E-2").unwrap(), JsonValue::Float(f) if f == 0.01));
    }

    #[test]
    fn int_decoding_follows_d14() {
        assert_eq!(parse("8").unwrap().as_int(), Some(8));
        assert_eq!(parse("8.0").unwrap().as_int(), Some(8));
        assert_eq!(parse("8.5").unwrap().as_int(), None);
        assert_eq!(parse("1e300").unwrap().as_int(), None);
        assert_eq!(parse("9223372036854775808").unwrap().as_int(), None);
        assert_eq!(parse("\"8\"").unwrap().as_int(), None);
        assert_eq!(parse("8").unwrap().as_float(), Some(8.0));
    }

    #[test]
    fn rejects_non_rfc8259() {
        let cases = [
            ("", "found end of input"),
            ("[1,]", "trailing comma before `]`"),
            ("{\"a\":1,}", "trailing comma before `}`"),
            ("{'a':1}", "double quotes"),
            ("[NaN]", "NaN and Infinity"),
            ("// c\n1", "comments"),
            ("01", "leading zeros"),
            ("1.", "after `.`"),
            ("1e", "exponent"),
            ("-", "expected a digit"),
            (".5", "expected a JSON value"),
            ("\"a\nb\"", "U+000A"),
            ("\"\\x\"", "invalid escape `\\x`"),
            ("\"\\ud800\"", "lone surrogate"),
            ("\"\\udc00\"", "lone surrogate"),
            ("\"\\u12\"", "4 hex digits"),
            ("\"abc", "unterminated string"),
            ("[1 2]", "expected `,` or `]`"),
            ("{\"a\" 1}", "expected `:`"),
            ("{1:2}", "expected a key"),
            ("1 2", "unexpected `2` after the JSON value"),
            ("tru", "expected a JSON value"),
            ("1e400", "out of range"),
            ("+1", "expected a JSON value"),
        ];
        for (text, want) in cases {
            let (_, _, detail) = syntax(text);
            assert!(detail.contains(want), "{text:?}: {detail}");
        }
    }

    #[test]
    fn error_positions_are_line_and_char_column() {
        assert_eq!(syntax("{\n  \"a\": [1,]\n}").0, 2);
        assert_eq!(syntax("{\n  \"a\": [1,]\n}").1, 11);
        // Columns count characters, not bytes.
        assert_eq!(syntax("[\"é\", x]").1, 7);
        assert_eq!(syntax("").0, 1);
    }

    #[test]
    fn depth_is_limited() {
        let deep = "[".repeat(MAX_DEPTH + 1);
        assert!(syntax(&deep).2.contains("nesting"));
        let ok = format!("{}{}", "[".repeat(MAX_DEPTH), "]".repeat(MAX_DEPTH));
        assert!(parse(&ok).is_ok());
    }

    #[test]
    fn duplicate_keys_last_wins() {
        let v = parse(r#"{"a":1,"b":2,"a":3}"#).unwrap();
        let o = v.as_object().unwrap();
        assert_eq!(o.keys().collect::<Vec<_>>(), ["a", "b"]);
        assert_eq!(o["a"], JsonValue::Int(3));
    }

    #[test]
    fn object_equality_ignores_order() {
        assert_eq!(parse(r#"{"a":1,"b":2}"#).unwrap(), parse(r#"{"b":2,"a":1}"#).unwrap());
        assert_eq!(parse("1").unwrap(), parse("1.0").unwrap());
        assert_ne!(parse("[1,2]").unwrap(), parse("[2,1]").unwrap());
    }

    #[test]
    fn encodes_compact_and_pretty() {
        let text = r#"{"name":"Ada","tags":["x","y"],"n":1,"f":2.0,"g":0.5,"z":null,"e":[],"o":{}}"#;
        let v = parse(text).unwrap();
        assert_eq!(encode(&v), text);
        let pretty = encode_pretty(&v);
        assert_eq!(
            pretty,
            "{\n  \"name\": \"Ada\",\n  \"tags\": [\n    \"x\",\n    \"y\"\n  ],\n  \"n\": 1,\n  \"f\": 2.0,\n  \"g\": 0.5,\n  \"z\": null,\n  \"e\": [],\n  \"o\": {}\n}"
        );
        assert_eq!(parse(&pretty).unwrap(), v);
    }

    #[test]
    fn encodes_strings_and_special_floats() {
        let mut w = JsonWriter::compact();
        w.begin_array();
        w.string("q\"b\\n\n\u{1}é/");
        w.float(f64::NAN);
        w.float(f64::INFINITY);
        w.float(1e16);
        w.float(-0.0);
        w.end_array();
        let out = w.finish();
        assert_eq!(out, r#"["q\"b\\n\n\u0001é/",null,null,1.0e16,-0.0]"#);
        let back = parse(&out).unwrap();
        assert_eq!(back.as_array().unwrap()[3], JsonValue::Float(1e16));
    }

    #[test]
    fn writer_handles_deep_trees_iteratively() {
        let mut v = JsonValue::Int(1);
        for _ in 0..100_000 {
            v = JsonValue::Array(vec![v]);
        }
        let s = encode(&v);
        assert_eq!(s.len(), 200_001);
        // Dropping a deep tree recurses; leak it here (the parser limits real input depth).
        std::mem::forget(v);
    }

    #[test]
    fn paths_and_shape_errors() {
        let mut p = JsonPath::root();
        assert_eq!(p.to_string(), "$");
        p.push_key("repos");
        p.push_index(2);
        p.push_key("name");
        assert_eq!(p.to_string(), "$.repos[2].name");
        p.pop();
        p.push_key("first name");
        assert_eq!(p.to_string(), "$.repos[2][\"first name\"]");
        let e = JsonError::shape(&p, "Int", Some(&JsonValue::String("42".into())));
        assert_eq!(
            e.to_string(),
            r#"JsonError.Shape(path: "$.repos[2][\"first name\"]", expected: "Int", found: "string \"42\"")"#
        );
        let missing = JsonError::shape(&JsonPath::root(), "Repo", None);
        assert!(matches!(missing, JsonError::Shape { ref found, .. } if found == "missing"));
        assert_eq!(JsonValue::Float(8.5).describe(), "number 8.5");
        assert_eq!(JsonValue::Array(vec![JsonValue::Null]).describe(), "array of 1 item");
        let long = JsonValue::String("x".repeat(100)).describe();
        assert!(long.ends_with("...\"") && long.len() < 60, "{long}");
        let inv = JsonError::invariant(&JsonPath::root(), "start <= end");
        assert_eq!(inv.to_string(), r#"JsonError.Invariant(path: "$", detail: "start <= end")"#);
        let syn = parse("[").unwrap_err();
        assert_eq!(
            syn.to_string(),
            r#"JsonError.Syntax(line: 1, col: 2, detail: "expected a JSON value, found end of input")"#
        );
    }
}
