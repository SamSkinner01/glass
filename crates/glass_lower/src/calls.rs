//! Calls: user functions and methods (monomorphized), variant constructors, function
//! values, and the standard library (intrinsics, plus `panic`, `todo`, `assert`, `dbg`).

use crate::expr::strip;
use crate::func::FnCx;
use glass_check::{AdtRef, ArgSlot, CallInfo, Callee, ConstValue, ItemId, Res, Ty};
use glass_ir::{AssertInfo, AssertPart, Intrinsic, MutCallee, Operand, PanicKind, Rvalue, TypeId};
use glass_syntax::ast::{Arg, BinaryOp, Expr, ExprId, ExprKind};
use rustc_hash::FxHashMap;

type Defaults<'c> = Vec<Option<(&'c ConstValue, Ty)>>;

impl<'a, 'c, 'm> FnCx<'a, 'c, 'm> {
    pub fn call(&mut self, e: &'c Expr) -> Operand {
        let Some(info) = self.body.calls.get(&e.id) else {
            self.fail("internal error: call without call information", e.span);
            return Operand::unit();
        };
        match &info.callee {
            Callee::Fn(item) => {
                if self.st.c.program.is_std_item(*item) {
                    self.std_call(e, *item, info)
                } else {
                    self.user_call(e, *item, info)
                }
            }
            Callee::Variant { adt, variant } => self.variant_call(e, *adt, *variant, info),
            Callee::Value { field } => self.value_call(e, *field, info),
        }
    }

    pub fn ast_args(e: &'c Expr) -> &'c [Arg] {
        match &e.kind {
            ExprKind::Call { args, .. } | ExprKind::MethodCall { args, .. } => args,
            _ => &[],
        }
    }

    pub fn receiver(e: &'c Expr) -> Option<&'c Expr> {
        match &e.kind {
            ExprKind::MethodCall { receiver, .. } => Some(receiver),
            _ => None,
        }
    }

    /// Evaluates the arguments in source order; returns them in declaration order with
    /// defaults filled in.
    pub fn eval_args(&mut self, e: &'c Expr, info: &'c CallInfo, defaults: Defaults<'c>) -> Vec<Operand> {
        let mut vals: FxHashMap<ExprId, Operand> = FxHashMap::default();
        for a in Self::ast_args(e) {
            let v = self.expr(&a.value);
            vals.insert(a.value.id, v);
        }
        let mut out = Vec::new();
        for (i, slot) in info.args.iter().enumerate() {
            match slot {
                ArgSlot::Expr(id) => out.push(vals.remove(id).unwrap_or_else(Operand::unit)),
                ArgSlot::Default => match defaults.get(i).cloned().flatten() {
                    Some((cv, ty)) => {
                        let op = self.const_value(cv, &ty);
                        out.push(op);
                    }
                    None => {
                        self.fail("internal error: a missing argument has no default", e.span);
                        out.push(Operand::unit());
                    }
                },
            }
        }
        out
    }

    fn type_args(&self, info: &CallInfo) -> Vec<Ty> {
        info.type_args.iter().map(|t| t.subst(&self.subst)).collect()
    }

    fn fn_defaults(&self, item: ItemId, targs: &[Ty]) -> Defaults<'c> {
        let c: &'c glass_check::Checked = self.st.c;
        let sig = c.program.fn_sig(item).expect("a function");
        sig.params.iter().map(|p| p.default.as_ref().map(|d| (d, p.ty.subst(targs)))).collect()
    }

    fn user_call(&mut self, e: &'c Expr, item: ItemId, info: &'c CallInfo) -> Operand {
        let c: &'c glass_check::Checked = self.st.c;
        let sig = c.program.fn_sig(item).expect("a function");
        let targs = self.type_args(info);
        let defaults = self.fn_defaults(item, &targs);
        let f = self.st.fn_instance(self.b.module, item, &targs);
        let ret = self.b.module.func(f).ret;
        if sig.self_param == Some(true) {
            let Some(recv) = Self::receiver(e) else { return Operand::unit() };
            let Some(place) = self.try_place(recv) else {
                self.fail("internal error: a `var self` call without a place", recv.span);
                return Operand::unit();
            };
            let args = self.eval_args(e, info, defaults);
            self.b.at(e.span);
            let dst = self.b.call_mut(place.clone(), MutCallee::Func(f), args);
            self.after_write(recv, &place);
            return dst.map(Operand::Move).unwrap_or_else(Operand::unit);
        }
        let mut ops = Vec::new();
        if info.receiver.is_some() {
            if let Some(r) = Self::receiver(e) {
                ops.push(self.expr(r));
            }
        }
        ops.extend(self.eval_args(e, info, defaults));
        self.b.at(e.span);
        if ret == TypeId::UNIT {
            self.b.eval(Rvalue::Call(f, ops));
            Operand::unit()
        } else {
            Operand::Move(self.b.call(f, ops))
        }
    }

    fn variant_call(&mut self, e: &'c Expr, adt: AdtRef, variant: u32, info: &'c CallInfo) -> Operand {
        let c: &'c glass_check::Checked = self.st.c;
        let cty = self.cty(e.id);
        let defaults: Defaults<'c> = match adt {
            AdtRef::Item(id) => {
                let args = match &cty {
                    Ty::Adt(_, a) => a.clone(),
                    _ => Vec::new(),
                };
                match c.program.enum_def(id).and_then(|en| en.variants.get(variant as usize)) {
                    Some(v) => v.field_list().iter().map(|f| f.default.as_ref().map(|d| (d, f.ty.subst(&args)))).collect(),
                    None => Vec::new(),
                }
            }
            _ => vec![None],
        };
        let ops = self.eval_args(e, info, defaults);
        let ty = self.lower(&cty);
        self.b.at(e.span);
        Operand::Move(self.b.make_variant(ty, variant, ops))
    }

    fn value_call(&mut self, e: &'c Expr, field: Option<(ItemId, u32)>, info: &'c CallInfo) -> Operand {
        let callee = match (field, &e.kind) {
            (None, ExprKind::Call { callee, .. }) => self.expr(callee),
            (Some((_, idx)), _) => {
                let Some(r) = Self::receiver(e) else { return Operand::unit() };
                if self.parts.is_empty() && self.is_place(r) {
                    let p = self.place_of(r).field(idx);
                    Operand::Move(self.b.read(p))
                } else {
                    let l = self.expr_local(r);
                    Operand::Move(self.b.field(l, idx))
                }
            }
            _ => {
                self.fail("internal error: unexpected function-value call", e.span);
                return Operand::unit();
            }
        };
        let args = self.eval_args(e, info, Vec::new());
        self.b.at(e.span);
        let ty = self.ty_of(e);
        if ty == TypeId::UNIT {
            self.b.eval(Rvalue::CallClosure(callee, args));
            Operand::unit()
        } else {
            Operand::Move(self.b.value(ty, Rvalue::CallClosure(callee, args)))
        }
    }

    fn std_call(&mut self, e: &'c Expr, item: ItemId, info: &'c CallInfo) -> Operand {
        let c: &'c glass_check::Checked = self.st.c;
        let it = c.program.item(item);
        let name = it.intrinsic_name();
        let targs = self.type_args(info);
        let defaults = self.fn_defaults(item, &targs);
        match name.as_str() {
            "panic" | "todo" => {
                let kind = if name == "todo" { PanicKind::Todo } else { PanicKind::Explicit };
                let args = self.eval_args(e, info, defaults);
                self.b.at(e.span);
                self.b.panic(kind, args.into_iter().next().unwrap_or_else(|| Operand::str("")));
                self.diverge();
                let ty = self.ty_of(e);
                return self.dummy(ty);
            }
            "assert" => return self.assert_call(e, info),
            "dbg" => {
                let text = Self::ast_args(e).first().map(|a| self.src(a.value.span).to_string()).unwrap_or_default();
                let mut args = self.eval_args(e, info, defaults);
                self.b.at(e.span);
                let v = if args.is_empty() { Operand::unit() } else { args.remove(0) };
                return Operand::Move(self.b.dbg(v, &text));
            }
            _ => {}
        }
        if let Some(op) = self.try_split_count(e) {
            return op;
        }
        if let Some(op) = self.try_chain(e) {
            return op;
        }
        let Some(intr) = Intrinsic::from_name(&name) else {
            self.fail(format!("internal error: no intrinsic for `{}`", it.qualified), e.span);
            return Operand::unit();
        };
        if intr.is_mutating() {
            let Some(recv) = Self::receiver(e) else { return Operand::unit() };
            let Some(place) = self.try_place(recv) else {
                self.fail("internal error: a mutating method without a place", recv.span);
                return Operand::unit();
            };
            let args = self.eval_args(e, info, defaults);
            self.b.at(e.span);
            let dst = self.b.call_mut(place.clone(), MutCallee::Intrinsic(intr), args);
            self.after_write(recv, &place);
            return dst.map(Operand::Move).unwrap_or_else(Operand::unit);
        }
        let mut ops = Vec::new();
        if info.receiver.is_some() {
            if let Some(r) = Self::receiver(e) {
                if intr == Intrinsic::RangeToList {
                    self.range_operands(r, &mut ops);
                } else {
                    ops.push(self.expr(r));
                }
            }
        }
        ops.extend(self.eval_args(e, info, defaults));
        self.b.at(e.span);
        let ty = self.ty_of(e);
        if ty == TypeId::UNIT {
            self.b.intrinsic_eval(intr, ops);
            Operand::unit()
        } else {
            Operand::Move(self.b.intrinsic_typed(intr, ops, ty))
        }
    }

    /// `start, end, inclusive` of a `Range` expression.
    pub fn range_operands(&mut self, r: &'c Expr, ops: &mut Vec<Operand>) {
        if let ExprKind::Range { start, end, inclusive } = &strip(r).kind {
            ops.push(self.expr(start));
            ops.push(self.expr(end));
            ops.push(Operand::bool(*inclusive));
        } else {
            let l = self.expr_local(r);
            for i in 0..3 {
                let f = self.b.field(l, i);
                ops.push(Operand::Move(f));
            }
        }
    }

    /// `assert(cond)` with the values of `cond`'s subexpressions (power-assert).
    fn assert_call(&mut self, e: &'c Expr, info: &'c CallInfo) -> Operand {
        let Some(cond) = Self::ast_args(e).first().map(|a| &a.value) else { return Operand::unit() };
        let _ = info;
        let mut found = Vec::new();
        self.collect_parts(cond, true, &mut found);
        let top = strip(cond);
        // A structural diff of `a == b`, unless a side is a scalar literal, whose value the
        // other side's part already shows next to it.
        let eq = match &top.kind {
            ExprKind::Binary { op: BinaryOp::Eq | BinaryOp::Ne, lhs, rhs }
                if !scalar_literal(strip(lhs)) && !scalar_literal(strip(rhs)) =>
            {
                Some((strip(lhs), strip(rhs)))
            }
            _ => None,
        };
        if let Some((l, r)) = eq {
            for side in [l, r] {
                if !found.iter().any(|x: &&Expr| x.id == side.id) {
                    found.push(side);
                }
            }
            found.sort_by_key(|x| (x.span.start, std::cmp::Reverse(x.span.end)));
        }
        let mut parts: Vec<(ExprId, AssertPart)> = Vec::new();
        let mut map = FxHashMap::default();
        for p in found {
            let t = self.cty(p.id);
            if matches!(t, Ty::Fn(_) | Ty::Unit | Ty::Never | Ty::Error | Ty::Task(_)) {
                continue;
            }
            // `xs` twice shows once (the first, which is evaluated first), unless it's an
            // `==` side, which the diff needs.
            let text = self.src(p.span);
            let is_side = eq.is_some_and(|(l, r)| l.id == p.id || r.id == p.id);
            if !is_side && parts.iter().any(|(_, q)| q.text == text) {
                continue;
            }
            let ty = self.lower(&t);
            let l = self.b.temp(ty);
            map.insert(p.id, l);
            parts.push((p.id, AssertPart { text: self.src(p.span).to_string(), span: p.span, value: l }));
        }
        let eq_sides = eq.and_then(|(l, r)| {
            let a = parts.iter().position(|(id, _)| *id == l.id)?;
            let b = parts.iter().position(|(id, _)| *id == r.id)?;
            Some((a, b))
        });
        let saved = std::mem::replace(&mut self.parts, map);
        let c = self.expr(cond);
        self.parts = saved;
        self.b.at(e.span);
        let text = self.src(cond.span).to_string();
        self.b.assert(c, AssertInfo { text, parts: parts.into_iter().map(|(_, p)| p).collect(), eq_sides });
        Operand::unit()
    }

    /// Subexpressions worth showing when an assertion fails, outermost first.
    fn collect_parts(&self, e: &'c Expr, top: bool, out: &mut Vec<&'c Expr>) {
        let res = self.body.res.get(&e.id);
        let include = !top
            && match &e.kind {
                ExprKind::Name(_) | ExprKind::SelfValue => matches!(res, Some(Res::Local(_))),
                ExprKind::Field { .. } => matches!(res, Some(Res::Field { .. })),
                ExprKind::TupleField { .. }
                | ExprKind::Index { .. }
                | ExprKind::Call { .. }
                | ExprKind::MethodCall { .. }
                | ExprKind::Binary { .. }
                | ExprKind::Unary { .. }
                | ExprKind::Try(_) => true,
                ExprKind::Str(s) => s.as_plain().is_none(),
                _ => false,
            };
        if include {
            out.push(e);
        }
        match &e.kind {
            ExprKind::Paren(x) => self.collect_parts(x, top, out),
            ExprKind::Field { base, .. } | ExprKind::TupleField { base, .. } => {
                if matches!(res, Some(Res::Field { .. })) || matches!(e.kind, ExprKind::TupleField { .. }) {
                    self.collect_parts(base, false, out);
                }
            }
            ExprKind::Index { base, index } => {
                self.collect_parts(base, false, out);
                self.collect_parts(index, false, out);
            }
            ExprKind::Call { args, .. } => {
                for a in args {
                    self.collect_parts(&a.value, false, out);
                }
            }
            ExprKind::MethodCall { receiver, args, .. } => {
                if !matches!(self.body.res.get(&receiver.id), Some(Res::Module(_) | Res::Type(_))) {
                    self.collect_parts(receiver, false, out);
                }
                for a in args {
                    self.collect_parts(&a.value, false, out);
                }
            }
            ExprKind::Binary { lhs, rhs, .. } => {
                self.collect_parts(lhs, false, out);
                self.collect_parts(rhs, false, out);
            }
            ExprKind::Unary { operand, .. } => self.collect_parts(operand, false, out),
            ExprKind::Try(x) => self.collect_parts(x, false, out),
            ExprKind::Tuple(xs) | ExprKind::List(xs) => {
                for x in xs {
                    self.collect_parts(x, false, out);
                }
            }
            ExprKind::Str(s) => {
                for p in &s.parts {
                    if let glass_syntax::ast::StrPart::Interp(x) = p {
                        self.collect_parts(x, false, out);
                    }
                }
            }
            _ => {}
        }
    }
}

/// `1`, `-2.5`, `"text"`, `'c'`, `true`.
fn scalar_literal(e: &Expr) -> bool {
    match &e.kind {
        ExprKind::Int { .. } | ExprKind::Float { .. } | ExprKind::Bool(_) | ExprKind::Char(_) => true,
        ExprKind::Str(s) => s.as_plain().is_some(),
        ExprKind::Unary { operand, .. } => scalar_literal(strip(operand)),
        _ => false,
    }
}
