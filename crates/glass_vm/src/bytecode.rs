//! The bytecode: register-based (as in Lua 5), type-specialized instructions.
//!
//! * Each IR function compiles to a [`Proto`]. IR local `i` is register `i`; constants in
//!   operand positions are loaded into temporaries after the locals; the **call area** sits
//!   at the top of the frame. Calls use overlapping register windows: arguments are written
//!   to the call area, and the callee's frame starts there, so its parameters are already in
//!   place.
//! * Instructions are a 12-byte `Copy` enum. Rarely used details (intrinsic call sites,
//!   places, chains, checks) live in per-proto side tables indexed by the instruction.
//! * `spans[pc]` is the source span of `code[pc]`, for panic reports and traces.

use crate::value::Value;
use glass_ir::{BinOp, CheckKind, FileId, FuncId, Intrinsic, Span, TypeId};

pub type R = u16;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cmp {
    Lt,
    Le,
    Gt,
    Ge,
    Eq,
    Ne,
}

impl Cmp {
    pub fn negate(self) -> Cmp {
        match self {
            Cmp::Lt => Cmp::Ge,
            Cmp::Le => Cmp::Gt,
            Cmp::Gt => Cmp::Le,
            Cmp::Ge => Cmp::Lt,
            Cmp::Eq => Cmp::Ne,
            Cmp::Ne => Cmp::Eq,
        }
    }

    #[inline(always)]
    pub fn int(self, a: i64, b: i64) -> bool {
        match self {
            Cmp::Lt => a < b,
            Cmp::Le => a <= b,
            Cmp::Gt => a > b,
            Cmp::Ge => a >= b,
            Cmp::Eq => a == b,
            Cmp::Ne => a != b,
        }
    }

    #[inline(always)]
    pub fn float(self, a: f64, b: f64) -> bool {
        match self {
            Cmp::Lt => a < b,
            Cmp::Le => a <= b,
            Cmp::Gt => a > b,
            Cmp::Ge => a >= b,
            Cmp::Eq => a == b,
            Cmp::Ne => a != b,
        }
    }
}

/// Integer operators that aren't hot enough for their own instruction.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IntOp {
    Shl,
    Shr,
    And,
    Or,
    Xor,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConcatKind {
    Str,
    List,
    Bytes,
}

#[derive(Clone, Copy, Debug)]
pub enum Op {
    Nop,
    /// `dst = src` (clone).
    Copy {
        dst: R,
        src: R,
    },
    /// `dst = src`, leaving `src` uninitialized.
    Move {
        dst: R,
        src: R,
    },
    LoadK {
        dst: R,
        k: u32,
    },
    LoadInt {
        dst: R,
        v: i32,
    },
    LoadUnit {
        dst: R,
    },
    // ---- Int (overflow-checked) ----
    AddI {
        dst: R,
        a: R,
        b: R,
    },
    SubI {
        dst: R,
        a: R,
        b: R,
    },
    MulI {
        dst: R,
        a: R,
        b: R,
    },
    DivI {
        dst: R,
        a: R,
        b: R,
    },
    RemI {
        dst: R,
        a: R,
        b: R,
    },
    AddIK {
        dst: R,
        a: R,
        k: i16,
    },
    SubIK {
        dst: R,
        a: R,
        k: i16,
    },
    IntOp {
        dst: R,
        a: R,
        b: R,
        op: IntOp,
    },
    NegI {
        dst: R,
        a: R,
    },
    BitNot {
        dst: R,
        a: R,
    },
    // ---- Float (IEEE, never panic) ----
    AddF {
        dst: R,
        a: R,
        b: R,
    },
    SubF {
        dst: R,
        a: R,
        b: R,
    },
    MulF {
        dst: R,
        a: R,
        b: R,
    },
    DivF {
        dst: R,
        a: R,
        b: R,
    },
    RemF {
        dst: R,
        a: R,
        b: R,
    },
    NegF {
        dst: R,
        a: R,
    },
    // ---- comparisons and logic ----
    Not {
        dst: R,
        a: R,
    },
    CmpI {
        dst: R,
        a: R,
        b: R,
        op: Cmp,
    },
    CmpIK {
        dst: R,
        a: R,
        k: i16,
        op: Cmp,
    },
    CmpF {
        dst: R,
        a: R,
        b: R,
        op: Cmp,
    },
    /// Structural comparison (`==` on any type, `<` on orderable types).
    CmpV {
        dst: R,
        a: R,
        b: R,
        op: Cmp,
    },
    /// `a + b` on String, List or Bytes; `mv` takes `a` (so a unique left side grows in place).
    Concat {
        dst: R,
        a: R,
        b: R,
        kind: ConcatKind,
        mv: bool,
    },
    // ---- control ----
    Jmp {
        t: u32,
    },
    JmpIf {
        c: R,
        t: u32,
    },
    JmpIfNot {
        c: R,
        t: u32,
    },
    /// Jumps when `a op b` (Int).
    JCmpI {
        a: R,
        b: R,
        op: Cmp,
        t: u32,
    },
    JCmpIK {
        a: R,
        k: i16,
        op: Cmp,
        t: u32,
    },
    /// Jumps on an enum tag through `switch_tables[table]`.
    Switch {
        v: R,
        table: u32,
    },
    /// Jumps on an Int/Char/Bool through `int_tables[table]`.
    SwitchInt {
        v: R,
        table: u32,
    },
    Ret {
        src: R,
    },
    // ---- calls ----
    /// Calls `func` with its arguments in `base..`; the callee's frame starts at `base`.
    Call {
        dst: R,
        func: u32,
        base: R,
    },
    CallClosure {
        dst: R,
        f: R,
        base: R,
        n: u16,
    },
    Intr {
        dst: R,
        site: u32,
    },
    CallMut {
        site: u32,
    },
    // ---- aggregates (operands in `base..base+n`, moved out) ----
    MakeRecord {
        dst: R,
        base: R,
        n: u16,
    },
    MakeVariant {
        dst: R,
        tag: u16,
        base: R,
        n: u16,
    },
    MakeList {
        dst: R,
        base: R,
        n: u16,
    },
    /// `n` key/value pairs.
    MakeMap {
        dst: R,
        base: R,
        n: u16,
    },
    MakeClosure {
        dst: R,
        func: u32,
        base: R,
        n: u16,
    },
    // ---- reads and writes ----
    GetField {
        dst: R,
        src: R,
        i: u16,
    },
    GetIndex {
        dst: R,
        list: R,
        idx: R,
    },
    GetTag {
        dst: R,
        src: R,
    },
    ListLen {
        dst: R,
        src: R,
    },
    ReadPlace {
        dst: R,
        place: u32,
    },
    SetField {
        obj: R,
        i: u16,
        src: R,
        mv: bool,
    },
    SetIndex {
        list: R,
        idx: R,
        src: R,
        mv: bool,
    },
    StorePlace {
        place: u32,
        src: R,
        mv: bool,
    },
    ModifyPlace {
        place: u32,
        src: R,
        op: BinOp,
    },
    ListPush {
        list: R,
        src: R,
        mv: bool,
    },
    // ---- the rest ----
    Interp {
        dst: R,
        site: u32,
    },
    Chain {
        dst: R,
        site: u32,
    },
    Check {
        c: R,
        site: u32,
    },
    CheckInv {
        place: u32,
    },
    ScopeEnter {
        dst: R,
    },
    ScopeExit {
        scope: R,
        cancel: bool,
    },
    Spawn {
        dst: R,
        scope: R,
        body: R,
    },
    Join {
        dst: R,
        task: R,
    },
    Dbg {
        dst: R,
        src: R,
        site: u32,
    },
    Panic {
        msg: R,
        todo: bool,
    },
    Unreachable,
}

/// A compiled place: the base register and its steps.
#[derive(Clone, Debug)]
pub struct CPlace {
    pub base: R,
    pub proj: Vec<CProj>,
    /// The type of the value at the place.
    pub ty: TypeId,
}

#[derive(Clone, Copy, Debug)]
pub enum CProj {
    Field(u32),
    VField(u32),
    Index(R),
    /// A map key and its type (for the missing-key message).
    Key(R, TypeId),
}

#[derive(Clone, Debug)]
pub struct IntrSite {
    pub intr: Intrinsic,
    pub base: R,
    pub n: u16,
    /// Operand types (receiver first).
    pub arg_tys: Vec<TypeId>,
    /// The destination type.
    pub ret: TypeId,
}

#[derive(Clone, Debug)]
pub enum CMutCallee {
    Func(u32),
    Intrinsic(Intrinsic),
}

#[derive(Clone, Debug)]
pub struct CallMutSite {
    pub place: u32,
    pub callee: CMutCallee,
    /// For a function callee, the receiver goes to `base` and the arguments to `base+1..`;
    /// for an intrinsic, the arguments are at `base..`.
    pub base: R,
    pub n: u16,
    pub dst: Option<R>,
    pub arg_tys: Vec<TypeId>,
    pub ret: TypeId,
}

#[derive(Clone, Debug)]
pub enum CSource {
    List(R),
    Range { start: R, end: R, inclusive: bool },
}

#[derive(Clone, Copy, Debug)]
pub enum CStage {
    Map(R),
    Filter(R),
    FlatMap(R),
    Enumerate,
    Zip(R),
    Take(R),
    Skip(R),
}

#[derive(Clone, Copy, Debug)]
pub enum CSink {
    ToList,
    Any(R),
    All(R),
    Find(R),
    First,
    Fold { init: R, f: R },
    SumInt,
    SumFloat,
    Len,
}

#[derive(Clone, Debug)]
pub struct ChainSite {
    pub source: CSource,
    pub stages: Vec<CStage>,
    pub sink: CSink,
}

#[derive(Clone, Debug)]
pub enum CPart {
    Lit(String),
    Show(R, TypeId),
}

#[derive(Clone, Debug)]
pub struct CheckSite {
    pub kind: CheckKind,
    /// Power-assert parts: register and type of each `AssertPart`.
    pub parts: Vec<(R, TypeId)>,
}

#[derive(Clone, Debug)]
pub struct DbgSite {
    pub text: String,
    pub ty: TypeId,
}

/// One compiled function.
#[derive(Debug)]
pub struct Proto {
    pub func: FuncId,
    /// The IR function had no body: calling it is an internal error.
    pub missing: bool,
    pub name: String,
    pub nparams: u16,
    pub ncaptures: u16,
    pub nregs: u32,
    /// The first register of the call area (native frames start their callees here).
    pub call_area: u32,
    pub var_self: bool,
    pub code: Vec<Op>,
    pub spans: Vec<Span>,
    pub file: Option<FileId>,
    pub consts: Vec<Value>,
    pub switch_tables: Vec<Vec<u32>>,
    pub int_tables: Vec<(Vec<(i64, u32)>, u32)>,
    pub intr_sites: Vec<IntrSite>,
    pub places: Vec<CPlace>,
    pub callmut_sites: Vec<CallMutSite>,
    pub chain_sites: Vec<ChainSite>,
    pub interp_sites: Vec<Vec<CPart>>,
    pub check_sites: Vec<CheckSite>,
    pub dbg_sites: Vec<DbgSite>,
    /// Parameter names and types, for argument values in stack traces.
    pub params: Vec<(String, TypeId)>,
    /// The type of every IR local (registers `0..locals.len()`).
    pub local_types: Vec<TypeId>,
}
