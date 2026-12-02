//! Diagnostics: the one problem shape every Glass tool reports (PROMPT.md §5.1).
//!
//! Spans are byte offsets into a source file. They are converted to 1-based
//! line/column positions (columns count Unicode scalar values) only when a
//! diagnostic is rendered, as JSON or as human-readable text.

mod codes;
mod render;

pub use codes::{explain, lookup, CodeInfo, CODES};
pub use render::{render_human, render_json, render_json_value};

use std::sync::Arc;

/// A byte range `[start, end)` in one source file.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Span {
    pub start: u32,
    pub end: u32,
}

impl Span {
    pub fn new(start: usize, end: usize) -> Span {
        Span { start: start as u32, end: end as u32 }
    }
    pub fn empty(at: usize) -> Span {
        Span::new(at, at)
    }
    pub fn to(self, other: Span) -> Span {
        Span { start: self.start.min(other.start), end: self.end.max(other.end) }
    }
    pub fn len(self) -> usize {
        (self.end - self.start) as usize
    }
    pub fn is_empty(self) -> bool {
        self.end == self.start
    }
}

/// A source file with a precomputed line table.
#[derive(Debug)]
pub struct SourceFile {
    pub name: String,
    pub text: String,
    line_starts: Vec<usize>,
}

impl SourceFile {
    pub fn new(name: impl Into<String>, text: impl Into<String>) -> Arc<SourceFile> {
        let text = text.into();
        let mut line_starts = vec![0];
        for (i, b) in text.bytes().enumerate() {
            if b == b'\n' {
                line_starts.push(i + 1);
            }
        }
        Arc::new(SourceFile { name: name.into(), text, line_starts })
    }

    /// 1-based line and column (in Unicode scalar values) for a byte offset.
    pub fn position(&self, offset: u32) -> Pos {
        let offset = (offset as usize).min(self.text.len());
        let line = match self.line_starts.binary_search(&offset) {
            Ok(i) => i,
            Err(i) => i - 1,
        };
        let start = self.line_starts[line];
        let col = self.text[start..offset].chars().count();
        Pos { line: line as u32 + 1, col: col as u32 + 1 }
    }

    /// The full text of a 1-based line, without its newline.
    pub fn line_text(&self, line: u32) -> &str {
        let i = (line as usize).saturating_sub(1);
        if i >= self.line_starts.len() {
            return "";
        }
        let start = self.line_starts[i];
        let end = self.line_starts.get(i + 1).copied().unwrap_or(self.text.len());
        self.text[start..end].trim_end_matches(['\n', '\r'])
    }

    pub fn line_count(&self) -> usize {
        self.line_starts.len()
    }

    pub fn slice(&self, span: Span) -> &str {
        let end = (span.end as usize).min(self.text.len());
        let start = (span.start as usize).min(end);
        &self.text[start..end]
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Pos {
    pub line: u32,
    pub col: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Severity {
    Error,
    Warning,
}

impl Severity {
    pub fn as_str(self) -> &'static str {
        match self {
            Severity::Error => "error",
            Severity::Warning => "warning",
        }
    }
}

/// One text replacement.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Edit {
    pub span: Span,
    pub replacement: String,
}

/// A suggested fix. `certain` fixes are mechanically correct and applied by `--fix`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fix {
    pub title: String,
    pub certain: bool,
    pub edits: Vec<Edit>,
}

impl Fix {
    pub fn certain(title: impl Into<String>, edits: Vec<Edit>) -> Fix {
        Fix { title: title.into(), certain: true, edits }
    }
    pub fn maybe(title: impl Into<String>, edits: Vec<Edit>) -> Fix {
        Fix { title: title.into(), certain: false, edits }
    }
    pub fn replace(title: impl Into<String>, span: Span, text: impl Into<String>) -> Fix {
        Fix::certain(title, vec![Edit { span, replacement: text.into() }])
    }
}

/// The one problem shape. Codes are `E` (error), `W` (warning), `R` (runtime), `T` (test).
#[derive(Clone, Debug)]
pub struct Diagnostic {
    pub code: &'static str,
    pub severity: Severity,
    pub message: String,
    pub file: Option<Arc<SourceFile>>,
    pub span: Span,
    /// Secondary labelled spans in the same file, shown in human output.
    pub labels: Vec<(Span, String)>,
    pub notes: Vec<String>,
    pub fixes: Vec<Fix>,
}

impl Diagnostic {
    pub fn new(code: &'static str, message: impl Into<String>) -> Diagnostic {
        let severity = if code.starts_with('W') { Severity::Warning } else { Severity::Error };
        Diagnostic {
            code,
            severity,
            message: message.into(),
            file: None,
            span: Span::default(),
            labels: Vec::new(),
            notes: Vec::new(),
            fixes: Vec::new(),
        }
    }

    pub fn at(mut self, file: &Arc<SourceFile>, span: Span) -> Diagnostic {
        self.file = Some(file.clone());
        self.span = span;
        self
    }

    pub fn with_span(mut self, span: Span) -> Diagnostic {
        self.span = span;
        self
    }

    pub fn label(mut self, span: Span, text: impl Into<String>) -> Diagnostic {
        self.labels.push((span, text.into()));
        self
    }

    pub fn note(mut self, note: impl Into<String>) -> Diagnostic {
        self.notes.push(note.into());
        self
    }

    pub fn fix(mut self, fix: Fix) -> Diagnostic {
        self.fixes.push(fix);
        self
    }

    pub fn is_error(&self) -> bool {
        self.severity == Severity::Error
    }
}

/// Applies every certain fix in `diags` to `text`, skipping overlapping edits.
/// Returns the new text and the number of fixes applied.
pub fn apply_certain_fixes(text: &str, diags: &[Diagnostic]) -> (String, usize) {
    let mut edits: Vec<&Edit> = Vec::new();
    let mut applied = 0;
    for d in diags {
        let Some(f) = d.fixes.iter().find(|f| f.certain) else { continue };
        if f.edits.iter().any(|e| edits.iter().any(|o| overlaps(o.span, e.span))) {
            continue;
        }
        edits.extend(f.edits.iter());
        applied += 1;
    }
    edits.sort_by_key(|e| (e.span.start, e.span.end));
    let mut out = String::with_capacity(text.len());
    let mut last = 0usize;
    for e in edits {
        let (s, t) = (e.span.start as usize, e.span.end as usize);
        out.push_str(&text[last..s]);
        out.push_str(&e.replacement);
        last = t;
    }
    out.push_str(&text[last..]);
    (out, applied)
}

fn overlaps(a: Span, b: Span) -> bool {
    match (a.is_empty(), b.is_empty()) {
        (true, true) => a.start == b.start,
        (true, false) => a.start > b.start && a.start < b.end,
        (false, true) => b.start > a.start && b.start < a.end,
        (false, false) => a.start < b.end && b.start < a.end,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn positions_count_scalar_values() {
        let f = SourceFile::new("t.gls", "let s = \"wörld\"\nx");
        assert_eq!(f.position(0), Pos { line: 1, col: 1 });
        // the byte after "ö" (2 bytes) is column 12
        let off = "let s = \"wö".len() as u32;
        assert_eq!(f.position(off), Pos { line: 1, col: 12 });
        assert_eq!(f.position(f.text.len() as u32 - 1), Pos { line: 2, col: 1 });
        assert_eq!(f.line_text(1), "let s = \"wörld\"");
    }

    #[test]
    fn applies_fixes() {
        let d = Diagnostic::new("E0207", "x").fix(Fix::replace("name", Span::new(4, 5), "a: 1"));
        let (out, n) = apply_certain_fixes("foo(1, 2)", &[d]);
        assert_eq!(n, 1);
        assert_eq!(out, "foo(a: 1, 2)");
    }

    #[test]
    fn json_matches_schema_shape() {
        let f = SourceFile::new("src/thumbs.gls", "fn f() {\n    let t = resize(img, 640, 480)\n}\n");
        let d = Diagnostic::new("E0207", "arguments for `width` and `height` must be named: both parameters have type Int")
            .at(&f, Span::new(33, 41))
            .note("signature: fn resize(img: Image, width: Int, height: Int) -> Image")
            .fix(Fix::replace("name the arguments", Span::new(33, 41), "width: 640, height: 480"));
        let v = render_json_value(&d);
        assert_eq!(v["code"], "E0207");
        assert_eq!(v["severity"], "error");
        assert_eq!(v["span"]["start"]["line"], 2);
        assert_eq!(v["span"]["start"]["col"], 25);
        assert_eq!(v["snippet"], "    let t = resize(img, 640, 480)");
        assert_eq!(v["fixes"][0]["certain"], true);
        assert_eq!(v["explain"], "glass explain E0207");
    }
}
