//! `glass outline`: declarations without bodies, in the format of the
//! `glass-outline` blocks of `docs/STDLIB.md`.
//!
//! The outline is syntactic (it needs only a parse): each declaration is
//! printed as written, up to its body, so contracts and formatting survive.
//! Text output lists `pub` items (without the `pub` keyword, as in
//! STDLIB.md); JSON output lists every top-level item in source order,
//! including `use` and `test`, with a `pub` flag.

use glass_diag::{Diagnostic, SourceFile, Span};
use glass_syntax::ast::{self, ItemKind};
use serde_json::{json, Value};

/// One declaration in an outline.
#[derive(Clone, Debug)]
pub struct OutlineItem {
    /// `fn`, `struct`, `enum`, `impl`, `const`, `test` or `use`.
    pub kind: &'static str,
    /// The declared name; an impl's target as written; a test's
    /// description; a use's module path.
    pub name: String,
    /// The declaration without its body or doc comment.
    pub signature: String,
    pub docs: Option<String>,
    pub is_pub: bool,
    pub span: Span,
    /// Members of an `impl` block.
    pub members: Vec<OutlineItem>,
}

/// The outline of a parsed file.
pub fn outline(file: &SourceFile, ast: &ast::File) -> Vec<OutlineItem> {
    ast.items.iter().filter_map(|i| outline_item(file, i)).collect()
}

fn decl_text(file: &SourceFile, item: &ast::Item, end: u32) -> String {
    let text = file.slice(Span::new(item.span.start as usize, end.max(item.span.start) as usize));
    let text = text.strip_prefix("pub").map(|t| t.trim_start()).unwrap_or(text);
    text.trim_end().to_string()
}

fn outline_item(file: &SourceFile, item: &ast::Item) -> Option<OutlineItem> {
    let docs = item.docs.as_ref().map(|d| d.text.clone());
    let mk = |kind: &'static str, name: String, signature: String| OutlineItem {
        kind,
        name,
        signature,
        docs: docs.clone(),
        is_pub: item.is_pub,
        span: item.span,
        members: Vec::new(),
    };
    Some(match &item.kind {
        ItemKind::Fn(f) => {
            let end = f.body.as_ref().map(|b| b.span.start).unwrap_or(item.span.end);
            mk("fn", f.name.name.clone(), decl_text(file, item, end))
        }
        ItemKind::Struct(s) => mk("struct", s.name.name.clone(), decl_text(file, item, item.span.end)),
        ItemKind::Enum(e) => mk("enum", e.name.name.clone(), decl_text(file, item, item.span.end)),
        ItemKind::Const(c) => mk("const", c.name.name.clone(), decl_text(file, item, item.span.end)),
        ItemKind::Impl(imp) => {
            let target = file.slice(imp.target.span).to_string();
            let mut o = mk("impl", target.clone(), format!("impl {target}"));
            o.members = imp.members.iter().filter_map(|m| outline_item(file, m)).collect();
            o
        }
        ItemKind::Test(t) => {
            let end = t.body.span.start;
            mk("test", t.name.clone(), decl_text(file, item, end))
        }
        ItemKind::Use(u) => mk("use", u.path.to_dotted(), decl_text(file, item, item.span.end)),
        ItemKind::Error => return None,
    })
}

/// Removes `///` lines (field and variant docs) for `--brief`.
fn strip_docs(sig: &str) -> String {
    sig.lines().filter(|l| !l.trim_start().starts_with("///")).collect::<Vec<_>>().join("\n")
}

fn push_docs(out: &mut String, docs: &Option<String>, indent: &str) {
    if let Some(d) = docs {
        for l in d.lines() {
            if l.is_empty() {
                out.push_str(&format!("{indent}///\n"));
            } else {
                out.push_str(&format!("{indent}/// {l}\n"));
            }
        }
    }
}

/// Text output: the `pub` items, separated by blank lines (one per line with `brief`).
pub fn render_text(items: &[OutlineItem], brief: bool) -> String {
    let mut out = String::new();
    // Types that are pub: their impl blocks are shown.
    for it in items {
        let show = match it.kind {
            "impl" => it.members.iter().any(|m| m.is_pub),
            "test" | "use" => false,
            _ => it.is_pub,
        };
        if !show {
            continue;
        }
        if !out.is_empty() && !brief {
            out.push('\n');
        }
        if it.kind == "impl" {
            out.push_str(&format!("{} {{\n", it.signature));
            for (i, m) in it.members.iter().filter(|m| m.is_pub).enumerate() {
                if !brief {
                    if i > 0 {
                        out.push('\n');
                    }
                    push_docs(&mut out, &m.docs, "    ");
                }
                let sig = if brief { strip_docs(&m.signature) } else { m.signature.clone() };
                for (k, l) in sig.lines().enumerate() {
                    if k == 0 {
                        out.push_str(&format!("    {}\n", l.trim_end()));
                    } else {
                        out.push_str(&format!("{}\n", l.trim_end()));
                    }
                }
            }
            out.push_str("}\n");
            continue;
        }
        if !brief {
            push_docs(&mut out, &it.docs, "");
        }
        let sig = if brief { strip_docs(&it.signature) } else { it.signature.clone() };
        out.push_str(&sig);
        out.push('\n');
    }
    out
}

fn item_json(file: &SourceFile, it: &OutlineItem) -> Value {
    let s = file.position(it.span.start);
    let e = file.position(it.span.end);
    let mut v = json!({
        "kind": it.kind,
        "name": it.name,
        "signature": it.signature,
        "docs": it.docs,
        "pub": it.is_pub,
        "span": { "line": s.line, "col": s.col, "end_line": e.line, "end_col": e.col },
    });
    if it.kind == "impl" {
        v["members"] = Value::Array(it.members.iter().map(|m| item_json(file, m)).collect());
    }
    v
}

/// JSON output: `{"file", "items": [...], "diagnostics": [...]}`.
pub fn render_json(file: &SourceFile, items: &[OutlineItem], diags: &[Diagnostic]) -> Value {
    json!({
        "file": file.name,
        "items": items.iter().map(|i| item_json(file, i)).collect::<Vec<_>>(),
        "diagnostics": diags.iter().map(glass_diag::render_json_value).collect::<Vec<_>>(),
    })
}

/// Parses a file and outlines it; returns the parse diagnostics too.
pub fn outline_source(file: &std::sync::Arc<SourceFile>) -> (Vec<OutlineItem>, Vec<Diagnostic>) {
    let (ast, diags) = glass_syntax::parse_file(file);
    (outline(file, &ast), diags)
}
