//! Code actions: the fixes diagnostics carry (certain ones are preferred
//! quick fixes: fill missing match arms, add a missing `uses`, name
//! same-typed arguments, ...), plus two refactors that need no diagnostic:
//! add a type annotation to a `let`, and name every argument of a call.

use super::diagnostics::to_lsp;
use super::Doc;
use crate::features::completion::{call_params, enclosing_call};
use crate::query;
use glass_diag::Span;
use glass_syntax::ast::{self, ExprKind};
use glass_syntax::visit::{self, Visitor};
use serde_json::{json, Value};

fn overlaps(a: Span, b: Span) -> bool {
    a.start <= b.end && b.start <= a.end
}

pub fn code_actions(d: &Doc, range: Span, only: &[String]) -> Value {
    let want = |kind: &str| only.is_empty() || only.iter().any(|o| kind == o || kind.starts_with(&format!("{o}.")));
    let mut out = Vec::new();
    let uri = d.uri();
    if want("quickfix") {
        for diag in d.p.diagnostics(d.idx) {
            if !overlaps(diag.span, range) {
                continue;
            }
            let lsp = to_lsp(diag, d.text, d.lines, uri);
            for fix in &diag.fixes {
                let edits: Vec<Value> = fix.edits.iter().map(|e| json!({ "range": d.range(e.span), "newText": e.replacement })).collect();
                out.push(json!({
                    "title": fix.title,
                    "kind": "quickfix",
                    "diagnostics": [lsp.clone()],
                    "isPreferred": fix.certain,
                    "edit": { "changes": { uri: edits } },
                }));
            }
        }
    }
    if want("refactor.rewrite") {
        annotate(d, range, &mut out);
        name_args(d, range, &mut out);
    }
    Value::Array(out)
}

/// `let x = ...` → `let x: T = ...`.
fn annotate(d: &Doc, range: Span, out: &mut Vec<Value>) {
    let prog = d.prog();
    let Some((owner, body)) = query::body_at(d.p, d.mid(), range.start) else { return };
    let Some(node) = prog.item_ast(owner) else { return };
    struct V {
        at: Span,
        found: Option<(Span, Span)>,
    }
    impl Visitor for V {
        fn visit_stmt(&mut self, s: &ast::Stmt) {
            if let ast::StmtKind::Let { pat, ty: None, .. } = &s.kind {
                if let ast::PatKind::Binding(id) = &pat.kind {
                    if s.span.start <= self.at.start && self.at.start <= s.span.end {
                        self.found = Some((s.span, id.span));
                    }
                }
            }
            visit::walk_stmt(self, s);
        }
    }
    let mut v = V { at: range, found: None };
    v.visit_item(node);
    let Some((_, name)) = v.found else { return };
    let Some(b) = query::binding_at(body, name) else { return };
    let ty = &body.binding(b).ty;
    if ty.has_error() {
        return;
    }
    let ts = prog.ty_str(ty);
    out.push(json!({
        "title": format!("Add type annotation `: {ts}`"),
        "kind": "refactor.rewrite",
        "edit": { "changes": { d.uri(): [{ "range": d.range(Span::empty(name.end as usize)), "newText": format!(": {ts}") }] } },
    }));
}

/// `f(a, b)` → `f(x: a, y: b)`.
fn name_args(d: &Doc, range: Span, out: &mut Vec<Value>) {
    let prog = d.prog();
    let Some((owner, body)) = query::body_at(d.p, d.mid(), range.start) else { return };
    let Some(node) = prog.item_ast(owner) else { return };
    let Some(call) = enclosing_call(node, range.start) else { return };
    let args = match &call.kind {
        ExprKind::Call { args, .. } | ExprKind::MethodCall { args, .. } => args,
        _ => return,
    };
    if !args.iter().any(|a| a.name.is_none()) {
        return;
    }
    let self_owner = query::owner_of_item(prog, owner);
    let Some((params, Some(_))) = call_params(prog, body, d.mid(), self_owner, call) else { return };
    let named: Vec<&str> = args.iter().filter_map(|a| a.name.as_ref().map(|n| n.name.as_str())).collect();
    let mut free = params.iter().map(|(n, _)| n.as_str()).filter(|n| !named.contains(n));
    let mut edits = Vec::new();
    for a in args.iter().filter(|a| a.name.is_none()) {
        let Some(n) = free.next() else { return };
        edits.push(json!({ "range": d.range(Span::empty(a.span.start as usize)), "newText": format!("{n}: ") }));
    }
    out.push(json!({
        "title": "Name all arguments",
        "kind": "refactor.rewrite",
        "edit": { "changes": { d.uri(): edits } },
    }));
}
