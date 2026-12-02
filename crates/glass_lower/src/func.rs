//! The per-function lowering context and the builders for each kind of body.

use crate::State;
use glass_check::{BindingId, Body, ItemId, ItemKind, ModId, Ty};
use glass_diag::Span;
use glass_ir::{
    BlockId, CheckKind, FnBuilder, FuncId, Intrinsic, Local, Module, Operand, PanicKind, Place, Rvalue, Terminator, TypeId,
};
use glass_syntax::ast::{self, Expr, ExprId, ExprKind};
use glass_syntax::visit::{self, Visitor};
use rustc_hash::{FxHashMap, FxHashSet};

/// A lambda or `spawn` body to build.
pub(crate) struct LambdaJob<'c> {
    pub item: ItemId,
    pub subst: Vec<Ty>,
    /// The `Lambda` expression, or the spawned expression.
    pub expr: &'c Expr,
    pub spawn: bool,
    pub func: FuncId,
    pub captures: Vec<BindingId>,
    /// The innermost `scope` handle is passed as the last capture.
    pub scope_capture: bool,
    /// The name lambdas inside are numbered under.
    pub root: String,
}

#[derive(Clone, Copy)]
pub(crate) struct LoopCx {
    pub brk: BlockId,
    pub cont: BlockId,
    /// `scopes.len()` when the loop started: scopes above it are cancelled by `break`.
    pub scopes: usize,
}

/// Lowering state for one IR function.
pub(crate) struct FnCx<'a, 'c, 'm> {
    pub st: &'a mut State<'c>,
    pub b: FnBuilder<'m>,
    pub body: &'c Body,
    pub module: ModId,
    pub item: ItemId,
    /// Concrete type arguments of the instance being built.
    pub subst: Vec<Ty>,
    pub locals: FxHashMap<BindingId, Local>,
    /// Locals of `var` bindings (and a `var self` receiver).
    pub mutable: FxHashSet<Local>,
    pub root: String,
    pub ret_ty: TypeId,
    /// The shared exit block and its return-value local (functions with `ensures` or a
    /// receiver invariant to check).
    pub exit: Option<(BlockId, Local)>,
    pub loops: Vec<LoopCx>,
    /// Active `scope` handles, innermost last.
    pub scopes: Vec<Local>,
    /// Scopes before this index belong to an enclosing function (a captured handle).
    pub own_scopes: usize,
    pub olds: FxHashMap<ExprId, Local>,
    pub result: Option<Local>,
    /// Power-assert: subexpressions whose values are recorded.
    pub parts: FxHashMap<ExprId, Local>,
    /// `self` in a `var self` method whose struct has invariants (checked at exit).
    pub self_local: Option<Local>,
}

impl<'a, 'c, 'm> FnCx<'a, 'c, 'm> {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        st: &'a mut State<'c>,
        b: FnBuilder<'m>,
        body: &'c Body,
        module: ModId,
        item: ItemId,
        subst: Vec<Ty>,
        root: String,
        ret_ty: TypeId,
    ) -> Self {
        FnCx {
            st,
            b,
            body,
            module,
            item,
            subst,
            locals: FxHashMap::default(),
            mutable: FxHashSet::default(),
            root,
            ret_ty,
            exit: None,
            loops: Vec::new(),
            scopes: Vec::new(),
            own_scopes: 0,
            olds: FxHashMap::default(),
            result: None,
            parts: FxHashMap::default(),
            self_local: None,
        }
    }

    // ---- helpers ----

    pub fn src(&self, span: Span) -> &'c str {
        let c: &'c glass_check::Checked = self.st.c;
        c.program.module(self.module).file.slice(span)
    }

    pub fn fail(&mut self, msg: impl Into<String>, span: Span) {
        self.st.fail(msg, Some(self.module), span);
    }

    /// The concrete checker type of an expression.
    pub fn cty(&self, id: ExprId) -> Ty {
        self.body.expr_ty(id).subst(&self.subst)
    }

    pub fn lower(&mut self, t: &Ty) -> TypeId {
        let t = t.subst(&self.subst);
        self.st.lower_ty(self.b.module, &t)
    }

    /// The IR type of an expression.
    pub fn ty_of(&mut self, e: &Expr) -> TypeId {
        let t = self.body.expr_ty(e.id).clone();
        self.lower(&t)
    }

    /// Starts a fresh (unreachable) block after a terminator.
    pub fn diverge(&mut self) {
        let bb = self.b.new_block();
        self.b.switch_to(bb);
    }

    /// A placeholder value in unreachable code.
    pub fn dummy(&mut self, ty: TypeId) -> Operand {
        if ty == TypeId::UNIT {
            return Operand::unit();
        }
        Operand::Copy(self.b.temp(ty))
    }

    /// A local holding `op` that stays valid (and unchanged) while it is used.
    pub fn local_of(&mut self, op: Operand, ty: TypeId) -> Local {
        match op {
            Operand::Move(l) => l,
            Operand::Copy(l) if !self.mutable.contains(&l) => l,
            other => {
                let ty = match &other {
                    Operand::Copy(l) => self.b.local_type(*l),
                    _ => ty,
                };
                let t = self.b.temp(ty);
                self.b.copy(t, other);
                t
            }
        }
    }

    pub fn expr_local(&mut self, e: &'c Expr) -> Local {
        let op = self.expr(e);
        let ty = self.ty_of(e);
        self.local_of(op, ty)
    }

    /// The local of a binding, created on first use.
    pub fn binding_local(&mut self, b: BindingId) -> Local {
        if let Some(l) = self.locals.get(&b) {
            return *l;
        }
        let bd = self.body.binding(b);
        let ty = bd.ty.clone();
        let t = self.lower(&ty);
        let l = self.b.local(t, &bd.name);
        if bd.is_var {
            self.mutable.insert(l);
        }
        self.locals.insert(b, l);
        l
    }

    /// The next lambda name under this function: `main.<lambda#2>`.
    pub fn next_name(&mut self, kind: &str) -> String {
        let n = self.st.lambda_names.entry(self.root.clone()).or_insert(0);
        *n += 1;
        format!("{}.<{kind}#{n}>", self.root)
    }

    /// Ends every scope from index `from` up (an early exit cancels their tasks).
    pub fn cancel_scopes(&mut self, from: usize) {
        let scopes: Vec<Local> = self.scopes[from.min(self.scopes.len())..].to_vec();
        for s in scopes.into_iter().rev() {
            self.b.scope_exit(s, true);
        }
    }

    /// `return value` from the current function (through the exit block, if any).
    pub fn emit_return(&mut self, value: Operand) {
        self.cancel_scopes(self.own_scopes);
        let value = if self.ret_ty == TypeId::UNIT { Operand::unit() } else { value };
        match self.exit {
            Some((bb, v)) => {
                self.b.copy(v, value);
                self.b.goto(bb);
            }
            None => self.b.ret(value),
        }
    }

    /// Erases unreachable blocks (dead code after `return`, `break`, `panic`, ...) and marks
    /// the body built.
    pub fn finish(mut self) {
        if !self.b.is_terminated() {
            self.b.unreachable();
        }
        let fid = self.b.func_id();
        let f = self.b.module.func_mut(fid);
        let n = f.blocks.len();
        let mut seen = vec![false; n];
        let mut stack = vec![0usize];
        while let Some(i) = stack.pop() {
            if i >= n || seen[i] {
                continue;
            }
            seen[i] = true;
            match &f.blocks[i].term {
                Terminator::Goto(t) => stack.push(t.index()),
                Terminator::Branch { then_bb, else_bb, .. } => {
                    stack.push(then_bb.index());
                    stack.push(else_bb.index());
                }
                Terminator::Switch { cases, default, .. } => {
                    stack.extend(cases.iter().map(|c| c.1.index()));
                    stack.extend(default.iter().map(|d| d.index()));
                }
                Terminator::SwitchInt { cases, default, .. } => {
                    stack.extend(cases.iter().map(|c| c.1.index()));
                    stack.push(default.index());
                }
                _ => {}
            }
        }
        for (i, blk) in f.blocks.iter_mut().enumerate() {
            if !seen[i] {
                blk.insts.clear();
                blk.term = Terminator::Unreachable;
            } else if matches!(blk.term, Terminator::Missing) {
                blk.term = Terminator::Unreachable;
            }
        }
        self.b.finish();
    }
}

/// `old(e)` expressions in `ensures` clauses.
struct Olds<'c> {
    found: Vec<&'c Expr>,
}

impl<'c> Olds<'c> {
    fn visit(&mut self, e: &'c Expr) {
        if let ExprKind::Old(_) = &e.kind {
            self.found.push(e);
            return;
        }
        let mut sub = Vec::new();
        children(e, &mut sub);
        for x in sub {
            self.visit(x);
        }
    }
}

/// The direct subexpressions of `e` (not inside blocks' statements' patterns).
pub(crate) fn children<'c>(e: &'c Expr, out: &mut Vec<&'c Expr>) {
    struct C<'c, 'o> {
        out: &'o mut Vec<&'c Expr>,
    }
    // A shallow walk: collect the first level of expressions only.
    impl<'c> C<'c, '_> {
        fn push(&mut self, e: &'c Expr) {
            self.out.push(e);
        }
    }
    let mut c = C { out };
    match &e.kind {
        ExprKind::Str(s) => {
            for p in &s.parts {
                if let ast::StrPart::Interp(x) = p {
                    c.push(x);
                }
            }
        }
        ExprKind::Old(x) | ExprKind::Paren(x) | ExprKind::Try(x) | ExprKind::Spawn(x) => c.push(x),
        ExprKind::Tuple(xs) | ExprKind::List(xs) => xs.iter().for_each(|x| c.push(x)),
        ExprKind::Map(es) => es.iter().for_each(|en| {
            c.push(&en.key);
            c.push(&en.value);
        }),
        ExprKind::StructLit { fields, .. } => fields.iter().filter_map(|f| f.value.as_ref()).for_each(|x| c.push(x)),
        ExprKind::Field { base, .. } | ExprKind::TupleField { base, .. } => c.push(base),
        ExprKind::Index { base, index } => {
            c.push(base);
            c.push(index);
        }
        ExprKind::Call { callee, args, .. } => {
            c.push(callee);
            args.iter().for_each(|a| c.push(&a.value));
        }
        ExprKind::MethodCall { receiver, args, .. } => {
            c.push(receiver);
            args.iter().for_each(|a| c.push(&a.value));
        }
        ExprKind::Unary { operand, .. } => c.push(operand),
        ExprKind::Binary { lhs, rhs, .. } => {
            c.push(lhs);
            c.push(rhs);
        }
        ExprKind::Range { start, end, .. } => {
            c.push(start);
            c.push(end);
        }
        ExprKind::If { cond, then_block, else_branch } => {
            c.push(cond);
            block_exprs(then_block, c.out);
            if let Some(x) = else_branch {
                c.push(x);
            }
        }
        ExprKind::Match { scrutinee, arms, .. } => {
            c.push(scrutinee);
            for a in arms {
                if let Some(g) = &a.guard {
                    c.push(g);
                }
                c.push(&a.body);
            }
        }
        ExprKind::Block(b) | ExprKind::Scope(b) => block_exprs(b, c.out),
        ExprKind::Lambda { body, .. } => c.push(body),
        ExprKind::For { iter, body, .. } => {
            c.push(iter);
            block_exprs(body, c.out);
        }
        ExprKind::While { cond, body } => {
            c.push(cond);
            block_exprs(body, c.out);
        }
        ExprKind::Return(Some(x)) => c.push(x),
        _ => {}
    }
}

fn block_exprs<'c>(b: &'c ast::Block, out: &mut Vec<&'c Expr>) {
    for s in &b.stmts {
        match &s.kind {
            ast::StmtKind::Expr(e) => out.push(e),
            ast::StmtKind::Let { value, .. } => out.push(value),
            ast::StmtKind::Assign { target, value, .. } => {
                out.push(target);
                out.push(value);
            }
        }
    }
}

/// Whether `e` spawns outside a nested `scope` (so a lambda around it needs the handle).
pub(crate) fn contains_spawn(e: &Expr) -> bool {
    struct S(bool);
    impl Visitor for S {
        fn visit_expr(&mut self, e: &Expr) {
            match &e.kind {
                ExprKind::Spawn(_) => self.0 = true,
                ExprKind::Scope(_) => {}
                _ => visit::walk_expr(self, e),
            }
        }
    }
    let mut s = S(false);
    s.visit_expr(e);
    s.0
}

/// Bindings `e` mentions that are declared outside it, in first-use order.
pub(crate) fn free_bindings(body: &Body, e: &Expr) -> Vec<BindingId> {
    struct F<'b> {
        body: &'b Body,
        used: Vec<BindingId>,
        declared: FxHashSet<BindingId>,
    }
    impl Visitor for F<'_> {
        fn visit_expr(&mut self, e: &Expr) {
            if let Some(glass_check::Res::Local(b)) = self.body.res.get(&e.id) {
                if !self.used.contains(b) {
                    self.used.push(*b);
                }
            }
            if let ExprKind::StructLit { fields, .. } = &e.kind {
                for (i, _) in fields.iter().enumerate() {
                    if let Some(b) = self.body.shorthand.get(&(e.id, i as u32)) {
                        if !self.used.contains(b) {
                            self.used.push(*b);
                        }
                    }
                }
            }
            if let Some(l) = self.body.lambdas.get(&e.id) {
                self.declared.extend(l.params.iter().copied());
            }
            visit::walk_expr(self, e);
        }
        fn visit_pat(&mut self, p: &ast::Pat) {
            if let Some(glass_check::PatRes::Binding(b)) = self.body.pat_res.get(&p.id) {
                self.declared.insert(*b);
            }
            visit::walk_pat(self, p);
        }
    }
    let mut f = F { body, used: Vec::new(), declared: FxHashSet::default() };
    f.visit_expr(e);
    f.used.into_iter().filter(|b| !f.declared.contains(b)).collect()
}

// ---------------------------------------------------------------------------
// Body builders
// ---------------------------------------------------------------------------

/// A user function or method instance.
pub(crate) fn build_fn(st: &mut State, m: &mut Module, item: ItemId, subst: &[Ty], func: FuncId) {
    let c = st.c;
    let prog = &c.program;
    let it = prog.item(item);
    let (Some(body), Some(decl), Some(sig)) = (c.body(item), prog.fn_ast(item), prog.fn_sig(item)) else {
        st.fail(format!("internal error: `{}` has no body", it.qualified), Some(it.module), it.name_span);
        return;
    };
    let Some(block) = decl.body.as_ref() else {
        st.fail(format!("internal error: `{}` has no body", it.qualified), Some(it.module), it.name_span);
        return;
    };
    let ret_ty = m.func(func).ret;
    let var_self = sig.self_param == Some(true);
    let check_ens = st.opts.check_ensures && !decl.ensures.is_empty();
    let self_inv = var_self
        && st.opts.check_requires
        && match sig.owner {
            Some(glass_check::Owner::Adt(id)) => prog.struct_def(id).is_some_and(|s| s.has_invariants),
            _ => false,
        };
    let root = st.item_name(item);
    let mut cx = FnCx::new(st, m.build(func), body, it.module, item, subst.to_vec(), root, ret_ty);
    for (i, b) in body.params.iter().enumerate() {
        let l = cx.b.param(i);
        cx.locals.insert(*b, l);
    }
    if var_self {
        cx.mutable.insert(Local(0));
    }
    // requires: checked on entry; the VM blames the caller.
    let requires: &[_] = if cx.st.opts.check_requires { &decl.requires } else { &[] };
    for clause in requires {
        let v = cx.expr(clause);
        cx.b.at(clause.span);
        let text = cx.src(clause.span).to_string();
        cx.b.check(v, CheckKind::Requires { clause: text });
    }
    // old(...) values, saved on entry.
    if check_ens {
        let mut olds = Olds { found: Vec::new() };
        for e in &decl.ensures {
            olds.visit(e);
        }
        for o in olds.found {
            let ExprKind::Old(inner) = &o.kind else { continue };
            let v = cx.expr(inner);
            let ty = cx.ty_of(inner);
            let l = cx.b.local(ty, "old");
            cx.b.copy(l, v);
            cx.olds.insert(o.id, l);
        }
    }
    if check_ens || self_inv {
        let bb = cx.b.new_block();
        let v = cx.b.temp(ret_ty);
        cx.exit = Some((bb, v));
    }
    if self_inv {
        cx.self_local = Some(Local(0));
    }
    let end = Span::new((block.span.end as usize).saturating_sub(1), block.span.end as usize);
    cx.tail_block(block, ret_ty);
    if let Some((bb, v)) = cx.exit {
        cx.b.switch_to(bb);
        if self_inv {
            cx.b.at(end);
            cx.b.check_invariant(Place::local(Local(0)));
        }
        if check_ens {
            cx.result = Some(v);
            for clause in &decl.ensures {
                let ok = cx.expr(clause);
                cx.b.at(clause.span);
                let text = cx.src(clause.span).to_string();
                cx.b.check(ok, CheckKind::Ensures { clause: text });
            }
        }
        cx.b.at(end);
        cx.b.ret(Operand::Copy(v));
    }
    cx.finish();
}

/// A lambda or a `spawn` body.
pub(crate) fn build_lambda<'c>(st: &mut State<'c>, m: &mut Module, job: LambdaJob<'c>) {
    let c = st.c;
    let it = c.program.item(job.item);
    let Some(body) = c.body(job.item) else { return };
    let ret_ty = m.func(job.func).ret;
    let mut cx = FnCx::new(st, m.build(job.func), body, it.module, job.item, job.subst, job.root, ret_ty);
    let inner = if job.spawn {
        job.expr
    } else {
        let info = &body.lambdas[&job.expr.id];
        for (i, b) in info.params.iter().enumerate() {
            let l = cx.b.param(i);
            cx.locals.insert(*b, l);
        }
        match &job.expr.kind {
            ExprKind::Lambda { body, .. } => &**body,
            _ => job.expr,
        }
    };
    for (i, b) in job.captures.iter().enumerate() {
        let l = cx.b.capture(i);
        cx.locals.insert(*b, l);
    }
    if job.scope_capture {
        let s = cx.b.capture(job.captures.len());
        cx.scopes.push(s);
        cx.own_scopes = 1;
    }
    cx.tail(inner);
    cx.finish();
}

/// One invariant clause: `fn(self: T) -> Bool` with the fields bound by name.
pub(crate) fn build_invariant(st: &mut State, m: &mut Module, item: ItemId, subst: &[Ty], clause: usize, func: FuncId) {
    let c = st.c;
    let prog = &c.program;
    let it = prog.item(item);
    let Some(body) = c.body(item) else { return };
    let Some(node) = prog.item_ast(item) else { return };
    let ast::ItemKind::Struct(sd) = &node.kind else { return };
    let mut cx = FnCx::new(st, m.build(func), body, it.module, item, subst.to_vec(), st_name(prog, item), TypeId::BOOL);
    let me = cx.b.param(0);
    for b in &body.params {
        if let glass_check::BindingKind::Field(i) = body.binding(*b).kind {
            let v = cx.b.field(me, i);
            cx.locals.insert(*b, v);
        }
    }
    let e = &sd.invariants[clause];
    let v = cx.expr(e);
    cx.b.at(e.span);
    cx.b.ret(v);
    cx.finish();
}

fn st_name(prog: &glass_check::Program, item: ItemId) -> String {
    prog.item(item).name.clone()
}

/// A test body and its `requires` filter.
pub(crate) fn build_test(st: &mut State, m: &mut Module, item: ItemId, func: FuncId, requires: Option<FuncId>) {
    let c = st.c;
    let prog = &c.program;
    let it = prog.item(item);
    let Some(body) = c.body(item) else { return };
    let Some(node) = prog.item_ast(item) else { return };
    let ast::ItemKind::Test(decl) = &node.kind else { return };
    let root = format!("test \"{}\"", decl.name);
    {
        let mut cx = FnCx::new(st, m.build(func), body, it.module, item, Vec::new(), root.clone(), TypeId::UNIT);
        for (i, b) in body.params.iter().enumerate() {
            let l = cx.b.param(i);
            cx.locals.insert(*b, l);
        }
        cx.block(&decl.body, TypeId::UNIT);
        let end = Span::new((decl.body.span.end as usize).saturating_sub(1), decl.body.span.end as usize);
        cx.b.at(end);
        cx.emit_return(Operand::unit());
        cx.finish();
    }
    if let Some(rf) = requires {
        let mut cx = FnCx::new(st, m.build(rf), body, it.module, item, Vec::new(), root, TypeId::BOOL);
        for (i, b) in body.params.iter().enumerate() {
            let l = cx.b.param(i);
            cx.locals.insert(*b, l);
        }
        let fail = cx.b.new_block();
        for clause in &decl.requires {
            let ok = cx.b.new_block();
            cx.branch_on(clause, ok, fail);
            cx.b.switch_to(ok);
        }
        cx.b.ret(Operand::bool(true));
        cx.b.switch_to(fail);
        cx.b.ret(Operand::bool(false));
        cx.finish();
    }
}

/// A std function used as a value: calls its intrinsic with the parameters.
pub(crate) fn build_std_value(st: &mut State, m: &mut Module, item: ItemId, func: FuncId) {
    let c = st.c;
    let prog = &c.program;
    let it = prog.item(item);
    let name = it.intrinsic_name();
    let (n, ret) = {
        let f = m.func(func);
        (f.nparams as usize, f.ret)
    };
    let mut b = m.build(func);
    let ops: Vec<Operand> = (0..n).map(|i| Operand::Copy(Local(i as u32))).collect();
    match name.as_str() {
        "panic" | "todo" => {
            let kind = if name == "todo" { PanicKind::Todo } else { PanicKind::Explicit };
            b.panic(kind, ops.into_iter().next().unwrap_or_else(|| Operand::str("")));
        }
        "dbg" | "assert" => {
            st.fail(format!("`{name}` can't be used as a function value"), Some(it.module), it.name_span);
            return;
        }
        _ => match Intrinsic::from_name(&name) {
            Some(intr) if !intr.is_mutating() => {
                if ret == TypeId::UNIT {
                    b.intrinsic_eval(intr, ops);
                    b.ret_unit();
                } else {
                    let v = b.value(ret, Rvalue::Intrinsic(intr, ops));
                    b.ret(Operand::Move(v));
                }
            }
            _ => {
                st.fail(format!("internal error: no intrinsic for `{name}`"), Some(it.module), it.name_span);
                return;
            }
        },
    }
    b.finish();
}

/// Whether a struct item has invariants.
pub(crate) fn has_invariants(prog: &glass_check::Program, id: ItemId) -> bool {
    matches!(&prog.item(id).kind, ItemKind::Struct(s) if s.has_invariants)
}
