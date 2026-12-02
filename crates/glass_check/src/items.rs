//! Checking the body of one item: a function or method, a test, or a
//! struct's invariants.

use crate::body::*;
use crate::output::*;
use crate::program::*;
use crate::traits;
use crate::ty::*;
use glass_diag::{Diagnostic, Span};
use glass_syntax::ast::{self, Expr};
use glass_syntax::visit::{self, Visitor};

/// The result of checking one body.
pub struct BodyResult {
    pub body: Body,
    pub diags: Vec<Diagnostic>,
    pub info: EffectInfo,
    /// Effects the body performs, including those it gets from the
    /// function-typed parameters' arguments (`spawn` excluded).
    pub concrete: EffectSet,
}

/// The smallest and largest expression and pattern ids in an item.
#[derive(Default)]
struct IdRange {
    e: Option<(u32, u32)>,
    p: Option<(u32, u32)>,
}

impl Visitor for IdRange {
    fn visit_expr(&mut self, e: &Expr) {
        let id = e.id.0;
        self.e = Some(match self.e {
            Some((lo, hi)) => (lo.min(id), hi.max(id)),
            None => (id, id),
        });
        visit::walk_expr(self, e);
    }
    fn visit_pat(&mut self, p: &ast::Pat) {
        let id = p.id.0;
        self.p = Some(match self.p {
            Some((lo, hi)) => (lo.min(id), hi.max(id)),
            None => (id, id),
        });
        visit::walk_pat(self, p);
    }
}

/// Finds `Error` nodes.
#[derive(Default)]
struct HasErrorNode(bool);

impl Visitor for HasErrorNode {
    fn visit_expr(&mut self, e: &Expr) {
        self.0 |= matches!(e.kind, ast::ExprKind::Error);
        visit::walk_expr(self, e);
    }
    fn visit_pat(&mut self, p: &ast::Pat) {
        self.0 |= matches!(p.kind, ast::PatKind::Error);
        visit::walk_pat(self, p);
    }
    fn visit_type(&mut self, t: &ast::Type) {
        self.0 |= matches!(t.kind, ast::TypeKind::Error);
        visit::walk_type(self, t);
    }
}

/// Does the item contain a syntax error: an `Error` node, or an error the
/// lexer or parser reported inside its span?
fn has_syntax_error(prog: &Program, m: ModId, node: &ast::Item) -> bool {
    let span = node.span;
    if prog.module(m).ast.syntax_errors.iter().any(|s| span.start <= s.start && s.start <= span.end) {
        return true;
    }
    let mut v = HasErrorNode::default();
    v.visit_item(node);
    v.0
}

fn reserve(bc: &mut BodyChecker, node: &ast::Item) {
    let mut r = IdRange::default();
    r.visit_item(node);
    let (lo_e, hi_e) = r.e.unwrap_or((1, 0));
    let (lo_p, hi_p) = r.p.unwrap_or((1, 0));
    bc.reserve_ids(lo_e, hi_e, lo_p, hi_p);
}

/// Checks the body of `id`, if it has one.
pub fn check_item(prog: &Program, id: ItemId, opts: BodyOptions) -> Option<BodyResult> {
    let item = prog.item(id);
    match &item.kind {
        ItemKind::Fn(sig) if sig.has_body => check_fn(prog, id, sig, opts),
        ItemKind::Test(t) => check_test(prog, id, t, opts),
        ItemKind::Struct(s) if s.has_invariants => check_invariants(prog, id, s, opts),
        _ => None,
    }
}

fn check_fn<'p>(prog: &'p Program, id: ItemId, sig: &'p FnSig, opts: BodyOptions) -> Option<BodyResult> {
    let item = prog.item(id);
    let node = prog.item_ast(id)?;
    let ast::ItemKind::Fn(f) = &node.kind else { return None };
    let body = f.body.as_ref()?;
    let m = item.module;
    let mut bc = BodyChecker::new(prog, m, Some(id), opts);
    reserve(&mut bc, node);
    bc.sig = Some(sig);
    bc.snippet = f.synthetic;
    bc.syntax_broken = has_syntax_error(prog, m, node);
    bc.generics = &sig.generics;
    bc.self_ty = sig.owner.map(|o| {
        let args: Vec<Ty> = sig.generics[..sig.impl_generics].iter().enumerate().map(|(i, g)| Ty::Param(i as u32, g.name)).collect();
        prog.owner_ty(o, &args)
    });
    bc.push_eff(if f.synthetic { EffKind::Test } else { EffKind::Fn });
    bc.push_scope();
    let mut params = Vec::new();
    if let (Some(is_var), Some(sp)) = (sig.self_param, f.self_param.as_ref()) {
        let st = bc.self_ty.clone().unwrap_or(Ty::Error);
        let b = bc.new_binding("self", st, is_var, sp.span, BindingKind::SelfParam);
        bc.meta[b.index()].used = true;
        params.push(b);
    }
    for (i, p) in sig.params.iter().enumerate() {
        let span = f.params.get(i).map(|x| x.name.span).unwrap_or(p.span);
        let b = bc.new_binding(&p.name, p.ty.clone(), false, span, BindingKind::Param(i as u32));
        params.push(b);
    }
    bc.body.params = params.clone();
    // requires
    contracts(&mut bc, &f.requires, "requires");
    // body
    let why = Why::Ret(f.ret.as_ref().map(|t| t.span));
    bc.ret_stack.push((sig.ret.clone(), why));
    let exp = bc.body_exp(&sig.ret, why);
    bc.check_block(body, &exp);
    // A function value escaping through the return type must not spawn.
    if let Some(tail) = body.tail() {
        let t = bc.zonk(&bc.body.expr_ty(tail.id).clone());
        if t.carries_spawn() {
            let d = bc.err("E0802", tail.span, "a function that spawns can't be returned: `spawn` must stay inside its `scope`");
            bc.report(d);
        }
    }
    bc.ret_stack.pop();
    // ensures
    contracts(&mut bc, &f.ensures, "ensures");
    bc.pop_scope();
    let cx = bc.pop_eff();
    // main's signature
    if sig.is_main {
        check_main(&mut bc, f, sig);
    }
    let mut concrete = cx.effects.set;
    concrete.remove(Effect::Spawn);
    bc.fn_sites = cx.sites;
    bc.body.effects = concrete.user();
    let sites = std::mem::take(&mut bc.fn_sites);
    let (body, diags, mut info) = bc.finish();
    info.sites = sites;
    Some(BodyResult { body, diags, info, concrete: concrete.user() })
}

fn contracts<'p>(bc: &mut BodyChecker<'p>, exprs: &'p [Expr], what: &str) {
    if exprs.is_empty() {
        return;
    }
    bc.push_eff(EffKind::Contract);
    for e in exprs {
        let t = bc.check_expr(e, &Exp::None);
        let r = bc.resolve(&t);
        match r {
            Ty::Bool | Ty::Error | Ty::Never => {}
            Ty::Var(_) => {
                bc.unify(&r, &Ty::Bool);
            }
            other => {
                let ts = bc.prog.ty_str(&bc.zonk(&other));
                let d = bc.err("E0701", e.span, format!("`{what}` clauses must be Bool, found `{ts}`"));
                bc.report(d);
            }
        }
    }
    bc.pop_eff();
}

fn check_main(bc: &mut BodyChecker, f: &ast::FnDecl, sig: &FnSig) {
    let params_ok = sig.params.is_empty() || (sig.params.len() == 1 && sig.params[0].ty == Ty::list(Ty::String));
    let ret_ok = match &sig.ret {
        Ty::Unit => true,
        Ty::Result(ok, err) if **ok == Ty::Unit => {
            if traits::lacks(bc.prog, err, Bounds::SHOW, &sig.generics).is_some() {
                let span = f.ret.as_ref().map(|t| t.span).unwrap_or(f.name.span);
                let d = bc.err("E0118", span, "`main`'s error type must be printable (Show): an `Err` is printed before exiting");
                bc.report(d);
            }
            true
        }
        _ => false,
    };
    if !params_ok || !ret_ok || !sig.generics.is_empty() {
        let span = Span::new(f.name.span.start as usize, f.ret.as_ref().map(|t| t.span.end).unwrap_or(f.params_span.end) as usize);
        let d = bc
            .err("E0118", span, "`main` must be `fn main()` or `fn main(args: List[String])`, returning `()` or `Result[(), E]`")
            .note("`args` excludes the program name; an `Err(e)` prints `error: e` and exits with status 1");
        bc.report(d);
    }
}

fn check_test<'p>(prog: &'p Program, id: ItemId, t: &'p TestDef, opts: BodyOptions) -> Option<BodyResult> {
    let item = prog.item(id);
    let node = prog.item_ast(id)?;
    let ast::ItemKind::Test(td) = &node.kind else { return None };
    let m = item.module;
    let mut bc = BodyChecker::new(prog, m, Some(id), opts);
    reserve(&mut bc, node);
    bc.syntax_broken = has_syntax_error(prog, m, node);
    bc.push_eff(EffKind::Test);
    bc.push_scope();
    let mut params = Vec::new();
    for (i, input) in td.inputs.iter().enumerate() {
        let ty = t.inputs.get(i).map(|x| x.1.clone()).unwrap_or(Ty::Error);
        if !ty.has_error() {
            if let Err(why) = traits::generatable(prog, &ty) {
                let d = bc
                    .err("E0705", input.ty.span, format!("property inputs of type `{}` can't be generated: {why}", prog.ty_str(&ty)))
                    .note("inputs are built from Int, Float, Bool, Char, String, Bytes, collections, options, tuples, and structs and enums of those");
                bc.report(d);
            }
        }
        if let Some(r) = &input.range {
            match ty {
                Ty::Int | Ty::Float => {
                    for x in [&r.start, &r.end] {
                        bc.check_expr(x, &Exp::Ty(ty.clone(), Why::RangeBound));
                    }
                }
                Ty::Error => {}
                _ => {
                    for x in [&r.start, &r.end] {
                        bc.infer_expr(x);
                    }
                    let d = bc
                        .err("E0706", r.span, format!("`in a..b` bounds only Int and Float inputs, but `{}` is `{}`", input.name.name, prog.ty_str(&ty)))
                        .note("filter other inputs with `requires`");
                    bc.report(d);
                }
            }
        }
        let b = bc.new_binding(&input.name.name, ty, false, input.name.span, BindingKind::TestInput);
        params.push(b);
    }
    bc.body.params = params;
    for e in &td.requires {
        bc.check_cond(e);
    }
    bc.ret_stack.push((Ty::Unit, Why::Ret(None)));
    bc.check_block(&td.body, &Exp::Discard);
    bc.ret_stack.pop();
    bc.pop_scope();
    let cx = bc.pop_eff();
    let mut concrete = cx.effects.set;
    concrete.remove(Effect::Spawn);
    bc.body.effects = concrete.user();
    let (body, diags, info) = bc.finish();
    Some(BodyResult { body, diags, info, concrete: concrete.user() })
}

fn check_invariants<'p>(prog: &'p Program, id: ItemId, s: &'p StructDef, opts: BodyOptions) -> Option<BodyResult> {
    let item = prog.item(id);
    let node = prog.item_ast(id)?;
    let ast::ItemKind::Struct(sd) = &node.kind else { return None };
    let m = item.module;
    let mut bc = BodyChecker::new(prog, m, Some(id), opts);
    reserve(&mut bc, node);
    bc.generics = &s.generics;
    bc.self_ty = Some(Ty::Adt(id, s.generics.iter().enumerate().map(|(i, g)| Ty::Param(i as u32, g.name)).collect()));
    bc.push_eff(EffKind::Fn);
    bc.push_scope();
    let mut params = Vec::new();
    for (i, f) in s.fields.iter().enumerate() {
        let b = bc.new_binding(&f.name, f.ty.clone(), false, f.span, BindingKind::Field(i as u32));
        params.push(b);
    }
    bc.body.params = params;
    contracts(&mut bc, &sd.invariants, "requires");
    bc.pop_scope();
    bc.pop_eff();
    let (body, diags, info) = bc.finish();
    Some(BodyResult { body, diags, info, concrete: EffectSet::EMPTY })
}
