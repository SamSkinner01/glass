//! The typed output of checking one body: what IR lowering consumes.
//!
//! A [`Body`] exists for every function and method with a body, every
//! test, every struct with invariants and every constant. It refers to the
//! syntax tree of its module ([`crate::Module::ast`]) by [`ExprId`] and
//! [`PatId`]. All types in it are fully resolved: no [`Ty::Var`]. A body
//! that had errors may contain [`Ty::Error`]; lowering only runs on programs
//! without errors.

use crate::program::{AdtRef, ItemId, ModId};
use crate::ty::{EffectSet, FnTy, Ty};
use glass_diag::Span;
use glass_syntax::ast::{ExprId, PatId};
use rustc_hash::FxHashMap;

/// A local binding (parameter, `self`, `let`/`var`, pattern binding, lambda
/// parameter, property-test input, struct field inside an invariant),
/// unique within its [`Body`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct BindingId(pub u32);

impl BindingId {
    pub fn index(self) -> usize {
        self.0 as usize
    }
}

#[derive(Clone, Debug)]
pub struct Binding {
    pub name: String,
    pub ty: Ty,
    /// Declared with `var` (or `var self`).
    pub is_var: bool,
    pub span: Span,
    pub kind: BindingKind,
    /// The innermost lambda this binding belongs to (`None`: the body itself).
    pub lambda: Option<ExprId>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BindingKind {
    /// `self` or `var self`.
    SelfParam,
    /// The n-th parameter after `self`.
    Param(u32),
    /// A `let` or `var` statement's pattern.
    Let,
    /// A `match` arm or `for` pattern.
    Pattern,
    LambdaParam,
    TestInput,
    /// A struct field, inside the struct's invariants.
    Field(u32),
}

/// What a name or path expression resolves to. Recorded on `Name`, `Field`
/// (when it isn't a field access), `SelfValue`, and the callee of calls.
#[derive(Clone, Debug, PartialEq)]
pub enum Res {
    Local(BindingId),
    /// A function used as a value (`xs.map(double)`), with its instantiation.
    Fn { item: ItemId, type_args: Vec<Ty> },
    /// A top-level, `impl` or std constant (`MAX_RETRIES`, `Int.MAX`, `math.PI`).
    Const(ItemId),
    /// A variant value without payload (`None`, `Shape.Empty`).
    Variant { adt: AdtRef, variant: u32, type_args: Vec<Ty> },
    /// A struct field access `base.name`: field index in the struct definition.
    Field { adt: ItemId, index: u32 },
    /// An intermediate path segment: a module (`json` in `json.decode`).
    Module(ModId),
    /// An intermediate path segment: a type (`Point` in `Point.origin()`).
    Type(crate::program::Owner),
}

/// How a call was resolved. Recorded on `Call` and `MethodCall` expressions.
#[derive(Clone, Debug)]
pub struct CallInfo {
    pub callee: Callee,
    /// The instantiation of the callee's generics (impl generics first, then
    /// the function's own; for a variant, the enum's).
    pub type_args: Vec<Ty>,
    /// One slot per declared parameter, in declaration order (the receiver
    /// excluded). Lowering fills `Default` from [`crate::ParamSig::default`].
    pub args: Vec<ArgSlot>,
    /// The receiver of a method call.
    pub receiver: Option<Receiver>,
    /// Concrete effects this call performs (declared effects of the callee
    /// plus those of the function values it receives).
    pub effects: EffectSet,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Callee {
    /// A user or std function, method or static function.
    Fn(ItemId),
    /// A variant constructor: `Shape.Circle(radius: 1.0)`, `Some(x)`.
    Variant { adt: AdtRef, variant: u32 },
    /// A call through a function value. For `Call`, the callee expression
    /// is the value; for `MethodCall`, it is the struct field named by the
    /// method (`self.handler(req)` calls field `handler`).
    Value { field: Option<(ItemId, u32)> },
}

#[derive(Clone, Debug, PartialEq)]
pub enum ArgSlot {
    Expr(ExprId),
    Default,
}

#[derive(Clone, Debug)]
pub struct Receiver {
    pub expr: ExprId,
    /// For a `var self` method: the place it mutates.
    pub place: Option<Place>,
}

/// A place (§4.3): a `var` binding followed by projections.
#[derive(Clone, Debug, PartialEq)]
pub struct Place {
    pub root: BindingId,
    pub projs: Vec<Proj>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Proj {
    /// A struct field, by index in the struct definition.
    Field { adt: ItemId, index: u32 },
    /// A tuple element.
    Tuple(u32),
    /// `[index]` on a `List` (Int index) or `Map` (key).
    Index { index: ExprId, map: bool },
}

/// A lambda's parameters, captures (by value, in order of first use) and type.
#[derive(Clone, Debug)]
pub struct LambdaInfo {
    pub params: Vec<BindingId>,
    pub captures: Vec<BindingId>,
    pub ty: FnTy,
}

/// What a pattern resolves to.
#[derive(Clone, Debug, PartialEq)]
pub enum PatRes {
    Binding(BindingId),
    /// A variant pattern; `fields` maps payload field indices (declaration
    /// order) to the sub-pattern matching it. Fields not listed are ignored
    /// (`..`). For `Some(p)`, `Ok(p)`, `Err(p)` the payload is field 0.
    Variant { adt: AdtRef, variant: u32, fields: Vec<(u32, PatId)> },
}

/// A reference to a declaration, for `glass find`, renames and unused-import checks.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RefTarget {
    Item(ItemId),
    Variant(ItemId, u32),
    Field(ItemId, u32),
    /// A parameter of a function, named at a call site (`resize(width: 3)`).
    Param(ItemId, u32),
}

/// The typed output of one body.
#[derive(Clone, Debug, Default)]
pub struct Body {
    pub item: Option<ItemId>,
    pub module: Option<ModId>,
    /// Every binding; parameters first (`self`, then declared parameters).
    pub bindings: Vec<Binding>,
    pub params: Vec<BindingId>,
    pub(crate) expr_base: u32,
    pub(crate) expr_types: Vec<Ty>,
    pub(crate) pat_base: u32,
    pub(crate) pat_types: Vec<Ty>,
    pub res: FxHashMap<ExprId, Res>,
    pub pat_res: FxHashMap<PatId, PatRes>,
    pub calls: FxHashMap<ExprId, CallInfo>,
    pub lambdas: FxHashMap<ExprId, LambdaInfo>,
    /// The place of every assignment target (keyed by the target expression).
    pub places: FxHashMap<ExprId, Place>,
    /// Struct-literal shorthand fields (`Point { x, y }`): (struct literal,
    /// position in its field list) to the binding read.
    pub shorthand: FxHashMap<(ExprId, u32), BindingId>,
    /// Concrete effects the body performs (lambdas only count where they
    /// are called or passed on); `spawn` is never included.
    pub effects: EffectSet,
    /// Every reference to a declaration, with the span of the name.
    pub refs: Vec<(RefTarget, Span)>,
    /// Spans where each binding is referenced, reads and assignments
    /// (indexed by binding).
    pub binding_uses: Vec<Vec<Span>>,
    /// Module-level names (imports) the body used.
    pub(crate) used_scope_names: Vec<String>,
}

impl Body {
    /// The type of an expression in this body.
    pub fn expr_ty(&self, id: ExprId) -> &Ty {
        static ERR: Ty = Ty::Error;
        id.0.checked_sub(self.expr_base).and_then(|i| self.expr_types.get(i as usize)).unwrap_or(&ERR)
    }
    /// The type of a pattern in this body.
    pub fn pat_ty(&self, id: PatId) -> &Ty {
        static ERR: Ty = Ty::Error;
        id.0.checked_sub(self.pat_base).and_then(|i| self.pat_types.get(i as usize)).unwrap_or(&ERR)
    }
    pub fn binding(&self, id: BindingId) -> &Binding {
        &self.bindings[id.index()]
    }
    /// Every expression id with a recorded type, and the type.
    pub fn expr_types(&self) -> impl Iterator<Item = (ExprId, &Ty)> {
        self.expr_types.iter().enumerate().map(move |(i, t)| (ExprId(self.expr_base + i as u32), t))
    }
}
