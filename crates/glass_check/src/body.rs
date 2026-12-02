//! Checking one body: bidirectional type checking with unification
//! variables scoped to the body (§9), plus the body-local rules (places,
//! unused values and bindings, holes, `dbg`, contracts, concurrency).

use crate::exhaust::{DPat, Matcher};
use crate::output::*;
use crate::program::*;
use crate::traits;
use crate::ty::*;
use glass_diag::{Diagnostic, Fix, Severity, SourceFile, Span};
use glass_syntax::ast::{self, Block, Expr, ExprId, ExprKind, Stmt, StmtKind};
use rustc_hash::FxHashMap;
use std::sync::Arc;

/// Options that change what a body reports.
#[derive(Clone, Copy, Debug, Default)]
pub struct BodyOptions {
    /// `--strict`: `dbg` is an error (E0605).
    pub strict: bool,
    /// A release build: `dbg` is an error (E0605).
    pub release: bool,
    /// The body is in a dependency: `dbg` is an error (E0605).
    pub dependency: bool,
}

/// Why a type was expected; rendered into "expected X because ...".
#[derive(Clone, Copy, Debug)]
pub(crate) enum Why {
    None,
    /// The declared return type (span of the type), or `()` when omitted.
    Ret(Option<Span>),
    LambdaRet,
    Annot(Span),
    Param { callee: ItemId, idx: u32 },
    ValueParam,
    Field { adt: ItemId, idx: u32 },
    VariantField { adt: AdtRef, variant: u32, idx: u32 },
    Branch(Span),
    Arm(Span),
    Elem(Span),
    MapKey(Span),
    MapValue(Span),
    Assign(Span),
    Index,
    RangeBound,
}

#[derive(Clone, Debug)]
pub(crate) enum Exp {
    None,
    Ty(Ty, Why),
    /// Statement position: the value is discarded, so it must be `()` (E0503).
    Discard,
}

pub(crate) struct BMeta {
    pub used: bool,
    pub mutated: bool,
    pub lambda_depth: usize,
    pub scope_depth: u32,
    /// The `let` keyword (for "change to var").
    pub let_kw: Option<Span>,
    /// The `var` keyword (for "change to let").
    pub var_kw: Option<Span>,
    /// Bound by field shorthand in a variant pattern (`Shape.Circle(radius)`).
    pub shorthand: bool,
}

pub(crate) struct LambdaCx {
    pub id: ExprId,
    pub captures: Vec<BindingId>,
    pub loop_depth: u32,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum EffKind {
    Fn,
    Test,
    Lambda,
    Scope,
    Contract,
}

pub(crate) struct EffCx {
    pub kind: EffKind,
    pub effects: Effects,
    pub sites: Vec<(Effect, Span, String)>,
}

pub(crate) struct Hole {
    pub span: Span,
    pub ty: Ty,
    pub visible: Vec<BindingId>,
    pub note: Option<String>,
}

/// Effect bookkeeping a body hands to the package-level effect pass.
#[derive(Clone, Debug, Default)]
pub struct EffectInfo {
    /// First site of each effect: (effect, span, description).
    pub sites: Vec<(Effect, Span, String)>,
    /// References to functions (calls and values), for `--fix` propagation.
    pub fn_refs: Vec<(ItemId, Span)>,
    /// Effects passed to a function-typed parameter: (callee, parameter,
    /// effects of the argument, span of the argument).
    pub poly_args: Vec<(ItemId, u32, EffectSet, Span)>,
    /// Bounds this body puts on its own function-typed parameters by
    /// storing them in data: (parameter, allowed effects, where).
    pub param_bounds: Vec<(u32, EffectSet, String)>,
}

pub(crate) struct BodyChecker<'p> {
    pub prog: &'p Program,
    pub m: ModId,
    pub file: Arc<SourceFile>,
    pub item: Option<ItemId>,
    pub sig: Option<&'p FnSig>,
    pub generics: &'p [Generic],
    pub self_ty: Option<Ty>,
    pub opts: BodyOptions,
    pub vars: Vec<Option<Ty>>,
    pub trail: Vec<u32>,
    pub body: Body,
    pub diags: Vec<Diagnostic>,
    pub error_count: usize,
    pub scope_names: Vec<(String, BindingId)>,
    pub scope_marks: Vec<usize>,
    pub meta: Vec<BMeta>,
    pub lambdas: Vec<LambdaCx>,
    pub fn_loop_depth: u32,
    pub scope_depth: u32,
    pub eff: Vec<EffCx>,
    pub ret_stack: Vec<(Ty, Why)>,
    pub obligations: Vec<(Ty, Bounds, Span, String)>,
    pub holes: Vec<Hole>,
    pub in_assign_target: bool,
    pub effect_info: EffectInfo,
    pub fn_sites: Vec<(Effect, Span, String)>,
    /// Effect sites inside each lambda, reported when the lambda's effects
    /// reach the function (the call chain of E0601).
    pub lambda_sites: FxHashMap<ExprId, Vec<(Effect, Span, String)>>,
    pub(crate) or_env: Option<crate::pats::OrEnv>,
    /// The synthetic function of a doc snippet: top-level values and
    /// bindings may go unused.
    pub snippet: bool,
    /// The item has a syntax error. Recovery may have dropped the code that
    /// used a value or a binding, so the unused-value and unused-binding
    /// lints (E0503, E0504, E0505) stay quiet instead of piling on.
    pub syntax_broken: bool,
}

impl<'p> BodyChecker<'p> {
    pub fn new(prog: &'p Program, m: ModId, item: Option<ItemId>, opts: BodyOptions) -> BodyChecker<'p> {
        let module = prog.module(m);
        BodyChecker {
            prog,
            m,
            file: module.file.clone(),
            item,
            sig: None,
            generics: &[],
            self_ty: None,
            opts,
            vars: Vec::new(),
            trail: Vec::new(),
            body: Body { item, module: Some(m), ..Default::default() },
            diags: Vec::new(),
            error_count: 0,
            scope_names: Vec::new(),
            scope_marks: Vec::new(),
            meta: Vec::new(),
            lambdas: Vec::new(),
            fn_loop_depth: 0,
            scope_depth: 0,
            eff: Vec::new(),
            ret_stack: Vec::new(),
            obligations: Vec::new(),
            holes: Vec::new(),
            in_assign_target: false,
            effect_info: EffectInfo::default(),
            fn_sites: Vec::new(),
            lambda_sites: FxHashMap::default(),
            or_env: None,
            snippet: false,
            syntax_broken: false,
        }
    }

    /// Sizes the dense side tables for the id ranges a node covers.
    pub fn reserve_ids(&mut self, lo_e: u32, hi_e: u32, lo_p: u32, hi_p: u32) {
        if hi_e >= lo_e {
            self.body.expr_base = lo_e;
            self.body.expr_types = vec![Ty::Error; (hi_e - lo_e + 1) as usize];
        }
        if hi_p >= lo_p {
            self.body.pat_base = lo_p;
            self.body.pat_types = vec![Ty::Error; (hi_p - lo_p + 1) as usize];
        }
    }

    // ---------------------------------------------------------------
    // Diagnostics
    // ---------------------------------------------------------------

    pub fn report(&mut self, d: Diagnostic) {
        if d.severity == Severity::Error {
            self.error_count += 1;
        }
        self.diags.push(d);
    }

    pub fn err(&mut self, code: &'static str, span: Span, msg: impl Into<String>) -> Diagnostic {
        Diagnostic::new(code, msg).at(&self.file, span)
    }

    pub fn line(&self, span: Span) -> u32 {
        self.file.position(span.start).line
    }

    pub fn src(&self, span: Span) -> &str {
        self.file.slice(span)
    }

    pub fn why_text(&self, why: Why) -> String {
        match why {
            Why::None => String::new(),
            Why::Ret(Some(s)) => format!(" because of the return type declared at line {}", self.line(s)),
            Why::Ret(None) => " because the function declares no return type, so it returns ()".to_string(),
            Why::LambdaRet => " because of the lambda's return type".to_string(),
            Why::Annot(s) => format!(" because of the type annotation at line {}", self.line(s)),
            Why::Param { callee, idx } => {
                let item = self.prog.item(callee);
                let pname = item.as_fn().and_then(|f| f.params.get(idx as usize)).map(|p| p.name.as_str()).unwrap_or("?");
                format!(" because parameter `{pname}` of `{}` has that type", item.name)
            }
            Why::ValueParam => " because of the function's parameter type".to_string(),
            Why::Field { adt, idx } => {
                let name = self.prog.struct_def(adt).and_then(|s| s.fields.get(idx as usize)).map(|f| f.name.as_str()).unwrap_or("?");
                format!(" because field `{name}` of `{}` has that type", self.prog.item(adt).name)
            }
            Why::VariantField { adt, variant, idx } => {
                let fname = match adt {
                    AdtRef::Item(id) => self
                        .prog
                        .enum_def(id)
                        .and_then(|e| e.variants.get(variant as usize))
                        .and_then(|v| v.field_list().get(idx as usize))
                        .map(|f| f.name.clone())
                        .unwrap_or_default(),
                    _ => "value".into(),
                };
                format!(" because field `{fname}` of `{}` has that type", self.prog.variant_path(adt, variant))
            }
            Why::Branch(s) => format!(" because the first branch (line {}) has that type", self.line(s)),
            Why::Arm(s) => format!(" because the first arm (line {}) has that type", self.line(s)),
            Why::Elem(s) => format!(" because the first element (line {}) has that type", self.line(s)),
            Why::MapKey(s) => format!(" because the first key (line {}) has that type", self.line(s)),
            Why::MapValue(s) => format!(" because the first value (line {}) has that type", self.line(s)),
            Why::Assign(s) => format!(" because the assigned place (line {}) has that type", self.line(s)),
            Why::Index => " because indexes are Int".to_string(),
            Why::RangeBound => " because ranges are bounded by Ints".to_string(),
        }
    }

    // ---------------------------------------------------------------
    // Inference variables
    // ---------------------------------------------------------------

    pub fn fresh(&mut self) -> Ty {
        self.vars.push(None);
        Ty::Var(self.vars.len() as u32 - 1)
    }

    /// Follows variable bindings at the top level.
    pub fn resolve(&self, t: &Ty) -> Ty {
        let mut t = t.clone();
        while let Ty::Var(v) = t {
            match &self.vars[v as usize] {
                Some(b) => t = b.clone(),
                None => return Ty::Var(v),
            }
        }
        t
    }

    /// Replaces every bound variable, recursively.
    pub fn zonk(&self, t: &Ty) -> Ty {
        if !t.has_var() {
            return t.clone();
        }
        t.map(&mut |x| match x {
            Ty::Var(v) => match &self.vars[v as usize] {
                Some(b) => self.zonk(b),
                None => Ty::Var(v),
            },
            x => x,
        })
    }

    fn bind(&mut self, v: u32, t: Ty) {
        self.vars[v as usize] = Some(t);
        self.trail.push(v);
    }

    pub fn snapshot(&self) -> usize {
        self.trail.len()
    }

    pub fn rollback(&mut self, s: usize) {
        while self.trail.len() > s {
            let v = self.trail.pop().unwrap();
            self.vars[v as usize] = None;
        }
    }

    fn occurs(&self, v: u32, t: &Ty) -> bool {
        let t = self.zonk(t);
        let mut found = false;
        t.walk(&mut |x| found |= *x == Ty::Var(v));
        found
    }

    /// Structural unification. `Never` and `Error` unify with anything.
    /// Function effects are ignored here (see [`Self::coerce`]).
    pub fn unify(&mut self, a: &Ty, b: &Ty) -> bool {
        let a = self.resolve(a);
        let b = self.resolve(b);
        match (&a, &b) {
            (Ty::Error, _) | (_, Ty::Error) | (Ty::Never, _) | (_, Ty::Never) => true,
            (Ty::Var(x), Ty::Var(y)) if x == y => true,
            (Ty::Var(x), t) | (t, Ty::Var(x)) => {
                if self.occurs(*x, t) {
                    return false;
                }
                self.bind(*x, t.clone());
                true
            }
            (Ty::Tuple(xs), Ty::Tuple(ys)) => xs.len() == ys.len() && xs.iter().zip(ys).all(|(x, y)| self.unify(x, y)),
            (Ty::List(x), Ty::List(y)) | (Ty::Set(x), Ty::Set(y)) | (Ty::Option(x), Ty::Option(y)) | (Ty::Task(x), Ty::Task(y)) => {
                self.unify(x, y)
            }
            (Ty::Map(a1, b1), Ty::Map(a2, b2)) | (Ty::Result(a1, b1), Ty::Result(a2, b2)) => self.unify(a1, a2) && self.unify(b1, b2),
            (Ty::Fn(f), Ty::Fn(g)) => {
                f.params.len() == g.params.len() && f.params.iter().zip(&g.params).all(|(x, y)| self.unify(x, y)) && self.unify(&f.ret, &g.ret)
            }
            (Ty::Adt(i, xs), Ty::Adt(j, ys)) => i == j && xs.len() == ys.len() && xs.iter().zip(ys).all(|(x, y)| self.unify(x, y)),
            (Ty::Param(i, _), Ty::Param(j, _)) => i == j,
            _ => a == b,
        }
    }

    /// Unifies, undoing partial bindings on failure.
    pub fn try_unify(&mut self, a: &Ty, b: &Ty) -> bool {
        let s = self.snapshot();
        if self.unify(a, b) {
            true
        } else {
            self.rollback(s);
            false
        }
    }

    /// Checks that `found` fits `expected` at `e`, reporting a mismatch
    /// with the reason. Function values must not have more effects than
    /// an expected function type allows (unless it's a polymorphic parameter).
    pub fn coerce(&mut self, e: &Expr, found: &Ty, expected: &Ty, why: Why) -> bool {
        if self.try_unify(found, expected) {
            if !matches!(why, Why::Param { .. } | Why::ValueParam) {
                let f = self.resolve(found);
                let x = self.resolve(expected);
                if let (Ty::Fn(ff), Ty::Fn(xf)) = (&f, &x) {
                    self.check_fn_effects(e.span, &ff.effects, &xf.effects, expected, why);
                }
            }
            return true;
        }
        self.mismatch(e, found, expected, why);
        false
    }

    /// Effect subsumption for function values flowing into a declared function type.
    pub fn check_fn_effects(&mut self, span: Span, found: &Effects, allowed: &Effects, expected: &Ty, why: Why) {
        let extra = found.set.minus(allowed.set);
        let where_ = match why {
            Why::Field { adt, idx } => {
                let n = self.prog.struct_def(adt).and_then(|s| s.fields.get(idx as usize)).map(|f| f.name.clone()).unwrap_or_default();
                format!("field `{n}` of `{}`", self.prog.item(adt).name)
            }
            Why::VariantField { adt, variant, idx } => {
                let _ = idx;
                format!("a field of `{}`", self.prog.variant_path(adt, variant))
            }
            Why::Ret(_) => "the declared return type".to_string(),
            Why::Annot(_) => "the type annotation".to_string(),
            _ => "the expected type".to_string(),
        };
        for v in &found.vars {
            if !allowed.vars.contains(v) {
                self.effect_info.param_bounds.push((*v, allowed.set, where_.clone()));
            }
        }
        if extra.contains(Effect::Spawn) {
            let d = self
                .err("E0802", span, "a function that calls `spawn` can't leave its `scope`")
                .note(format!("it would flow into {where_}, outside the scope that discharges `spawn`"))
                .note("call it inside the scope, or return the joined results instead");
            self.report(d);
            return;
        }
        if !extra.is_empty() {
            let ty = self.prog.ty_str(&self.zonk(expected));
            let d = self
                .err("E0606", span, format!("this function uses {} but {where_} allows {}", extra.to_list(), describe_allowed(allowed.set)))
                .note(format!("expected type: {ty}"))
                .note("function types stored in data or returned must name their effects; add them to that type's `uses`");
            self.report(d);
        }
    }

    /// Reports "expected X because Y, found Z" with fixes for common cases.
    pub fn mismatch(&mut self, e: &Expr, found: &Ty, expected: &Ty, why: Why) {
        let found = self.zonk(found);
        let expected = self.zonk(expected);
        if found.has_error() || expected.has_error() {
            return;
        }
        let fs = self.prog.ty_str(&found);
        let es = self.prog.ty_str(&expected);
        let code = if matches!(why, Why::Ret(_)) { "E0310" } else { "E0301" };
        let mut d = self.err(code, e.span, format!("expected `{es}`{}, found `{fs}`", self.why_text(why)));
        let text = self.src(e.span).to_string();
        match (&found, &expected) {
            (Ty::Int, Ty::Float) => {
                if let ExprKind::Int { value: Some(v) } = &e.kind {
                    d = d.fix(Fix::replace("write a Float literal", e.span, format!("{v}.0")));
                } else {
                    d = d.fix(Fix::replace("convert with `.to_float()`", e.span, format!("{}.to_float()", paren_if_needed(e, &text))));
                }
                d = d.note("Glass has no implicit numeric conversions");
            }
            (Ty::Float, Ty::Int) => {
                d = d
                    .fix(Fix::maybe("truncate with `.to_int()`", vec![glass_diag::Edit { span: e.span, replacement: format!("{}.to_int()", paren_if_needed(e, &text)) }]))
                    .note("Glass has no implicit numeric conversions; `.to_int()` truncates toward zero, `.round()` rounds first");
            }
            (_, Ty::String) if traits::lacks(self.prog, &found, Bounds::SHOW, self.generics).is_none() && !matches!(found, Ty::Var(_)) => {
                d = d.fix(Fix::maybe("interpolate it", vec![glass_diag::Edit { span: e.span, replacement: format!("\"${{{text}}}\"") }]));
            }
            (_, Ty::Option(inner)) if self.try_unify(&found, inner) => {
                d = d.fix(Fix::maybe("wrap it in `Some`", vec![glass_diag::Edit { span: e.span, replacement: format!("Some({text})") }]));
            }
            (_, Ty::Result(inner, _)) if self.try_unify(&found, inner) => {
                d = d.fix(Fix::maybe("wrap it in `Ok`", vec![glass_diag::Edit { span: e.span, replacement: format!("Ok({text})") }]));
            }
            (Ty::Option(inner), _) if self.try_unify(inner, &expected) => {
                d = d.note("unwrap the Option with `match`, `?` (in a function returning Option), `.unwrap_or(default)` or `.expect(\"why\")`");
            }
            (Ty::Result(inner, _), _) if self.try_unify(inner, &expected) => {
                d = d.note("handle the Result with `?`, `match`, `.unwrap_or(default)` or `.expect(\"why\")`");
            }
            _ => {}
        }
        self.report(d);
    }

    // ---------------------------------------------------------------
    // Recording
    // ---------------------------------------------------------------

    pub fn record(&mut self, id: ExprId, ty: Ty) {
        if let Some(i) = id.0.checked_sub(self.body.expr_base) {
            if let Some(slot) = self.body.expr_types.get_mut(i as usize) {
                *slot = ty;
                return;
            }
        }
        // Outside the reserved range (shouldn't happen): grow.
        if id.0 < self.body.expr_base {
            let extra = (self.body.expr_base - id.0) as usize;
            let mut v = vec![Ty::Error; extra];
            v.append(&mut self.body.expr_types);
            self.body.expr_types = v;
            self.body.expr_base = id.0;
        }
        let i = (id.0 - self.body.expr_base) as usize;
        if i >= self.body.expr_types.len() {
            self.body.expr_types.resize(i + 1, Ty::Error);
        }
        self.body.expr_types[i] = ty;
    }

    pub fn record_pat(&mut self, id: ast::PatId, ty: Ty) {
        if id.0 < self.body.pat_base || self.body.pat_types.is_empty() {
            if self.body.pat_types.is_empty() {
                self.body.pat_base = id.0;
            } else {
                let extra = (self.body.pat_base - id.0) as usize;
                let mut v = vec![Ty::Error; extra];
                v.append(&mut self.body.pat_types);
                self.body.pat_types = v;
                self.body.pat_base = id.0;
            }
        }
        let i = (id.0 - self.body.pat_base) as usize;
        if i >= self.body.pat_types.len() {
            self.body.pat_types.resize(i + 1, Ty::Error);
        }
        self.body.pat_types[i] = ty;
    }

    pub fn expr_ty(&self, id: ExprId) -> Ty {
        self.resolve(self.body.expr_ty(id))
    }

    // ---------------------------------------------------------------
    // Scopes and bindings
    // ---------------------------------------------------------------

    pub fn push_scope(&mut self) {
        self.scope_marks.push(self.scope_names.len());
    }

    pub fn pop_scope(&mut self) {
        let m = self.scope_marks.pop().unwrap_or(0);
        self.scope_names.truncate(m);
    }

    pub fn new_binding(&mut self, name: &str, ty: Ty, is_var: bool, span: Span, kind: BindingKind) -> BindingId {
        let id = BindingId(self.body.bindings.len() as u32);
        self.body.bindings.push(Binding { name: name.to_string(), ty, is_var, span, kind, lambda: self.lambdas.last().map(|l| l.id) });
        self.body.binding_uses.push(Vec::new());
        self.meta.push(BMeta {
            used: false,
            mutated: false,
            lambda_depth: self.lambdas.len(),
            scope_depth: self.scope_depth,
            let_kw: None,
            var_kw: None,
            shorthand: false,
        });
        if name != "_" && !name.is_empty() {
            self.scope_names.push((name.to_string(), id));
        }
        id
    }

    pub fn lookup_local(&self, name: &str) -> Option<BindingId> {
        self.scope_names.iter().rev().find(|(n, _)| n == name).map(|(_, b)| *b)
    }

    /// Marks a read of a binding (and records lambda captures).
    pub fn use_binding(&mut self, b: BindingId, span: Span) {
        if !self.in_assign_target {
            self.meta[b.index()].used = true;
        }
        self.body.binding_uses[b.index()].push(span);
        let depth = self.meta[b.index()].lambda_depth;
        for l in self.lambdas.iter_mut().skip(depth) {
            if !l.captures.contains(&b) {
                l.captures.push(b);
            }
        }
    }

    /// The names visible now, innermost first, without shadowed ones.
    pub fn visible_bindings(&self) -> Vec<BindingId> {
        let mut seen: Vec<&str> = Vec::new();
        let mut out = Vec::new();
        for (n, b) in self.scope_names.iter().rev() {
            if !seen.contains(&n.as_str()) {
                seen.push(n);
                out.push(*b);
            }
        }
        out
    }

    // ---------------------------------------------------------------
    // Effects
    // ---------------------------------------------------------------

    /// Adds effects performed at `span` to the innermost effect context.
    pub fn perform(&mut self, eff: &Effects, span: Span, desc: &dyn Fn() -> String) {
        if eff.is_empty() {
            return;
        }
        let Some(top) = self.eff.last_mut() else { return };
        if top.kind == EffKind::Contract {
            let user = eff.set.user();
            if !user.is_empty() {
                let d = self
                    .err("E0704", span, format!("contracts must be pure, but this uses {}", user.to_list()))
                    .note(format!("{} ", desc()).trim_end().to_string())
                    .note("`requires`, `ensures` and invariants can't perform effects");
                self.report(d);
            }
            return;
        }
        top.effects.add(eff);
        for e in eff.set.iter() {
            if !top.sites.iter().any(|(x, _, _)| *x == e) {
                top.sites.push((e, span, desc()));
            }
        }
    }

    pub fn push_eff(&mut self, kind: EffKind) {
        self.eff.push(EffCx { kind, effects: Effects::default(), sites: Vec::new() });
    }

    pub fn pop_eff(&mut self) -> EffCx {
        self.eff.pop().unwrap_or(EffCx { kind: EffKind::Fn, effects: Effects::default(), sites: Vec::new() })
    }

    // ---------------------------------------------------------------
    // Expressions: the entry point
    // ---------------------------------------------------------------

    /// Checks `e` against `exp` and records its type.
    pub fn check_expr(&mut self, e: &'p Expr, exp: &Exp) -> Ty {
        let ty = self.infer(e, exp);
        match exp {
            Exp::Ty(t, why) => {
                let t = t.clone();
                self.coerce(e, &ty, &t, *why);
            }
            Exp::Discard => {
                let r = self.resolve(&ty);
                if !matches!(r, Ty::Unit | Ty::Never | Ty::Error | Ty::Var(_)) {
                    self.unused_value(e, &r);
                }
            }
            Exp::None => {}
        }
        self.record(e.id, ty.clone());
        ty
    }

    /// An expression's type with no expectation.
    pub fn infer_expr(&mut self, e: &'p Expr) -> Ty {
        self.check_expr(e, &Exp::None)
    }

    /// Expected type for a body whose result is `t`: `()` means "discard".
    pub fn body_exp(&self, t: &Ty, why: Why) -> Exp {
        match self.resolve(t) {
            Ty::Unit => Exp::Discard,
            t => Exp::Ty(t, why),
        }
    }

    fn unused_value(&mut self, e: &Expr, ty: &Ty) {
        if (self.snippet && self.lambdas.is_empty()) || self.syntax_broken {
            return;
        }
        let tys = self.prog.ty_str(&self.zonk(ty));
        let mut d = self.err("E0503", e.span, format!("this value of type `{tys}` is discarded"));
        let mut handled = false;
        if let ExprKind::MethodCall { receiver, method, .. } = &e.kind {
            let m = method.name.as_str();
            if matches!(m, "sorted" | "sorted_by" | "reversed" | "map" | "filter" | "take" | "skip" | "unique" | "flat_map" | "trim" | "to_upper" | "to_lower" | "replace" | "union" | "intersection" | "difference") {
                let r = self.src(receiver.span).to_string();
                let call = self.src(e.span).to_string();
                d = d.note(format!("`{m}` returns a new value and leaves `{r}` unchanged"));
                if is_simple_place(receiver) {
                    d = d.fix(Fix::maybe(format!("assign the result: `{r} = ...`"), vec![glass_diag::Edit { span: e.span, replacement: format!("{r} = {call}") }]));
                }
                handled = true;
            }
        }
        if matches!(ty, Ty::Result(..)) && !handled {
            d = d.note("an ignored Result hides failures: propagate it with `?`, handle it with `match`, or discard it on purpose with `let _ = ...`");
        }
        let text = self.src(e.span).to_string();
        d = d.fix(Fix::maybe("discard it on purpose", vec![glass_diag::Edit { span: e.span, replacement: format!("let _ = {text}") }]));
        self.report(d);
    }

    // ---------------------------------------------------------------
    // Blocks and statements
    // ---------------------------------------------------------------

    pub fn check_block(&mut self, b: &'p Block, exp: &Exp) -> Ty {
        self.push_scope();
        let n = b.stmts.len();
        let mut diverges = false;
        let mut ty = Ty::Unit;
        for (i, s) in b.stmts.iter().enumerate() {
            let is_tail = i + 1 == n && matches!(s.kind, StmtKind::Expr(_));
            if is_tail {
                if let StmtKind::Expr(e) = &s.kind {
                    ty = self.check_expr(e, exp);
                    if diverges && !matches!(exp, Exp::Discard) {
                        ty = Ty::Never;
                    }
                }
            } else {
                let t = self.check_stmt(s);
                if matches!(self.resolve(&t), Ty::Never) {
                    diverges = true;
                }
            }
        }
        let has_tail = b.stmts.last().is_some_and(|s| matches!(s.kind, StmtKind::Expr(_)));
        if !has_tail {
            ty = if diverges { Ty::Never } else { Ty::Unit };
            if let Exp::Ty(t, why) = exp {
                let t = t.clone();
                let r = self.resolve(&t);
                if !diverges && !matches!(r, Ty::Unit | Ty::Error | Ty::Var(_)) {
                    let es = self.prog.ty_str(&self.zonk(&r));
                    let code = if matches!(why, Why::Ret(_)) { "E0310" } else { "E0301" };
                    // A match arm's bare assignment (`x => n += 1`) has no braces.
                    let (at, what) = match b.bare_assignment() {
                        Some(s) => (s.span, "an assignment has no value"),
                        None => (Span::new(b.span.end.saturating_sub(1) as usize, b.span.end as usize), "the block has no final expression"),
                    };
                    let mut d = self.err(code, at, format!("expected `{es}`{}, found `()`: {what}", self.why_text(*why)));
                    if let Some(last) = b.stmts.last() {
                        if let StmtKind::Let { pat, .. } = &last.kind {
                            if let ast::PatKind::Binding(id) = &pat.kind {
                                d = d.note(format!("the block ends with a `let`; add `{}` on its own line to return it", id.name));
                            }
                        }
                    }
                    self.report(d);
                } else if matches!(r, Ty::Var(_)) {
                    self.unify(&r, &Ty::Unit);
                }
            }
        }
        self.pop_scope();
        if let Exp::Discard = exp {
            return if diverges { Ty::Never } else { Ty::Unit };
        }
        ty
    }

    pub fn check_stmt(&mut self, s: &'p Stmt) -> Ty {
        match &s.kind {
            StmtKind::Expr(e) => self.check_expr(e, &Exp::Discard),
            StmtKind::Let { is_var, pat, ty, value } => {
                let (vt, annotated) = match ty {
                    Some(t) => {
                        let lowered = self.lower_ty(t);
                        let vt = self.check_expr(value, &Exp::Ty(lowered.clone(), Why::Annot(t.span)));
                        let _ = vt;
                        (lowered, true)
                    }
                    None => (self.infer_expr(value), false),
                };
                let _ = annotated;
                let first_new = self.body.bindings.len();
                let dp = self.check_pat(pat, &vt, BindingKind::Let, *is_var);
                self.require_irrefutable(&dp, &vt, pat.span, "a `let`");
                let kw = Span::new(s.span.start as usize, (s.span.start + 3) as usize);
                for b in first_new..self.body.bindings.len() {
                    if *is_var {
                        self.meta[b].var_kw = Some(kw);
                    } else {
                        self.meta[b].let_kw = Some(kw);
                    }
                }
                if matches!(self.resolve(&vt), Ty::Never) {
                    Ty::Never
                } else {
                    Ty::Unit
                }
            }
            StmtKind::Assign { target, op, value } => {
                self.check_assign(target, *op, value);
                Ty::Unit
            }
        }
    }

    pub fn require_irrefutable(&mut self, dp: &DPat, ty: &Ty, span: Span, what: &str) {
        let ty = self.zonk(ty);
        if ty.has_error() || ty.has_var() {
            return;
        }
        let m = Matcher::new(self.prog);
        let missing = m.missing(&[vec![dp.clone()]], std::slice::from_ref(&ty));
        if let Some(w) = missing.first() {
            let shown = m.render(&w[0]);
            let d = self
                .err("E0403", span, format!("{what} pattern must always match, but `{shown}` isn't covered"))
                .note("use `match` for patterns that can fail");
            self.report(d);
        }
    }

    fn check_assign(&mut self, target: &'p Expr, op: ast::AssignOp, value: &'p Expr) {
        let plain = op == ast::AssignOp::Assign;
        self.in_assign_target = plain;
        let tt = self.check_expr(target, &Exp::None);
        self.in_assign_target = false;
        let place = self.place_of(target);
        match op.binary() {
            None => {
                self.check_expr(value, &Exp::Ty(tt.clone(), Why::Assign(target.span)));
            }
            Some(bop) => {
                let vt = self.infer_expr(value);
                self.binary_types(bop, target, &tt, value, &vt, target.span.to(value.span));
            }
        }
        let Some(place) = place else {
            if !matches!(self.resolve(&tt), Ty::Error) {
                let d = self
                    .err("E0014", target.span, "only places can be assigned: a `var` binding followed by `.field` and `[index]`")
                    .note("to change a value returned by a call, store it in a `var` first");
                self.report(d);
            }
            return;
        };
        self.mutate_place(&place, target.span, "assign to");
        let vt = self.zonk(&self.body.expr_ty(value.id).clone());
        if vt.carries_spawn() && self.meta[place.root.index()].scope_depth < self.scope_depth {
            let d = self
                .err("E0802", value.span, "a `Task` or a function that spawns can't be assigned to a variable declared outside its `scope`")
                .note("keep tasks in variables declared inside the scope, and join them there");
            self.report(d);
        }
        self.body.places.insert(target.id, place);
    }

    /// Checks that a place can be mutated: rooted at a `var`, not captured by a lambda.
    pub fn mutate_place(&mut self, place: &Place, span: Span, what: &str) -> bool {
        let root = place.root;
        let b = self.body.bindings[root.index()].clone();
        let meta_depth = self.meta[root.index()].lambda_depth;
        if meta_depth < self.lambdas.len() {
            self.meta[root.index()].mutated = true;
            let d = self
                .err("E0506", span, format!("a lambda can't {what} `{}`, which belongs to the enclosing function", b.name))
                .note("lambdas capture values, not variables: return the new value instead, or use `fold`");
            self.report(d);
            return false;
        }
        if !b.is_var {
            let mut d = match b.kind {
                BindingKind::SelfParam => self
                    .err("E0501", span, format!("can't {what} `self`: this method takes `self`, not `var self`"))
                    .note("declare the method `fn name(var self, ...)` to change the receiver"),
                BindingKind::Param(_) | BindingKind::LambdaParam | BindingKind::TestInput => self
                    .err("E0501", span, format!("can't {what} `{}`: parameters are immutable", b.name))
                    .note(format!("make a mutable copy first: `var {0} = {0}`", b.name)),
                _ => self.err("E0501", span, format!("can't {what} `{}`: it was declared with `let`", b.name)),
            };
            if let Some(kw) = self.meta[root.index()].let_kw {
                d = d.fix(Fix::replace("declare it with `var`", kw, "var"));
            }
            self.report(d);
            return false;
        }
        self.meta[root.index()].mutated = true;
        true
    }

    /// The place an expression denotes, if it is one (checked already).
    pub fn place_of(&mut self, e: &Expr) -> Option<Place> {
        match &e.kind {
            ExprKind::Paren(inner) => self.place_of(inner),
            ExprKind::Name(_) | ExprKind::SelfValue => match self.body.res.get(&e.id) {
                Some(Res::Local(b)) => Some(Place { root: *b, projs: Vec::new() }),
                _ => None,
            },
            ExprKind::Field { base, .. } => {
                let mut p = self.place_of(base)?;
                match self.body.res.get(&e.id) {
                    Some(Res::Field { adt, index }) => {
                        p.projs.push(Proj::Field { adt: *adt, index: *index });
                        Some(p)
                    }
                    _ => None,
                }
            }
            ExprKind::TupleField { base, index, .. } => {
                let mut p = self.place_of(base)?;
                p.projs.push(Proj::Tuple(*index));
                Some(p)
            }
            ExprKind::Index { base, index } => {
                let mut p = self.place_of(base)?;
                let bt = self.expr_ty(base.id);
                match bt {
                    Ty::Map(..) => p.projs.push(Proj::Index { index: index.id, map: true }),
                    Ty::List(_) => p.projs.push(Proj::Index { index: index.id, map: false }),
                    Ty::Bytes => p.projs.push(Proj::Index { index: index.id, map: false }),
                    _ => return None,
                }
                Some(p)
            }
            _ => None,
        }
    }

    pub fn lower_ty(&mut self, t: &ast::Type) -> Ty {
        let mut diags = Vec::new();
        let ty = crate::collect::TyCx::for_body(self.prog, &mut diags, self.m, self.generics, self.self_ty.clone()).lower(t);
        for d in diags {
            self.report(d);
        }
        ty
    }

    // ---------------------------------------------------------------
    // Finishing
    // ---------------------------------------------------------------

    /// Resolves every recorded type and runs the end-of-body checks.
    pub fn finish(mut self) -> (Body, Vec<Diagnostic>, EffectInfo) {
        // Deferred bound obligations.
        let obligations = std::mem::take(&mut self.obligations);
        let mut reported: Vec<Span> = Vec::new();
        for (ty, bound, span, what) in obligations {
            let t = self.zonk(&ty);
            if t.has_error() || t.has_var() || reported.contains(&span) {
                continue;
            }
            if let Some(why) = traits::lacks(self.prog, &t, bound, self.generics) {
                reported.push(span);
                let ts = self.prog.ty_str(&t);
                let mut d = self.err("E0303", span, format!("{what} needs `{}`, but `{ts}` isn't: {why}", bound.name()));
                if bound == Bounds::SHOW && matches!(t, Ty::Fn(_) | Ty::Task(_)) {
                    d = d.note("functions and tasks can't be printed");
                }
                if bound == Bounds::ORD {
                    d = d.note("to sort structs or enums, sort by a key: `xs.sorted_by(fn(x) => x.name)`");
                }
                if let Ty::Param(_, n) = t {
                    d = d.note(format!("add the bound to the signature: `[{n}: {}]`", bound.name()));
                }
                self.report(d);
            }
        }
        // Holes.
        let holes = std::mem::take(&mut self.holes);
        for h in holes {
            let ty = self.zonk(&h.ty);
            if ty.has_error() {
                continue;
            }
            let ts = if ty.has_var() { "unknown (add a type annotation)".to_string() } else { self.prog.ty_str(&ty) };
            let mut d = Diagnostic::new("W0101", format!("hole of type `{ts}`")).at(&self.file, h.span);
            if let Some(n) = &h.note {
                d = d.note(format!("note: {n}"));
            }
            let mut locals: Vec<String> = Vec::new();
            for b in &h.visible {
                let bd = &self.body.bindings[b.index()];
                locals.push(format!("{}: {}", bd.name, self.prog.ty_str(&self.zonk(&bd.ty))));
            }
            if !locals.is_empty() {
                locals.truncate(12);
                d = d.note(format!("bindings in scope: {}", locals.join(", ")));
            }
            let cands = self.hole_candidates(&ty);
            if !cands.is_empty() {
                d = d.note(format!("functions returning `{ts}`: {}", cands.join("; ")));
            }
            self.report(d);
        }
        // Zonk everything.
        let mut unresolved: Option<Span> = None;
        let exprs: Vec<Ty> = std::mem::take(&mut self.body.expr_types);
        let mut out = Vec::with_capacity(exprs.len());
        for t in exprs {
            out.push(self.final_ty(&t, &mut unresolved));
        }
        self.body.expr_types = out;
        let pats: Vec<Ty> = std::mem::take(&mut self.body.pat_types);
        self.body.pat_types = pats.iter().map(|t| self.final_ty(t, &mut unresolved)).collect();
        let mut bindings = std::mem::take(&mut self.body.bindings);
        let mut first_unresolved_binding: Option<(String, Span)> = None;
        for b in bindings.iter_mut() {
            let z = self.zonk(&b.ty);
            if z.has_var() && !b.name.starts_with('_') {
                // Reported as E0302 below (the first one): the error type keeps other
                // diagnostics about it quiet.
                if first_unresolved_binding.is_none() {
                    first_unresolved_binding = Some((b.name.clone(), b.span));
                }
                b.ty = z.map(&mut |x| if matches!(x, Ty::Var(_)) { Ty::Error } else { x });
                continue;
            }
            b.ty = self.final_ty(&b.ty, &mut None);
        }
        self.body.bindings = bindings;
        let calls: Vec<ExprId> = self.body.calls.keys().copied().collect();
        for id in calls {
            let ta: Vec<Ty> = self.body.calls[&id].type_args.clone();
            let z: Vec<Ty> = ta.iter().map(|t| self.final_ty(t, &mut None)).collect();
            self.body.calls.get_mut(&id).unwrap().type_args = z;
        }
        let res: Vec<ExprId> = self.body.res.keys().copied().collect();
        for id in res {
            let r = self.body.res[&id].clone();
            let nr = match r {
                Res::Fn { item, type_args } => Res::Fn { item, type_args: type_args.iter().map(|t| self.final_ty(t, &mut None)).collect() },
                Res::Variant { adt, variant, type_args } => {
                    Res::Variant { adt, variant, type_args: type_args.iter().map(|t| self.final_ty(t, &mut None)).collect() }
                }
                r => r,
            };
            self.body.res.insert(id, nr);
        }
        let lams: Vec<ExprId> = self.body.lambdas.keys().copied().collect();
        for id in lams {
            let ft = self.body.lambdas[&id].ty.clone();
            let t = self.final_ty(&Ty::Fn(Box::new(ft)), &mut None);
            if let Ty::Fn(f) = t {
                self.body.lambdas.get_mut(&id).unwrap().ty = *f;
            }
        }
        if self.error_count == 0 {
            if let Some((name, span)) = first_unresolved_binding {
                let d = Diagnostic::new("E0302", format!("can't infer the type of `{name}`"))
                    .at(&self.file, span)
                    .note("annotate the binding, for example `let xs: List[Int] = []`")
                    .fix(Fix::maybe("annotate the binding", vec![glass_diag::Edit { span: Span::empty(span.end as usize), replacement: ": TYPE".into() }]));
                self.report(d);
            } else if let Some(span) = unresolved {
                let d = Diagnostic::new("E0302", "can't infer the type of this expression")
                    .at(&self.file, span)
                    .note("add a type annotation to the `let` binding that holds it");
                self.report(d);
            }
        }
        // Unused bindings and `var` never mutated.
        self.unused_bindings();
        let info = std::mem::take(&mut self.effect_info);
        (self.body, self.diags, info)
    }

    /// The final type of `t`. A variable nothing constrained (the `T` of a `panic(...)`
    /// whose value is discarded, or the element type of an unused `[]`) falls back to `()`,
    /// as in Rust; unresolved bindings were already reported (E0302). After an error it
    /// becomes the error type instead, to avoid cascades.
    fn final_ty(&self, t: &Ty, unresolved: &mut Option<Span>) -> Ty {
        let z = self.zonk(t);
        if z.has_var() {
            let _ = unresolved;
            let fallback = if self.error_count == 0 { Ty::Unit } else { Ty::Error };
            z.map(&mut |x| if matches!(x, Ty::Var(_)) { fallback.clone() } else { x })
        } else {
            z
        }
    }

    fn hole_candidates(&self, ty: &Ty) -> Vec<String> {
        if ty.has_var() || ty.has_error() || matches!(ty, Ty::Never) {
            return Vec::new();
        }
        let mut out = Vec::new();
        let module = self.prog.module(self.m);
        let mut names: Vec<(&String, &ScopeEntry)> = module.scope.iter().collect();
        names.sort_by(|a, b| a.0.cmp(b.0));
        for (_, e) in names {
            if let ScopeEntry::Item(id) = e {
                if Some(*id) == self.item {
                    continue;
                }
                if let Some(f) = self.prog.fn_sig(*id) {
                    if f.generics.is_empty() && &f.ret == ty && f.owner.is_none() {
                        out.push(self.prog.fn_signature(*id));
                        if out.len() >= 5 {
                            break;
                        }
                    }
                }
            }
        }
        out
    }

    fn unused_bindings(&mut self) {
        if self.snippet || self.syntax_broken {
            return;
        }
        for (i, b) in self.body.bindings.clone().iter().enumerate() {
            let meta = &self.meta[i];
            if b.name.starts_with('_') || b.name.is_empty() {
                continue;
            }
            if b.ty.has_error() {
                continue;
            }
            let check_unused = matches!(b.kind, BindingKind::Let | BindingKind::Pattern | BindingKind::LambdaParam);
            if check_unused && !meta.used {
                let (title, replacement) = if meta.shorthand {
                    ("ignore the field", format!("{}: _", b.name))
                } else if b.kind == BindingKind::LambdaParam {
                    ("name it `_`", "_".to_string())
                } else {
                    ("prefix it with `_`", format!("_{}", b.name))
                };
                let what = if meta.mutated { "is assigned but never read" } else { "is never used" };
                let d = Diagnostic::new("E0504", format!("`{}` {what}", b.name))
                    .at(&self.file, b.span)
                    .note("remove it, or start its name with `_` to keep it")
                    .fix(Fix::replace(title, b.span, replacement));
                self.report(d);
                continue;
            }
            if b.is_var && b.kind == BindingKind::Let && !meta.mutated {
                let mut d = Diagnostic::new("E0505", format!("`{}` is declared with `var` but never changed", b.name)).at(&self.file, b.span);
                if let Some(kw) = meta.var_kw {
                    d = d.fix(Fix::replace("declare it with `let`", kw, "let"));
                }
                self.report(d);
            }
        }
    }
}

fn describe_allowed(s: EffectSet) -> String {
    let u = s.user();
    if u.is_empty() {
        "no effects".to_string()
    } else {
        format!("only {}", u.to_list())
    }
}

/// Wraps an expression's text in parentheses when appending `.method()` needs it.
pub(crate) fn paren_if_needed(e: &Expr, text: &str) -> String {
    match &e.kind {
        ExprKind::Name(_)
        | ExprKind::Int { .. }
        | ExprKind::Float { .. }
        | ExprKind::Field { .. }
        | ExprKind::TupleField { .. }
        | ExprKind::Call { .. }
        | ExprKind::MethodCall { .. }
        | ExprKind::Index { .. }
        | ExprKind::Paren(_)
        | ExprKind::SelfValue
        | ExprKind::Str(_) => text.to_string(),
        _ => format!("({text})"),
    }
}

/// `xs`, `self.items`, `a.b[i]`: an expression that could be a place.
pub(crate) fn is_simple_place(e: &Expr) -> bool {
    match &e.kind {
        ExprKind::Name(_) | ExprKind::SelfValue => true,
        ExprKind::Field { base, .. } | ExprKind::TupleField { base, .. } => is_simple_place(base),
        ExprKind::Index { base, .. } => is_simple_place(base),
        ExprKind::Paren(i) => is_simple_place(i),
        _ => false,
    }
}

