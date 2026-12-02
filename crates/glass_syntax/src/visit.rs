//! A read-only visitor over the syntax tree.
//!
//! Override the `visit_*` methods you care about and call the matching
//! `walk_*` function to continue into children.

use crate::ast::*;

/// Visits nodes of a [`File`]. Every method defaults to walking the node's children.
pub trait Visitor: Sized {
    fn visit_item(&mut self, item: &Item) {
        walk_item(self, item)
    }
    fn visit_block(&mut self, block: &Block) {
        walk_block(self, block)
    }
    fn visit_stmt(&mut self, stmt: &Stmt) {
        walk_stmt(self, stmt)
    }
    fn visit_expr(&mut self, expr: &Expr) {
        walk_expr(self, expr)
    }
    fn visit_pat(&mut self, pat: &Pat) {
        walk_pat(self, pat)
    }
    fn visit_type(&mut self, ty: &Type) {
        walk_type(self, ty)
    }
}

/// Visits every item of a file.
pub fn walk_file<V: Visitor>(v: &mut V, file: &File) {
    for item in &file.items {
        v.visit_item(item);
    }
}

pub fn walk_item<V: Visitor>(v: &mut V, item: &Item) {
    match &item.kind {
        ItemKind::Fn(f) => {
            for g in &f.params {
                v.visit_type(&g.ty);
                if let Some(d) = &g.default {
                    v.visit_expr(d);
                }
            }
            if let Some(r) = &f.ret {
                v.visit_type(r);
            }
            for e in f.requires.iter().chain(&f.ensures) {
                v.visit_expr(e);
            }
            if let Some(b) = &f.body {
                v.visit_block(b);
            }
        }
        ItemKind::Struct(s) => {
            for e in &s.invariants {
                v.visit_expr(e);
            }
            for f in &s.fields {
                walk_field_decl(v, f);
            }
        }
        ItemKind::Enum(e) => {
            for var in &e.variants {
                for f in var.fields.iter().flatten() {
                    walk_field_decl(v, f);
                }
            }
        }
        ItemKind::Impl(i) => {
            v.visit_type(&i.target);
            for m in &i.members {
                v.visit_item(m);
            }
        }
        ItemKind::Const(c) => {
            if let Some(t) = &c.ty {
                v.visit_type(t);
            }
            if let Some(e) = &c.value {
                v.visit_expr(e);
            }
        }
        ItemKind::Test(t) => {
            for i in &t.inputs {
                v.visit_type(&i.ty);
                if let Some(r) = &i.range {
                    v.visit_expr(&r.start);
                    v.visit_expr(&r.end);
                }
            }
            for e in &t.requires {
                v.visit_expr(e);
            }
            v.visit_block(&t.body);
        }
        ItemKind::Use(_) | ItemKind::Error => {}
    }
}

fn walk_field_decl<V: Visitor>(v: &mut V, f: &FieldDecl) {
    v.visit_type(&f.ty);
    if let Some(d) = &f.default {
        v.visit_expr(d);
    }
}

pub fn walk_block<V: Visitor>(v: &mut V, block: &Block) {
    for s in &block.stmts {
        v.visit_stmt(s);
    }
}

pub fn walk_stmt<V: Visitor>(v: &mut V, stmt: &Stmt) {
    match &stmt.kind {
        StmtKind::Let { pat, ty, value, .. } => {
            v.visit_expr(value);
            v.visit_pat(pat);
            if let Some(t) = ty {
                v.visit_type(t);
            }
        }
        StmtKind::Assign { target, value, .. } => {
            v.visit_expr(target);
            v.visit_expr(value);
        }
        StmtKind::Expr(e) => v.visit_expr(e),
    }
}

pub fn walk_expr<V: Visitor>(v: &mut V, expr: &Expr) {
    match &expr.kind {
        ExprKind::Int { .. }
        | ExprKind::Float { .. }
        | ExprKind::Bool(_)
        | ExprKind::Char(_)
        | ExprKind::Name(_)
        | ExprKind::SelfValue
        | ExprKind::Result
        | ExprKind::Break
        | ExprKind::Continue
        | ExprKind::Error => {}
        ExprKind::Str(s) => walk_str(v, s),
        ExprKind::Old(e) | ExprKind::Paren(e) | ExprKind::Try(e) | ExprKind::Spawn(e) => v.visit_expr(e),
        ExprKind::Tuple(es) | ExprKind::List(es) => es.iter().for_each(|e| v.visit_expr(e)),
        ExprKind::Map(entries) => {
            for m in entries {
                v.visit_expr(&m.key);
                v.visit_expr(&m.value);
            }
        }
        ExprKind::StructLit { fields, .. } => {
            for f in fields {
                if let Some(e) = &f.value {
                    v.visit_expr(e);
                }
            }
        }
        ExprKind::Field { base, .. } | ExprKind::TupleField { base, .. } => v.visit_expr(base),
        ExprKind::Index { base, index } => {
            v.visit_expr(base);
            v.visit_expr(index);
        }
        ExprKind::Call { callee, args, .. } => {
            v.visit_expr(callee);
            args.iter().for_each(|a| v.visit_expr(&a.value));
        }
        ExprKind::MethodCall { receiver, args, .. } => {
            v.visit_expr(receiver);
            args.iter().for_each(|a| v.visit_expr(&a.value));
        }
        ExprKind::Unary { operand, .. } => v.visit_expr(operand),
        ExprKind::Binary { lhs, rhs, .. } => {
            v.visit_expr(lhs);
            v.visit_expr(rhs);
        }
        ExprKind::Range { start, end, .. } => {
            v.visit_expr(start);
            v.visit_expr(end);
        }
        ExprKind::If { cond, then_block, else_branch } => {
            v.visit_expr(cond);
            v.visit_block(then_block);
            if let Some(e) = else_branch {
                v.visit_expr(e);
            }
        }
        ExprKind::Match { scrutinee, arms, .. } => {
            v.visit_expr(scrutinee);
            for a in arms {
                v.visit_pat(&a.pat);
                if let Some(g) = &a.guard {
                    v.visit_expr(g);
                }
                v.visit_expr(&a.body);
            }
        }
        ExprKind::Block(b) | ExprKind::Scope(b) => v.visit_block(b),
        ExprKind::Lambda { params, body } => {
            for p in params {
                if let Some(t) = &p.ty {
                    v.visit_type(t);
                }
            }
            v.visit_expr(body);
        }
        ExprKind::For { pat, iter, body } => {
            v.visit_expr(iter);
            v.visit_pat(pat);
            v.visit_block(body);
        }
        ExprKind::While { cond, body } => {
            v.visit_expr(cond);
            v.visit_block(body);
        }
        ExprKind::Return(e) => {
            if let Some(e) = e {
                v.visit_expr(e);
            }
        }
    }
}

/// Visits the interpolated expressions of a string literal.
pub fn walk_str<V: Visitor>(v: &mut V, s: &StrLit) {
    for p in &s.parts {
        if let StrPart::Interp(e) = p {
            v.visit_expr(e);
        }
    }
}

pub fn walk_pat<V: Visitor>(v: &mut V, pat: &Pat) {
    match &pat.kind {
        PatKind::Tuple(ps) | PatKind::Or(ps) => ps.iter().for_each(|p| v.visit_pat(p)),
        PatKind::Variant { args: Some(args), .. } => args.fields.iter().for_each(|f| v.visit_pat(&f.pat)),
        _ => {}
    }
}

pub fn walk_type<V: Visitor>(v: &mut V, ty: &Type) {
    match &ty.kind {
        TypeKind::Named { args, .. } => args.iter().for_each(|t| v.visit_type(t)),
        TypeKind::Tuple(ts) => ts.iter().for_each(|t| v.visit_type(t)),
        TypeKind::Fn { params, ret, .. } => {
            params.iter().for_each(|t| v.visit_type(t));
            if let Some(r) = ret {
                v.visit_type(r);
            }
        }
        TypeKind::Paren(t) => v.visit_type(t),
        TypeKind::Error => {}
    }
}

/// The names a pattern binds, in order.
pub fn pattern_bindings(pat: &Pat) -> Vec<&Ident> {
    let mut out = Vec::new();
    collect_bindings(pat, &mut out);
    out
}

fn collect_bindings<'p>(pat: &'p Pat, out: &mut Vec<&'p Ident>) {
    match &pat.kind {
        PatKind::Binding(id) => out.push(id),
        PatKind::Tuple(ps) => ps.iter().for_each(|p| collect_bindings(p, out)),
        // Alternatives bind the same names; take the first's.
        PatKind::Or(ps) => {
            if let Some(p) = ps.first() {
                collect_bindings(p, out)
            }
        }
        PatKind::Variant { args: Some(args), .. } => args.fields.iter().for_each(|f| collect_bindings(&f.pat, out)),
        _ => {}
    }
}
