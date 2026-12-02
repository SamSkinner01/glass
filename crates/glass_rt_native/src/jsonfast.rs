//! `json.decode` straight from the text into native values, for the shapes typed decoding
//! usually meets: `Int`, `Float`, `Bool`, `String`, `List`, `Option` and structs without
//! invariants or field defaults. The VM's decoder (`glass_vm::codec`, run through the
//! effect bridge) parses into a JSON tree, then into VM values, which are then converted:
//! three copies of the document. This path builds the result directly (ADR-233).
//!
//! The VM's decoder stays the reference. This path is stricter than it: whatever it doesn't
//! accept (a syntax or shape error, a duplicate key, a `\u` escape it doesn't need to handle,
//! another type) makes it give up, and the call goes to the VM's decoder, which produces the
//! same value or the exact error. A first pass checks the whole text against the type without
//! allocating, so giving up never leaves half-built values; a second pass builds.

use crate::list;
use crate::reflect::Reflect;
use crate::string::{self, GStr};
use glass_ir::{Type, TypeId, OPTION_SOME, RESULT_OK};
use std::ptr;

/// Nesting deeper than this gives up (the VM's parser allows 1000; this one recurses).
const MAX_DEPTH: usize = 256;

enum Shape {
    Int,
    Float,
    Bool,
    Str,
    List { elem: Box<Shape>, size: usize },
    /// `Option[T]`: `size` bytes, tag `OPTION_SOME` with the value at `at`.
    Opt { inner: Box<Shape>, size: usize, at: usize },
    Struct { fields: Vec<Field>, size: usize },
}

struct Field {
    name: String,
    at: usize,
    shape: Shape,
    /// May be missing (an `Option`): then it stays `None`.
    optional: bool,
}

fn shape(r: &Reflect, t: TypeId, depth: usize) -> Option<Shape> {
    if depth > 32 {
        return None;
    }
    let types = &r.types;
    Some(match types.get(t) {
        Type::Int => Shape::Int,
        Type::Float => Shape::Float,
        Type::Bool => Shape::Bool,
        Type::String => Shape::Str,
        Type::List(e) => Shape::List { elem: Box::new(shape(r, *e, depth + 1)?), size: r.size(*e).max(1) },
        Type::Enum(_) if types.is_option(t) => {
            let inner = types.option_inner(t)?;
            let l = r.layout(t);
            let var = l.variants.get(OPTION_SOME as usize)?;
            if var.boxed {
                return None;
            }
            let at = l.payload as usize + *var.offsets.first()? as usize;
            Shape::Opt { inner: Box::new(shape(r, inner, depth + 1)?), size: l.size as usize, at }
        }
        Type::Struct(_) => {
            let d = types.struct_def(t);
            if !d.invariants.is_empty() || d.fields.len() > 64 {
                return None;
            }
            let l = r.layout(t);
            let mut fields = Vec::with_capacity(d.fields.len());
            for (f, off) in d.fields.iter().zip(l.offsets.iter()) {
                if f.default.is_some() {
                    return None;
                }
                fields.push(Field {
                    name: f.wire_name().to_string(),
                    at: *off as usize,
                    shape: shape(r, f.ty, depth + 1)?,
                    optional: types.is_option(f.ty),
                });
            }
            Shape::Struct { fields, size: l.size as usize }
        }
        _ => return None,
    })
}

enum Num {
    Int(i64),
    Float(f64),
}

struct P<'a> {
    b: &'a [u8],
    pos: usize,
    /// Array lengths, in the order the arrays start (pass 1 records, pass 2 reads).
    lens: Vec<usize>,
    next_len: usize,
    buf: Vec<u8>,
}

impl P<'_> {
    #[inline]
    fn ws(&mut self) {
        while let Some(&c) = self.b.get(self.pos) {
            if matches!(c, b' ' | b'\t' | b'\n' | b'\r') {
                self.pos += 1;
            } else {
                break;
            }
        }
    }

    #[inline]
    fn peek(&self) -> Option<u8> {
        self.b.get(self.pos).copied()
    }

    fn eat(&mut self, c: u8) -> bool {
        if self.peek() == Some(c) {
            self.pos += 1;
            true
        } else {
            false
        }
    }

    fn literal(&mut self, word: &[u8]) -> bool {
        if self.b[self.pos..].starts_with(word) {
            self.pos += word.len();
            true
        } else {
            false
        }
    }

    fn digits(&mut self) -> usize {
        let start = self.pos;
        while matches!(self.peek(), Some(b'0'..=b'9')) {
            self.pos += 1;
        }
        self.pos - start
    }

    /// A number, classified as the VM's parser classifies it.
    fn number(&mut self) -> Option<Num> {
        let start = self.pos;
        self.eat(b'-');
        let int_start = self.pos;
        match self.digits() {
            0 => return None,
            n if n > 1 && self.b[int_start] == b'0' => return None,
            _ => {}
        }
        let mut integral = true;
        if self.eat(b'.') {
            integral = false;
            if self.digits() == 0 {
                return None;
            }
        }
        if matches!(self.peek(), Some(b'e' | b'E')) {
            self.pos += 1;
            integral = false;
            if matches!(self.peek(), Some(b'+' | b'-')) {
                self.pos += 1;
            }
            if self.digits() == 0 {
                return None;
            }
        }
        // ASCII digits and signs only.
        let text = unsafe { std::str::from_utf8_unchecked(&self.b[start..self.pos]) };
        if integral {
            if text == "-0" {
                return Some(Num::Float(-0.0));
            }
            if let Ok(n) = text.parse::<i64>() {
                return Some(Num::Int(n));
            }
        }
        let f: f64 = text.parse().ok()?;
        f.is_finite().then_some(Num::Float(f))
    }

    /// Checks a string literal (at `"`); `true` if it has escapes. Gives up on a `\u`
    /// escape that isn't a plain BMP character or a valid surrogate pair.
    fn check_string(&mut self) -> Option<bool> {
        if !self.eat(b'"') {
            return None;
        }
        let mut escaped = false;
        loop {
            let c = self.peek()?;
            self.pos += 1;
            match c {
                b'"' => return Some(escaped),
                b'\\' => {
                    escaped = true;
                    let e = self.peek()?;
                    self.pos += 1;
                    match e {
                        b'"' | b'\\' | b'/' | b'b' | b'f' | b'n' | b'r' | b't' => {}
                        b'u' => {
                            let hi = self.hex4()?;
                            if (0xD800..0xDC00).contains(&hi) {
                                if !self.literal(b"\\u") {
                                    return None;
                                }
                                let lo = self.hex4()?;
                                if !(0xDC00..0xE000).contains(&lo) {
                                    return None;
                                }
                            } else {
                                char::from_u32(hi)?;
                            }
                        }
                        _ => return None,
                    }
                }
                c if c < 0x20 => return None,
                _ => {}
            }
        }
    }

    fn hex4(&mut self) -> Option<u32> {
        let d = self.b.get(self.pos..self.pos + 4)?;
        if !d.iter().all(u8::is_ascii_hexdigit) {
            return None;
        }
        self.pos += 4;
        u32::from_str_radix(std::str::from_utf8(d).ok()?, 16).ok()
    }

    /// Pass 2: the string literal at `"` (already checked), unescaped.
    fn read_string(&mut self) -> GStr {
        let start = self.pos;
        self.pos += 1;
        let run = self.pos;
        while !matches!(self.b[self.pos], b'"' | b'\\') {
            self.pos += 1;
        }
        if self.b[self.pos] == b'"' {
            self.pos += 1;
            // Valid UTF-8: the document is a Glass string and the run ends at ASCII.
            return string::from_str(unsafe { std::str::from_utf8_unchecked(&self.b[run..self.pos - 1]) });
        }
        self.pos = start + 1;
        let mut out = std::mem::take(&mut self.buf);
        out.clear();
        loop {
            let c = self.b[self.pos];
            self.pos += 1;
            match c {
                b'"' => break,
                b'\\' => {
                    let e = self.b[self.pos];
                    self.pos += 1;
                    let ch = match e {
                        b'"' => '"',
                        b'\\' => '\\',
                        b'/' => '/',
                        b'b' => '\u{8}',
                        b'f' => '\u{c}',
                        b'n' => '\n',
                        b'r' => '\r',
                        b't' => '\t',
                        _ => {
                            let hi = self.hex4().unwrap_or(0);
                            let cp = if (0xD800..0xDC00).contains(&hi) {
                                self.pos += 2;
                                let lo = self.hex4().unwrap_or(0xDC00);
                                0x10000 + ((hi - 0xD800) << 10) + (lo - 0xDC00)
                            } else {
                                hi
                            };
                            char::from_u32(cp).unwrap_or('\u{FFFD}')
                        }
                    };
                    let mut tmp = [0u8; 4];
                    out.extend_from_slice(ch.encode_utf8(&mut tmp).as_bytes());
                }
                c => out.push(c),
            }
        }
        let s = string::from_str(unsafe { std::str::from_utf8_unchecked(&out) });
        self.buf = out;
        s
    }

    /// Pass 1: any value, checked as the VM's parser would accept it.
    fn skip(&mut self, depth: usize) -> Option<()> {
        self.ws();
        match self.peek()? {
            b'"' => {
                self.check_string()?;
            }
            b'-' | b'0'..=b'9' => {
                self.number()?;
            }
            b't' => self.literal(b"true").then_some(())?,
            b'f' => self.literal(b"false").then_some(())?,
            b'n' => self.literal(b"null").then_some(())?,
            b'[' => {
                if depth >= MAX_DEPTH {
                    return None;
                }
                self.pos += 1;
                self.ws();
                if !self.eat(b']') {
                    loop {
                        self.skip(depth + 1)?;
                        self.ws();
                        if self.eat(b']') {
                            break;
                        }
                        if !self.eat(b',') {
                            return None;
                        }
                    }
                }
            }
            b'{' => {
                if depth >= MAX_DEPTH {
                    return None;
                }
                self.pos += 1;
                self.ws();
                if !self.eat(b'}') {
                    loop {
                        self.ws();
                        self.check_string()?;
                        self.ws();
                        if !self.eat(b':') {
                            return None;
                        }
                        self.skip(depth + 1)?;
                        self.ws();
                        if self.eat(b'}') {
                            break;
                        }
                        if !self.eat(b',') {
                            return None;
                        }
                    }
                }
            }
            _ => return None,
        }
        Some(())
    }

    /// Pass 1: a value of shape `s`.
    fn check(&mut self, s: &Shape, depth: usize) -> Option<()> {
        self.ws();
        match s {
            Shape::Int => match self.number()? {
                Num::Int(_) => {}
                Num::Float(_) => return None,
            },
            Shape::Float => {
                self.number()?;
            }
            Shape::Bool => {
                if !(self.literal(b"true") || self.literal(b"false")) {
                    return None;
                }
            }
            Shape::Str => {
                if self.peek() != Some(b'"') {
                    return None;
                }
                self.check_string()?;
            }
            Shape::Opt { inner, .. } => {
                if !self.literal(b"null") {
                    self.check(inner, depth)?;
                }
            }
            Shape::List { elem, .. } => {
                if depth >= MAX_DEPTH || !self.eat(b'[') {
                    return None;
                }
                let slot = self.lens.len();
                self.lens.push(0);
                let mut n = 0;
                self.ws();
                if !self.eat(b']') {
                    loop {
                        self.check(elem, depth + 1)?;
                        n += 1;
                        self.ws();
                        if self.eat(b']') {
                            break;
                        }
                        if !self.eat(b',') {
                            return None;
                        }
                    }
                }
                self.lens[slot] = n;
            }
            Shape::Struct { fields, .. } => {
                if depth >= MAX_DEPTH || !self.eat(b'{') {
                    return None;
                }
                let mut seen = 0u64;
                self.ws();
                if !self.eat(b'}') {
                    loop {
                        self.ws();
                        let k = self.pos;
                        if self.check_string()? {
                            return None; // an escaped key: let the VM match it
                        }
                        let key = &self.b[k + 1..self.pos - 1];
                        self.ws();
                        if !self.eat(b':') {
                            return None;
                        }
                        match fields.iter().position(|f| f.name.as_bytes() == key) {
                            Some(i) => {
                                if seen & (1 << i) != 0 {
                                    return None; // a duplicate key
                                }
                                seen |= 1 << i;
                                self.check(&fields[i].shape, depth + 1)?;
                            }
                            None => self.skip(depth + 1)?,
                        }
                        self.ws();
                        if self.eat(b'}') {
                            break;
                        }
                        if !self.eat(b',') {
                            return None;
                        }
                    }
                }
                for (i, f) in fields.iter().enumerate() {
                    if seen & (1 << i) == 0 && !f.optional {
                        return None;
                    }
                }
            }
        }
        Some(())
    }

    /// Pass 2: writes the (checked) value of shape `s` at `dst`.
    unsafe fn build(&mut self, s: &Shape, dst: *mut u8) {
        self.ws();
        match s {
            Shape::Int => {
                if let Some(Num::Int(i)) = self.number() {
                    *(dst as *mut i64) = i;
                }
            }
            Shape::Float => {
                *(dst as *mut f64) = match self.number() {
                    Some(Num::Int(i)) => i as f64,
                    Some(Num::Float(f)) => f,
                    None => 0.0,
                };
            }
            Shape::Bool => {
                *dst = self.literal(b"true") as u8;
                if *dst == 0 {
                    self.literal(b"false");
                }
            }
            Shape::Str => *(dst as *mut GStr) = self.read_string(),
            Shape::Opt { inner, size, at } => {
                ptr::write_bytes(dst, 0, *size);
                if !self.literal(b"null") {
                    *(dst as *mut u32) = OPTION_SOME;
                    self.build(inner, dst.add(*at));
                }
            }
            Shape::List { elem, size } => {
                let n = self.lens[self.next_len];
                self.next_len += 1;
                self.pos += 1; // [
                let l = list::alloc_list(n, *size);
                let data = list::data(l);
                for i in 0..n {
                    self.build(elem, data.add(i * size));
                    self.ws();
                    self.pos += 1; // , or ]
                }
                if n == 0 {
                    self.ws();
                    self.pos += 1; // ]
                } else {
                    (*l).len = n as i64;
                }
                *(dst as *mut *mut list::ListObj) = l;
            }
            Shape::Struct { fields, size } => {
                // Missing fields are `Option`s: zero bytes are `None`.
                ptr::write_bytes(dst, 0, *size);
                self.pos += 1; // {
                self.ws();
                if self.eat(b'}') {
                    return;
                }
                loop {
                    self.ws();
                    let k = self.pos;
                    self.check_string();
                    let key = &self.b[k + 1..self.pos - 1];
                    self.ws();
                    self.pos += 1; // :
                    match fields.iter().position(|f| f.name.as_bytes() == key) {
                        Some(i) => self.build(&fields[i].shape, dst.add(fields[i].at)),
                        None => {
                            self.skip(0);
                        }
                    }
                    self.ws();
                    let c = self.b[self.pos];
                    self.pos += 1;
                    if c == b'}' {
                        break;
                    }
                }
            }
        }
    }
}

/// `json.decode(text)` into `out`, a `Result[T, JsonError]` of type `ret`, when `T` and the
/// text are in this path's reach. `false`: nothing was written; use the VM's decoder.
pub unsafe fn decode(r: &Reflect, text: &GStr, ret: TypeId, out: *mut u8) -> bool {
    let Some((target, _)) = r.types.result_parts(ret) else { return false };
    let Some(s) = shape(r, target, 0) else { return false };
    let lr = r.layout(ret);
    let Some(var) = lr.variants.get(RESULT_OK as usize) else { return false };
    let Some(&off) = var.offsets.first() else { return false };
    if var.boxed {
        return false;
    }
    let mut p = P { b: text.bytes(), pos: 0, lens: Vec::new(), next_len: 0, buf: Vec::new() };
    if p.check(&s, 0).is_none() {
        return false;
    }
    p.ws();
    if p.pos != p.b.len() {
        return false;
    }
    p.pos = 0;
    ptr::write_bytes(out, 0, lr.size as usize);
    *(out as *mut u32) = RESULT_OK;
    p.build(&s, out.add(lr.payload as usize + off as usize));
    true
}
