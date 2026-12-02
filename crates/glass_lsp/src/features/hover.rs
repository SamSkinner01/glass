//! Hover: declarations in `outline` format with their `///` docs, the type
//! of any expression, and for a `todo()` hole its expected type and
//! candidates (§4.10).

use super::{code_block, outline_text, Doc};
use crate::query::{self, contains, touches, Sym};
use glass_check::{BindingKind, ItemKind, Owner, Program, Ty};
use glass_syntax::ast::ExprKind;
use serde_json::{json, Value};

pub fn hover(d: &Doc, off: u32) -> Option<Value> {
    let (md, span) = hole(d, off).or_else(|| named_arg(d, off)).or_else(|| symbol(d, off)).or_else(|| expr_type(d, off))?;
    Some(json!({ "contents": { "kind": "markdown", "value": md }, "range": d.range(span) }))
}

/// A `todo()` hole: the W0101 diagnostic's facts.
fn hole(d: &Doc, off: u32) -> Option<(String, glass_diag::Span)> {
    let diag = d.p.files[d.idx].check_diags.iter().find(|x| x.code == "W0101" && touches(x.span, off))?;
    let ty = diag.message.strip_prefix("hole of type ").unwrap_or(&diag.message).trim_matches('`');
    let mut md = code_block(&format!("{}: {ty}", d.slice(diag.span)));
    md.push_str(&format!("\n\n**Hole**: a value of type `{ty}` is expected here.\n"));
    for n in &diag.notes {
        let n = n.strip_prefix("note: ").unwrap_or(n);
        md.push_str(&format!("\n- {n}"));
    }
    Some((md, diag.span))
}

/// The label of a named argument, `name: value`: the parameter it fills
/// (also for variant payloads, which have no symbol of their own).
fn named_arg(d: &Doc, off: u32) -> Option<(String, glass_diag::Span)> {
    let (owner, body) = query::body_at(d.p, d.mid(), off)?;
    let node = d.prog().item_ast(owner)?;
    let call = query::innermost_expr(node, &|e| match &e.kind {
        ExprKind::Call { args, .. } | ExprKind::MethodCall { args, .. } => args.iter().any(|a| a.name.as_ref().is_some_and(|n| touches(n.span, off))),
        _ => false,
    })?;
    let (ExprKind::Call { args, .. } | ExprKind::MethodCall { args, .. }) = &call.kind else { return None };
    let name = args.iter().find_map(|a| a.name.as_ref().filter(|n| touches(n.span, off)))?;
    let self_owner = query::owner_of_item(d.prog(), owner);
    let (params, callee) = super::completion::call_params(d.prog(), body, d.mid(), self_owner, call)?;
    let (pname, ty) = params.iter().find(|(n, _)| *n == name.name)?;
    let mut md = code_block(&format!("{pname}: {}", d.prog().ty_str(ty)));
    let of = match (callee, body.calls.get(&call.id).map(|c| &c.callee)) {
        (Some(id), _) => Some(d.prog().item(id).qualified.clone()),
        (None, Some(glass_check::Callee::Variant { adt, variant })) => Some(d.prog().variant_path(*adt, *variant)),
        _ => None,
    };
    if let Some(of) = of {
        md.push_str(&format!("\n\nparameter of `{of}`"));
    }
    Some((md, name.span))
}

fn symbol(d: &Doc, off: u32) -> Option<(String, glass_diag::Span)> {
    let (sym, span) = query::symbol_at(d.p, d.idx, off)?;
    let md = symbol_markdown(d, sym)?;
    // A call: add the effects it performs.
    let mut md = md;
    if let Some((owner, body)) = query::body_at(d.p, d.mid(), off) {
        let call = d.prog().item_ast(owner).and_then(|node| query::innermost_expr(node, &|e| callee_span(e) == Some(span)));
        if let Some(info) = call.and_then(|e| body.calls.get(&e.id)) {
            if !info.effects.user().is_empty() {
                md.push_str(&format!("\n\n*This call uses* `{}`", info.effects.user().to_list()));
            }
        }
    }
    Some((md, span))
}

/// The span of the name a call is made through.
fn callee_span(e: &glass_syntax::ast::Expr) -> Option<glass_diag::Span> {
    match &e.kind {
        ExprKind::Call { callee, .. } => match &callee.kind {
            ExprKind::Name(n) => Some(n.span),
            ExprKind::Field { name, .. } => Some(name.span),
            _ => None,
        },
        ExprKind::MethodCall { method, .. } => Some(method.span),
        _ => None,
    }
}

/// Markdown describing a symbol.
pub fn symbol_markdown(d: &Doc, sym: Sym) -> Option<String> {
    let prog = d.prog();
    Some(match sym {
        Sym::Item(id) => item_markdown(prog, id),
        Sym::Variant(id, v) => {
            let e = prog.enum_def(id)?;
            let var = e.variants.get(v as usize)?;
            let mut s = format!("{}.{}", prog.type_name(id), var.name);
            if let Some(fs) = &var.fields {
                let parts: Vec<String> = fs.iter().map(|f| format!("{}: {}", f.name, prog.ty_str(&f.ty))).collect();
                s.push_str(&format!("({})", parts.join(", ")));
            }
            let mut md = code_block(&s);
            if let Some(doc) = &var.docs {
                md.push_str(&format!("\n\n{doc}"));
            }
            md
        }
        Sym::Field(id, f) => {
            let s = prog.struct_def(id)?;
            let field = s.fields.get(f as usize)?;
            let mut line = format!("{}.{}: {}", prog.type_name(id), field.name, prog.ty_str(&field.ty));
            if let Some(w) = &field.wire {
                line.push_str(&format!(" as {w:?}"));
            }
            if let Some(dv) = &field.default {
                line.push_str(&format!(" = {}", prog.const_str(dv)));
            }
            let mut md = code_block(&line);
            if let Some(doc) = &field.docs {
                md.push_str(&format!("\n\n{doc}"));
            }
            md
        }
        Sym::Param(id, i) => {
            let f = prog.fn_sig(id)?;
            let p = f.params.get(i as usize)?;
            let mut md = code_block(&format!("{}: {}", p.name, prog.ty_str(&p.ty)));
            md.push_str(&format!("\n\nparameter of `{}`", prog.fn_signature(id)));
            md
        }
        Sym::Local(owner, b) => {
            let body = d.p.checked.bodies.get(&owner)?;
            let bd = body.binding(b);
            let ty = prog.ty_str(&bd.ty);
            let (line, what) = match bd.kind {
                BindingKind::SelfParam => (format!("{}self: {ty}", if bd.is_var { "var " } else { "" }), "the receiver"),
                BindingKind::Param(_) => (format!("{}: {ty}", bd.name), "parameter"),
                BindingKind::Let => (format!("{} {}: {ty}", if bd.is_var { "var" } else { "let" }, bd.name), "local"),
                BindingKind::Pattern => (format!("{}: {ty}", bd.name), "pattern binding"),
                BindingKind::LambdaParam => (format!("{}: {ty}", bd.name), "lambda parameter"),
                BindingKind::TestInput => (format!("{}: {ty}", bd.name), "property-test input"),
                BindingKind::Field(_) => (format!("{}: {ty}", bd.name), "field"),
            };
            format!("{}\n\n{what}", code_block(&line))
        }
        Sym::Module(m) => {
            let module = prog.module(m);
            let mut md = code_block(&format!("use {}", module.name));
            let n = module.items.iter().filter(|i| prog.item(**i).is_pub && !matches!(prog.item(**i).kind, ItemKind::Test(_))).count();
            md.push_str(&format!("\n\nmodule `{}`: {n} public item{}", module.name, if n == 1 { "" } else { "s" }));
            md
        }
    })
}

/// An item in outline format, with its docs and where it lives.
pub fn item_markdown(prog: &Program, id: glass_check::ItemId) -> String {
    let item = prog.item(id);
    let mut md = String::new();
    let owner = match &item.kind {
        ItemKind::Fn(f) => f.owner,
        ItemKind::Const(c) => c.owner,
        _ => None,
    };
    let sig = outline_text(prog, id);
    md.push_str(&code_block(&sig));
    // Std items come from the listing, which has no docs; `docs/std/*.gls` does (ADR-222).
    let std_doc = if item.docs.is_none() && prog.is_std_item(id) { glass_check::stdlib::item_doc(&item.qualified) } else { None };
    if let Some(doc) = item.docs.as_ref().or(std_doc.as_ref()) {
        md.push_str("\n\n");
        md.push_str(doc);
    }
    let mut facts: Vec<String> = Vec::new();
    if let Some(o) = owner {
        let tn = match o {
            Owner::Adt(t) => prog.type_name(t),
            Owner::Builtin(b) => b.name().to_string(),
        };
        let what = if item.as_fn().is_some_and(|f| f.self_param.is_some()) { "method of" } else { "in" };
        facts.push(format!("{what} `{tn}`"));
    }
    if let Some(f) = item.as_fn() {
        if f.uses.user().is_empty() {
            facts.push("pure (no effects)".into());
        } else {
            facts.push(format!("effects: `{}`", f.uses.user().to_list()));
        }
    }
    facts.push(prog.item_location(id));
    md.push_str(&format!("\n\n---\n{}", facts.join(" · ")));
    md
}

/// The type of the innermost expression at the cursor.
fn expr_type(d: &Doc, off: u32) -> Option<(String, glass_diag::Span)> {
    let (owner, body) = query::body_at(d.p, d.mid(), off)?;
    let node = d.prog().item_ast(owner)?;
    let e = query::innermost_expr(node, &|e| contains(e.span, off) && !body.expr_ty(e.id).is_error() && !is_callee_unit(body, e))?;
    let ty = body.expr_ty(e.id);
    let mut md = code_block(&d.prog().ty_str(ty));
    if *ty == Ty::Never {
        md.push_str("\n\nthis expression never produces a value");
    }
    if let Some(info) = body.calls.get(&e.id) {
        if !info.effects.user().is_empty() {
            md.push_str(&format!("\n\n*This call uses* `{}`", info.effects.user().to_list()));
        }
    }
    Some((md, e.span))
}

/// The callee name of a direct call has type `()`; it isn't interesting.
fn is_callee_unit(body: &glass_check::Body, e: &glass_syntax::ast::Expr) -> bool {
    *body.expr_ty(e.id) == Ty::Unit && body.res.contains_key(&e.id) && !matches!(body.res.get(&e.id), Some(glass_check::Res::Local(_)))
}
