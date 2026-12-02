//! Inlay hints: inferred types after `let`/`var` bindings without an
//! annotation, and after lambda parameters without one. Both kinds can be
//! turned off (`glass.inlayHints.types`, `glass.inlayHints.lambdaParameterTypes`).

use super::Doc;
use crate::query;
use glass_check::{Body, Program};
use glass_diag::Span;
use glass_syntax::ast::{self, ExprKind};
use glass_syntax::visit::{self, Visitor};
use serde_json::{json, Value};

#[derive(Clone, Copy, Debug)]
pub struct Settings {
    pub types: bool,
    pub lambda_params: bool,
}

impl Default for Settings {
    fn default() -> Settings {
        Settings { types: true, lambda_params: true }
    }
}

pub fn inlay_hints(d: &Doc, range: Span, s: Settings) -> Value {
    let prog = d.prog();
    let mut out = Vec::new();
    if !s.types && !s.lambda_params {
        return json!([]);
    }
    for id in query::module_items(prog, d.mid()) {
        let it = prog.item(id);
        if it.span.end < range.start || it.span.start > range.end {
            continue;
        }
        let (Some(body), Some(node)) = (d.p.checked.bodies.get(&id), prog.item_ast(id)) else { continue };
        let mut v = Hints { prog, body, s, range, hints: Vec::new() };
        v.visit_item(node);
        for (at, label) in v.hints {
            out.push(json!({
                "position": d.lines.pos_json(d.text, at as usize),
                "label": format!(": {label}"),
                "kind": 1,
                "paddingLeft": false,
                "paddingRight": false,
            }));
        }
    }
    Value::Array(out)
}

struct Hints<'a> {
    prog: &'a Program,
    body: &'a Body,
    s: Settings,
    range: Span,
    hints: Vec<(u32, String)>,
}

impl Hints<'_> {
    fn hint(&mut self, name: Span) {
        if name.end < self.range.start || name.start > self.range.end {
            return;
        }
        let Some(b) = query::binding_at(self.body, name) else { return };
        let ty = &self.body.binding(b).ty;
        if ty.has_error() || self.body.binding(b).name.starts_with('_') {
            return;
        }
        self.hints.push((name.end, self.prog.ty_str(ty)));
    }
}

impl Visitor for Hints<'_> {
    fn visit_stmt(&mut self, stmt: &ast::Stmt) {
        if let ast::StmtKind::Let { pat, ty: None, .. } = &stmt.kind {
            if self.s.types {
                for id in visit::pattern_bindings(pat) {
                    self.hint(id.span);
                }
            }
        }
        visit::walk_stmt(self, stmt);
    }
    fn visit_expr(&mut self, e: &ast::Expr) {
        if let ExprKind::Lambda { params, .. } = &e.kind {
            if self.s.lambda_params {
                for p in params.iter().filter(|p| p.ty.is_none()) {
                    self.hint(p.name.span);
                }
            }
        }
        visit::walk_expr(self, e);
    }
}
