//! The Glass syntax tree.
//!
//! # How the pieces fit
//!
//! A source file parses to a [`File`]: a list of top-level [`Item`]s plus every
//! comment in the file ([`File::comments`]), in source order. Items are
//! functions, structs, enums, `impl` blocks, constants, tests and `use`
//! declarations ([`ItemKind`]). An `impl` block holds its methods and
//! constants as nested `Item`s, so `pub` and `///` docs work the same way at
//! both levels.
//!
//! Function bodies, test bodies and every `{ ... }` expression are [`Block`]s:
//! a list of [`Stmt`]s. A block's value is its last statement when that
//! statement is an expression statement ([`Block::tail`]). Statements are
//! `let`/`var` bindings, assignments (including compound assignment) to a
//! place, and expression statements. Everything else is an [`Expr`]:
//! control flow (`if`, `match`, `for`, `while`, `break`, `continue`,
//! `return`), `scope`/`spawn`, lambdas, calls, literals and so on.
//! Patterns ([`Pat`]) appear in `let`, `for`, and `match` arms. Types
//! ([`Type`]) appear in signatures, annotations, struct fields and test
//! inputs.
//!
//! # Spans and ids
//!
//! Every node has a [`Span`] of byte offsets into the source. Every
//! expression has an [`ExprId`] and every pattern a [`PatId`]. Ids are dense
//! (`0..File::expr_count` and `0..File::pat_count`) and unique within one
//! file, so later passes can keep side tables in plain vectors indexed by id
//! (types of expressions, resolutions of names, and so on).
//!
//! # What the parser does *not* decide
//!
//! The parser is purely syntactic, so some distinctions are left to name
//! resolution:
//! - `a.b` is always [`ExprKind::Field`] and `a.b(x)` is always
//!   [`ExprKind::MethodCall`], whether `a` turns out to be a value, a module
//!   (`json.decode(t)`), or a type (`Point.origin()`, `Shape.Circle(radius: 1.0)`).
//! - `Self` is an ordinary identifier: [`ExprKind::Name`] in expressions and
//!   a one-segment [`TypeKind::Named`] in types.
//! - Holes (`todo()`, `todo("note")`) are ordinary calls of the prelude
//!   function `todo`.
//! - In a variant pattern, `Shape.Circle(radius)` and `Some(x)` have the same
//!   shape ([`FieldPat`] with no name). For user variants an unnamed field
//!   pattern must be a binding named after the field; for the prelude
//!   constructors `Some`, `Ok` and `Err` it is the positional payload pattern.
//! - A single identifier pattern starting with an uppercase letter (`None`,
//!   `Empty`) is a [`PatKind::Variant`] without arguments; any other single
//!   identifier is a [`PatKind::Binding`]. Naming case is enforced, so this is
//!   unambiguous.
//!
//! # Recovery
//!
//! The parser always produces a tree, even for broken input.
//! [`ExprKind::Error`], [`PatKind::Error`], [`TypeKind::Error`] and
//! [`ItemKind::Error`] mark places where something unparseable was skipped,
//! and an [`Ident`] with an empty name marks a missing name (for example the
//! field of a dangling `foo.`, which the language server completes).
//! Consumers should stay quiet about `Error` nodes: the parser has already
//! reported them. Recovery can also skip tokens without leaving a node;
//! [`File::syntax_errors`] says where every syntax error was reported.
//!
//! # Comments
//!
//! All comments, including `///` doc comments, are in [`File::comments`]
//! for the formatter. Doc comments are also attached, as cooked text, to the
//! item, field or variant they precede ([`Doc`]).

use glass_diag::Span;

/// Dense index of an expression within its [`File`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ExprId(pub u32);

/// Dense index of a pattern within its [`File`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct PatId(pub u32);

impl ExprId {
    /// The id as a vector index.
    pub fn index(self) -> usize {
        self.0 as usize
    }
}

impl PatId {
    /// The id as a vector index.
    pub fn index(self) -> usize {
        self.0 as usize
    }
}

/// How a file was parsed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ParseMode {
    /// An ordinary `.gls` source file.
    Normal,
    /// Declaration-only mode (`glass outline` output and ```` ```glass-outline ````
    /// blocks): functions may omit their bodies and constants their values.
    Outline,
    /// A documentation snippet: top-level statements are allowed and are
    /// collected into one synthetic function (see [`FnDecl::synthetic`]).
    Snippet,
}

/// A parsed source file.
#[derive(Clone, Debug)]
pub struct File {
    /// Top-level items in source order.
    pub items: Vec<Item>,
    /// Every comment in the file, in source order (doc comments included).
    pub comments: Vec<Comment>,
    /// Number of expression ids handed out: every [`ExprId`] is below this.
    pub expr_count: u32,
    /// Number of pattern ids handed out: every [`PatId`] is below this.
    pub pat_count: u32,
    /// The whole file.
    pub span: Span,
    /// How the file was parsed.
    pub mode: ParseMode,
    /// Where the lexer and parser reported errors, in source order. Recovery
    /// may have skipped code there, so later passes stay quiet about what
    /// that could cause (the checker's unused-value and unused-binding lints).
    pub syntax_errors: Vec<Span>,
}

/// A `//` or `///` comment.
#[derive(Clone, Debug, PartialEq)]
pub struct Comment {
    pub kind: CommentKind,
    pub span: Span,
    /// The full source text, including the leading slashes.
    pub text: String,
}

/// Which kind of comment.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CommentKind {
    /// `// ...`
    Line,
    /// `/// ...`, attached to the next item, field or variant.
    Doc,
}

/// A name. An empty `name` means the name was missing (parse recovery).
#[derive(Clone, Debug, PartialEq)]
pub struct Ident {
    pub name: String,
    pub span: Span,
}

impl Ident {
    /// True when the parser found no name here.
    pub fn is_missing(&self) -> bool {
        self.name.is_empty()
    }
}

/// A dotted path such as `std.json`, `Shape.Circle` or `http.Response`.
#[derive(Clone, Debug, PartialEq)]
pub struct Path {
    pub segments: Vec<Ident>,
    pub span: Span,
}

impl Path {
    /// The segments joined with `.`.
    pub fn to_dotted(&self) -> String {
        self.segments.iter().map(|s| s.name.as_str()).collect::<Vec<_>>().join(".")
    }

    /// The last segment.
    pub fn last(&self) -> &Ident {
        self.segments.last().expect("paths have at least one segment")
    }
}

/// The text of the `///` comments before a declaration, with the `///` and
/// one following space removed from each line, joined with `\n`.
#[derive(Clone, Debug, PartialEq)]
pub struct Doc {
    pub text: String,
    pub span: Span,
}

// ---------------------------------------------------------------------------
// Items
// ---------------------------------------------------------------------------

/// A top-level declaration, or a member of an `impl` block.
#[derive(Clone, Debug)]
pub struct Item {
    pub kind: ItemKind,
    /// Declared with `pub`.
    pub is_pub: bool,
    /// The `///` comment directly before the item, if any.
    pub docs: Option<Doc>,
    /// From the first token (`pub` or the keyword) to the end; excludes docs.
    pub span: Span,
}

/// The kinds of item.
#[derive(Clone, Debug)]
pub enum ItemKind {
    Fn(FnDecl),
    Struct(StructDecl),
    Enum(EnumDecl),
    Impl(ImplDecl),
    Const(ConstDecl),
    Test(TestDecl),
    Use(UseDecl),
    /// Something that couldn't be parsed as an item; already reported.
    Error,
}

/// `fn name[T: Bound](self, p: T = default) -> R uses e requires c ensures c { body }`.
#[derive(Clone, Debug)]
pub struct FnDecl {
    pub name: Ident,
    pub generics: Vec<GenericParam>,
    /// `self` or `var self` as the first parameter (methods only).
    pub self_param: Option<SelfParam>,
    /// The parameters after `self`.
    pub params: Vec<Param>,
    /// The parenthesized parameter list, parentheses included.
    pub params_span: Span,
    /// The return type; `None` means `()`.
    pub ret: Option<Type>,
    /// Effects after `uses`.
    pub uses: Vec<Ident>,
    /// `requires` clauses (preconditions), in order.
    pub requires: Vec<Expr>,
    /// `ensures` clauses (postconditions), in order. Inside these,
    /// `result` parses as [`ExprKind::Result`] and `old(e)` as [`ExprKind::Old`].
    pub ensures: Vec<Expr>,
    /// The body; `None` for a declaration in outline mode (or when missing).
    pub body: Option<Block>,
    /// True for the function [`ParseMode::Snippet`] creates to hold a
    /// snippet's loose statements. Its name is `__snippet__`.
    pub synthetic: bool,
}

/// A generic parameter: `T`, `K: Hash`, `T: Hash + Ord`.
#[derive(Clone, Debug)]
pub struct GenericParam {
    pub name: Ident,
    /// Bounds after `:`, separated by `+`. Only `Eq`, `Hash`, `Ord`, `Show`
    /// and `Json` are meaningful; the checker enforces that.
    pub bounds: Vec<Ident>,
    pub span: Span,
}

/// `self` (reads the receiver) or `var self` (mutates it).
#[derive(Clone, Debug)]
pub struct SelfParam {
    pub is_var: bool,
    pub span: Span,
}

/// A named function parameter: `name: Type` or `name: Type = default`.
#[derive(Clone, Debug)]
pub struct Param {
    pub name: Ident,
    pub ty: Type,
    /// Default value; must be a literal (checked later).
    pub default: Option<Expr>,
    pub span: Span,
}

/// `struct Name[T] requires inv, ... { field: Type, ... }`.
#[derive(Clone, Debug)]
pub struct StructDecl {
    pub name: Ident,
    pub generics: Vec<GenericParam>,
    /// Invariants: the `requires` clauses before `{`. Field names are in scope.
    pub invariants: Vec<Expr>,
    pub fields: Vec<FieldDecl>,
    /// The braces, inclusive.
    pub body_span: Span,
}

/// A struct field or enum payload field:
/// `name: Type as "wireName" = default`.
#[derive(Clone, Debug)]
pub struct FieldDecl {
    pub docs: Option<Doc>,
    pub name: Ident,
    pub ty: Type,
    /// The name used in JSON, CSV and command-line flags (`as "..."`).
    pub wire_name: Option<WireName>,
    /// Default value; must be a literal (checked later).
    pub default: Option<Expr>,
    pub span: Span,
}

/// A wire name: the string after `as` on a field or variant.
#[derive(Clone, Debug, PartialEq)]
pub struct WireName {
    pub value: String,
    pub span: Span,
}

/// `enum Name[T] { Variant(field: Type), Unit, ... }`.
#[derive(Clone, Debug)]
pub struct EnumDecl {
    pub name: Ident,
    pub generics: Vec<GenericParam>,
    pub variants: Vec<VariantDecl>,
    /// The braces, inclusive.
    pub body_span: Span,
}

/// One enum variant: `Circle(radius: Float) as "circle"`.
#[derive(Clone, Debug)]
pub struct VariantDecl {
    pub docs: Option<Doc>,
    pub name: Ident,
    /// Payload fields; `None` when the variant has no parentheses.
    pub fields: Option<Vec<FieldDecl>>,
    pub wire_name: Option<WireName>,
    pub span: Span,
}

/// `impl Type { members }`. The target may carry type parameters
/// (`impl List[T]`); the checker decides which names are parameters.
#[derive(Clone, Debug)]
pub struct ImplDecl {
    pub target: Type,
    /// Methods, static functions and constants ([`ItemKind::Fn`] and
    /// [`ItemKind::Const`] only).
    pub members: Vec<Item>,
    /// The braces, inclusive.
    pub body_span: Span,
}

/// `const NAME: Type = value`. In outline mode the value may be absent.
#[derive(Clone, Debug)]
pub struct ConstDecl {
    pub name: Ident,
    pub ty: Option<Type>,
    pub value: Option<Expr>,
}

/// `test "name" for x: T in a..b, ... requires cond, ... { body }`.
#[derive(Clone, Debug)]
pub struct TestDecl {
    /// The test's description (the string literal's text).
    pub name: String,
    pub name_span: Span,
    /// Property-test inputs after `for`; empty for an example test.
    pub inputs: Vec<TestInput>,
    /// Input filters after `requires`.
    pub requires: Vec<Expr>,
    pub body: Block,
}

/// One property-test input: `name: Type` or `name: Type in a..b`.
#[derive(Clone, Debug)]
pub struct TestInput {
    pub name: Ident,
    pub ty: Type,
    pub range: Option<RangeBound>,
    pub span: Span,
}

/// The `a..b` or `a..=b` bounding a test input.
#[derive(Clone, Debug)]
pub struct RangeBound {
    pub start: Expr,
    pub end: Expr,
    /// `..=` rather than `..`.
    pub inclusive: bool,
    pub span: Span,
}

/// `use a.b` (imports module `b`) or `use a.b.{x, y as z}` (imports items).
#[derive(Clone, Debug)]
pub struct UseDecl {
    pub path: Path,
    /// The braced list; `None` for a plain module import.
    pub items: Option<Vec<UseItem>>,
}

/// One name in `use a.b.{...}`, optionally renamed with `as`.
#[derive(Clone, Debug)]
pub struct UseItem {
    pub name: Ident,
    pub alias: Option<Ident>,
    pub span: Span,
}

// ---------------------------------------------------------------------------
// Types
// ---------------------------------------------------------------------------

/// A type expression.
#[derive(Clone, Debug)]
pub struct Type {
    pub kind: TypeKind,
    pub span: Span,
}

/// The kinds of type expression.
#[derive(Clone, Debug)]
pub enum TypeKind {
    /// `Int`, `List[T]`, `Map[K, V]`, `http.Response`, `Self`, `T`.
    Named { path: Path, args: Vec<Type> },
    /// `()` (unit, no elements), `(A, B)`, or `(A,)`.
    Tuple(Vec<Type>),
    /// `fn(A, B) -> R uses e1, e2`. `ret: None` means `()`.
    Fn { params: Vec<Type>, ret: Option<Box<Type>>, uses: Vec<Ident> },
    /// `(T)`: kept so that `-> (fn(A) -> B uses io)` round-trips.
    Paren(Box<Type>),
    /// Unparseable type; already reported.
    Error,
}

// ---------------------------------------------------------------------------
// Statements and blocks
// ---------------------------------------------------------------------------

/// `{ stmt* }`.
#[derive(Clone, Debug)]
pub struct Block {
    pub stmts: Vec<Stmt>,
    /// The braces, inclusive. A match arm's bare assignment has no braces:
    /// its block's span is the statement's (see [`Block::bare_assignment`]).
    pub span: Span,
}

impl Block {
    /// The block's value expression: its last statement if that is an
    /// expression statement.
    pub fn tail(&self) -> Option<&Expr> {
        match self.stmts.last() {
            Some(Stmt { kind: StmtKind::Expr(e), .. }) => Some(e),
            _ => None,
        }
    }

    /// The assignment, when this block is the body of a match arm written
    /// `pattern => place = value` (or `place op= value`). The parser makes
    /// that body a block holding just the assignment, as if it were written
    /// `pattern => { place = value }`, but without braces: the block's span
    /// is the statement's. Its value is `()`.
    pub fn bare_assignment(&self) -> Option<&Stmt> {
        match self.stmts.as_slice() {
            [s @ Stmt { kind: StmtKind::Assign { .. }, span }] if *span == self.span => Some(s),
            _ => None,
        }
    }
}

/// One statement.
#[derive(Clone, Debug)]
pub struct Stmt {
    pub kind: StmtKind,
    pub span: Span,
}

/// The kinds of statement.
#[derive(Clone, Debug)]
pub enum StmtKind {
    /// `let pat: Type = value` (`is_var: false`) or `var pat = value`.
    Let { is_var: bool, pat: Pat, ty: Option<Type>, value: Expr },
    /// `place = value` or `place op= value`. `target` is syntactically a
    /// place: a name, `self`, or a chain of `.field`, `.0` and `[index]`.
    Assign { target: Expr, op: AssignOp, value: Expr },
    /// An expression used as a statement (or as the block's value).
    Expr(Expr),
}

/// `=` and the compound assignment operators.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AssignOp {
    Assign,
    Add,
    Sub,
    Mul,
    Div,
    Rem,
    BitAnd,
    BitOr,
    BitXor,
    Shl,
    Shr,
}

impl AssignOp {
    /// The operator's spelling.
    pub fn as_str(self) -> &'static str {
        match self {
            AssignOp::Assign => "=",
            AssignOp::Add => "+=",
            AssignOp::Sub => "-=",
            AssignOp::Mul => "*=",
            AssignOp::Div => "/=",
            AssignOp::Rem => "%=",
            AssignOp::BitAnd => "&=",
            AssignOp::BitOr => "|=",
            AssignOp::BitXor => "^=",
            AssignOp::Shl => "<<=",
            AssignOp::Shr => ">>=",
        }
    }

    /// The binary operator a compound assignment applies.
    pub fn binary(self) -> Option<BinaryOp> {
        Some(match self {
            AssignOp::Assign => return None,
            AssignOp::Add => BinaryOp::Add,
            AssignOp::Sub => BinaryOp::Sub,
            AssignOp::Mul => BinaryOp::Mul,
            AssignOp::Div => BinaryOp::Div,
            AssignOp::Rem => BinaryOp::Rem,
            AssignOp::BitAnd => BinaryOp::BitAnd,
            AssignOp::BitOr => BinaryOp::BitOr,
            AssignOp::BitXor => BinaryOp::BitXor,
            AssignOp::Shl => BinaryOp::Shl,
            AssignOp::Shr => BinaryOp::Shr,
        })
    }
}

// ---------------------------------------------------------------------------
// Expressions
// ---------------------------------------------------------------------------

/// An expression.
#[derive(Clone, Debug)]
pub struct Expr {
    pub id: ExprId,
    pub kind: ExprKind,
    pub span: Span,
}

/// The kinds of expression.
#[derive(Clone, Debug)]
pub enum ExprKind {
    /// An integer literal. `value` is `None` when it doesn't fit in 64 bits;
    /// the literal's spelling is the source text under the span. Hex, octal
    /// and binary literals above `Int.MAX` keep their unsigned value; the
    /// checker decides what they mean.
    Int { value: Option<u64> },
    /// A float literal.
    Float { value: f64 },
    /// `true` or `false`.
    Bool(bool),
    /// A character literal.
    Char(char),
    /// A string literal, possibly with interpolation.
    Str(StrLit),
    /// A plain name: a local, function, module, type, constant or `Self`.
    Name(Ident),
    /// `self` inside a method.
    SelfValue,
    /// `result` inside an `ensures` clause: the function's return value.
    Result,
    /// `old(expr)` inside an `ensures` clause: `expr` evaluated on entry.
    Old(Box<Expr>),
    /// `(expr)`. Semantically transparent; kept for the formatter.
    Paren(Box<Expr>),
    /// `()` (unit: no elements), `(a, b)`, or `(a,)`.
    Tuple(Vec<Expr>),
    /// `[a, b, c]` or `[]`.
    List(Vec<Expr>),
    /// `[k: v, ...]` or `[:]` (no entries).
    Map(Vec<MapEntry>),
    /// `Path { field: value, shorthand, ... }`.
    StructLit { path: Path, fields: Vec<FieldInit>, fields_span: Span },
    /// `base.name`. `name` is missing (empty) for a dangling `base.`.
    Field { base: Box<Expr>, name: Ident },
    /// `base.0`: a tuple element.
    TupleField { base: Box<Expr>, index: u32, index_span: Span },
    /// `base[index]`.
    Index { base: Box<Expr>, index: Box<Expr> },
    /// `callee(args)`, where `callee` isn't a `.name` (see `MethodCall`).
    Call { callee: Box<Expr>, args: Vec<Arg>, args_span: Span },
    /// `receiver.method(args)`. `receiver` may turn out to be a module or a
    /// type, making this a qualified call or a variant constructor.
    MethodCall { receiver: Box<Expr>, method: Ident, args: Vec<Arg>, args_span: Span },
    /// `-x` or `!x`.
    Unary { op: UnaryOp, operand: Box<Expr> },
    /// `lhs op rhs`.
    Binary { op: BinaryOp, lhs: Box<Expr>, rhs: Box<Expr> },
    /// `start..end` or `start..=end`.
    Range { start: Box<Expr>, end: Box<Expr>, inclusive: bool },
    /// `expr?`.
    Try(Box<Expr>),
    /// `if cond { ... } else ...`. `else_branch` is a [`ExprKind::Block`]
    /// or another [`ExprKind::If`].
    If { cond: Box<Expr>, then_block: Block, else_branch: Option<Box<Expr>> },
    /// `match scrutinee { arms }`.
    Match { scrutinee: Box<Expr>, arms: Vec<MatchArm>, body_span: Span },
    /// `{ ... }` used as an expression.
    Block(Block),
    /// `fn(a, b: T) => body`.
    Lambda { params: Vec<LambdaParam>, body: Box<Expr> },
    /// `for pat in iter { body }` (type `()`).
    For { pat: Pat, iter: Box<Expr>, body: Block },
    /// `while cond { body }` (type `()`).
    While { cond: Box<Expr>, body: Block },
    /// `break`.
    Break,
    /// `continue`.
    Continue,
    /// `return` or `return value`.
    Return(Option<Box<Expr>>),
    /// `scope { ... }`.
    Scope(Block),
    /// `spawn expr`.
    Spawn(Box<Expr>),
    /// Unparseable expression; already reported.
    Error,
}

/// `-` or `!` (`!` on an `Int` flips its bits).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UnaryOp {
    Neg,
    Not,
}

impl UnaryOp {
    /// The operator's spelling.
    pub fn as_str(self) -> &'static str {
        match self {
            UnaryOp::Neg => "-",
            UnaryOp::Not => "!",
        }
    }
}

/// Binary operators, excluding ranges (see [`ExprKind::Range`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BinaryOp {
    Mul,
    Div,
    Rem,
    Add,
    Sub,
    Shl,
    Shr,
    BitAnd,
    BitXor,
    BitOr,
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
    And,
    Or,
}

impl BinaryOp {
    /// The operator's spelling.
    pub fn as_str(self) -> &'static str {
        match self {
            BinaryOp::Mul => "*",
            BinaryOp::Div => "/",
            BinaryOp::Rem => "%",
            BinaryOp::Add => "+",
            BinaryOp::Sub => "-",
            BinaryOp::Shl => "<<",
            BinaryOp::Shr => ">>",
            BinaryOp::BitAnd => "&",
            BinaryOp::BitXor => "^",
            BinaryOp::BitOr => "|",
            BinaryOp::Eq => "==",
            BinaryOp::Ne => "!=",
            BinaryOp::Lt => "<",
            BinaryOp::Le => "<=",
            BinaryOp::Gt => ">",
            BinaryOp::Ge => ">=",
            BinaryOp::And => "&&",
            BinaryOp::Or => "||",
        }
    }

    /// Binding power; higher binds tighter. Ranges sit at 4, between `|`
    /// and the comparisons.
    pub fn precedence(self) -> u8 {
        match self {
            BinaryOp::Or => 1,
            BinaryOp::And => 2,
            BinaryOp::Eq | BinaryOp::Ne | BinaryOp::Lt | BinaryOp::Le | BinaryOp::Gt | BinaryOp::Ge => 3,
            BinaryOp::BitOr => 5,
            BinaryOp::BitXor => 6,
            BinaryOp::BitAnd => 7,
            BinaryOp::Shl | BinaryOp::Shr => 8,
            BinaryOp::Add | BinaryOp::Sub => 9,
            BinaryOp::Mul | BinaryOp::Div | BinaryOp::Rem => 10,
        }
    }

    /// True for `== != < <= > >=`, which don't chain.
    pub fn is_comparison(self) -> bool {
        self.precedence() == 3
    }
}

/// A call argument: `value` or `name: value`.
#[derive(Clone, Debug)]
pub struct Arg {
    pub name: Option<Ident>,
    pub value: Expr,
    pub span: Span,
}

/// One field in a struct literal: `name: value`, or the shorthand `name`
/// (`value: None`), which means `name: name`.
#[derive(Clone, Debug)]
pub struct FieldInit {
    pub name: Ident,
    pub value: Option<Expr>,
    pub span: Span,
}

/// One entry of a map literal.
#[derive(Clone, Debug)]
pub struct MapEntry {
    pub key: Expr,
    pub value: Expr,
    pub span: Span,
}

/// A lambda parameter: `x` or `x: Type` (`_` ignores the argument).
#[derive(Clone, Debug)]
pub struct LambdaParam {
    pub name: Ident,
    pub ty: Option<Type>,
    pub span: Span,
}

/// One `match` arm: `pattern if guard => body`. A body written as an
/// assignment (`pattern => count += 1`) is a [`ExprKind::Block`] holding that
/// statement, without braces (see [`Block::bare_assignment`]).
#[derive(Clone, Debug)]
pub struct MatchArm {
    pub pat: Pat,
    pub guard: Option<Expr>,
    pub body: Expr,
    pub span: Span,
}

/// A string literal.
#[derive(Clone, Debug)]
pub struct StrLit {
    pub kind: StrKind,
    /// Text and interpolations in order. Adjacent text is merged, and a
    /// literal without interpolation has at most one `Text` part.
    pub parts: Vec<StrPart>,
    /// `{name}` / `$name` sequences that look like mistaken interpolation.
    /// They are errors (E0007) only when `name` is a binding in scope; the
    /// parser checks that itself (see `crate::interp`).
    pub suspects: Vec<Suspect>,
}

impl StrLit {
    /// The literal's text if it has no interpolation.
    pub fn as_plain(&self) -> Option<String> {
        let mut s = String::new();
        for p in &self.parts {
            match p {
                StrPart::Text { value, .. } => s.push_str(value),
                StrPart::Interp(_) => return None,
            }
        }
        Some(s)
    }
}

pub use crate::token::StrKind;

/// A piece of a string literal.
#[derive(Clone, Debug)]
pub enum StrPart {
    /// Literal text, escapes processed (and indentation stripped in `"""`).
    Text { value: String, span: Span },
    /// `${expr}`.
    Interp(Expr),
}

/// A `{name}` or `$name` sequence inside a non-raw string.
#[derive(Clone, Debug, PartialEq)]
pub struct Suspect {
    pub kind: SuspectKind,
    /// The dotted name inside, such as `name` or `user.name`.
    pub path: String,
    /// The whole sequence, from `{` or `$` through the end.
    pub span: Span,
    /// A format spec after `:`, as in `{x:.2f}` or `{n:>4}`, without the colon.
    pub spec: Option<String>,
}

/// Which interpolation habit a [`Suspect`] resembles.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SuspectKind {
    /// `{name}` or `{name.field}` (Python, Rust, C#).
    Brace,
    /// `$name` (Kotlin, shell).
    Dollar,
}

// ---------------------------------------------------------------------------
// Patterns
// ---------------------------------------------------------------------------

/// A pattern.
#[derive(Clone, Debug)]
pub struct Pat {
    pub id: PatId,
    pub kind: PatKind,
    pub span: Span,
}

/// The kinds of pattern.
#[derive(Clone, Debug)]
pub enum PatKind {
    /// `_`.
    Wildcard,
    /// A lowercase name: matches anything and binds it.
    Binding(Ident),
    /// A literal: `42`, `-1`, `"GET"`, `'a'`, `true`.
    Lit(LitPat),
    /// `()` (no elements), `(a, b)`, or `(a,)`.
    Tuple(Vec<Pat>),
    /// `Shape.Circle(radius)`, `Some(x)`, `None`, `Shape.Empty`,
    /// `http.HttpError.Timeout`, `Shape.Rect(width: w, ..)`.
    /// `args` is `None` without parentheses.
    Variant { path: Path, args: Option<VariantPatArgs> },
    /// `p | q | ...`.
    Or(Vec<Pat>),
    /// Unparseable pattern; already reported.
    Error,
}

/// A literal pattern.
#[derive(Clone, Debug)]
pub enum LitPat {
    Int { value: Option<u64>, negative: bool },
    Float { value: f64, negative: bool },
    Str(StrLit),
    Char(char),
    Bool(bool),
}

/// The parenthesized part of a variant pattern.
#[derive(Clone, Debug)]
pub struct VariantPatArgs {
    pub fields: Vec<FieldPat>,
    /// The span of a trailing `..` (ignore the remaining fields).
    pub rest: Option<Span>,
    /// The parentheses, inclusive.
    pub span: Span,
}

/// One field in a variant pattern: `name: pat`, or an unnamed `pat` (see
/// the module docs for how unnamed fields are interpreted).
#[derive(Clone, Debug)]
pub struct FieldPat {
    pub name: Option<Ident>,
    pub pat: Pat,
    pub span: Span,
}
