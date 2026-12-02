//! Whole-document formatting with `glass fmt`.

use super::Doc;
use glass_diag::{SourceFile, Span};
use serde_json::{json, Value};

/// The edits that format the document: none when it is already formatted
/// or has syntax errors (the formatter only formats code that parses).
pub fn format(d: &Doc) -> Value {
    let file = SourceFile::new(d.p.files[d.idx].meta.display.clone(), d.text.to_string());
    match glass_fmt::format_source(&file) {
        Ok(out) if out != d.text => json!([{ "range": d.range(Span::new(0, d.text.len())), "newText": out }]),
        _ => json!([]),
    }
}
