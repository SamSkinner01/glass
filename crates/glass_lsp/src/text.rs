//! Positions and URIs.
//!
//! The checker works in byte offsets. LSP positions are 0-based lines and
//! columns counted in UTF-16 code units (the default `positionEncoding`), so
//! every conversion goes through a [`LineIndex`] of the exact text the
//! offsets refer to.

use serde_json::{json, Value};
use std::path::{Path, PathBuf};

/// Line starts of one text.
#[derive(Clone, Debug, Default)]
pub struct LineIndex {
    starts: Vec<usize>,
}

impl LineIndex {
    pub fn new(text: &str) -> LineIndex {
        let mut starts = vec![0];
        for (i, b) in text.bytes().enumerate() {
            if b == b'\n' {
                starts.push(i + 1);
            }
        }
        LineIndex { starts }
    }

    /// 0-based line of a byte offset.
    pub fn line_of(&self, offset: usize) -> usize {
        match self.starts.binary_search(&offset) {
            Ok(i) => i,
            Err(i) => i - 1,
        }
    }

    pub fn line_start(&self, line: usize) -> usize {
        self.starts.get(line).copied().unwrap_or(*self.starts.last().unwrap_or(&0))
    }

    pub fn line_count(&self) -> usize {
        self.starts.len()
    }

    /// LSP position `(line, utf16 column)` of a byte offset in `text`.
    pub fn position(&self, text: &str, offset: usize) -> (u32, u32) {
        let mut offset = offset.min(text.len());
        while !text.is_char_boundary(offset) {
            offset -= 1;
        }
        let line = self.line_of(offset);
        let start = self.starts[line];
        let col: usize = text[start..offset].encode_utf16().count();
        (line as u32, col as u32)
    }

    /// Byte offset of an LSP position; columns past the end of the line clamp to it.
    pub fn offset(&self, text: &str, line: u32, col: u32) -> usize {
        let line = line as usize;
        if line >= self.starts.len() {
            return text.len();
        }
        let start = self.starts[line];
        let mut end = self.starts.get(line + 1).map(|e| e - 1).unwrap_or(text.len());
        if end > start && text.as_bytes()[end - 1] == b'\r' {
            end -= 1;
        }
        let mut units = 0u32;
        for (i, c) in text[start..end].char_indices() {
            if units >= col {
                return start + i;
            }
            units += c.len_utf16() as u32;
        }
        end
    }

    /// An LSP `Range` for byte offsets.
    pub fn range(&self, text: &str, start: usize, end: usize) -> Value {
        let (sl, sc) = self.position(text, start);
        let (el, ec) = self.position(text, end.max(start));
        json!({ "start": { "line": sl, "character": sc }, "end": { "line": el, "character": ec } })
    }

    pub fn pos_json(&self, text: &str, offset: usize) -> Value {
        let (l, c) = self.position(text, offset);
        json!({ "line": l, "character": c })
    }
}

/// Reads `{line, character}`.
pub fn read_pos(v: &Value) -> Option<(u32, u32)> {
    Some((v.get("line")?.as_u64()? as u32, v.get("character")?.as_u64()? as u32))
}

/// The length of a string in UTF-16 code units.
pub fn utf16_len(s: &str) -> u32 {
    s.encode_utf16().count() as u32
}

/// The file path of a `file:` URI.
pub fn uri_to_path(uri: &str) -> Option<PathBuf> {
    let rest = uri.strip_prefix("file://")?;
    // Skip an authority (`file://host/path`); only local files are supported.
    let rest = if rest.starts_with('/') { rest } else { &rest[rest.find('/')?..] };
    let decoded = percent_decode(rest);
    #[cfg(windows)]
    {
        let d = decoded.strip_prefix('/').unwrap_or(&decoded);
        return Some(PathBuf::from(d.replace('/', "\\")));
    }
    #[cfg(not(windows))]
    Some(PathBuf::from(decoded))
}

/// A `file:` URI for a path, encoded the way VS Code encodes them.
pub fn path_to_uri(path: &Path) -> String {
    let s = path.to_string_lossy().replace('\\', "/");
    let mut out = String::from("file://");
    if !s.starts_with('/') {
        out.push('/');
    }
    for b in s.bytes() {
        let keep = b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~' | b'/');
        if keep {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            if let Some(v) = std::str::from_utf8(&b[i + 1..i + 3]).ok().and_then(|h| u8::from_str_radix(h, 16).ok()) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Is `c` part of an identifier?
pub fn is_ident_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// The start of the identifier that ends at `offset` (or `offset` itself).
pub fn word_start(text: &str, offset: usize) -> usize {
    let mut i = offset.min(text.len());
    while i > 0 {
        let c = text[..i].chars().next_back().unwrap();
        if is_ident_char(c) {
            i -= c.len_utf8();
        } else {
            break;
        }
    }
    i
}

/// The end of the identifier that starts at or contains `offset`.
pub fn word_end(text: &str, offset: usize) -> usize {
    let mut i = offset.min(text.len());
    for c in text[i..].chars() {
        if is_ident_char(c) {
            i += c.len_utf8();
        } else {
            break;
        }
    }
    i
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn utf16_positions() {
        let t = "let s = \"a😀b\"\nxé = 1\r\nz";
        let li = LineIndex::new(t);
        let b = t.find('b').unwrap();
        // `😀` is two UTF-16 units.
        assert_eq!(li.position(t, b), (0, 12));
        assert_eq!(li.offset(t, 0, 12), b);
        let z = t.find('z').unwrap();
        assert_eq!(li.position(t, z), (2, 0));
        assert_eq!(li.offset(t, 2, 0), z);
        // Past the end of a line clamps before `\r\n`.
        assert_eq!(li.offset(t, 1, 99), t.find('\r').unwrap());
        let e = t.find(" = 1").unwrap() + 1;
        assert_eq!(li.position(t, e), (1, 3));
    }

    #[test]
    fn uris() {
        let p = Path::new("/tmp/a b/c#d.gls");
        let u = path_to_uri(p);
        assert_eq!(u, "file:///tmp/a%20b/c%23d.gls");
        assert_eq!(uri_to_path(&u).unwrap(), p);
        assert_eq!(uri_to_path("file:///x/%C3%A9.gls").unwrap(), Path::new("/x/é.gls"));
        assert!(uri_to_path("untitled:Untitled-1").is_none());
    }

    #[test]
    fn words() {
        let t = "foo.bar_baz(x)";
        assert_eq!(word_start(t, 11), 4);
        assert_eq!(word_end(t, 4), 11);
        assert_eq!(word_start(t, 4), 4);
    }
}
