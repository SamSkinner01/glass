//! Rendering diagnostics as JSON (the agent contract) and as Rust-style text.

use crate::{Diagnostic, SourceFile, Span};
use serde_json::{json, Value};

fn span_json(file: Option<&SourceFile>, span: Span) -> Value {
    match file {
        Some(f) => {
            let s = f.position(span.start);
            let e = f.position(span.end);
            json!({"start": {"line": s.line, "col": s.col}, "end": {"line": e.line, "col": e.col}})
        }
        None => Value::Null,
    }
}

pub fn render_json_value(d: &Diagnostic) -> Value {
    let file = d.file.as_deref();
    let snippet = file.map(|f| f.line_text(f.position(d.span.start).line).to_string());
    let fixes: Vec<Value> = d
        .fixes
        .iter()
        .map(|fx| {
            json!({
                "title": fx.title,
                "certain": fx.certain,
                "edits": fx.edits.iter().map(|e| json!({
                    "span": span_json(file, e.span),
                    "replacement": e.replacement,
                })).collect::<Vec<_>>(),
            })
        })
        .collect();
    json!({
        "code": d.code,
        "severity": d.severity.as_str(),
        "message": d.message,
        "file": file.map(|f| f.name.clone()),
        "span": span_json(file, d.span),
        "snippet": snippet,
        "labels": d.labels.iter().map(|(sp, text)| json!({"span": span_json(file, *sp), "text": text})).collect::<Vec<_>>(),
        "notes": d.notes,
        "fixes": fixes,
        "explain": format!("glass explain {}", d.code),
    })
}

pub fn render_json(d: &Diagnostic) -> String {
    render_json_value(d).to_string()
}

/// Rust-style output: header, location, snippet with carets, labels, notes, fixes.
pub fn render_human(d: &Diagnostic, color: bool) -> String {
    let (bold, red, yellow, blue, reset) = if color {
        ("\x1b[1m", "\x1b[1;31m", "\x1b[1;33m", "\x1b[1;34m", "\x1b[0m")
    } else {
        ("", "", "", "", "")
    };
    let sev_color = if d.is_error() { red } else { yellow };
    let mut out = format!("{sev_color}{}[{}]{reset}{bold}: {}{reset}\n", d.severity.as_str(), d.code, d.message);
    if let Some(f) = d.file.as_deref() {
        let start = f.position(d.span.start);
        let end = f.position(d.span.end);
        let gutter = format!("{}", end.line.max(start.line)).len();
        let pad = " ".repeat(gutter);
        out += &format!("{pad}{blue}-->{reset} {}:{}:{}\n", f.name, start.line, start.col);
        out += &format!("{pad} {blue}|{reset}\n");
        let primary_label = d.labels.iter().find(|(s, _)| *s == d.span).map(|(_, l)| l.clone()).unwrap_or_default();
        let mut marks: Vec<(Span, String, bool)> = vec![(d.span, primary_label, true)];
        for (s, l) in &d.labels {
            if *s != d.span {
                marks.push((*s, l.clone(), false));
            }
        }
        let mut lines: Vec<u32> = marks.iter().map(|(s, _, _)| f.position(s.start).line).collect();
        lines.sort();
        lines.dedup();
        for line in lines {
            let text = f.line_text(line);
            out += &format!("{blue}{:>gutter$} |{reset} {}\n", line, text);
            for (s, label, primary) in &marks {
                let a = f.position(s.start);
                if a.line != line {
                    continue;
                }
                let b = f.position(s.end);
                let width = if b.line == a.line { (b.col.saturating_sub(a.col)).max(1) } else { (text.chars().count() as u32 + 1).saturating_sub(a.col).max(1) };
                let ch = if *primary { "^" } else { "-" };
                let c = if *primary { sev_color } else { blue };
                out += &format!(
                    "{pad} {blue}|{reset} {}{c}{}{}{reset}\n",
                    " ".repeat(a.col as usize - 1),
                    ch.repeat(width as usize),
                    if label.is_empty() { String::new() } else { format!(" {label}") }
                );
            }
        }
        out += &format!("{pad} {blue}|{reset}\n");
    }
    for n in &d.notes {
        // Continuation lines line up under the note's first character.
        let n = n.trim_end().replace('\n', "\n          ");
        out += &format!("  {bold}= note:{reset} {n}\n");
    }
    for fx in &d.fixes {
        // Deletions show nothing, and a multi-line insertion is shown on one line.
        let parts: Vec<String> = fx
            .edits
            .iter()
            .map(|e| if e.replacement.contains('\n') { e.replacement.split_whitespace().collect::<Vec<_>>().join(" ") } else { e.replacement.clone() })
            .filter(|r| !r.trim().is_empty())
            .collect();
        let shown: Vec<String> = if parts.iter().all(|r| fx.title.contains(r.trim().trim_start_matches(", "))) {
            Vec::new()
        } else {
            parts.iter().map(|r| format!("`{r}`")).collect()
        };
        out += &format!(
            "  {bold}= {}:{reset} {}{}\n",
            if fx.certain { "fix" } else { "maybe" },
            fx.title,
            if shown.is_empty() || shown.len() > 3 { String::new() } else { format!(": {}", shown.join(", ")) }
        );
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn multi_line_notes_are_indented() {
        let d = Diagnostic::new("E0301", "mismatch").note("expected:\n  Int\nfound:\n  String");
        let out = render_human(&d, false);
        assert!(out.contains("  = note: expected:\n            Int\n          found:\n            String\n"), "{out}");
    }
}
