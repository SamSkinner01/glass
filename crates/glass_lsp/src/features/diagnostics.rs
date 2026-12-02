//! `Diagnostic` (PROMPT.md §5.1) to LSP diagnostics.
//!
//! Each code links to its `glass explain` text through `codeDescription`:
//! the explanation is written once to a Markdown file in the user's cache
//! directory (`~/.cache/glass/explain/<version>/E0207.md`), so the link works
//! in any editor without a network or a custom URI scheme. The `data` field
//! carries the same text and the `glass explain` command.

use crate::text::{path_to_uri, LineIndex};
use glass_diag::{Diagnostic, Severity};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Mutex;

/// The file URI of a code's explanation, writing the file if needed.
pub fn explain_href(code: &str) -> Option<String> {
    static DONE: Mutex<Option<HashMap<String, Option<String>>>> = Mutex::new(None);
    let mut guard = DONE.lock().unwrap_or_else(|e| e.into_inner());
    let map = guard.get_or_insert_with(HashMap::new);
    if let Some(v) = map.get(code) {
        return v.clone();
    }
    let href = write_explain(code);
    map.insert(code.to_string(), href.clone());
    href
}

fn explain_dir() -> PathBuf {
    let base = std::env::var_os("XDG_CACHE_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".cache")))
        .unwrap_or_else(std::env::temp_dir);
    base.join("glass").join("explain").join(env!("CARGO_PKG_VERSION"))
}

fn write_explain(code: &str) -> Option<String> {
    let text = glass_diag::explain(code)?;
    let dir = explain_dir();
    let path = dir.join(format!("{code}.md"));
    let body = format!("# {}", text.replacen(": ", " — ", 1));
    let current = std::fs::read_to_string(&path).ok();
    if current.as_deref() != Some(body.as_str()) {
        std::fs::create_dir_all(&dir).ok()?;
        std::fs::write(&path, &body).ok()?;
    }
    Some(path_to_uri(&path))
}

/// Codes whose span is code that can be removed (shown faded).
const UNNECESSARY: &[&str] = &["E0115", "E0504"];

/// One LSP diagnostic.
pub fn to_lsp(d: &Diagnostic, text: &str, lines: &LineIndex, uri: &str) -> Value {
    let mut message = d.message.clone();
    for n in &d.notes {
        message.push('\n');
        message.push_str(n);
    }
    let mut v = json!({
        "range": lines.range(text, d.span.start as usize, d.span.end as usize),
        "severity": if d.severity == Severity::Error { 1 } else { 2 },
        "code": d.code,
        "source": "glass",
        "message": message,
    });
    if let Some(href) = explain_href(d.code) {
        v["codeDescription"] = json!({ "href": href });
    }
    if let Some(info) = glass_diag::lookup(d.code) {
        v["data"] = json!({ "explain": format!("glass explain {}", d.code), "title": info.title, "text": info.explain });
    }
    if UNNECESSARY.contains(&d.code) {
        v["tags"] = json!([1]);
    }
    if !d.labels.is_empty() {
        let rel: Vec<Value> = d
            .labels
            .iter()
            .map(|(s, msg)| {
                json!({
                    "location": { "uri": uri, "range": lines.range(text, s.start as usize, s.end as usize) },
                    "message": msg,
                })
            })
            .collect();
        v["relatedInformation"] = Value::Array(rel);
    }
    v
}
