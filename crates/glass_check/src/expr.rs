//! Expressions other than names, paths and calls (see `calls.rs`).

use crate::body::*;
use crate::exhaust::{DPat, Matcher};
use crate::output::*;
use crate::program::*;
use crate::ty::*;
use glass_diag::{Edit, Fix, Span};
use glass_syntax::ast::{self, BinaryOp, Block, Expr, ExprKind, MatchArm, UnaryOp};

impl<'p> BodyChecker<'p> {
    /// Computes the type of `e`, using `exp` as a hint. Expressions that
    /// push the expectation into their parts (blocks, `if`, `match`, ...)
    /// coerce internally and return the expected type.
    pub fn infer(&mut self, e: &'p Expr, exp: &Exp) -> Ty {
        match &e.kind {
            ExprKind::Int { value } => self.int_lit(e, *value),
            ExprKind::Float { .. } => Ty::Float,
            ExprKind::Bool(_) => Ty::Bool,
            ExprKind::Char(_) => Ty::Char,
            ExprKind::Str(s) => {
                // A mistaken interpolation (`"{name}"`, E0007, reported by the parser) counts
                // as a use of `name`: its certain fix makes it one, and without this the
                // unused-binding fix (`_name`) would also apply and the two would conflict.
                for sus in &s.suspects {
                    let root = sus.path.split('.').next().unwrap_or("");
                    if let Some(b) = self.lookup_local(root) {
                        self.meta[b.index()].used = true;
                    }
                }
                for p in &s.parts {
                    if let ast::StrPart::Interp(x) = p {
                        let t = self.infer_expr(x);
                        self.obligations.push((t, Bounds::SHOW, x.span, "string interpolation".into()));
                    }
                }
                Ty::String
            }
            ExprKind::Name(id) => self.name_expr(e, id, exp),
            ExprKind::SelfValue => self.self_expr(e),
            ExprKind::Result => match self.sig {
                Some(s) => s.ret.clone(),
                None => Ty::Error,
            },
            ExprKind::Old(inner) => self.infer_expr(inner),
            ExprKind::Paren(inner) => {
                let t = self.infer(inner, exp);
                self.record(inner.id, t.clone());
                t
            }
            ExprKind::Tuple(xs) => {
                if xs.is_empty() {
                    return Ty::Unit;
                }
                let hint: Option<Vec<Ty>> = match exp {
                    Exp::Ty(t, _) => match self.resolve(t) {
                        Ty::Tuple(ts) if ts.len() == xs.len() => Some(ts),
                        _ => None,
                    },
                    _ => None,
                };
                let ts = xs
                    .iter()
                    .enumerate()
                    .map(|(i, x)| match &hint {
                        Some(h) => {
                            let t = self.infer(x, &Exp::Ty(h[i].clone(), Why::None));
                            self.record(x.id, t.clone());
                            t
                        }
                        None => self.infer_expr(x),
                    })
                    .collect();
                Ty::Tuple(ts)
            }
            ExprKind::List(xs) => self.list_lit(xs, exp),
            ExprKind::Map(entries) => self.map_lit(e, entries, exp),
            ExprKind::StructLit { path, fields, fields_span } => self.struct_lit(e, path, fields, *fields_span, exp),
            ExprKind::Field { base, name } => self.field_expr(e, base, name, exp),
            ExprKind::TupleField { base, index, index_span } => {
                let bt = self.infer_expr(base);
                match self.resolve(&bt) {
                    Ty::Tuple(ts) => match ts.get(*index as usize) {
                        Some(t) => t.clone(),
                        None => {
                            let d = self.err("E0102", *index_span, format!("this tuple has {} elements, so `.{index}` doesn't exist", ts.len()));
                            self.report(d);
                            Ty::Error
                        }
                    },
                    Ty::Error | Ty::Never => Ty::Error,
                    Ty::Var(_) => self.need_known(base.span, "access a tuple element"),
                    t => {
                        let ts = self.prog.ty_str(&self.zonk(&t));
                        let d = self.err("E0102", *index_span, format!("`.{index}` needs a tuple, but this is `{ts}`"));
                        self.report(d);
                        Ty::Error
                    }
                }
            }
            ExprKind::Index { base, index } => self.index_expr(e, base, index),
            ExprKind::Call { callee, args, args_span } => self.call_expr(e, callee, args, *args_span, exp),
            ExprKind::MethodCall { receiver, method, args, args_span } => self.method_call(e, receiver, method, args, *args_span, exp),
            ExprKind::Unary { op, operand } => self.unary(e, *op, operand, exp),
            ExprKind::Binary { op, lhs, rhs } => self.binary(e, *op, lhs, rhs),
            ExprKind::Range { start, end, .. } => {
                for x in [start, end] {
                    let t = self.infer_expr(x);
                    match self.resolve(&t) {
                        Ty::Int | Ty::Error | Ty::Never => {}
                        Ty::Var(_) => {
                            self.unify(&t, &Ty::Int);
                        }
                        Ty::Float => {
                            let d = self
                                .err("E0305", x.span, "ranges in expressions need Int bounds")
                                .note("`in a..b` with Float bounds is only allowed on property-test inputs");
                            self.report(d);
                        }
                        other => {
                            let ts = self.prog.ty_str(&self.zonk(&other));
                            let d = self.err("E0305", x.span, format!("ranges need Int bounds, found `{ts}`"));
                            self.report(d);
                        }
                    }
                }
                Ty::Range
            }
            ExprKind::Try(inner) => self.try_expr(e, inner, exp),
            ExprKind::If { cond, then_block, else_branch } => self.if_expr(e, cond, then_block, else_branch.as_deref(), exp),
            ExprKind::Match { scrutinee, arms, body_span } => self.match_expr(e, scrutinee, arms, *body_span, exp),
            ExprKind::Block(b) => {
                let t = self.check_block(b, exp);
                self.propagated(t, exp)
            }
            ExprKind::Lambda { params, body } => self.lambda(e, params, body, exp),
            ExprKind::For { pat, iter, body } => self.for_expr(pat, iter, body),
            ExprKind::While { cond, body } => {
                self.check_cond(cond);
                self.enter_loop();
                self.check_block(body, &Exp::Discard);
                self.exit_loop();
                Ty::Unit
            }
            ExprKind::Break | ExprKind::Continue => {
                if self.loop_depth() == 0 {
                    let kw = if matches!(e.kind, ExprKind::Break) { "break" } else { "continue" };
                    let in_outer_loop = self.fn_loop_depth > 0 || self.lambdas.iter().rev().skip(1).any(|l| l.loop_depth > 0);
                    let d = if !self.lambdas.is_empty() && in_outer_loop {
                        self.err("E0507", e.span, format!("`{kw}` can't leave a lambda to reach the loop around it"))
                            .note("inside a lambda, `return` leaves only the lambda; use a `for` loop instead of a lambda to break out")
                    } else {
                        self.err("E0507", e.span, format!("`{kw}` outside a loop")).note("`break` and `continue` must be inside `for` or `while`")
                    };
                    self.report(d);
                }
                Ty::Never
            }
            ExprKind::Return(v) => {
                let (rt, why) = self.ret_stack.last().cloned().unwrap_or((Ty::Unit, Why::Ret(None)));
                match v {
                    Some(v) => {
                        let exp = self.body_exp(&rt, why);
                        self.check_expr(v, &exp);
                    }
                    None => {
                        let r = self.resolve(&rt);
                        if !matches!(r, Ty::Unit | Ty::Error | Ty::Never) {
                            if let Ty::Var(_) = r {
                                self.unify(&r, &Ty::Unit);
                            } else {
                                let ts = self.prog.ty_str(&self.zonk(&r));
                                let d = self.err("E0310", e.span, format!("`return` needs a value of type `{ts}`{}", self.why_text(why)));
                                self.report(d);
                            }
                        }
                    }
                }
                Ty::Never
            }
            ExprKind::Scope(b) => {
                self.scope_depth += 1;
                self.push_eff(EffKind::Scope);
                let t = self.check_block(b, exp);
                let cx = self.pop_eff();
                self.scope_depth -= 1;
                let mut effs = cx.effects.clone();
                effs.set.remove(Effect::Spawn);
                for (eff, span, desc) in cx.sites {
                    if eff != Effect::Spawn {
                        let one = Effects { set: EffectSet::single(eff), vars: Vec::new() };
                        self.perform(&one, span, &|| desc.clone());
                    }
                }
                let vars = Effects { set: EffectSet::EMPTY, vars: effs.vars.clone() };
                self.perform(&vars, e.span, &|| "scope".into());
                let z = self.zonk(&t);
                if z.carries_spawn() {
                    let at = b.tail().map(|x| x.span).unwrap_or(b.span);
                    let d = self
                        .err("E0802", at, format!("a `scope` can't produce a `Task` or a function that spawns (this one produces `{}`)", self.prog.ty_str(&z)))
                        .note("join the tasks inside the scope and return their results: `tasks.map(fn(t) => t.join())`");
                    self.report(d);
                }
                self.propagated(t, exp)
            }
            ExprKind::Spawn(inner) => {
                if self.scope_depth == 0 {
                    let d = self
                        .err("E0801", e.span, "`spawn` must be inside a `scope` block in the same function")
                        .note("wrap the code that spawns and joins in `scope { ... }`; for a parallel map, use `xs.par_map(f)`");
                    self.report(d);
                }
                let iexp = match exp {
                    Exp::Ty(t, why) => match self.resolve(t) {
                        Ty::Task(x) => Exp::Ty(*x, *why),
                        _ => Exp::None,
                    },
                    _ => Exp::None,
                };
                let t = self.check_expr(inner, &iexp);
                self.perform(&Effects::concrete(EffectSet::single(Effect::Spawn)), e.span, &|| "spawn".into());
                Ty::Task(Box::new(t))
            }
            ExprKind::Error => Ty::Error,
        }
    }

    /// For expressions that coerced internally: report their type as the
    /// expected one, so the caller doesn't report the mismatch twice.
    fn propagated(&mut self, t: Ty, exp: &Exp) -> Ty {
        match exp {
            Exp::Ty(x, _) => {
                if matches!(self.resolve(&t), Ty::Never) {
                    Ty::Never
                } else {
                    x.clone()
                }
            }
            Exp::Discard => {
                if matches!(self.resolve(&t), Ty::Never) {
                    Ty::Never
                } else {
                    Ty::Unit
                }
            }
            Exp::None => t,
        }
    }

    pub fn need_known(&mut self, span: Span, what: &str) -> Ty {
        let d = self
            .err("E0302", span, format!("the type here must be known to {what}"))
            .note("add a type annotation, for example on the `let` binding or the lambda parameter: `fn(x: Int) => ...`");
        self.report(d);
        Ty::Error
    }

    fn int_lit(&mut self, e: &Expr, value: Option<u64>) -> Ty {
        let text = self.src(e.span).to_ascii_lowercase();
        let radix = text.starts_with("0x") || text.starts_with("0b") || text.starts_with("0o");
        match value {
            Some(v) if v <= i64::MAX as u64 || radix => {}
            _ => {
                let d = self
                    .err("E0309", e.span, "integer literal doesn't fit in a 64-bit Int")
                    .note("Int ranges from -9223372036854775808 to 9223372036854775807");
                self.report(d);
            }
        }
        Ty::Int
    }

    pub fn check_cond(&mut self, cond: &'p Expr) {
        let t = self.infer_expr(cond);
        match self.resolve(&t) {
            Ty::Bool | Ty::Error | Ty::Never => {}
            Ty::Var(_) => {
                self.unify(&t, &Ty::Bool);
            }
            other => {
                let ts = self.prog.ty_str(&self.zonk(&other));
                let text = self.src(cond.span).to_string();
                let mut d = self.err("E0306", cond.span, format!("conditions must be Bool, found `{ts}`")).note("Glass has no truthiness");
                let fix = match &other {
                    Ty::List(_) | Ty::Map(..) | Ty::Set(_) | Ty::String | Ty::Bytes => Some(format!("!{}.is_empty()", paren_if_needed(cond, &text))),
                    Ty::Option(_) => Some(format!("{}.is_some()", paren_if_needed(cond, &text))),
                    Ty::Int => Some(format!("{text} != 0")),
                    _ => None,
                };
                if let Some(f) = fix {
                    d = d.fix(Fix::maybe(format!("write `{f}`"), vec![Edit { span: cond.span, replacement: f }]));
                }
                self.report(d);
            }
        }
    }

    fn list_lit(&mut self, xs: &'p [Expr], exp: &Exp) -> Ty {
        let hint = match exp {
            Exp::Ty(t, _) => match self.resolve(t) {
                Ty::List(x) => Some(*x),
                _ => None,
            },
            _ => None,
        };
        let elem = hint.clone().unwrap_or_else(|| self.fresh());
        let mut first: Option<Span> = None;
        for x in xs {
            let why = match (first, &hint) {
                (_, Some(_)) => Why::None,
                (Some(s), None) => Why::Elem(s),
                (None, None) => Why::None,
            };
            let t = self.check_expr(x, &Exp::Ty(elem.clone(), why));
            if first.is_none() && !matches!(self.resolve(&t), Ty::Never) {
                first = Some(x.span);
            }
        }
        Ty::list(elem)
    }

    fn map_lit(&mut self, e: &Expr, entries: &'p [ast::MapEntry], exp: &Exp) -> Ty {
        let (k, v, hinted) = match exp {
            Exp::Ty(t, _) => match self.resolve(t) {
                Ty::Map(k, v) => (*k, *v, true),
                _ => (self.fresh(), self.fresh(), false),
            },
            _ => (self.fresh(), self.fresh(), false),
        };
        let mut first: Option<Span> = None;
        for en in entries {
            let (wk, wv) = match first {
                Some(s) => (Why::MapKey(s), Why::MapValue(s)),
                None => (Why::None, Why::None),
            };
            self.check_expr(&en.key, &Exp::Ty(k.clone(), wk));
            self.check_expr(&en.value, &Exp::Ty(v.clone(), wv));
            first.get_or_insert(en.span);
        }
        if !hinted {
            self.obligations.push((k.clone(), Bounds::HASH, e.span, "a map key".into()));
        }
        Ty::Map(Box::new(k), Box::new(v))
    }

    fn index_expr(&mut self, e: &Expr, base: &'p Expr, index: &'p Expr) -> Ty {
        let bt = self.infer_expr(base);
        // Inside an assignment target only the root binding is written; the index
        // expression is read, so its names count as uses (`m[k] = v` uses `k`).
        let in_target = std::mem::replace(&mut self.in_assign_target, false);
        let ty = self.index_ty(e, base, &bt, index);
        self.in_assign_target = in_target;
        ty
    }

    fn index_ty(&mut self, e: &Expr, base: &'p Expr, bt: &Ty, index: &'p Expr) -> Ty {
        match self.resolve(bt) {
            Ty::List(t) => {
                self.check_expr(index, &Exp::Ty(Ty::Int, Why::Index));
                *t
            }
            Ty::Map(k, v) => {
                self.check_expr(index, &Exp::Ty(*k, Why::None));
                *v
            }
            Ty::Bytes => {
                self.check_expr(index, &Exp::Ty(Ty::Int, Why::Index));
                Ty::Int
            }
            Ty::Error | Ty::Never => {
                self.infer_expr(index);
                Ty::Error
            }
            Ty::Var(_) => {
                self.infer_expr(index);
                self.need_known(base.span, "index it")
            }
            Ty::String => {
                self.infer_expr(index);
                let b = self.src(base.span).to_string();
                let i = self.src(index.span).to_string();
                let d = self
                    .err("E0305", e.span, "strings can't be indexed with `[i]`")
                    .note("positions in Glass strings count characters; index the characters, or take a one-character slice")
                    .fix(Fix::maybe("index the characters", vec![Edit { span: e.span, replacement: format!("{b}.chars()[{i}]") }]))
                    .fix(Fix::maybe("take a one-character slice", vec![Edit { span: e.span, replacement: format!("{b}.slice(start: {i}, end: {i} + 1)") }]));
                self.report(d);
                Ty::Error
            }
            Ty::Tuple(ts) => {
                self.infer_expr(index);
                let mut d = self.err("E0305", e.span, "tuples are indexed with `.0`, `.1`, ..., not `[i]`");
                if let ExprKind::Int { value: Some(n) } = &index.kind {
                    let b = self.src(base.span).to_string();
                    d = d.fix(Fix::replace(format!("write `.{n}`"), e.span, format!("{b}.{n}")));
                    if let Some(t) = ts.get(*n as usize) {
                        self.report(d);
                        return t.clone();
                    }
                }
                self.report(d);
                Ty::Error
            }
            other => {
                self.infer_expr(index);
                let ts = self.prog.ty_str(&self.zonk(&other));
                let d = self.err("E0305", e.span, format!("`{ts}` can't be indexed")).note("`[i]` works on List, Map and Bytes");
                self.report(d);
                Ty::Error
            }
        }
    }

    fn unary(&mut self, e: &Expr, op: UnaryOp, operand: &'p Expr, exp: &Exp) -> Ty {
        // `-9223372036854775808` is Int.MIN.
        if op == UnaryOp::Neg {
            if let ExprKind::Int { value: Some(v) } = &operand.kind {
                if *v == 1u64 << 63 {
                    self.record(operand.id, Ty::Int);
                    return Ty::Int;
                }
            }
        }
        let hint = match exp {
            Exp::Ty(t, w) => Exp::Ty(t.clone(), *w),
            _ => Exp::None,
        };
        let t = self.infer(operand, &match &hint {
            Exp::Ty(t, _) if matches!(self.resolve(t), Ty::Int | Ty::Float | Ty::Bool) => hint.clone(),
            _ => Exp::None,
        });
        self.record(operand.id, t.clone());
        let r = self.resolve(&t);
        match (op, &r) {
            (_, Ty::Error | Ty::Never) => Ty::Error,
            (UnaryOp::Neg, Ty::Int | Ty::Float) => r,
            (UnaryOp::Not, Ty::Bool | Ty::Int) => r,
            (_, Ty::Var(_)) => self.need_known(operand.span, &format!("apply `{}`", op.as_str())),
            (UnaryOp::Neg, _) => {
                let ts = self.prog.ty_str(&self.zonk(&r));
                let d = self.err("E0305", e.span, format!("`-` needs an Int or a Float, found `{ts}`"));
                self.report(d);
                Ty::Error
            }
            (UnaryOp::Not, _) => {
                let ts = self.prog.ty_str(&self.zonk(&r));
                let d = self.err("E0305", e.span, format!("`!` needs a Bool (logical not) or an Int (bitwise not), found `{ts}`"));
                self.report(d);
                Ty::Error
            }
        }
    }

    fn binary(&mut self, e: &Expr, op: BinaryOp, lhs: &'p Expr, rhs: &'p Expr) -> Ty {
        match op {
            BinaryOp::And | BinaryOp::Or => {
                for x in [lhs, rhs] {
                    let t = self.infer_expr(x);
                    match self.resolve(&t) {
                        Ty::Bool | Ty::Error | Ty::Never => {}
                        Ty::Var(_) => {
                            self.unify(&t, &Ty::Bool);
                        }
                        other => {
                            let ts = self.prog.ty_str(&self.zonk(&other));
                            let d = self.err("E0306", x.span, format!("`{}` needs Bool operands, found `{ts}`", op.as_str())).note("Glass has no truthiness");
                            self.report(d);
                        }
                    }
                }
                Ty::Bool
            }
            BinaryOp::Eq | BinaryOp::Ne | BinaryOp::Lt | BinaryOp::Le | BinaryOp::Gt | BinaryOp::Ge
                if matches!(&lhs.kind, ExprKind::Binary { op: inner, .. } if inner.is_comparison()) =>
            {
                // `a < b < c`: the parser reported E0016; comparing a Bool with `c` would be
                // a cascade. Check the operands and move on.
                self.infer_expr(lhs);
                self.infer_expr(rhs);
                Ty::Bool
            }
            BinaryOp::Eq | BinaryOp::Ne | BinaryOp::Lt | BinaryOp::Le | BinaryOp::Gt | BinaryOp::Ge => {
                let lt = self.infer_expr(lhs);
                let rt = self.check_operand(rhs, &lt);
                if !self.try_unify(&lt, &rt) {
                    self.operand_mismatch(e, op, lhs, &lt, rhs, &rt);
                    return Ty::Bool;
                }
                let t = self.resolve(&lt);
                if let Ty::Fn(_) = t {
                    let d = self.err("E0303", e.span, "functions can't be compared");
                    self.report(d);
                    return Ty::Bool;
                }
                let bound = if matches!(op, BinaryOp::Eq | BinaryOp::Ne) { Bounds::EQ } else { Bounds::ORD };
                self.obligations.push((lt, bound, e.span, format!("`{}`", op.as_str())));
                Ty::Bool
            }
            _ => {
                let lt = self.infer_expr(lhs);
                let rt = self.check_operand(rhs, &lt);
                self.binary_types(op, lhs, &lt, rhs, &rt, e.span)
            }
        }
    }

    /// Infers the right operand, using the left one's type as a hint for
    /// literals that need one (`[]`, `None`, lambdas).
    fn check_operand(&mut self, rhs: &'p Expr, lt: &Ty) -> Ty {
        let r = self.resolve(lt);
        let use_hint = matches!(&rhs.kind, ExprKind::List(xs) if xs.is_empty())
            || matches!(&rhs.kind, ExprKind::Map(xs) if xs.is_empty())
            || matches!(&rhs.kind, ExprKind::Name(n) if n.name == "None")
            || matches!(rhs.kind, ExprKind::Lambda { .. } | ExprKind::Call { .. } | ExprKind::MethodCall { .. } | ExprKind::List(_));
        if use_hint && !matches!(r, Ty::Var(_) | Ty::Error | Ty::Never) {
            let t = self.infer(rhs, &Exp::Ty(r, Why::None));
            self.record(rhs.id, t.clone());
            t
        } else {
            self.infer_expr(rhs)
        }
    }

    /// The result type of an arithmetic or bitwise operator (also for `op=`).
    pub fn binary_types(&mut self, op: BinaryOp, lhs: &Expr, lt: &Ty, rhs: &Expr, rt: &Ty, span: Span) -> Ty {
        let l = self.resolve(lt);
        let r = self.resolve(rt);
        if matches!(l, Ty::Error) || matches!(r, Ty::Error) {
            return Ty::Error;
        }
        if matches!(l, Ty::Never) {
            return r;
        }
        if matches!(r, Ty::Never) {
            return l;
        }
        if matches!(l, Ty::Var(_)) || matches!(r, Ty::Var(_)) {
            if self.unify(&l, &r) {
                return self.resolve(&l);
            }
        }
        let bitwise = matches!(op, BinaryOp::BitAnd | BinaryOp::BitOr | BinaryOp::BitXor | BinaryOp::Shl | BinaryOp::Shr);
        let ok = match (&l, &r) {
            (Ty::Int, Ty::Int) => true,
            (Ty::Float, Ty::Float) => !bitwise,
            (Ty::String, Ty::String) | (Ty::Bytes, Ty::Bytes) => op == BinaryOp::Add,
            (Ty::List(a), Ty::List(b)) if op == BinaryOp::Add => {
                let (a, b) = ((**a).clone(), (**b).clone());
                if self.try_unify(&a, &b) {
                    true
                } else {
                    self.operand_mismatch_arith(op, lhs, &l, rhs, &r, span);
                    return Ty::Error;
                }
            }
            _ => false,
        };
        if ok {
            return l;
        }
        self.operand_mismatch_arith(op, lhs, &l, rhs, &r, span);
        Ty::Error
    }

    fn operand_mismatch_arith(&mut self, op: BinaryOp, lhs: &Expr, l: &Ty, rhs: &Expr, r: &Ty, span: Span) {
        let ls = self.prog.ty_str(&self.zonk(l));
        let rs = self.prog.ty_str(&self.zonk(r));
        let o = op.as_str();
        let mut d;
        match (l, r) {
            (Ty::Int, Ty::Float) | (Ty::Float, Ty::Int) => {
                d = self.err("E0305", span, format!("`{o}` can't mix `{ls}` and `{rs}`")).note("Glass has no implicit numeric conversions");
                let int_side = if matches!(l, Ty::Int) { lhs } else { rhs };
                d = d.fix(self.to_float_fix(int_side));
            }
            (Ty::String, _) if op == BinaryOp::Add => {
                d = self.err("E0305", span, format!("`+` joins two Strings, but the right side is `{rs}`")).note("use interpolation: `\"n=${n}\"`");
                if let ExprKind::Str(s) = &lhs.kind {
                    if let Some(plain) = s.as_plain() {
                        if s.kind == ast::StrKind::Plain {
                            let escaped = plain.replace('\\', "\\\\").replace('"', "\\\"").replace('$', "\\$");
                            let rtext = self.src(rhs.span).to_string();
                            d = d.fix(Fix::maybe("interpolate", vec![Edit { span, replacement: format!("\"{escaped}${{{rtext}}}\"") }]));
                        }
                    }
                }
            }
            (_, Ty::String) if op == BinaryOp::Add => {
                d = self.err("E0305", span, format!("`+` joins two Strings, but the left side is `{ls}`")).note("use interpolation: `\"${n} items\"`");
            }
            _ if matches!(op, BinaryOp::BitAnd | BinaryOp::BitOr | BinaryOp::BitXor | BinaryOp::Shl | BinaryOp::Shr) => {
                d = self.err("E0305", span, format!("`{o}` works on Int only, found `{ls}` and `{rs}`"));
            }
            _ => {
                d = self.err("E0305", span, format!("`{o}` doesn't apply to `{ls}` and `{rs}`"));
                if op == BinaryOp::Add {
                    d = d.note("`+` adds two Ints or two Floats, and joins two Strings, Lists or Bytes");
                } else {
                    d = d.note("arithmetic needs two Ints or two Floats");
                }
            }
        }
        if !(l.has_error() || r.has_error()) {
            self.report(d);
        }
    }

    pub fn to_float_fix(&self, e: &Expr) -> Fix {
        let text = self.src(e.span).to_string();
        if let ExprKind::Int { value: Some(v) } = &e.kind {
            Fix::replace("write a Float literal", e.span, format!("{v}.0"))
        } else {
            Fix::replace("convert with `.to_float()`", e.span, format!("{}.to_float()", paren_if_needed(e, &text)))
        }
    }

    fn operand_mismatch(&mut self, e: &Expr, op: BinaryOp, lhs: &Expr, lt: &Ty, rhs: &Expr, rt: &Ty) {
        let l = self.zonk(lt);
        let r = self.zonk(rt);
        if l.has_error() || r.has_error() {
            return;
        }
        let ls = self.prog.ty_str(&l);
        let rs = self.prog.ty_str(&r);
        let mut d = self.err("E0305", e.span, format!("`{}` compares values of one type, but these are `{ls}` and `{rs}`", op.as_str()));
        if matches!((&l, &r), (Ty::Int, Ty::Float) | (Ty::Float, Ty::Int)) {
            let int_side = if matches!(l, Ty::Int) { lhs } else { rhs };
            d = d.fix(self.to_float_fix(int_side)).note("Glass has no implicit numeric conversions");
        }
        if let (Ty::Option(inner), _) = (&l, &r) {
            if **inner == r {
                d = d.note("the left side is an Option: compare with `Some(x)`, or unwrap it first");
            }
        }
        self.report(d);
    }

    fn try_expr(&mut self, e: &Expr, inner: &'p Expr, exp: &Exp) -> Ty {
        let (ret, _) = self.ret_stack.last().cloned().unwrap_or((Ty::Unit, Why::Ret(None)));
        let ret_r = self.resolve(&ret);
        let want = match exp {
            Exp::Ty(t, _) => Some(t.clone()),
            _ => None,
        };
        let hint = match (&ret_r, &want) {
            (Ty::Result(..), Some(t)) => {
                let e2 = self.fresh();
                Exp::Ty(Ty::result(t.clone(), e2), Why::None)
            }
            (Ty::Option(_), Some(t)) => Exp::Ty(Ty::option(t.clone()), Why::None),
            _ => Exp::None,
        };
        // Use the hint only to steer inference; report mismatches below.
        let s = self.snapshot();
        let it = self.infer(inner, &hint);
        let _ = s;
        self.record(inner.id, it.clone());
        let it_r = self.resolve(&it);
        let in_test = self.ret_stack.len() == 1 && self.item.map(|i| matches!(self.prog.item(i).kind, ItemKind::Test(_))).unwrap_or(false);
        match (&it_r, &ret_r) {
            (Ty::Error | Ty::Never, _) | (_, Ty::Error) => Ty::Error,
            (Ty::Result(t, err), Ty::Result(_, ferr)) => {
                let (t, err, ferr) = ((**t).clone(), (**err).clone(), (**ferr).clone());
                if !self.try_unify(&err, &ferr) {
                    let es = self.prog.ty_str(&self.zonk(&err));
                    let fs = self.prog.ty_str(&self.zonk(&ferr));
                    let text = self.src(inner.span).to_string();
                    let mut d = self
                        .err("E0304", e.span, format!("`?` would return an error of type `{es}`, but the enclosing function returns errors of type `{fs}`"))
                        .note("Glass never converts errors implicitly: convert it first with `.map_err(...)`");
                    if matches!(self.zonk(&ferr), Ty::String) && crate::traits::lacks(self.prog, &self.zonk(&err), Bounds::SHOW, self.generics).is_none() {
                        d = d.fix(Fix::maybe(
                            "convert the error to a String",
                            vec![Edit { span: inner.span, replacement: format!("{text}.map_err(fn(e) => \"${{e}}\")") }],
                        ));
                    }
                    self.report(d);
                }
                t
            }
            (Ty::Option(t), Ty::Option(_)) => (**t).clone(),
            (Ty::Result(t, _), Ty::Var(_)) => {
                let t = (**t).clone();
                let fresh_ok = self.fresh();
                if let Ty::Result(_, err) = &it_r {
                    let want_ret = Ty::result(fresh_ok, (**err).clone());
                    self.unify(&ret_r, &want_ret);
                }
                t
            }
            (Ty::Option(t), Ty::Var(_)) => {
                let t = (**t).clone();
                let fresh = self.fresh();
                self.unify(&ret_r, &Ty::option(fresh));
                t
            }
            (Ty::Option(_), Ty::Result(..)) => {
                let text = self.src(inner.span).to_string();
                let d = self
                    .err("E0304", e.span, "`?` on an Option needs a function that returns an Option, but this one returns a Result")
                    .note("turn the Option into a Result first: `.ok_or(error)`")
                    .fix(Fix::maybe("convert with `.ok_or(...)`", vec![Edit { span: inner.span, replacement: format!("{text}.ok_or(\"missing\")") }]));
                self.report(d);
                Ty::Error
            }
            (Ty::Result(..), Ty::Option(_)) => {
                let d = self
                    .err("E0304", e.span, "`?` on a Result needs a function that returns a Result, but this one returns an Option")
                    .note("turn the Result into an Option first: `.ok()`");
                self.report(d);
                Ty::Error
            }
            (Ty::Var(_), _) => self.need_known(inner.span, "use `?`"),
            (Ty::Result(..) | Ty::Option(_), _) => {
                let rs = self.prog.ty_str(&self.zonk(&ret_r));
                let msg = if in_test {
                    "`?` can't be used in a test, which returns `()`".to_string()
                } else {
                    format!("`?` needs the enclosing function to return a Result or an Option, but it returns `{rs}`")
                };
                let d = self.err("E0304", e.span, msg).note("handle the failure with `match` or `.expect(\"why this can't fail\")`");
                self.report(d);
                Ty::Error
            }
            (other, _) => {
                let ts = self.prog.ty_str(&self.zonk(other));
                let d = self.err("E0304", e.span, format!("`?` works on Result and Option, but this is `{ts}`"));
                self.report(d);
                Ty::Error
            }
        }
    }

    fn if_expr(&mut self, e: &Expr, cond: &'p Expr, then_block: &'p Block, else_branch: Option<&'p Expr>, exp: &Exp) -> Ty {
        self.check_cond(cond);
        match else_branch {
            None => {
                let then_exp = if matches!(exp, Exp::Ty(..)) { Exp::None } else { Exp::Discard };
                let t = self.check_block(then_block, &then_exp);
                if let Exp::Ty(x, why) = exp {
                    let r = self.resolve(x);
                    if matches!(r, Ty::Var(_)) {
                        self.unify(&r, &Ty::Unit);
                    } else if !matches!(r, Ty::Unit | Ty::Error | Ty::Never) {
                        let ts = self.prog.ty_str(&self.zonk(&r));
                        let d = self
                            .err("E0308", e.span, format!("this `if` has no `else`, so its value is `()`, but `{ts}` is expected{}", self.why_text(*why)))
                            .note("add an `else` branch that produces the value");
                        self.report(d);
                        return x.clone();
                    }
                }
                let _ = t;
                Ty::Unit
            }
            Some(els) => match exp {
                Exp::Ty(x, _) => {
                    let tt = self.check_block(then_block, exp);
                    let et = self.check_expr(els, exp);
                    if matches!(self.resolve(&tt), Ty::Never) && matches!(self.resolve(&et), Ty::Never) {
                        Ty::Never
                    } else {
                        x.clone()
                    }
                }
                Exp::Discard => {
                    let tt = self.check_block(then_block, exp);
                    let et = self.check_expr(els, exp);
                    if matches!(self.resolve(&tt), Ty::Never) && matches!(self.resolve(&et), Ty::Never) {
                        Ty::Never
                    } else {
                        Ty::Unit
                    }
                }
                Exp::None => {
                    let tt = self.check_block(then_block, &Exp::None);
                    if matches!(self.resolve(&tt), Ty::Never) {
                        self.check_expr(els, &Exp::None)
                    } else {
                        let why = Why::Branch(then_block.tail().map(|t| t.span).unwrap_or(then_block.span));
                        self.check_expr(els, &Exp::Ty(tt.clone(), why));
                        tt
                    }
                }
            },
        }
    }

    fn match_expr(&mut self, e: &Expr, scrutinee: &'p Expr, arms: &'p [MatchArm], body_span: Span, exp: &Exp) -> Ty {
        let st = self.infer_expr(scrutinee);
        let mut rows: Vec<Vec<DPat>> = Vec::new();
        let mut ref_ty: Option<(Ty, Span)> = None;
        let mut all_never = true;
        let mut wild_arms: Vec<Span> = Vec::new();
        let mut pat_errors = false;
        for arm in arms {
            self.push_scope();
            let before = self.error_count;
            let dp = self.check_pat(&arm.pat, &st, BindingKind::Pattern, false);
            let bad_pat = self.error_count > before;
            pat_errors |= bad_pat;
            if let Some(g) = &arm.guard {
                self.check_cond(g);
            }
            let bexp = match exp {
                Exp::Ty(t, w) => Exp::Ty(t.clone(), *w),
                Exp::Discard => Exp::Discard,
                Exp::None => match &ref_ty {
                    Some((t, s)) => Exp::Ty(t.clone(), Why::Arm(*s)),
                    None => Exp::None,
                },
            };
            let bt = self.check_expr(&arm.body, &bexp);
            let never = matches!(self.resolve(&bt), Ty::Never);
            if !never {
                all_never = false;
                if ref_ty.is_none() && matches!(exp, Exp::None) {
                    ref_ty = Some((bt, arm.body.span));
                }
            }
            self.pop_scope();
            // Reachability.
            let sz = self.zonk(&st);
            if bad_pat {
                continue;
            }
            if !sz.has_error() && !sz.has_var() {
                let m = Matcher::new(self.prog);
                if !m.useful(&rows, std::slice::from_ref(&dp), std::slice::from_ref(&sz)) {
                    let d = self
                        .err("E0401", arm.pat.span, "this arm can never match: earlier arms already cover every value it matches")
                        .note("remove it, or move it above the arm that covers it");
                    self.report(d);
                } else if matches!(arm.pat.kind, ast::PatKind::Wildcard) && arm.guard.is_none() && self.is_local_enum(&sz) {
                    wild_arms.push(arm.pat.span);
                }
            }
            if arm.guard.is_none() {
                rows.push(vec![dp]);
            }
        }
        let sz = self.zonk(&st);
        if !sz.has_error() && !sz.has_var() && !pat_errors {
            let m = Matcher::new(self.prog);
            let missing = m.missing(&rows, std::slice::from_ref(&sz));
            if !missing.is_empty() {
                let shown: Vec<String> = missing.iter().map(|w| m.render(&w[0])).collect();
                self.report_non_exhaustive(e, scrutinee, arms, body_span, &sz, &shown);
            }
            for span in wild_arms {
                let ts = self.prog.ty_str(&sz);
                let names = self.variant_names(&sz);
                let d = glass_diag::Diagnostic::new("W0103", format!("`_` arm on `{ts}`, an enum defined in this package"))
                    .at(&self.file, span)
                    .note("when a variant is added, the compiler can't point here; list the remaining variants instead")
                    .note(format!("variants: {}", names.join(", ")));
                self.report(d);
            }
        }
        match exp {
            Exp::Ty(t, _) => {
                if all_never && !arms.is_empty() {
                    Ty::Never
                } else {
                    t.clone()
                }
            }
            Exp::Discard => {
                if all_never && !arms.is_empty() {
                    Ty::Never
                } else {
                    Ty::Unit
                }
            }
            Exp::None => ref_ty.map(|(t, _)| t).unwrap_or(Ty::Never),
        }
    }

    fn is_local_enum(&self, ty: &Ty) -> bool {
        match ty {
            Ty::Adt(id, _) => {
                let item = self.prog.item(*id);
                let m = self.prog.module(item.module);
                matches!(item.kind, ItemKind::Enum(_)) && !m.is_std && m.package == self.prog.module(self.m).package
            }
            _ => false,
        }
    }

    fn variant_names(&self, ty: &Ty) -> Vec<String> {
        match ty {
            Ty::Adt(id, _) => self.prog.enum_def(*id).map(|e| e.variants.iter().map(|v| v.name.clone()).collect()).unwrap_or_default(),
            _ => Vec::new(),
        }
    }

    fn report_non_exhaustive(&mut self, e: &Expr, scrutinee: &Expr, arms: &[MatchArm], body_span: Span, ty: &Ty, missing: &[String]) {
        let ts = self.prog.ty_str(ty);
        let list = missing.iter().map(|m| format!("`{m}`")).collect::<Vec<_>>().join(", ");
        let msg = if missing.len() == 1 {
            format!("this `match` on `{ts}` doesn't handle {list}")
        } else {
            format!("this `match` on `{ts}` doesn't handle {} cases: {list}", missing.len())
        };
        let at = Span::new(e.span.start as usize, scrutinee.span.end as usize);
        let mut d = self.err("E0410", at, msg).note("every case must be handled; the fix adds an arm with a `todo()` hole for each");
        // Build the fix.
        let text = &self.file.text;
        let close = (body_span.end as usize).saturating_sub(1);
        if text.as_bytes().get(close) == Some(&b'}') {
            let line_start = text[..close].rfind('\n').map(|i| i + 1).unwrap_or(0);
            let own_line = text[line_start..close].trim().is_empty();
            let mut edits = Vec::new();
            if own_line {
                let close_indent = &text[line_start..close];
                let indent = match arms.first() {
                    Some(a) => {
                        let s = a.span.start as usize;
                        let ls = text[..s].rfind('\n').map(|i| i + 1).unwrap_or(0);
                        text[ls..s].to_string()
                    }
                    None => format!("{close_indent}    "),
                };
                if let Some(last) = arms.last() {
                    let between = &text[last.span.end as usize..line_start];
                    if !between.contains(',') {
                        edits.push(Edit { span: Span::empty(last.span.end as usize), replacement: ",".into() });
                    }
                }
                let mut ins = String::new();
                for m in missing {
                    ins.push_str(&format!("{indent}{m} => todo(),\n"));
                }
                edits.push(Edit { span: Span::empty(line_start), replacement: ins });
            } else {
                let before = text[..close].trim_end();
                let sep = if before.ends_with(',') || before.ends_with('{') { " " } else { ", " };
                let arms_text = missing.iter().map(|m| format!("{m} => todo()")).collect::<Vec<_>>().join(", ");
                edits.push(Edit { span: Span::new(before.len(), close), replacement: format!("{sep}{arms_text} ") });
            }
            d = d.fix(Fix::certain("add the missing arms", edits));
        }
        self.report(d);
    }

    fn lambda(&mut self, e: &'p Expr, params: &'p [ast::LambdaParam], body: &'p Expr, exp: &Exp) -> Ty {
        let expected_fn = match exp {
            Exp::Ty(t, _) => match self.resolve(t) {
                Ty::Fn(ft) => Some(*ft),
                _ => None,
            },
            _ => None,
        };
        let mut wrong_arity = false;
        if let Some(ft) = &expected_fn {
            if ft.params.len() != params.len() {
                wrong_arity = true;
                let d = self.err(
                    "E0201",
                    e.span,
                    format!("this lambda takes {} parameter(s), but a function with {} is expected", params.len(), ft.params.len()),
                );
                self.report(d);
            }
        }
        let mut ptys = Vec::new();
        for (i, p) in params.iter().enumerate() {
            let annotated = p.ty.as_ref().map(|t| self.lower_ty(t));
            let from_exp = expected_fn.as_ref().and_then(|f| f.params.get(i).cloned());
            let t = match (annotated, from_exp) {
                (Some(a), Some(x)) => {
                    if !self.try_unify(&a, &x) {
                        let az = self.prog.ty_str(&self.zonk(&a));
                        let xz = self.prog.ty_str(&self.zonk(&x));
                        let d = self.err("E0301", p.span, format!("this parameter is annotated `{az}`, but the expected function takes `{xz}`"));
                        self.report(d);
                    }
                    a
                }
                (Some(a), None) => a,
                (None, Some(x)) => x,
                (None, None) => self.fresh(),
            };
            ptys.push(t);
        }
        let ret = expected_fn.as_ref().map(|f| f.ret.clone()).unwrap_or_else(|| self.fresh());
        self.lambdas.push(LambdaCx { id: e.id, captures: Vec::new(), loop_depth: 0 });
        self.push_eff(EffKind::Lambda);
        self.ret_stack.push((ret.clone(), Why::LambdaRet));
        self.push_scope();
        let mut pids = Vec::new();
        for (p, t) in params.iter().zip(&ptys) {
            let id = self.new_binding(&p.name.name, t.clone(), false, p.name.span, BindingKind::LambdaParam);
            pids.push(id);
        }
        let bexp = self.body_exp(&ret, Why::LambdaRet);
        let bt = self.check_expr(body, &bexp);
        if let Exp::Discard = bexp {
            // `()` result
        } else if let Ty::Var(_) = self.resolve(&ret) {
            self.unify(&ret, &bt);
        }
        self.pop_scope();
        self.ret_stack.pop();
        let cx = self.pop_eff();
        let lcx = self.lambdas.pop().unwrap();
        // Captures from outer lambdas propagate.
        let n = self.lambdas.len();
        for b in &lcx.captures {
            let depth = self.meta[b.index()].lambda_depth;
            if let Some(outer) = self.lambdas.last_mut() {
                if depth < n && !outer.captures.contains(b) {
                    outer.captures.push(*b);
                }
            }
        }
        let ft = FnTy { params: ptys, ret, effects: cx.effects.clone() };
        self.lambda_sites.insert(e.id, cx.sites);
        self.body.lambdas.insert(e.id, LambdaInfo { params: pids, captures: lcx.captures, ty: ft.clone() });
        if wrong_arity {
            // Already reported (E0201): a type mismatch on top would be a cascade.
            return Ty::Error;
        }
        Ty::Fn(Box::new(ft))
    }

    fn for_expr(&mut self, pat: &'p ast::Pat, iter: &'p Expr, body: &'p Block) -> Ty {
        let it = self.infer_expr(iter);
        let elem = match self.resolve(&it) {
            Ty::List(t) | Ty::Set(t) => *t,
            Ty::Range => Ty::Int,
            Ty::Error | Ty::Never => Ty::Error,
            Ty::Var(_) => self.need_known(iter.span, "loop over it"),
            other => {
                let ts = self.prog.ty_str(&self.zonk(&other));
                let text = self.src(iter.span).to_string();
                let p = paren_if_needed(iter, &text);
                let mut d = self.err("E0311", iter.span, format!("`for` can't iterate `{ts}`")).note("`for` iterates a List, a Set or a range");
                let elem = match &other {
                    Ty::Map(k, v) => {
                        d = d
                            .note("iterate a Map through its entries; each has `.key` and `.value`")
                            .fix(Fix::replace("iterate `.entries()`", iter.span, format!("{p}.entries()")));
                        self.prog.entry.map(|en| Ty::Adt(en, vec![(**k).clone(), (**v).clone()])).unwrap_or(Ty::Error)
                    }
                    Ty::String => {
                        d = d.fix(Fix::replace("iterate `.chars()`", iter.span, format!("{p}.chars()")));
                        Ty::Char
                    }
                    Ty::Bytes => {
                        d = d.fix(Fix::replace("iterate `.to_list()`", iter.span, format!("{p}.to_list()")));
                        Ty::Int
                    }
                    Ty::Option(_) => {
                        d = d.note("to act on an Option's value, use `match`");
                        Ty::Error
                    }
                    Ty::Int => {
                        d = d.fix(Fix::maybe("iterate `0..n`", vec![Edit { span: iter.span, replacement: format!("0..{p}") }]));
                        Ty::Int
                    }
                    _ => Ty::Error,
                };
                self.report(d);
                elem
            }
        };
        self.push_scope();
        let dp = self.check_pat(pat, &elem, BindingKind::Pattern, false);
        self.require_irrefutable(&dp, &elem, pat.span, "a `for`");
        self.enter_loop();
        self.check_block(body, &Exp::Discard);
        self.exit_loop();
        self.pop_scope();
        Ty::Unit
    }

    fn loop_depth(&self) -> u32 {
        match self.lambdas.last() {
            Some(l) => l.loop_depth,
            None => self.fn_loop_depth,
        }
    }

    fn enter_loop(&mut self) {
        match self.lambdas.last_mut() {
            Some(l) => l.loop_depth += 1,
            None => self.fn_loop_depth += 1,
        }
    }

    fn exit_loop(&mut self) {
        match self.lambdas.last_mut() {
            Some(l) => l.loop_depth -= 1,
            None => self.fn_loop_depth -= 1,
        }
    }
}
