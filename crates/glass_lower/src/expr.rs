//! Expressions, statements and control flow.

use crate::func::{contains_spawn, free_bindings, FnCx, LambdaJob, LoopCx};
use crate::types::std_const;
use crate::Job;
use glass_check::{ConstValue, ItemId, ItemKind, Res, Ty};
use glass_diag::Span;
use glass_ir::{
    BinOp, FnSig, InterpPart, Intrinsic, Local, Operand, Place, Rvalue, TypeId, UnOp, OPTION_NONE, OPTION_SOME, RESULT_ERR,
    RESULT_OK,
};
use glass_syntax::ast::{self, AssignOp, BinaryOp, Block, Expr, ExprKind, Pat, StmtKind, UnaryOp};

/// `e` without parentheses.
pub(crate) fn strip(e: &Expr) -> &Expr {
    match &e.kind {
        ExprKind::Paren(x) => strip(x),
        _ => e,
    }
}

impl<'a, 'c, 'm> FnCx<'a, 'c, 'm> {
    /// Lowers an expression; the operand holds its value (`Move` for a fresh temporary).
    pub fn expr(&mut self, e: &'c Expr) -> Operand {
        let op = self.expr_inner(e);
        if let Some(&p) = self.parts.get(&e.id) {
            self.b.copy(p, op);
            return Operand::Copy(p);
        }
        op
    }

    fn expr_inner(&mut self, e: &'c Expr) -> Operand {
        match &e.kind {
            ExprKind::Int { value } => Operand::int(value.unwrap_or(0) as i64),
            ExprKind::Float { value } => Operand::float(*value),
            ExprKind::Bool(b) => Operand::bool(*b),
            ExprKind::Char(c) => Operand::char(*c),
            ExprKind::Str(s) => self.string(s),
            ExprKind::Name(_) | ExprKind::SelfValue => self.name(e),
            ExprKind::Result => match self.result {
                Some(l) => Operand::Copy(l),
                None => {
                    self.fail("`result` outside `ensures`", e.span);
                    Operand::unit()
                }
            },
            ExprKind::Old(_) => match self.olds.get(&e.id) {
                Some(l) => Operand::Copy(*l),
                None => {
                    self.fail("`old` outside `ensures`", e.span);
                    Operand::unit()
                }
            },
            ExprKind::Paren(x) => self.expr(x),
            ExprKind::Tuple(xs) => {
                if xs.is_empty() {
                    return Operand::unit();
                }
                let ops: Vec<Operand> = xs.iter().map(|x| self.expr(x)).collect();
                let ty = self.ty_of(e);
                Operand::Move(self.b.value(ty, Rvalue::Tuple(ops)))
            }
            ExprKind::List(xs) => {
                let ops: Vec<Operand> = xs.iter().map(|x| self.expr(x)).collect();
                let ty = self.ty_of(e);
                Operand::Move(self.b.value(ty, Rvalue::List(ty, ops)))
            }
            ExprKind::Map(es) => {
                let mut pairs = Vec::new();
                for en in es {
                    let k = self.expr(&en.key);
                    let v = self.expr(&en.value);
                    pairs.push((k, v));
                }
                let ty = self.ty_of(e);
                self.b.at(e.span);
                Operand::Move(self.b.value(ty, Rvalue::Map(ty, pairs)))
            }
            ExprKind::StructLit { fields, .. } => self.struct_lit(e, fields),
            ExprKind::Field { base, .. } => self.field(e, base),
            ExprKind::TupleField { base, index, .. } => {
                if self.parts.is_empty() {
                    if let Some(p) = self.try_place(e) {
                        return Operand::Move(self.b.read(p));
                    }
                }
                let ty = self.ty_of(base);
                let l = self.expr(base);
                let l = self.local_of(l, ty);
                Operand::Move(self.b.field(l, *index))
            }
            ExprKind::Index { base, index } => self.index(e, base, index),
            ExprKind::Call { .. } | ExprKind::MethodCall { .. } => self.call(e),
            ExprKind::Unary { op, operand } => self.unary(e, *op, operand),
            ExprKind::Binary { op, lhs, rhs } => self.binary(e, *op, lhs, rhs),
            ExprKind::Range { start, end, inclusive } => {
                let s = self.expr(start);
                let en = self.expr(end);
                let ty = self.st.range_ty(self.b.module);
                Operand::Move(self.b.value(ty, Rvalue::Tuple(vec![s, en, Operand::bool(*inclusive)])))
            }
            ExprKind::Try(inner) => self.try_expr(e, inner),
            ExprKind::If { cond, then_block, else_branch } => self.if_expr(e, cond, then_block, else_branch.as_deref()),
            ExprKind::Match { scrutinee, arms, .. } => self.match_expr(e, scrutinee, arms),
            ExprKind::Block(b) => {
                let ty = self.ty_of(e);
                self.block(b, ty)
            }
            ExprKind::Lambda { .. } => self.lambda(e),
            ExprKind::For { pat, iter, body } => self.for_expr(pat, iter, body),
            ExprKind::While { cond, body } => self.while_expr(cond, body),
            ExprKind::Break | ExprKind::Continue => {
                let Some(lp) = self.loops.last().copied() else {
                    self.fail("`break` outside a loop", e.span);
                    return Operand::unit();
                };
                self.b.at(e.span);
                self.cancel_scopes(lp.scopes);
                let target = if matches!(e.kind, ExprKind::Break) { lp.brk } else { lp.cont };
                self.b.goto(target);
                self.diverge();
                Operand::unit()
            }
            ExprKind::Return(v) => {
                let op = match v {
                    Some(x) => self.expr(x),
                    None => Operand::unit(),
                };
                self.b.at(e.span);
                self.emit_return(op);
                self.diverge();
                Operand::unit()
            }
            ExprKind::Scope(b) => {
                let ty = self.ty_of(e);
                self.b.at(e.span);
                let s = self.b.scope_enter();
                self.scopes.push(s);
                let v = self.block(b, ty);
                self.scopes.pop();
                let end = Span::new((b.span.end as usize).saturating_sub(1), b.span.end as usize);
                self.b.at(end);
                self.b.scope_exit(s, false);
                v
            }
            ExprKind::Spawn(inner) => self.spawn(e, inner),
            ExprKind::Error => {
                self.fail("internal error: lowering an erroneous expression", e.span);
                Operand::unit()
            }
        }
    }

    fn string(&mut self, s: &'c ast::StrLit) -> Operand {
        if let Some(t) = s.as_plain() {
            return Operand::str(t);
        }
        let mut parts = Vec::new();
        for p in &s.parts {
            match p {
                ast::StrPart::Text { value, .. } => parts.push(InterpPart::Lit(value.clone())),
                ast::StrPart::Interp(x) => {
                    let v = self.expr(x);
                    parts.push(InterpPart::Show(v));
                }
            }
        }
        Operand::Move(self.b.interp(parts))
    }

    fn name(&mut self, e: &'c Expr) -> Operand {
        match self.body.res.get(&e.id) {
            Some(Res::Local(b)) => match self.locals.get(b) {
                Some(l) => Operand::Copy(*l),
                None => {
                    let name = self.body.binding(*b).name.clone();
                    self.fail(format!("internal error: binding `{name}` has no local"), e.span);
                    Operand::unit()
                }
            },
            Some(Res::Fn { item, type_args }) => self.fn_value(*item, type_args, e),
            Some(Res::Const(item)) => self.const_item(*item),
            Some(Res::Variant { variant, .. }) => {
                let ty = self.ty_of(e);
                Operand::Move(self.b.make_variant(ty, *variant, vec![]))
            }
            _ => Operand::unit(),
        }
    }

    /// A function used as a value.
    fn fn_value(&mut self, item: ItemId, type_args: &[Ty], e: &Expr) -> Operand {
        let targs: Vec<Ty> = type_args.iter().map(|t| t.subst(&self.subst)).collect();
        let f = if self.st.c.program.is_std_item(item) {
            self.st.std_value(self.b.module, item, &targs)
        } else {
            self.st.fn_instance(self.b.module, item, &targs)
        };
        self.b.at(e.span);
        Operand::Move(self.b.closure(f, vec![]))
    }

    pub fn const_item(&mut self, item: ItemId) -> Operand {
        let c = self.st.c;
        let it = c.program.item(item);
        if let Some(k) = std_const(&it.qualified) {
            return Operand::Const(k);
        }
        match &it.kind {
            ItemKind::Const(cd) => match &cd.value {
                Some(v) => self.const_value(v, &cd.ty),
                None => {
                    self.fail(format!("internal error: constant `{}` has no value", it.name), it.name_span);
                    Operand::unit()
                }
            },
            _ => Operand::unit(),
        }
    }

    /// A literal constant (a default or `const`) of type `ty`.
    pub fn const_value(&mut self, v: &ConstValue, ty: &Ty) -> Operand {
        match v {
            ConstValue::Unit => Operand::unit(),
            ConstValue::Int(i) => Operand::int(*i),
            ConstValue::Float(f) => Operand::float(*f),
            ConstValue::Bool(b) => Operand::bool(*b),
            ConstValue::Char(c) => Operand::char(*c),
            ConstValue::Str(s) => Operand::str(s.clone()),
            ConstValue::List(xs) => {
                let elem = match ty {
                    Ty::List(t) => (**t).clone(),
                    _ => Ty::Error,
                };
                let ops: Vec<Operand> = xs.iter().map(|x| self.const_value(x, &elem)).collect();
                let lt = self.lower(ty);
                Operand::Move(self.b.value(lt, Rvalue::List(lt, ops)))
            }
            ConstValue::Map(ps) => {
                let (kt, vt) = match ty {
                    Ty::Map(k, v) => ((**k).clone(), (**v).clone()),
                    _ => (Ty::Error, Ty::Error),
                };
                let pairs: Vec<(Operand, Operand)> = ps.iter().map(|(k, v)| (self.const_value(k, &kt), self.const_value(v, &vt))).collect();
                let mt = self.lower(ty);
                Operand::Move(self.b.value(mt, Rvalue::Map(mt, pairs)))
            }
            ConstValue::Tuple(xs) => {
                let ts = match ty {
                    Ty::Tuple(ts) => ts.clone(),
                    _ => vec![Ty::Error; xs.len()],
                };
                let ops: Vec<Operand> = xs.iter().zip(&ts).map(|(x, t)| self.const_value(x, t)).collect();
                let tt = self.lower(ty);
                Operand::Move(self.b.value(tt, Rvalue::Tuple(ops)))
            }
            ConstValue::None => {
                let t = self.lower(ty);
                Operand::Move(self.b.make_variant(t, OPTION_NONE, vec![]))
            }
            ConstValue::Some(x) => {
                let inner = match ty {
                    Ty::Option(t) => (**t).clone(),
                    _ => Ty::Error,
                };
                let op = self.const_value(x, &inner);
                let t = self.lower(ty);
                Operand::Move(self.b.make_variant(t, OPTION_SOME, vec![op]))
            }
            ConstValue::Variant { variant, .. } => {
                let t = self.lower(ty);
                Operand::Move(self.b.make_variant(t, *variant, vec![]))
            }
        }
    }

    // ---- places ----

    /// Whether `e` denotes a place rooted at a local (`p.x`, `xs[i].name`).
    pub fn is_place(&self, e: &Expr) -> bool {
        match &e.kind {
            ExprKind::Paren(x) => self.is_place(x),
            ExprKind::Name(_) | ExprKind::SelfValue => match self.body.res.get(&e.id) {
                Some(Res::Local(b)) => self.locals.contains_key(b),
                _ => false,
            },
            ExprKind::Field { base, .. } => matches!(self.body.res.get(&e.id), Some(Res::Field { .. })) && self.is_place(base),
            ExprKind::TupleField { base, .. } => self.is_place(base),
            ExprKind::Index { base, .. } => {
                matches!(self.body.expr_ty(base.id), Ty::List(_) | Ty::Map(..)) && self.is_place(base)
            }
            _ => false,
        }
    }

    /// The IR place of a place expression; index expressions are evaluated here.
    pub fn place_of(&mut self, e: &'c Expr) -> Place {
        match &e.kind {
            ExprKind::Paren(x) => self.place_of(x),
            ExprKind::Name(_) | ExprKind::SelfValue => match self.body.res.get(&e.id) {
                Some(Res::Local(b)) => Place::local(self.locals[b]),
                _ => unreachable!("checked by is_place"),
            },
            ExprKind::Field { base, .. } => {
                let p = self.place_of(base);
                match self.body.res.get(&e.id) {
                    Some(Res::Field { index, .. }) => p.field(*index),
                    _ => p,
                }
            }
            ExprKind::TupleField { base, index, .. } => self.place_of(base).field(*index),
            ExprKind::Index { base, index } => {
                let p = self.place_of(base);
                let map = matches!(self.body.expr_ty(base.id), Ty::Map(..));
                let i = self.expr(index);
                if map {
                    p.key(i)
                } else {
                    p.index(i)
                }
            }
            _ => unreachable!("checked by is_place"),
        }
    }

    pub fn try_place(&mut self, e: &'c Expr) -> Option<Place> {
        if self.is_place(e) {
            Some(self.place_of(e))
        } else {
            None
        }
    }

    /// After a write through `target` (a place expression): checks the invariants of every
    /// struct the write changed, except the receiver of the current `var self` method
    /// (checked when it returns).
    pub fn after_write(&mut self, target: &'c Expr, place: &Place) {
        if !self.st.opts.check_requires {
            return;
        }
        let mut chain: Vec<&Expr> = Vec::new();
        let mut cur = target;
        loop {
            match &cur.kind {
                ExprKind::Paren(x) => cur = x,
                ExprKind::Field { base, .. } | ExprKind::TupleField { base, .. } | ExprKind::Index { base, .. } => {
                    chain.push(cur);
                    cur = base;
                }
                _ => {
                    chain.push(cur);
                    break;
                }
            }
        }
        chain.reverse();
        let prog = &self.st.c.program;
        let mut checks = Vec::new();
        for (k, node) in chain.iter().enumerate().skip(1) {
            if let ExprKind::Field { .. } = node.kind {
                if let Some(Res::Field { adt, .. }) = self.body.res.get(&node.id) {
                    if crate::func::has_invariants(prog, *adt) {
                        let nproj = k - 1;
                        if nproj == 0 && Some(place.base) == self.self_local {
                            continue;
                        }
                        if nproj <= place.proj.len() {
                            checks.push(Place { base: place.base, proj: place.proj[..nproj].to_vec() });
                        }
                    }
                }
            }
        }
        for p in checks.into_iter().rev() {
            self.b.check_invariant(p);
        }
    }

    fn field(&mut self, e: &'c Expr, base: &'c Expr) -> Operand {
        match self.body.res.get(&e.id) {
            Some(Res::Field { index, .. }) => {
                let index = *index;
                if self.parts.is_empty() {
                    if let Some(p) = self.try_place(e) {
                        return Operand::Move(self.b.read(p));
                    }
                }
                let l = self.expr_local(base);
                Operand::Move(self.b.field(l, index))
            }
            Some(Res::Variant { variant, .. }) => {
                let variant = *variant;
                let ty = self.ty_of(e);
                Operand::Move(self.b.make_variant(ty, variant, vec![]))
            }
            Some(Res::Fn { item, type_args }) => self.fn_value(*item, type_args, e),
            Some(Res::Const(item)) => self.const_item(*item),
            _ => {
                self.fail("internal error: unresolved field access", e.span);
                Operand::unit()
            }
        }
    }

    fn index(&mut self, e: &'c Expr, base: &'c Expr, index: &'c Expr) -> Operand {
        match self.body.expr_ty(base.id) {
            Ty::Bytes => {
                let b = self.expr(base);
                let i = self.expr(index);
                self.b.at(e.span);
                Operand::Move(self.b.intrinsic_typed(Intrinsic::BytesIndex, vec![b, i], TypeId::INT))
            }
            t => {
                let map = matches!(t, Ty::Map(..));
                if self.parts.is_empty() {
                    if let Some(p) = self.try_place(e) {
                        self.b.at(e.span);
                        return Operand::Move(self.b.read(p));
                    }
                }
                let l = self.expr_local(base);
                let i = self.expr(index);
                let p = if map { Place::local(l).key(i) } else { Place::local(l).index(i) };
                self.b.at(e.span);
                Operand::Move(self.b.read(p))
            }
        }
    }

    fn struct_lit(&mut self, e: &'c Expr, fields: &'c [ast::FieldInit]) -> Operand {
        let c = self.st.c;
        let cty = self.cty(e.id);
        let Ty::Adt(id, args) = &cty else {
            self.fail("internal error: struct literal of a non-struct type", e.span);
            return Operand::unit();
        };
        let Some(sdef) = c.program.struct_def(*id) else {
            self.fail("internal error: struct literal of a non-struct type", e.span);
            return Operand::unit();
        };
        let mut vals: Vec<Option<Operand>> = vec![None; sdef.fields.len()];
        for (fi, f) in fields.iter().enumerate() {
            let Some(idx) = sdef.fields.iter().position(|d| d.name == f.name.name) else { continue };
            let v = match &f.value {
                Some(v) => self.expr(v),
                None => match self.body.shorthand.get(&(e.id, fi as u32)) {
                    Some(b) => Operand::Copy(self.locals[b]),
                    None => {
                        self.fail("internal error: shorthand field without a binding", f.span);
                        Operand::unit()
                    }
                },
            };
            vals[idx] = Some(v);
        }
        let mut ops = Vec::new();
        for (i, v) in vals.into_iter().enumerate() {
            match v {
                Some(v) => ops.push(v),
                None => {
                    let fd = &sdef.fields[i];
                    match &fd.default {
                        Some(d) => {
                            let fty = fd.ty.subst(args);
                            let op = self.const_value(d, &fty);
                            ops.push(op);
                        }
                        None => {
                            self.fail(format!("internal error: field `{}` has no value", fd.name), e.span);
                            ops.push(Operand::unit());
                        }
                    }
                }
            }
        }
        let ty = self.lower(&cty);
        self.b.at(e.span);
        let t = self.b.make_struct(ty, ops);
        if sdef.has_invariants && self.st.opts.check_requires {
            self.b.check_invariant(Place::local(t));
        }
        Operand::Move(t)
    }

    fn unary(&mut self, e: &'c Expr, op: UnaryOp, operand: &'c Expr) -> Operand {
        let t = self.cty(operand.id);
        match op {
            UnaryOp::Neg => {
                match &strip(operand).kind {
                    ExprKind::Int { value: Some(v) } if self.parts.is_empty() => {
                        return Operand::int((*v as i64).wrapping_neg());
                    }
                    ExprKind::Float { value } if self.parts.is_empty() => return Operand::float(-value),
                    _ => {}
                }
                let v = self.expr(operand);
                self.b.at(e.span);
                let u = if t == Ty::Float { UnOp::NegFloat } else { UnOp::NegInt };
                Operand::Move(self.b.unary(u, v))
            }
            UnaryOp::Not => {
                let v = self.expr(operand);
                self.b.at(e.span);
                let u = if t == Ty::Int { UnOp::BitNot } else { UnOp::Not };
                Operand::Move(self.b.unary(u, v))
            }
        }
    }

    /// The IR operator for `op` on operands of type `t`.
    pub fn bin_op(op: BinaryOp, t: &Ty) -> BinOp {
        let int = matches!(t, Ty::Int);
        let float = matches!(t, Ty::Float);
        match op {
            BinaryOp::Add => match t {
                Ty::Float => BinOp::AddFloat,
                Ty::String => BinOp::ConcatStr,
                Ty::List(_) => BinOp::ConcatList,
                Ty::Bytes => BinOp::ConcatBytes,
                _ => BinOp::AddInt,
            },
            BinaryOp::Sub => if float { BinOp::SubFloat } else { BinOp::SubInt },
            BinaryOp::Mul => if float { BinOp::MulFloat } else { BinOp::MulInt },
            BinaryOp::Div => if float { BinOp::DivFloat } else { BinOp::DivInt },
            BinaryOp::Rem => if float { BinOp::RemFloat } else { BinOp::RemInt },
            BinaryOp::Shl => BinOp::Shl,
            BinaryOp::Shr => BinOp::Shr,
            BinaryOp::BitAnd => BinOp::BitAnd,
            BinaryOp::BitOr => BinOp::BitOr,
            BinaryOp::BitXor => BinOp::BitXor,
            BinaryOp::Eq => if int { BinOp::EqInt } else if float { BinOp::EqFloat } else { BinOp::Eq },
            BinaryOp::Ne => if int { BinOp::NeInt } else if float { BinOp::NeFloat } else { BinOp::Ne },
            BinaryOp::Lt => if int { BinOp::LtInt } else if float { BinOp::LtFloat } else { BinOp::Lt },
            BinaryOp::Le => if int { BinOp::LeInt } else if float { BinOp::LeFloat } else { BinOp::Le },
            BinaryOp::Gt => if int { BinOp::GtInt } else if float { BinOp::GtFloat } else { BinOp::Gt },
            BinaryOp::Ge => if int { BinOp::GeInt } else if float { BinOp::GeFloat } else { BinOp::Ge },
            BinaryOp::And | BinaryOp::Or => unreachable!("short-circuit operators are lowered to branches"),
        }
    }

    fn binary(&mut self, e: &'c Expr, op: BinaryOp, lhs: &'c Expr, rhs: &'c Expr) -> Operand {
        match op {
            BinaryOp::And | BinaryOp::Or => {
                let res = self.b.temp(TypeId::BOOL);
                let l = self.expr(lhs);
                self.b.copy(res, l);
                let (rhs_bb, join) = (self.b.new_block(), self.b.new_block());
                if op == BinaryOp::And {
                    self.b.branch(Operand::Copy(res), rhs_bb, join);
                } else {
                    self.b.branch(Operand::Copy(res), join, rhs_bb);
                }
                self.b.switch_to(rhs_bb);
                let r = self.expr(rhs);
                self.b.copy(res, r);
                self.b.goto(join);
                self.b.switch_to(join);
                Operand::Copy(res)
            }
            _ => {
                let mut t = self.cty(lhs.id);
                if matches!(t, Ty::Never | Ty::Error) {
                    t = self.cty(rhs.id);
                }
                let l = self.expr(lhs);
                let r = self.expr(rhs);
                self.b.at(e.span);
                let bop = Self::bin_op(op, &t);
                Operand::Move(self.b.binary(bop, l, r))
            }
        }
    }

    /// Jumps to `t` if the Bool expression `e` holds, else to `f` (short-circuiting
    /// `&&`, `||` and `!` without materializing Bools).
    pub fn branch_on(&mut self, e: &'c Expr, t: glass_ir::BlockId, f: glass_ir::BlockId) {
        if !self.parts.contains_key(&e.id) {
            match &e.kind {
                ExprKind::Paren(x) => return self.branch_on(x, t, f),
                ExprKind::Binary { op: BinaryOp::And, lhs, rhs } => {
                    let mid = self.b.new_block();
                    self.branch_on(lhs, mid, f);
                    self.b.switch_to(mid);
                    return self.branch_on(rhs, t, f);
                }
                ExprKind::Binary { op: BinaryOp::Or, lhs, rhs } => {
                    let mid = self.b.new_block();
                    self.branch_on(lhs, t, mid);
                    self.b.switch_to(mid);
                    return self.branch_on(rhs, t, f);
                }
                ExprKind::Unary { op: UnaryOp::Not, operand } if self.body.expr_ty(operand.id) == &Ty::Bool => {
                    return self.branch_on(operand, f, t);
                }
                _ => {}
            }
        }
        let v = self.expr(e);
        self.b.at(e.span);
        self.b.branch(v, t, f);
    }

    fn try_expr(&mut self, e: &'c Expr, inner: &'c Expr) -> Operand {
        let ty = self.ty_of(e);
        let ity = self.cty(inner.id);
        let v = self.expr_local(inner);
        let (ok, bad) = (self.b.new_block(), self.b.new_block());
        self.b.at(e.span);
        let is_result = matches!(ity, Ty::Result(..));
        let rt = self.ret_ty;
        let fits = if is_result { self.b.module.types.is_result(rt) } else { self.b.module.types.is_option(rt) };
        if !fits {
            self.fail("`?` isn't supported here (inside `spawn`)", e.span);
            return Operand::unit();
        }
        if is_result {
            self.b.switch(Operand::Copy(v), vec![(RESULT_OK, ok), (RESULT_ERR, bad)], None);
            self.b.switch_to(bad);
            let err = self.b.variant_field(v, RESULT_ERR, 0);
            let r = self.b.make_variant(rt, RESULT_ERR, vec![Operand::Move(err)]);
            self.emit_return(Operand::Move(r));
            self.b.switch_to(ok);
            if ty == TypeId::UNIT {
                Operand::unit()
            } else {
                Operand::Move(self.b.variant_field(v, RESULT_OK, 0))
            }
        } else {
            self.b.switch(Operand::Copy(v), vec![(OPTION_SOME, ok), (OPTION_NONE, bad)], None);
            self.b.switch_to(bad);
            let r = self.b.make_variant(rt, OPTION_NONE, vec![]);
            self.emit_return(Operand::Move(r));
            self.b.switch_to(ok);
            if ty == TypeId::UNIT {
                Operand::unit()
            } else {
                Operand::Move(self.b.variant_field(v, OPTION_SOME, 0))
            }
        }
    }

    fn if_expr(&mut self, e: &'c Expr, cond: &'c Expr, then_block: &'c Block, else_branch: Option<&'c Expr>) -> Operand {
        let ty = self.ty_of(e);
        let res = (ty != TypeId::UNIT).then(|| self.b.temp(ty));
        let (tb, eb, join) = (self.b.new_block(), self.b.new_block(), self.b.new_block());
        self.branch_on(cond, tb, eb);
        self.b.switch_to(tb);
        let v = self.block(then_block, ty);
        if let Some(r) = res {
            self.b.copy(r, v);
        }
        self.b.goto(join);
        self.b.switch_to(eb);
        if let Some(x) = else_branch {
            let v = self.expr(x);
            if let Some(r) = res {
                self.b.copy(r, v);
            }
        }
        self.b.goto(join);
        self.b.switch_to(join);
        match res {
            Some(r) => Operand::Move(r),
            None => Operand::unit(),
        }
    }

    fn match_expr(&mut self, e: &'c Expr, scrutinee: &'c Expr, arms: &'c [ast::MatchArm]) -> Operand {
        let ty = self.ty_of(e);
        let res = (ty != TypeId::UNIT).then(|| self.b.temp(ty));
        let s = self.expr_local(scrutinee);
        let join = self.b.new_block();
        for arm in arms {
            let next = self.b.new_block();
            self.test_pat(&arm.pat, s, next);
            if let Some(g) = &arm.guard {
                let ok = self.b.new_block();
                self.branch_on(g, ok, next);
                self.b.switch_to(ok);
            }
            let v = self.expr(&arm.body);
            if let Some(r) = res {
                self.b.copy(r, v);
            }
            self.b.goto(join);
            self.b.switch_to(next);
        }
        self.b.at(e.span);
        self.b.unreachable();
        self.b.switch_to(join);
        match res {
            Some(r) => Operand::Move(r),
            None => Operand::unit(),
        }
    }

    fn while_expr(&mut self, cond: &'c Expr, body: &'c Block) -> Operand {
        let (head, bodyb, exit) = (self.b.new_block(), self.b.new_block(), self.b.new_block());
        self.b.goto(head);
        self.b.switch_to(head);
        self.branch_on(cond, bodyb, exit);
        self.b.switch_to(bodyb);
        self.loops.push(LoopCx { brk: exit, cont: head, scopes: self.scopes.len() });
        self.block(body, TypeId::UNIT);
        self.loops.pop();
        self.b.goto(head);
        self.b.switch_to(exit);
        Operand::unit()
    }

    fn for_expr(&mut self, pat: &'c Pat, iter: &'c Expr, body: &'c Block) -> Operand {
        let (head, bodyb, latch, exit) = (self.b.new_block(), self.b.new_block(), self.b.new_block(), self.b.new_block());
        let ity = self.cty(iter.id);
        match ity {
            Ty::Range => {
                // (start, end, inclusive): a literal range keeps `inclusive` static.
                let (start, end, incl): (Operand, Local, Result<bool, Local>) = match &strip(iter).kind {
                    ExprKind::Range { start, end, inclusive } => {
                        let s = self.expr(start);
                        let en = self.expr(end);
                        let en = self.local_of(en, TypeId::INT);
                        (s, en, Ok(*inclusive))
                    }
                    _ => {
                        let r = self.expr_local(iter);
                        let s = self.b.field(r, 0);
                        let en = self.b.field(r, 1);
                        let inc = self.b.field(r, 2);
                        (Operand::Move(s), en, Err(inc))
                    }
                };
                let i = self.b.local(TypeId::INT, "i");
                self.b.copy(i, start);
                self.b.goto(head);
                self.b.switch_to(head);
                self.b.at(iter.span);
                match incl {
                    Ok(false) => {
                        let c = self.b.binary(BinOp::LtInt, i, end);
                        self.b.branch(Operand::Move(c), bodyb, exit);
                    }
                    Ok(true) => {
                        let c = self.b.binary(BinOp::LeInt, i, end);
                        self.b.branch(Operand::Move(c), bodyb, exit);
                    }
                    Err(flag) => {
                        let (chk, chk2) = (self.b.new_block(), self.b.new_block());
                        let c = self.b.binary(BinOp::LtInt, i, end);
                        self.b.branch(Operand::Move(c), bodyb, chk);
                        self.b.switch_to(chk);
                        let c2 = self.b.binary(BinOp::EqInt, i, end);
                        self.b.branch(Operand::Move(c2), chk2, exit);
                        self.b.switch_to(chk2);
                        self.b.branch(Operand::Copy(flag), bodyb, exit);
                    }
                }
                self.b.switch_to(bodyb);
                self.bind_loop_var(pat, i);
                self.loops.push(LoopCx { brk: exit, cont: latch, scopes: self.scopes.len() });
                self.block(body, TypeId::UNIT);
                self.loops.pop();
                self.b.goto(latch);
                self.b.switch_to(latch);
                self.b.at(iter.span);
                if incl != Ok(false) {
                    let inc = self.b.new_block();
                    let eq = self.b.binary(BinOp::EqInt, i, end);
                    self.b.branch(Operand::Move(eq), exit, inc);
                    self.b.switch_to(inc);
                }
                self.b.assign(i, Rvalue::Binary(BinOp::AddInt, Operand::Copy(i), Operand::int(1)));
                self.b.goto(head);
            }
            _ => {
                let set = matches!(ity, Ty::Set(_));
                let ty = self.ty_of(iter);
                let src = self.expr(iter);
                let mut l = self.local_of(src, ty);
                if set {
                    let elem = match &ity {
                        Ty::Set(t) => (**t).clone(),
                        _ => Ty::Error,
                    };
                    let et = self.lower(&elem);
                    let lt = self.b.module.types.list(et);
                    l = self.b.intrinsic_typed(Intrinsic::SetToList, vec![Operand::Copy(l)], lt);
                }
                let len = self.b.intrinsic_typed(Intrinsic::ListLen, vec![Operand::Copy(l)], TypeId::INT);
                let idx = self.b.local(TypeId::INT, "idx");
                self.b.copy(idx, Operand::int(0));
                self.b.goto(head);
                self.b.switch_to(head);
                let c = self.b.binary(BinOp::LtInt, idx, len);
                self.b.branch(Operand::Move(c), bodyb, exit);
                self.b.switch_to(bodyb);
                let x = self.b.read(Place::local(l).index(Operand::Copy(idx)));
                self.bind_loop_var(pat, x);
                self.loops.push(LoopCx { brk: exit, cont: latch, scopes: self.scopes.len() });
                self.block(body, TypeId::UNIT);
                self.loops.pop();
                self.b.goto(latch);
                self.b.switch_to(latch);
                self.b.assign(idx, Rvalue::Binary(BinOp::AddInt, Operand::Copy(idx), Operand::int(1)));
                self.b.goto(head);
            }
        }
        self.b.switch_to(exit);
        Operand::unit()
    }

    /// Binds a loop pattern to the current element (a plain name reuses the local).
    fn bind_loop_var(&mut self, pat: &'c Pat, v: Local) {
        if let ast::PatKind::Binding(_) = &pat.kind {
            if let Some(glass_check::PatRes::Binding(b)) = self.body.pat_res.get(&pat.id) {
                self.locals.insert(*b, v);
                return;
            }
        }
        self.bind_irrefutable(pat, Operand::Copy(v), false);
    }

    fn lambda(&mut self, e: &'c Expr) -> Operand {
        let Some(info) = self.body.lambdas.get(&e.id) else {
            self.fail("internal error: lambda without type information", e.span);
            return Operand::unit();
        };
        let ft = match Ty::Fn(Box::new(info.ty.clone())).subst(&self.subst) {
            Ty::Fn(ft) => ft,
            _ => unreachable!(),
        };
        let mut params = Vec::new();
        for (b, t) in info.params.iter().zip(&ft.params) {
            let name = self.body.binding(*b).name.clone();
            let t = self.lower(t);
            params.push((name, t));
        }
        let ret = self.lower(&ft.ret);
        let ExprKind::Lambda { body: lbody, .. } = &e.kind else { unreachable!() };
        let scope_capture = !self.scopes.is_empty() && contains_spawn(lbody);
        self.closure_for(e, info.captures.clone(), params, ret, scope_capture, false, "lambda")
    }

    /// Declares a lambda-like function over `captures` and returns its closure value.
    #[allow(clippy::too_many_arguments)]
    fn closure_for(
        &mut self,
        e: &'c Expr,
        captures: Vec<glass_check::BindingId>,
        params: Vec<(String, TypeId)>,
        ret: TypeId,
        scope_capture: bool,
        spawn: bool,
        kind: &str,
    ) -> Operand {
        let mut caps = Vec::new();
        let mut ops = Vec::new();
        for b in &captures {
            let bd = self.body.binding(*b);
            let (name, ty) = (bd.name.clone(), bd.ty.clone());
            let t = self.lower(&ty);
            caps.push((name.clone(), t));
            match self.locals.get(b) {
                Some(l) => ops.push(Operand::Copy(*l)),
                None => {
                    self.fail(format!("internal error: captured binding `{name}` has no local"), e.span);
                    ops.push(Operand::unit());
                }
            }
        }
        if scope_capture {
            let s = *self.scopes.last().expect("a scope");
            caps.push(("<scope>".into(), TypeId::SCOPE));
            ops.push(Operand::Copy(s));
        }
        let name = self.next_name(kind);
        let file = self.st.file_of(self.b.module, self.module);
        let span = e.span;
        let f = self.b.module.declare(FnSig::new(name, params, ret).captures(caps).at(file, span));
        self.st.queue.push_back(Job::Lambda(Box::new(LambdaJob {
            item: self.item,
            subst: self.subst.clone(),
            expr: e,
            spawn,
            func: f,
            captures,
            scope_capture,
            root: self.root.clone(),
        })));
        self.b.at(e.span);
        Operand::Move(self.b.closure(f, ops))
    }

    fn spawn(&mut self, e: &'c Expr, inner: &'c Expr) -> Operand {
        let Some(&scope) = self.scopes.last() else {
            self.fail("`spawn` outside a `scope`", e.span);
            return Operand::unit();
        };
        let free: Vec<_> = free_bindings(self.body, inner).into_iter().filter(|b| self.locals.contains_key(b)).collect();
        let ret = self.ty_of(inner);
        let nested = contains_spawn(inner);
        let clo = self.closure_for(inner, free, Vec::new(), ret, nested, true, "spawn");
        self.b.at(e.span);
        Operand::Move(self.b.spawn(scope, clo))
    }

    // ---- blocks and statements ----

    /// Lowers a function's or lambda's value `e` and returns it. An `if`, `match` or block
    /// in tail position returns from each branch, with no join block or result copy.
    pub fn tail(&mut self, e: &'c Expr) {
        let ty = self.ty_of(e);
        if ty != self.ret_ty && self.ret_ty != TypeId::UNIT {
            let v = self.expr(e);
            self.emit_return(v);
            return;
        }
        match &e.kind {
            ExprKind::Paren(x) => self.tail(x),
            ExprKind::If { cond, then_block, else_branch } => {
                let (tb, eb) = (self.b.new_block(), self.b.new_block());
                self.branch_on(cond, tb, eb);
                self.b.switch_to(tb);
                self.tail_block(then_block, ty);
                self.b.switch_to(eb);
                match else_branch {
                    Some(x) => self.tail(x),
                    None => self.emit_return(Operand::unit()),
                }
            }
            ExprKind::Match { scrutinee, arms, .. } => {
                let s = self.expr_local(scrutinee);
                for arm in arms {
                    let next = self.b.new_block();
                    self.test_pat(&arm.pat, s, next);
                    if let Some(g) = &arm.guard {
                        let ok = self.b.new_block();
                        self.branch_on(g, ok, next);
                        self.b.switch_to(ok);
                    }
                    self.tail(&arm.body);
                    self.b.switch_to(next);
                }
                self.b.at(e.span);
                self.b.unreachable();
            }
            ExprKind::Block(b) => self.tail_block(b, ty),
            _ => {
                let v = self.expr(e);
                self.emit_return(v);
            }
        }
    }

    /// [`Self::tail`] for a block of type `ty`.
    pub fn tail_block(&mut self, blk: &'c Block, ty: TypeId) {
        let tail_expr = match blk.stmts.last().map(|s| &s.kind) {
            Some(StmtKind::Expr(e)) if ty == self.ret_ty || self.ret_ty == TypeId::UNIT => Some(e),
            _ => None,
        };
        let Some(last) = tail_expr else {
            let v = self.block(blk, ty);
            self.emit_return(v);
            return;
        };
        for s in &blk.stmts[..blk.stmts.len() - 1] {
            self.stmt(s);
        }
        self.tail(last);
    }

    /// A statement whose value, if any, is dropped.
    fn stmt(&mut self, s: &'c ast::Stmt) {
        match &s.kind {
            StmtKind::Expr(e) => {
                self.expr(e);
            }
            StmtKind::Let { is_var, pat, value, .. } => {
                let v = self.expr(value);
                self.bind_irrefutable(pat, v, *is_var);
            }
            StmtKind::Assign { target, op, value } => self.assign(s.span, target, *op, value),
        }
    }

    /// A block; its value (of type `ty`) is the tail expression's, if `ty` isn't `()`.
    pub fn block(&mut self, blk: &'c Block, ty: TypeId) -> Operand {
        let n = blk.stmts.len();
        let mut last = Operand::unit();
        for (i, s) in blk.stmts.iter().enumerate() {
            match &s.kind {
                StmtKind::Expr(e) if i + 1 == n && ty != TypeId::UNIT => last = self.expr(e),
                _ => self.stmt(s),
            }
        }
        if ty == TypeId::UNIT {
            return Operand::unit();
        }
        // A block ending in a statement has no value: only possible when it diverged.
        if !matches!(blk.stmts.last().map(|s| &s.kind), Some(StmtKind::Expr(_))) {
            return self.dummy(ty);
        }
        last
    }

    fn assign(&mut self, span: Span, target: &'c Expr, op: AssignOp, value: &'c Expr) {
        let bop = op.binary();
        // A plain local.
        if let ExprKind::Name(_) | ExprKind::SelfValue = &strip(target).kind {
            if let Some(Res::Local(b)) = self.body.res.get(&strip(target).id) {
                let l = self.binding_local(*b);
                let v = self.expr(value);
                self.b.at(span);
                match bop {
                    None => self.b.copy(l, v),
                    Some(bop) => {
                        let t = self.cty(target.id);
                        let irop = Self::bin_op(bop, &t);
                        if matches!(irop, BinOp::ConcatStr | BinOp::ConcatList | BinOp::ConcatBytes) {
                            self.b.modify(Place::local(l), irop, v);
                        } else {
                            self.b.assign(l, Rvalue::Binary(irop, Operand::Copy(l), v));
                        }
                    }
                }
                return;
            }
        }
        if let ExprKind::Index { base, index } = &strip(target).kind {
            if self.is_bytes(base.id) {
                self.assign_byte(span, target, base, index, bop, value);
                return;
            }
        }
        let Some(place) = self.try_place(target) else {
            self.fail("assigning to this place isn't supported", target.span);
            return;
        };
        let v = self.expr(value);
        self.b.at(span);
        match bop {
            None => self.b.store(place.clone(), v),
            Some(bop) => {
                let t = self.cty(target.id);
                self.b.modify(place.clone(), Self::bin_op(bop, &t), v);
            }
        }
        self.after_write(target, &place);
    }
}

impl<'a, 'c, 'm> FnCx<'a, 'c, 'm> {
    /// Whether expression `id` has type `Bytes`.
    fn is_bytes(&self, id: glass_syntax::ast::ExprId) -> bool {
        matches!(self.cty(id), Ty::Bytes)
    }

    /// `b[i] = v` and `b[i] op= v` on `Bytes`: a `Bytes.set` call on the place `b`.
    /// A byte isn't a stored `Int`, so a Bytes element isn't a place.
    fn assign_byte(&mut self, span: Span, target: &'c Expr, base: &'c Expr, index: &'c Expr, bop: Option<BinaryOp>, value: &'c Expr) {
        let Some(place) = self.try_place(base) else {
            self.fail("internal error: a Bytes element assignment without a place", base.span);
            return;
        };
        let i = self.expr(index);
        let i = self.b.value(TypeId::INT, Rvalue::Use(i));
        let mut v = self.expr(value);
        if let Some(bop) = bop {
            let t = self.cty(target.id);
            let irop = Self::bin_op(bop, &t);
            self.b.at(span);
            let bytes = self.b.read(place.clone());
            let cur = self.b.value(TypeId::INT, Rvalue::Intrinsic(Intrinsic::BytesIndex, vec![Operand::Copy(bytes), Operand::Copy(i)]));
            let new = self.b.value(TypeId::INT, Rvalue::Binary(irop, Operand::Copy(cur), v));
            v = Operand::Copy(new);
        }
        self.b.at(span);
        let _ = self.b.call_mut(place.clone(), glass_ir::MutCallee::Intrinsic(Intrinsic::BytesSet), vec![Operand::Copy(i), v]);
        self.after_write(base, &place);
    }
}
