//! The IR proper: modules, functions, basic blocks, instructions, places and terminators.
//!
//! The shape follows Rust's MIR: a function has typed **locals** (parameters first, then
//! captures, then everything else); a body is a list of **basic blocks**, each a list of
//! instructions ending in one **terminator**. Locals may be assigned many times (they are
//! not SSA); a codegen backend promotes them to SSA values (LLVM `mem2reg`), and the VM maps
//! each local to one register.
//!
//! * **Operands** are `Copy(local)` (value semantics: the source stays valid), `Move(local)`
//!   (the source is dead afterwards, which lets the callee or container own the value
//!   uniquely and mutate it in place), or `Const`.
//! * **Places** (`base.f[i][k]`) are how mutation works (§4.3): [`InstKind::Store`],
//!   [`InstKind::Modify`] and [`InstKind::CallMut`] update the value at a place in place, with
//!   a copy-on-write uniqueness check at each level.
//! * **Reference counting** is implicit for now: a later Perceus pass may insert
//!   [`InstKind::Dup`] and [`InstKind::Drop`]; the VM ignores both.
//! * **Spans**: every instruction and terminator carries a [`Span`] into its function's file.
//!   Anything that can panic must have a real span, because panic reports and stack traces
//!   show it.

use crate::intrinsic::Intrinsic;
use crate::types::{TypeId, TypeTable};
use glass_diag::{SourceFile, Span};
use std::sync::Arc;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, PartialOrd, Ord)]
pub struct FuncId(pub u32);

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, PartialOrd, Ord)]
pub struct Local(pub u32);

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, PartialOrd, Ord)]
pub struct BlockId(pub u32);

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, PartialOrd, Ord)]
pub struct FileId(pub u32);

impl FuncId {
    pub fn index(self) -> usize {
        self.0 as usize
    }
}

impl Local {
    pub fn index(self) -> usize {
        self.0 as usize
    }
}

impl BlockId {
    pub fn index(self) -> usize {
        self.0 as usize
    }
}

/// A literal value. `EmptyList`, `EmptyMap`, `EmptySet` and `None` exist for field and
/// parameter defaults (`= []`, `= [:]`); their type comes from context.
#[derive(Clone, Debug, PartialEq)]
pub enum Const {
    Unit,
    Bool(bool),
    Int(i64),
    Float(f64),
    Char(char),
    Str(String),
    EmptyList,
    EmptyMap,
    EmptySet,
    /// `None` of any `Option` type.
    None,
}

impl Const {
    /// The type of a primitive constant (`None` for the context-typed ones).
    pub fn prim_type(&self) -> Option<TypeId> {
        match self {
            Const::Unit => Some(TypeId::UNIT),
            Const::Bool(_) => Some(TypeId::BOOL),
            Const::Int(_) => Some(TypeId::INT),
            Const::Float(_) => Some(TypeId::FLOAT),
            Const::Char(_) => Some(TypeId::CHAR),
            Const::Str(_) => Some(TypeId::STRING),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Operand {
    /// Read the local; it stays valid.
    Copy(Local),
    /// Read the local for the last time (it is dead afterwards).
    Move(Local),
    Const(Const),
}

impl Operand {
    pub fn int(v: i64) -> Operand {
        Operand::Const(Const::Int(v))
    }
    pub fn float(v: f64) -> Operand {
        Operand::Const(Const::Float(v))
    }
    pub fn bool(v: bool) -> Operand {
        Operand::Const(Const::Bool(v))
    }
    pub fn char(v: char) -> Operand {
        Operand::Const(Const::Char(v))
    }
    pub fn str(v: impl Into<String>) -> Operand {
        Operand::Const(Const::Str(v.into()))
    }
    pub fn unit() -> Operand {
        Operand::Const(Const::Unit)
    }
    pub fn mv(l: Local) -> Operand {
        Operand::Move(l)
    }
    pub fn local(&self) -> Option<Local> {
        match self {
            Operand::Copy(l) | Operand::Move(l) => Some(*l),
            Operand::Const(_) => None,
        }
    }
}

impl From<Local> for Operand {
    fn from(l: Local) -> Operand {
        Operand::Copy(l)
    }
}

impl From<Const> for Operand {
    fn from(c: Const) -> Operand {
        Operand::Const(c)
    }
}

impl From<i64> for Operand {
    fn from(v: i64) -> Operand {
        Operand::int(v)
    }
}

impl From<bool> for Operand {
    fn from(v: bool) -> Operand {
        Operand::bool(v)
    }
}

impl From<f64> for Operand {
    fn from(v: f64) -> Operand {
        Operand::float(v)
    }
}

impl From<&str> for Operand {
    fn from(v: &str) -> Operand {
        Operand::str(v)
    }
}

/// One step of a place.
#[derive(Clone, Debug, PartialEq)]
pub enum Proj {
    /// A struct field or tuple element, by index.
    Field(u32),
    /// A payload field of an enum value known to be `variant` (after a `Switch`).
    VariantField { variant: u32, field: u32 },
    /// `xs[i]` on a `List`: panics (R0003) out of range.
    Index(Operand),
    /// `m[k]` on a `Map`: panics (R0004) if `k` is missing, except as the last step of a
    /// [`InstKind::Store`], which inserts.
    Key(Operand),
}

/// A `var` local followed by any chain of field, index and key steps.
#[derive(Clone, Debug, PartialEq)]
pub struct Place {
    pub base: Local,
    pub proj: Vec<Proj>,
}

impl Place {
    pub fn local(base: Local) -> Place {
        Place { base, proj: Vec::new() }
    }
    pub fn field(mut self, i: u32) -> Place {
        self.proj.push(Proj::Field(i));
        self
    }
    pub fn variant_field(mut self, variant: u32, field: u32) -> Place {
        self.proj.push(Proj::VariantField { variant, field });
        self
    }
    pub fn index(mut self, i: impl Into<Operand>) -> Place {
        self.proj.push(Proj::Index(i.into()));
        self
    }
    pub fn key(mut self, k: impl Into<Operand>) -> Place {
        self.proj.push(Proj::Key(k.into()));
        self
    }
}

impl From<Local> for Place {
    fn from(l: Local) -> Place {
        Place::local(l)
    }
}

/// Binary operators, specialized by operand type. The `Int` ones panic on overflow (R0002),
/// division by zero (R0005) and bad shift amounts (R0010); the `Float` ones never panic.
/// `Eq`..`Ge` are structural and work on any type that supports them (`Lt` and friends on
/// `String`, `Char`, `Bool`, and tuples and lists of orderable types).
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum BinOp {
    AddInt,
    SubInt,
    MulInt,
    DivInt,
    RemInt,
    Shl,
    Shr,
    BitAnd,
    BitOr,
    BitXor,
    EqInt,
    NeInt,
    LtInt,
    LeInt,
    GtInt,
    GeInt,
    AddFloat,
    SubFloat,
    MulFloat,
    DivFloat,
    RemFloat,
    EqFloat,
    NeFloat,
    LtFloat,
    LeFloat,
    GtFloat,
    GeFloat,
    /// Structural equality (any `Eq` type; Map and Set ignore order; floats are IEEE).
    Eq,
    Ne,
    /// Structural ordering (IEEE for floats inside tuples and lists).
    Lt,
    Le,
    Gt,
    Ge,
    /// `String + String`
    ConcatStr,
    /// `List + List`
    ConcatList,
    /// `Bytes + Bytes`
    ConcatBytes,
}

impl BinOp {
    pub fn name(self) -> &'static str {
        use BinOp::*;
        match self {
            AddInt => "add_int",
            SubInt => "sub_int",
            MulInt => "mul_int",
            DivInt => "div_int",
            RemInt => "rem_int",
            Shl => "shl",
            Shr => "shr",
            BitAnd => "bit_and",
            BitOr => "bit_or",
            BitXor => "bit_xor",
            EqInt => "eq_int",
            NeInt => "ne_int",
            LtInt => "lt_int",
            LeInt => "le_int",
            GtInt => "gt_int",
            GeInt => "ge_int",
            AddFloat => "add_float",
            SubFloat => "sub_float",
            MulFloat => "mul_float",
            DivFloat => "div_float",
            RemFloat => "rem_float",
            EqFloat => "eq_float",
            NeFloat => "ne_float",
            LtFloat => "lt_float",
            LeFloat => "le_float",
            GtFloat => "gt_float",
            GeFloat => "ge_float",
            Eq => "eq",
            Ne => "ne",
            Lt => "lt",
            Le => "le",
            Gt => "gt",
            Ge => "ge",
            ConcatStr => "concat_str",
            ConcatList => "concat_list",
            ConcatBytes => "concat_bytes",
        }
    }

    /// The Glass operator, for messages.
    pub fn symbol(self) -> &'static str {
        use BinOp::*;
        match self {
            AddInt | AddFloat | ConcatStr | ConcatList | ConcatBytes => "+",
            SubInt | SubFloat => "-",
            MulInt | MulFloat => "*",
            DivInt | DivFloat => "/",
            RemInt | RemFloat => "%",
            Shl => "<<",
            Shr => ">>",
            BitAnd => "&",
            BitOr => "|",
            BitXor => "^",
            EqInt | EqFloat | Eq => "==",
            NeInt | NeFloat | Ne => "!=",
            LtInt | LtFloat | Lt => "<",
            LeInt | LeFloat | Le => "<=",
            GtInt | GtFloat | Gt => ">",
            GeInt | GeFloat | Ge => ">=",
        }
    }

    /// True for comparisons (result type `Bool`).
    pub fn is_comparison(self) -> bool {
        use BinOp::*;
        matches!(
            self,
            EqInt | NeInt | LtInt | LeInt | GtInt | GeInt | EqFloat | NeFloat | LtFloat | LeFloat | GtFloat | GeFloat | Eq | Ne | Lt | Le | Gt | Ge
        )
    }

    /// The operand type for type-specialized operators (`None` for structural ones).
    pub fn operand_type(self) -> Option<TypeId> {
        use BinOp::*;
        match self {
            AddInt | SubInt | MulInt | DivInt | RemInt | Shl | Shr | BitAnd | BitOr | BitXor | EqInt | NeInt | LtInt
            | LeInt | GtInt | GeInt => Some(TypeId::INT),
            AddFloat | SubFloat | MulFloat | DivFloat | RemFloat | EqFloat | NeFloat | LtFloat | LeFloat | GtFloat
            | GeFloat => Some(TypeId::FLOAT),
            ConcatStr => Some(TypeId::STRING),
            ConcatBytes => Some(TypeId::BYTES),
            Eq | Ne | Lt | Le | Gt | Ge | ConcatList => None,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum UnOp {
    /// `-x` on `Int` (panics on `Int.MIN`).
    NegInt,
    NegFloat,
    /// `!b` on `Bool`.
    Not,
    /// `!x` on `Int` (flips the bits).
    BitNot,
}

impl UnOp {
    pub fn name(self) -> &'static str {
        match self {
            UnOp::NegInt => "neg_int",
            UnOp::NegFloat => "neg_float",
            UnOp::Not => "not",
            UnOp::BitNot => "bit_not",
        }
    }
}

/// A piece of an interpolated string (`"a ${x} b"`).
#[derive(Clone, Debug, PartialEq)]
pub enum InterpPart {
    Lit(String),
    /// Shown with `Show`; a `String` or `Char` value prints as itself.
    Show(Operand),
}

/// A fused collection chain (PROMPT.md §6): `xs.map(f).filter(g).take(n).sum()` becomes one
/// `Chain` that processes **one element at a time** through every stage and stops as soon
/// as no later stage needs more. Emit one chain per maximal run of fusible calls whose
/// lambdas are all pure; for an impure lambda, emit a one-stage chain per call (eager order).
/// `sorted`, `reversed`, `group_by` and `unique` end a chain (they are plain intrinsics).
#[derive(Clone, Debug, PartialEq)]
pub struct Chain {
    pub source: ChainSource,
    pub stages: Vec<ChainStage>,
    pub sink: ChainSink,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ChainSource {
    /// A `List[T]` (or a `Set[T]`, iterated in insertion order).
    List(Operand),
    /// `start..end` or `start..=end` over `Int`.
    Range { start: Operand, end: Operand, inclusive: bool },
}

#[derive(Clone, Debug, PartialEq)]
pub enum ChainStage {
    /// `.map(f)`, `f: fn(T) -> U`
    Map(Operand),
    /// `.filter(keep)`, `keep: fn(T) -> Bool`
    Filter(Operand),
    /// `.flat_map(f)`, `f: fn(T) -> List[U]`
    FlatMap(Operand),
    /// `.enumerate()`: `(Int, T)`
    Enumerate,
    /// `.zip(other)`: `(T, U)`, stops at the shorter list
    Zip(Operand),
    /// `.take(n)`
    Take(Operand),
    /// `.skip(n)`
    Skip(Operand),
}

#[derive(Clone, Debug, PartialEq)]
pub enum ChainSink {
    /// The resulting `List[T]` (what a chain ending in `map`, `filter`, ... returns).
    ToList,
    /// `.any(test)` → `Bool`
    Any(Operand),
    /// `.all(test)` → `Bool`
    All(Operand),
    /// `.find(test)` → `Option[T]`
    Find(Operand),
    /// `.first()` → `Option[T]`
    First,
    /// `.fold(init, f)` → `A`, `f: fn(A, T) -> A`
    Fold { init: Operand, f: Operand },
    /// `.sum()` → `Int` (overflow panics) or `Float`, per the destination type
    Sum,
    /// `.len()` → `Int`
    Len,
}

/// What an instruction computes.
#[derive(Clone, Debug, PartialEq)]
pub enum Rvalue {
    Use(Operand),
    /// Reads (copies) the value at a place. Panics on a bad index or missing key.
    Read(Place),
    Unary(UnOp, Operand),
    Binary(BinOp, Operand, Operand),
    /// A tuple; its type is the destination's.
    Tuple(Vec<Operand>),
    /// A struct of type `ty`, fields in declaration order (defaults already filled in).
    Struct(TypeId, Vec<Operand>),
    /// Variant `variant` of enum type `ty` with its payload fields in declaration order.
    Variant(TypeId, u32, Vec<Operand>),
    /// A list literal of type `ty` (`List[T]`).
    List(TypeId, Vec<Operand>),
    /// A map literal of type `ty` (`Map[K, V]`); later duplicates win.
    Map(TypeId, Vec<(Operand, Operand)>),
    /// A function value for `func` with its captured values (in `func`'s capture order).
    /// A top-level function used as a value has no captures.
    Closure(FuncId, Vec<Operand>),
    /// A direct call.
    Call(FuncId, Vec<Operand>),
    /// A call through a function value.
    CallClosure(Operand, Vec<Operand>),
    /// A stdlib primitive. Type arguments come from the operand and destination types.
    Intrinsic(Intrinsic, Vec<Operand>),
    /// A fused collection chain.
    Chain(Box<Chain>),
    /// String interpolation.
    Interp(Vec<InterpPart>),
    /// The tag (variant index) of an enum value, as an `Int`.
    Tag(Operand),
    /// `spawn body()` inside the scope `scope`: `body` is a `fn() -> T`; the result is a
    /// `Task[T]`.
    Spawn { scope: Operand, body: Operand },
    /// `dbg(x)`: prints `file:line: text = value` to stderr and returns `x`.
    Dbg(Operand, String),
}

/// One subexpression of an `assert`, for the power-assert report: `value` holds the
/// subexpression's value if it was evaluated. A local that was never assigned (a
/// short-circuited operand) is reported as "not evaluated".
#[derive(Clone, Debug, PartialEq)]
pub struct AssertPart {
    pub text: String,
    pub span: Span,
    pub value: Local,
}

#[derive(Clone, Debug, PartialEq)]
pub struct AssertInfo {
    /// The asserted expression's source text.
    pub text: String,
    pub parts: Vec<AssertPart>,
    /// For a top-level `a == b`, the indices in `parts` of `a` and `b`: the report adds a
    /// structural diff.
    pub eq_sides: Option<(usize, usize)>,
}

/// What a failed [`InstKind::Check`] means.
#[derive(Clone, Debug, PartialEq)]
pub enum CheckKind {
    /// A `requires` clause of the current function: blames the caller (R0006).
    Requires { clause: String },
    /// An `ensures` clause: blames the current function (R0006).
    Ensures { clause: String },
    /// A struct invariant clause: blames the code that built or changed the value (R0006).
    Invariant { type_name: String, clause: String },
    /// `assert(cond)` (R0011), with the power-assert parts.
    Assert(Box<AssertInfo>),
}

/// The callee of a `var self` method call on a place.
#[derive(Clone, Debug, PartialEq)]
pub enum MutCallee {
    /// A user method whose function has `var_self` set: the place's value is moved into
    /// the callee's local 0 and the final value of local 0 is written back on return.
    Func(FuncId),
    /// A mutating stdlib method (`push`, `insert`, `update`, ...).
    Intrinsic(Intrinsic),
}

#[derive(Clone, Debug, PartialEq)]
pub enum InstKind {
    /// `dst = value`
    Assign(Local, Rvalue),
    /// Evaluates `value` and discards it (calls returning `()`).
    Eval(Rvalue),
    /// `place = value`. A final `Key` step inserts or replaces.
    Store(Place, Operand),
    /// `place op= value`, in place (`m[k] += 1`, `s = s + piece` via `ConcatStr`).
    Modify(Place, BinOp, Operand),
    /// A `var self` method on a place (`groups[k].push(row)`, `p.translate(dx: 1.0, dy: 2.0)`):
    /// `args` excludes the receiver; `dst` receives the return value, if wanted.
    CallMut { place: Place, callee: MutCallee, args: Vec<Operand>, dst: Option<Local> },
    /// Panics with `kind` when `cond` is false.
    Check(Operand, CheckKind),
    /// Checks every invariant clause of the struct at `place` (after a struct literal, a
    /// direct field assignment, or a `var self` method returning).
    CheckInvariant(Place),
    /// Starts a `scope { ... }`; writes its handle (type [`TypeId::SCOPE`]) to the local.
    ScopeEnter(Local),
    /// Ends a scope. `cancel: false` waits for every task (the normal end of the block);
    /// `cancel: true` cancels unfinished tasks first (an early exit through `return`, `?` or
    /// `break`). Panics leaving a scope cancel it automatically.
    ScopeExit { scope: Local, cancel: bool },
    /// Reference-count increment (Perceus). The VM ignores it.
    Dup(Local),
    /// Reference-count decrement (Perceus). The VM ignores it.
    Drop(Local),
    Nop,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Inst {
    pub kind: InstKind,
    pub span: Span,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PanicKind {
    /// `panic(msg)` (R0001)
    Explicit,
    /// `todo(note)` (R0007)
    Todo,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Terminator {
    Goto(BlockId),
    Branch { cond: Operand, then_bb: BlockId, else_bb: BlockId },
    /// Jumps on the tag of an enum value; `default` covers tags not listed (it must be given
    /// unless every variant is listed).
    Switch { value: Operand, cases: Vec<(u32, BlockId)>, default: Option<BlockId> },
    /// Jumps on an `Int`, `Char` (by code point) or `Bool` (0/1) value.
    SwitchInt { value: Operand, cases: Vec<(i64, BlockId)>, default: BlockId },
    Return(Operand),
    /// Panics with the `String` message.
    Panic(PanicKind, Operand),
    /// Control never reaches here (after a call that never returns).
    Unreachable,
    /// Not terminated yet (rejected by the verifier).
    Missing,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Block {
    pub insts: Vec<Inst>,
    pub term: Terminator,
    pub term_span: Span,
}

#[derive(Clone, Debug, PartialEq)]
pub struct LocalDecl {
    pub ty: TypeId,
    /// The source name, shown in traces and the printer (`None` for temporaries).
    pub name: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FuncKind {
    Function,
    Method,
    Lambda,
    Test,
    /// A contract or invariant clause helper.
    Contract,
}

/// A function body. Locals `0..nparams` are the parameters, `nparams..nparams+ncaptures`
/// the captured values of a lambda, and the rest are bindings and temporaries.
#[derive(Clone, Debug, PartialEq)]
pub struct Function {
    /// Shown in traces: `fib`, `Point.translate`, `top_words.<lambda#2>`.
    pub name: String,
    pub kind: FuncKind,
    pub nparams: u32,
    pub ncaptures: u32,
    /// Local 0 is a `var self` receiver, written back to the caller's place on return.
    pub var_self: bool,
    pub ret: TypeId,
    pub locals: Vec<LocalDecl>,
    pub blocks: Vec<Block>,
    pub file: Option<FileId>,
    pub span: Span,
    /// The body has been built (declared functions start without one).
    pub defined: bool,
}

impl Function {
    pub fn param_types(&self) -> impl Iterator<Item = TypeId> + '_ {
        self.locals[..self.nparams as usize].iter().map(|l| l.ty)
    }

    pub fn capture_types(&self) -> impl Iterator<Item = TypeId> + '_ {
        self.locals[self.nparams as usize..(self.nparams + self.ncaptures) as usize].iter().map(|l| l.ty)
    }

    pub fn local_type(&self, l: Local) -> TypeId {
        self.locals[l.index()].ty
    }
}

/// An `in a..b` / `in a..=b` bound on a property-test input.
#[derive(Clone, Debug, PartialEq)]
pub enum PropRange {
    Int { lo: i64, hi: i64, inclusive: bool },
    Float { lo: f64, hi: f64, inclusive: bool },
}

#[derive(Clone, Debug, PartialEq)]
pub struct PropInput {
    pub name: String,
    pub ty: TypeId,
    pub range: Option<PropRange>,
}

/// A `test "name" { ... }` block. For a property test (`for x: T, ...`), `func` takes the
/// inputs as parameters, and `requires` (if any) is a `fn(inputs...) -> Bool` filter.
#[derive(Clone, Debug, PartialEq)]
pub struct TestDef {
    pub name: String,
    pub func: FuncId,
    pub inputs: Vec<PropInput>,
    pub requires: Option<FuncId>,
    pub file: Option<FileId>,
    pub span: Span,
}

/// A whole program: types, functions, source files, tests and the entry point.
#[derive(Clone, Debug, Default)]
pub struct Module {
    pub types: TypeTable,
    pub functions: Vec<Function>,
    pub files: Vec<Arc<SourceFile>>,
    pub tests: Vec<TestDef>,
    /// `fn main()` or `fn main(args: List[String])`, returning `()` or `Result[(), E]`.
    pub main: Option<FuncId>,
}

impl Module {
    pub fn new() -> Module {
        Module::default()
    }

    pub fn add_file(&mut self, file: Arc<SourceFile>) -> FileId {
        self.files.push(file);
        FileId(self.files.len() as u32 - 1)
    }

    pub fn file(&self, id: FileId) -> &Arc<SourceFile> {
        &self.files[id.0 as usize]
    }

    pub fn func(&self, f: FuncId) -> &Function {
        &self.functions[f.index()]
    }

    pub fn func_mut(&mut self, f: FuncId) -> &mut Function {
        &mut self.functions[f.index()]
    }

    /// The function type (`fn(params) -> ret`) of `f`'s value.
    pub fn func_value_type(&mut self, f: FuncId) -> TypeId {
        let func = &self.functions[f.index()];
        let params: Vec<TypeId> = func.param_types().collect();
        let ret = func.ret;
        self.types.func(params, ret)
    }

    pub fn find_function(&self, name: &str) -> Option<FuncId> {
        self.functions.iter().position(|f| f.name == name).map(|i| FuncId(i as u32))
    }
}
