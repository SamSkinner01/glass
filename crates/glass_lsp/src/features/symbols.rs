//! Document symbols (an outline of the file) and workspace symbols.

use super::{location, Doc};
use crate::analysis::Project;
use glass_check::ItemKind;
use glass_diag::Span;
use glass_syntax::ast;
use serde_json::{json, Value};

/// LSP `SymbolKind`s.
mod kind {
    pub const MODULE: u32 = 2;
    pub const NAMESPACE: u32 = 3;
    pub const METHOD: u32 = 6;
    pub const FIELD: u32 = 8;
    pub const ENUM: u32 = 10;
    pub const FUNCTION: u32 = 12;
    pub const CONSTANT: u32 = 14;
    pub const ENUM_MEMBER: u32 = 22;
    pub const STRUCT: u32 = 23;
    pub const EVENT: u32 = 24;
}

fn full_span(item: &ast::Item) -> Span {
    let mut s = item.span;
    if let Some(d) = &item.docs {
        s.start = s.start.min(d.span.start);
    }
    s
}

fn sym(d: &Doc, name: &str, detail: String, k: u32, range: Span, sel: Span, children: Vec<Value>) -> Value {
    let sel = if sel.start >= range.start && sel.end <= range.end { sel } else { range };
    let mut v = json!({
        "name": if name.is_empty() { "?" } else { name },
        "detail": detail,
        "kind": k,
        "range": d.range(range),
        "selectionRange": d.range(sel),
    });
    if !children.is_empty() {
        v["children"] = Value::Array(children);
    }
    v
}

fn item_symbol(d: &Doc, item: &ast::Item, in_impl: bool) -> Option<Value> {
    let range = full_span(item);
    Some(match &item.kind {
        ast::ItemKind::Fn(f) => {
            let k = if in_impl && f.self_param.is_some() { kind::METHOD } else { kind::FUNCTION };
            let detail = super::outline_text_of(d, item).lines().next().unwrap_or("").to_string();
            sym(d, &f.name.name, detail, k, range, f.name.span, Vec::new())
        }
        ast::ItemKind::Struct(s) => {
            let kids = s.fields.iter().map(|f| sym(d, &f.name.name, d.slice(f.ty.span).to_string(), kind::FIELD, f.span, f.name.span, Vec::new())).collect();
            sym(d, &s.name.name, "struct".into(), kind::STRUCT, range, s.name.span, kids)
        }
        ast::ItemKind::Enum(e) => {
            let kids = e
                .variants
                .iter()
                .map(|v| {
                    let detail = v.fields.as_ref().map(|fs| fs.iter().map(|f| format!("{}: {}", f.name.name, d.slice(f.ty.span))).collect::<Vec<_>>().join(", ")).unwrap_or_default();
                    sym(d, &v.name.name, detail, kind::ENUM_MEMBER, v.span, v.name.span, Vec::new())
                })
                .collect();
            sym(d, &e.name.name, "enum".into(), kind::ENUM, range, e.name.span, kids)
        }
        ast::ItemKind::Impl(imp) => {
            let kids = imp.members.iter().filter_map(|m| item_symbol(d, m, true)).collect();
            let target = d.slice(imp.target.span).to_string();
            sym(d, &format!("impl {target}"), String::new(), kind::NAMESPACE, range, imp.target.span, kids)
        }
        ast::ItemKind::Const(c) => {
            let detail = c.ty.as_ref().map(|t| d.slice(t.span).to_string()).unwrap_or_default();
            sym(d, &c.name.name, detail, kind::CONSTANT, range, c.name.span, Vec::new())
        }
        ast::ItemKind::Test(t) => sym(d, &format!("test \"{}\"", t.name), "test".into(), kind::EVENT, range, t.name_span, Vec::new()),
        ast::ItemKind::Use(u) => sym(d, &u.path.to_dotted(), "use".into(), kind::MODULE, range, u.path.span, Vec::new()),
        ast::ItemKind::Error => return None,
    })
}

pub fn document_symbols(d: &Doc) -> Value {
    let ast = d.p.ast(d.idx);
    Value::Array(ast.items.iter().filter(|i| !matches!(i.kind, ast::ItemKind::Use(_))).filter_map(|i| item_symbol(d, i, false)).collect())
}

/// Case-insensitive subsequence match.
fn matches(query: &str, name: &str) -> bool {
    let mut it = name.chars().flat_map(char::to_lowercase);
    query.chars().flat_map(char::to_lowercase).all(|q| it.any(|c| c == q))
}

/// Workspace symbols of several projects.
pub fn workspace_symbols(projects: &[&Project], query: &str) -> Value {
    let mut out = Vec::new();
    for p in projects {
        let prog = p.program();
        for (fi, f) in p.files.iter().enumerate() {
            if !f.meta.report {
                continue;
            }
            for id in crate::query::module_items(prog, f.mod_id) {
                let it = prog.item(id);
                let (k, container) = match &it.kind {
                    ItemKind::Fn(sig) => match sig.owner {
                        Some(glass_check::Owner::Adt(t)) => (if sig.self_param.is_some() { kind::METHOD } else { kind::FUNCTION }, Some(prog.item(t).name.clone())),
                        _ => (kind::FUNCTION, None),
                    },
                    ItemKind::Struct(_) | ItemKind::Opaque(_) => (kind::STRUCT, None),
                    ItemKind::Enum(_) => (kind::ENUM, None),
                    ItemKind::Const(_) => (kind::CONSTANT, None),
                    ItemKind::Test(_) => continue,
                };
                let full = match &container {
                    Some(c) => format!("{c}.{}", it.name),
                    None => it.name.clone(),
                };
                if !query.is_empty() && !matches(query, &full) {
                    continue;
                }
                let mut v = json!({ "name": it.name, "kind": k, "location": location(p, fi, it.name_span) });
                v["containerName"] = json!(container.unwrap_or_else(|| f.meta.name.clone()));
                out.push(v);
                if out.len() >= 500 {
                    return Value::Array(out);
                }
            }
        }
    }
    Value::Array(out)
}
