//! A builder for IR functions, meant for the AST→IR lowering.
//!
//! ```
//! use glass_ir::*;
//! let mut m = Module::new();
//! // fn fib(n: Int) -> Int { if n < 2 { n } else { fib(n - 1) + fib(n - 2) } }
//! let fib = m.declare_fn("fib", &[("n", TypeId::INT)], TypeId::INT);
//! let mut b = m.build(fib);
//! let n = b.param(0);
//! let small = b.binary(BinOp::LtInt, n, 2);
//! let (base, rec) = (b.new_block(), b.new_block());
//! b.branch(small, base, rec);
//! b.switch_to(base);
//! b.ret(n);
//! b.switch_to(rec);
//! let n1 = b.binary(BinOp::SubInt, n, 1);
//! let a = b.call(fib, vec![Operand::mv(n1)]);
//! let n2 = b.binary(BinOp::SubInt, n, 2);
//! let c = b.call(fib, vec![Operand::mv(n2)]);
//! let sum = b.binary(BinOp::AddInt, Operand::mv(a), Operand::mv(c));
//! b.ret(Operand::mv(sum));
//! b.finish();
//! assert!(verify(&m).is_ok());
//! ```
//!
//! # Conventions for the lowering
//!
//! * **Declare before you build.** [`Module::declare_fn`] (and [`Module::declare`] for
//!   methods, lambdas and contract helpers) returns a [`FuncId`] at once, so mutual
//!   recursion and closures over functions not built yet just work. Build each body later
//!   with [`Module::build`].
//! * **Lambdas** are functions with captures: declare them with [`FnSig::captures`] and build
//!   their bodies after the enclosing function's builder is finished (keep a worklist). In
//!   the enclosing function, [`FnBuilder::closure`] makes the function value.
//! * **Every value-producing helper returns a fresh temporary** (`Local`) typed from its
//!   operands; use the `*_to` / [`FnBuilder::assign`] forms to write into a named local.
//! * **Spans**: [`FnBuilder::at`] sets the span attached to every following instruction.
//!   Set it before anything that can panic (arithmetic, indexing, calls, checks).
//! * **Moves**: pass `Operand::mv(local)` for a last use; it lets the VM hand over unique
//!   ownership (no copy on the next in-place update). `Copy` is always correct.

use crate::intrinsic::Intrinsic;
use crate::ir::*;
use crate::types::{Type, TypeId, TypeTable, OPTION_NONE, OPTION_SOME, RESULT_ERR, RESULT_OK};
use glass_diag::Span;

/// The signature of a function to declare.
#[derive(Clone, Debug)]
pub struct FnSig {
    pub name: String,
    pub kind: FuncKind,
    pub params: Vec<(String, TypeId)>,
    pub captures: Vec<(String, TypeId)>,
    pub ret: TypeId,
    pub var_self: bool,
    pub file: Option<FileId>,
    pub span: Span,
}

impl FnSig {
    pub fn new(name: impl Into<String>, params: Vec<(String, TypeId)>, ret: TypeId) -> FnSig {
        FnSig {
            name: name.into(),
            kind: FuncKind::Function,
            params,
            captures: Vec::new(),
            ret,
            var_self: false,
            file: None,
            span: Span::default(),
        }
    }

    pub fn kind(mut self, kind: FuncKind) -> FnSig {
        self.kind = kind;
        self
    }

    /// A lambda's captured values, in the order `Rvalue::Closure` passes them.
    pub fn captures(mut self, captures: Vec<(String, TypeId)>) -> FnSig {
        self.captures = captures;
        self.kind = FuncKind::Lambda;
        self
    }

    /// A `var self` method: parameter 0 is the receiver, written back on return.
    pub fn var_self(mut self) -> FnSig {
        self.var_self = true;
        self.kind = FuncKind::Method;
        self
    }

    pub fn at(mut self, file: FileId, span: Span) -> FnSig {
        self.file = Some(file);
        self.span = span;
        self
    }
}

impl Module {
    /// Declares a function (no body yet).
    pub fn declare(&mut self, sig: FnSig) -> FuncId {
        let mut locals = Vec::new();
        for (n, t) in sig.params.iter().chain(sig.captures.iter()) {
            locals.push(LocalDecl { ty: *t, name: Some(n.clone()) });
        }
        self.functions.push(Function {
            name: sig.name,
            kind: sig.kind,
            nparams: sig.params.len() as u32,
            ncaptures: sig.captures.len() as u32,
            var_self: sig.var_self,
            ret: sig.ret,
            locals,
            blocks: Vec::new(),
            file: sig.file,
            span: sig.span,
            defined: false,
        });
        FuncId(self.functions.len() as u32 - 1)
    }

    /// Declares a plain top-level function.
    pub fn declare_fn(&mut self, name: &str, params: &[(&str, TypeId)], ret: TypeId) -> FuncId {
        self.declare(FnSig::new(name, params.iter().map(|(n, t)| (n.to_string(), *t)).collect(), ret))
    }

    /// Starts (or restarts) building `f`'s body. The entry block is created for you.
    pub fn build(&mut self, f: FuncId) -> FnBuilder<'_> {
        let func = &mut self.functions[f.index()];
        func.blocks.clear();
        func.blocks.push(Block { insts: Vec::new(), term: Terminator::Missing, term_span: Span::default() });
        func.locals.truncate((func.nparams + func.ncaptures) as usize);
        let span = func.span;
        FnBuilder { module: self, func: f, cur: BlockId(0), span }
    }

    /// Registers an example test (`test "name" { ... }`); `func` takes no parameters.
    pub fn add_test(&mut self, name: &str, func: FuncId) {
        let f = &self.functions[func.index()];
        let (file, span) = (f.file, f.span);
        self.tests.push(TestDef { name: name.into(), func, inputs: Vec::new(), requires: None, file, span });
    }

    /// Registers a property test (`test "name" for x: T in a..b requires c { ... }`).
    pub fn add_property_test(&mut self, name: &str, func: FuncId, inputs: Vec<PropInput>, requires: Option<FuncId>) {
        let f = &self.functions[func.index()];
        let (file, span) = (f.file, f.span);
        self.tests.push(TestDef { name: name.into(), func, inputs, requires, file, span });
    }

    /// The type of the value at `place` in function `f`.
    pub fn place_type(&self, f: FuncId, place: &Place) -> Result<TypeId, String> {
        place_type(&self.types, &self.functions[f.index()], place)
    }
}

/// The type at `place` in `func`.
pub fn place_type(types: &TypeTable, func: &Function, place: &Place) -> Result<TypeId, String> {
    let mut ty = func
        .locals
        .get(place.base.index())
        .ok_or_else(|| format!("place base %{} doesn't exist", place.base.0))?
        .ty;
    for p in &place.proj {
        ty = match (p, types.get(ty)) {
            (Proj::Field(i), Type::Struct(_)) => {
                let d = types.struct_def(ty);
                d.fields.get(*i as usize).ok_or_else(|| format!("{} has no field {}", d.name, i))?.ty
            }
            (Proj::Field(i), Type::Tuple(es)) => {
                *es.get(*i as usize).ok_or_else(|| format!("{} has no element {}", types.display(ty), i))?
            }
            (Proj::VariantField { variant, field }, Type::Enum(_)) => {
                let d = types.enum_def(ty);
                let v = d.variants.get(*variant as usize).ok_or_else(|| format!("{} has no variant {}", d.name, variant))?;
                v.fields.get(*field as usize).ok_or_else(|| format!("{}.{} has no field {}", d.name, v.name, field))?.ty
            }
            (Proj::Index(_), Type::List(e)) => *e,
            (Proj::Key(_), Type::Map(_, v)) => *v,
            (p, _) => return Err(format!("can't apply {:?} to {}", p, types.display(ty))),
        };
    }
    Ok(ty)
}

/// Builds one function body. See the module docs.
pub struct FnBuilder<'m> {
    pub module: &'m mut Module,
    func: FuncId,
    cur: BlockId,
    span: Span,
}

impl<'m> FnBuilder<'m> {
    fn f(&self) -> &Function {
        &self.module.functions[self.func.index()]
    }

    fn fm(&mut self) -> &mut Function {
        &mut self.module.functions[self.func.index()]
    }

    pub fn func_id(&self) -> FuncId {
        self.func
    }

    pub fn types(&mut self) -> &mut TypeTable {
        &mut self.module.types
    }

    // ---- locals ----

    /// Parameter `i` (for a method, 0 is `self`).
    pub fn param(&self, i: usize) -> Local {
        assert!(i < self.f().nparams as usize, "{} has no parameter {}", self.f().name, i);
        Local(i as u32)
    }

    /// Captured value `i` of a lambda.
    pub fn capture(&self, i: usize) -> Local {
        let f = self.f();
        assert!(i < f.ncaptures as usize, "{} has no capture {}", f.name, i);
        Local(f.nparams + i as u32)
    }

    /// A named binding (`let x`, `var x`).
    pub fn local(&mut self, ty: TypeId, name: &str) -> Local {
        let f = self.fm();
        f.locals.push(LocalDecl { ty, name: Some(name.into()) });
        Local(f.locals.len() as u32 - 1)
    }

    /// A temporary.
    pub fn temp(&mut self, ty: TypeId) -> Local {
        let f = self.fm();
        f.locals.push(LocalDecl { ty, name: None });
        Local(f.locals.len() as u32 - 1)
    }

    pub fn local_type(&self, l: Local) -> TypeId {
        self.f().locals[l.index()].ty
    }

    /// The type of an operand (`None` for the context-typed constants `[]`, `[:]`, `None`).
    pub fn operand_type(&self, op: &Operand) -> Option<TypeId> {
        match op {
            Operand::Copy(l) | Operand::Move(l) => Some(self.local_type(*l)),
            Operand::Const(c) => c.prim_type(),
        }
    }

    fn op_ty(&self, op: &Operand, what: &str) -> TypeId {
        self.operand_type(op).unwrap_or_else(|| panic!("{what}: can't infer the type of {op:?}; use the *_to form"))
    }

    pub fn place_type(&self, place: &Place) -> TypeId {
        place_type(&self.module.types, self.f(), place).unwrap_or_else(|e| panic!("{e}"))
    }

    // ---- blocks and spans ----

    pub fn new_block(&mut self) -> BlockId {
        let f = self.fm();
        f.blocks.push(Block { insts: Vec::new(), term: Terminator::Missing, term_span: Span::default() });
        BlockId(f.blocks.len() as u32 - 1)
    }

    pub fn switch_to(&mut self, bb: BlockId) {
        self.cur = bb;
    }

    pub fn current_block(&self) -> BlockId {
        self.cur
    }

    /// Whether the current block already ends in a terminator.
    pub fn is_terminated(&self) -> bool {
        !matches!(self.f().blocks[self.cur.index()].term, Terminator::Missing)
    }

    /// Sets the span for the following instructions.
    pub fn at(&mut self, span: Span) -> &mut Self {
        self.span = span;
        self
    }

    pub fn span(&self) -> Span {
        self.span
    }

    // ---- raw emission ----

    pub fn push(&mut self, kind: InstKind) {
        let span = self.span;
        let cur = self.cur;
        assert!(!self.is_terminated(), "{}: emitting into terminated block bb{}", self.f().name, cur.0);
        self.fm().blocks[cur.index()].insts.push(Inst { kind, span });
    }

    pub fn assign(&mut self, dst: Local, value: Rvalue) {
        self.push(InstKind::Assign(dst, value));
    }

    /// Evaluates `value` for its effect.
    pub fn eval(&mut self, value: Rvalue) {
        self.push(InstKind::Eval(value));
    }

    /// Assigns `value` to a fresh temporary of type `ty`.
    pub fn value(&mut self, ty: TypeId, value: Rvalue) -> Local {
        let t = self.temp(ty);
        self.assign(t, value);
        t
    }

    pub fn copy(&mut self, dst: Local, src: impl Into<Operand>) {
        self.assign(dst, Rvalue::Use(src.into()));
    }

    // ---- arithmetic ----

    pub fn binary(&mut self, op: BinOp, a: impl Into<Operand>, b: impl Into<Operand>) -> Local {
        let (a, b) = (a.into(), b.into());
        let ty = if op.is_comparison() {
            TypeId::BOOL
        } else {
            match op.operand_type() {
                Some(t) => t,
                None => self.op_ty(&a, op.name()),
            }
        };
        self.value(ty, Rvalue::Binary(op, a, b))
    }

    pub fn unary(&mut self, op: UnOp, a: impl Into<Operand>) -> Local {
        let ty = match op {
            UnOp::NegInt | UnOp::BitNot => TypeId::INT,
            UnOp::NegFloat => TypeId::FLOAT,
            UnOp::Not => TypeId::BOOL,
        };
        self.value(ty, Rvalue::Unary(op, a.into()))
    }

    // ---- calls ----

    /// A direct call; the result has the callee's return type.
    pub fn call(&mut self, f: FuncId, args: Vec<Operand>) -> Local {
        let ret = self.module.functions[f.index()].ret;
        self.value(ret, Rvalue::Call(f, args))
    }

    /// A call through a function value.
    pub fn call_closure(&mut self, callee: impl Into<Operand>, args: Vec<Operand>) -> Local {
        let callee = callee.into();
        let fty = self.op_ty(&callee, "call_closure");
        let ret = self.module.types.fn_parts(fty).expect("call_closure on a non-function").1;
        self.value(ret, Rvalue::CallClosure(callee, args))
    }

    /// An intrinsic call whose result type follows from its operands. Panics for
    /// context-typed intrinsics (`json.decode`, `cli.parse`, `csv.decode`, `Set.new`); use
    /// [`FnBuilder::intrinsic_typed`] for those.
    pub fn intrinsic(&mut self, intr: Intrinsic, args: Vec<Operand>) -> Local {
        let tys: Vec<TypeId> = args.iter().map(|a| self.op_ty(a, intr.name())).collect();
        let ret = intr
            .signature(&mut self.module.types, &tys)
            .unwrap_or_else(|e| panic!("{e}"))
            .unwrap_or_else(|| panic!("{}: the result type comes from context; use intrinsic_typed", intr.name()));
        self.value(ret, Rvalue::Intrinsic(intr, args))
    }

    /// An intrinsic call with an explicit result type.
    pub fn intrinsic_typed(&mut self, intr: Intrinsic, args: Vec<Operand>, ret: TypeId) -> Local {
        self.value(ret, Rvalue::Intrinsic(intr, args))
    }

    /// An intrinsic called for its effect (`print`).
    pub fn intrinsic_eval(&mut self, intr: Intrinsic, args: Vec<Operand>) {
        self.eval(Rvalue::Intrinsic(intr, args));
    }

    // ---- places ----

    /// Reads (copies) the value at `place`.
    pub fn read(&mut self, place: Place) -> Local {
        let ty = self.place_type(&place);
        self.value(ty, Rvalue::Read(place))
    }

    /// Reads field `i` of a struct or tuple local.
    pub fn field(&mut self, base: Local, i: u32) -> Local {
        self.read(Place::local(base).field(i))
    }

    /// Reads payload field `field` of an enum value known to be `variant`.
    pub fn variant_field(&mut self, base: Local, variant: u32, field: u32) -> Local {
        self.read(Place::local(base).variant_field(variant, field))
    }

    /// `place = value`.
    pub fn store(&mut self, place: Place, value: impl Into<Operand>) {
        self.push(InstKind::Store(place, value.into()));
    }

    /// `place op= value`, in place.
    pub fn modify(&mut self, place: Place, op: BinOp, value: impl Into<Operand>) {
        self.push(InstKind::Modify(place, op, value.into()));
    }

    /// A `var self` method call on `place`. Returns the result in a temp when the method
    /// returns something other than `()`.
    pub fn call_mut(&mut self, place: Place, callee: MutCallee, args: Vec<Operand>) -> Option<Local> {
        let ret = match &callee {
            MutCallee::Func(f) => self.module.functions[f.index()].ret,
            MutCallee::Intrinsic(i) => {
                let mut tys = vec![self.place_type(&place)];
                for a in &args {
                    tys.push(self.op_ty(a, i.name()));
                }
                i.signature(&mut self.module.types, &tys).unwrap_or_else(|e| panic!("{e}")).unwrap_or(TypeId::UNIT)
            }
        };
        let dst = (ret != TypeId::UNIT).then(|| self.temp(ret));
        self.push(InstKind::CallMut { place, callee, args, dst });
        dst
    }

    // ---- aggregates ----

    pub fn make_struct(&mut self, ty: TypeId, fields: Vec<Operand>) -> Local {
        self.value(ty, Rvalue::Struct(ty, fields))
    }

    pub fn make_variant(&mut self, ty: TypeId, variant: u32, fields: Vec<Operand>) -> Local {
        self.value(ty, Rvalue::Variant(ty, variant, fields))
    }

    /// A variant by name.
    pub fn variant(&mut self, ty: TypeId, name: &str, fields: Vec<Operand>) -> Local {
        let idx = self.module.types.enum_def(ty).variant_index(name).unwrap_or_else(|| panic!("no variant {name}"));
        self.make_variant(ty, idx as u32, fields)
    }

    /// `Some(value)`.
    pub fn some(&mut self, value: impl Into<Operand>) -> Local {
        let value = value.into();
        let inner = self.op_ty(&value, "some");
        let ty = self.module.types.option(inner);
        self.make_variant(ty, OPTION_SOME, vec![value])
    }

    /// `None` of `Option[inner]`.
    pub fn none(&mut self, inner: TypeId) -> Local {
        let ty = self.module.types.option(inner);
        self.make_variant(ty, OPTION_NONE, vec![])
    }

    /// `Ok(value)` of `Result[T, err]`.
    pub fn ok(&mut self, value: impl Into<Operand>, err: TypeId) -> Local {
        let value = value.into();
        let t = self.op_ty(&value, "ok");
        let ty = self.module.types.result(t, err);
        self.make_variant(ty, RESULT_OK, vec![value])
    }

    /// `Err(error)` of `Result[ok, E]`.
    pub fn err(&mut self, error: impl Into<Operand>, ok: TypeId) -> Local {
        let error = error.into();
        let e = self.op_ty(&error, "err");
        let ty = self.module.types.result(ok, e);
        self.make_variant(ty, RESULT_ERR, vec![error])
    }

    pub fn tuple(&mut self, items: Vec<Operand>) -> Local {
        let tys: Vec<TypeId> = items.iter().map(|i| self.op_ty(i, "tuple")).collect();
        let ty = self.module.types.tuple(tys);
        self.value(ty, Rvalue::Tuple(items))
    }

    pub fn list(&mut self, elem: TypeId, items: Vec<Operand>) -> Local {
        let ty = self.module.types.list(elem);
        self.value(ty, Rvalue::List(ty, items))
    }

    pub fn map(&mut self, key: TypeId, value: TypeId, entries: Vec<(Operand, Operand)>) -> Local {
        let ty = self.module.types.map(key, value);
        self.value(ty, Rvalue::Map(ty, entries))
    }

    /// The function value of `f` with its captures.
    pub fn closure(&mut self, f: FuncId, captures: Vec<Operand>) -> Local {
        let ty = self.module.func_value_type(f);
        self.value(ty, Rvalue::Closure(f, captures))
    }

    pub fn interp(&mut self, parts: Vec<InterpPart>) -> Local {
        self.value(TypeId::STRING, Rvalue::Interp(parts))
    }

    /// `"${value}"`.
    pub fn show(&mut self, value: impl Into<Operand>) -> Local {
        self.value(TypeId::STRING, Rvalue::Intrinsic(Intrinsic::Show, vec![value.into()]))
    }

    /// A fused chain with result type `ty`.
    pub fn chain(&mut self, chain: Chain, ty: TypeId) -> Local {
        self.value(ty, Rvalue::Chain(Box::new(chain)))
    }

    pub fn tag(&mut self, value: impl Into<Operand>) -> Local {
        self.value(TypeId::INT, Rvalue::Tag(value.into()))
    }

    pub fn dbg(&mut self, value: impl Into<Operand>, text: &str) -> Local {
        let value = value.into();
        let ty = self.op_ty(&value, "dbg");
        self.value(ty, Rvalue::Dbg(value, text.into()))
    }

    // ---- checks and concurrency ----

    pub fn check(&mut self, cond: impl Into<Operand>, kind: CheckKind) {
        self.push(InstKind::Check(cond.into(), kind));
    }

    /// `assert(cond)` with power-assert parts.
    pub fn assert(&mut self, cond: impl Into<Operand>, info: AssertInfo) {
        self.check(cond, CheckKind::Assert(Box::new(info)));
    }

    pub fn check_invariant(&mut self, place: Place) {
        self.push(InstKind::CheckInvariant(place));
    }

    pub fn scope_enter(&mut self) -> Local {
        let s = self.temp(TypeId::SCOPE);
        self.push(InstKind::ScopeEnter(s));
        s
    }

    pub fn scope_exit(&mut self, scope: Local, cancel: bool) {
        self.push(InstKind::ScopeExit { scope, cancel });
    }

    /// `spawn body()` in `scope`; `body` is a `fn() -> T`.
    pub fn spawn(&mut self, scope: Local, body: impl Into<Operand>) -> Local {
        let body = body.into();
        let fty = self.op_ty(&body, "spawn");
        let ret = self.module.types.fn_parts(fty).expect("spawn needs a function value").1;
        let ty = self.module.types.task(ret);
        self.value(ty, Rvalue::Spawn { scope: Operand::Copy(scope), body })
    }

    // ---- terminators ----

    fn terminate(&mut self, term: Terminator) {
        let span = self.span;
        let cur = self.cur;
        assert!(!self.is_terminated(), "{}: bb{} is already terminated", self.f().name, cur.0);
        let b = &mut self.fm().blocks[cur.index()];
        b.term = term;
        b.term_span = span;
    }

    pub fn goto(&mut self, bb: BlockId) {
        self.terminate(Terminator::Goto(bb));
    }

    pub fn branch(&mut self, cond: impl Into<Operand>, then_bb: BlockId, else_bb: BlockId) {
        self.terminate(Terminator::Branch { cond: cond.into(), then_bb, else_bb });
    }

    pub fn switch(&mut self, value: impl Into<Operand>, cases: Vec<(u32, BlockId)>, default: Option<BlockId>) {
        self.terminate(Terminator::Switch { value: value.into(), cases, default });
    }

    pub fn switch_int(&mut self, value: impl Into<Operand>, cases: Vec<(i64, BlockId)>, default: BlockId) {
        self.terminate(Terminator::SwitchInt { value: value.into(), cases, default });
    }

    pub fn ret(&mut self, value: impl Into<Operand>) {
        self.terminate(Terminator::Return(value.into()));
    }

    pub fn ret_unit(&mut self) {
        self.terminate(Terminator::Return(Operand::unit()));
    }

    pub fn panic(&mut self, kind: PanicKind, message: impl Into<Operand>) {
        self.terminate(Terminator::Panic(kind, message.into()));
    }

    pub fn unreachable(&mut self) {
        self.terminate(Terminator::Unreachable);
    }

    /// Marks the body as built.
    pub fn finish(self) {
        let f = &mut self.module.functions[self.func.index()];
        f.defined = true;
    }
}
