//! Semantic types and effect sets.
//!
//! [`Ty`] is the checker's type. Inside a function body it may contain
//! inference variables ([`Ty::Var`]); every type in the typed output
//! ([`crate::Body`]) is fully resolved, so lowering never sees a `Var`.
//! Generic parameters of the signature being checked are rigid
//! ([`Ty::Param`]); a call site instantiates them (see [`crate::CallInfo::type_args`]).

use crate::program::ItemId;
use std::sync::Mutex;

/// An interned name (generic parameter names, field names in types).
pub type Name = &'static str;

/// Interns `s` for the life of the process. Names are few (generic
/// parameter names), so leaking them is fine.
pub fn intern(s: &str) -> Name {
    static NAMES: Mutex<Vec<&'static str>> = Mutex::new(Vec::new());
    let mut names = NAMES.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(n) = names.iter().find(|n| **n == s) {
        return n;
    }
    let n: &'static str = Box::leak(s.to_string().into_boxed_str());
    names.push(n);
    n
}

/// One effect of the closed v1 set, plus the internal `spawn` effect (§4.12).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Effect {
    Io,
    Fs,
    Net,
    Env,
    Clock,
    Random,
    Proc,
    State,
    /// Internal: discharged only by `scope`, never written in `uses`.
    Spawn,
}

impl Effect {
    /// The eight effects a `uses` clause may name, in canonical order.
    pub const USER: [Effect; 8] =
        [Effect::Io, Effect::Fs, Effect::Net, Effect::Env, Effect::Clock, Effect::Random, Effect::Proc, Effect::State];

    pub fn as_str(self) -> &'static str {
        match self {
            Effect::Io => "io",
            Effect::Fs => "fs",
            Effect::Net => "net",
            Effect::Env => "env",
            Effect::Clock => "clock",
            Effect::Random => "random",
            Effect::Proc => "proc",
            Effect::State => "state",
            Effect::Spawn => "spawn",
        }
    }

    /// Parses a user-writable effect name.
    pub fn from_name(name: &str) -> Option<Effect> {
        Effect::USER.into_iter().find(|e| e.as_str() == name)
    }

    fn bit(self) -> u16 {
        1 << (self as u16)
    }
}

/// A set of effects (a bit set).
#[derive(Clone, Copy, Default, PartialEq, Eq, Hash, Debug)]
pub struct EffectSet(pub u16);

impl EffectSet {
    pub const EMPTY: EffectSet = EffectSet(0);
    pub fn single(e: Effect) -> EffectSet {
        EffectSet(e.bit())
    }
    pub fn insert(&mut self, e: Effect) {
        self.0 |= e.bit();
    }
    pub fn remove(&mut self, e: Effect) {
        self.0 &= !e.bit();
    }
    pub fn contains(self, e: Effect) -> bool {
        self.0 & e.bit() != 0
    }
    pub fn is_empty(self) -> bool {
        self.0 == 0
    }
    pub fn union(self, o: EffectSet) -> EffectSet {
        EffectSet(self.0 | o.0)
    }
    pub fn minus(self, o: EffectSet) -> EffectSet {
        EffectSet(self.0 & !o.0)
    }
    pub fn is_subset(self, o: EffectSet) -> bool {
        self.0 & !o.0 == 0
    }
    /// The effects, in canonical order (`spawn` last).
    pub fn iter(self) -> impl Iterator<Item = Effect> {
        Effect::USER.into_iter().chain([Effect::Spawn]).filter(move |e| self.contains(*e))
    }
    pub fn names(self) -> Vec<&'static str> {
        self.iter().map(|e| e.as_str()).collect()
    }
    /// `io, fs` (for messages and `uses` clauses).
    pub fn to_list(self) -> String {
        self.names().join(", ")
    }
    /// Without the internal `spawn` effect.
    pub fn user(self) -> EffectSet {
        let mut s = self;
        s.remove(Effect::Spawn);
        s
    }
    /// The same set as a `glass_pkg` effect set (drops `spawn`).
    pub fn to_pkg(self) -> glass_pkg::EffectSet {
        let mut out = glass_pkg::EffectSet::new();
        for e in self.user().iter() {
            if let Some(p) = glass_pkg::Effect::from_name(e.as_str()) {
                out.insert(p);
            }
        }
        out
    }
    pub fn from_pkg(s: glass_pkg::EffectSet) -> EffectSet {
        let mut out = EffectSet::EMPTY;
        for e in s.iter() {
            if let Some(x) = Effect::from_name(e.as_str()) {
                out.insert(x);
            }
        }
        out
    }
}

/// The effects of a function type: a concrete set plus effect variables.
/// An effect variable `i` stands for "whatever the function passed as
/// parameter `i` of the enclosing signature does" (implicit effect
/// polymorphism, §4.7). Vars never appear in the typed output's
/// [`Body::effects`](crate::Body::effects).
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Effects {
    pub set: EffectSet,
    /// Parameter indices (sorted, deduplicated).
    pub vars: Vec<u32>,
}

impl Effects {
    pub fn concrete(set: EffectSet) -> Effects {
        Effects { set, vars: Vec::new() }
    }
    pub fn is_empty(&self) -> bool {
        self.set.is_empty() && self.vars.is_empty()
    }
    pub fn add(&mut self, other: &Effects) {
        self.set = self.set.union(other.set);
        for v in &other.vars {
            if !self.vars.contains(v) {
                self.vars.push(*v);
            }
        }
        self.vars.sort_unstable();
    }
    pub fn add_var(&mut self, v: u32) {
        if !self.vars.contains(&v) {
            self.vars.push(v);
            self.vars.sort_unstable();
        }
    }
}

/// Built-in type constructors that have methods (the `impl` targets of the
/// std listing that aren't declared as structs or enums).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Builtin {
    Unit,
    Bool,
    Int,
    Float,
    Char,
    String,
    Bytes,
    List,
    Map,
    Set,
    Option,
    Result,
    Task,
    Range,
}

impl Builtin {
    pub fn name(self) -> &'static str {
        match self {
            Builtin::Unit => "()",
            Builtin::Bool => "Bool",
            Builtin::Int => "Int",
            Builtin::Float => "Float",
            Builtin::Char => "Char",
            Builtin::String => "String",
            Builtin::Bytes => "Bytes",
            Builtin::List => "List",
            Builtin::Map => "Map",
            Builtin::Set => "Set",
            Builtin::Option => "Option",
            Builtin::Result => "Result",
            Builtin::Task => "Task",
            Builtin::Range => "Range",
        }
    }
    /// The built-in type a type name refers to, with its number of type arguments.
    pub fn from_name(s: &str) -> Option<(Builtin, usize)> {
        Some(match s {
            "Bool" => (Builtin::Bool, 0),
            "Int" => (Builtin::Int, 0),
            "Float" => (Builtin::Float, 0),
            "Char" => (Builtin::Char, 0),
            "String" => (Builtin::String, 0),
            "Bytes" => (Builtin::Bytes, 0),
            "List" => (Builtin::List, 1),
            "Map" => (Builtin::Map, 2),
            "Set" => (Builtin::Set, 1),
            "Option" => (Builtin::Option, 1),
            "Result" => (Builtin::Result, 2),
            "Task" => (Builtin::Task, 1),
            _ => return None,
        })
    }
}

/// A type.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Ty {
    Unit,
    Bool,
    Int,
    Float,
    Char,
    String,
    Bytes,
    /// The value of `a..b` / `a..=b` (Int bounds). Has `to_list()`.
    Range,
    /// The type of `return`, `break`, `continue`, `panic(...)` with no
    /// expected type: an expression that never produces a value. Unifies
    /// with every type.
    Never,
    /// An expression that already failed to check. Unifies with everything
    /// and suppresses further diagnostics (§5.1 rule 1). Only appears in the
    /// output of bodies that have errors.
    Error,
    Tuple(Vec<Ty>),
    List(Box<Ty>),
    Set(Box<Ty>),
    Map(Box<Ty>, Box<Ty>),
    Option(Box<Ty>),
    Result(Box<Ty>, Box<Ty>),
    Task(Box<Ty>),
    Fn(Box<FnTy>),
    /// A struct, enum or opaque type declared as an item (user or std:
    /// `Point`, `http.Response`, `Entry`, `Atom`, `Regex`), with type arguments.
    Adt(ItemId, Vec<Ty>),
    /// A generic parameter of the enclosing signature (index into
    /// [`crate::FnSig::generics`], impl generics first), with its name.
    Param(u32, Name),
    /// An inference variable (body-local; never in the output).
    Var(u32),
}

/// A function type.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct FnTy {
    pub params: Vec<Ty>,
    pub ret: Ty,
    pub effects: Effects,
}

impl Ty {
    pub fn list(t: Ty) -> Ty {
        Ty::List(Box::new(t))
    }
    pub fn option(t: Ty) -> Ty {
        Ty::Option(Box::new(t))
    }
    pub fn result(t: Ty, e: Ty) -> Ty {
        Ty::Result(Box::new(t), Box::new(e))
    }
    pub fn func(params: Vec<Ty>, ret: Ty, effects: Effects) -> Ty {
        Ty::Fn(Box::new(FnTy { params, ret, effects }))
    }

    pub fn is_error(&self) -> bool {
        matches!(self, Ty::Error)
    }

    /// True if `Error` appears anywhere inside.
    pub fn has_error(&self) -> bool {
        let mut found = false;
        self.walk(&mut |t| found |= matches!(t, Ty::Error));
        found
    }

    /// True if an inference variable appears anywhere inside.
    pub fn has_var(&self) -> bool {
        let mut found = false;
        self.walk(&mut |t| found |= matches!(t, Ty::Var(_)));
        found
    }

    /// Visits this type and every type inside it.
    pub fn walk(&self, f: &mut impl FnMut(&Ty)) {
        f(self);
        match self {
            Ty::Tuple(ts) | Ty::Adt(_, ts) => ts.iter().for_each(|t| t.walk(f)),
            Ty::List(t) | Ty::Set(t) | Ty::Option(t) | Ty::Task(t) => t.walk(f),
            Ty::Map(a, b) | Ty::Result(a, b) => {
                a.walk(f);
                b.walk(f);
            }
            Ty::Fn(ft) => {
                ft.params.iter().for_each(|t| t.walk(f));
                ft.ret.walk(f);
            }
            _ => {}
        }
    }

    /// Rebuilds the type bottom-up with `f` applied to every node (children first).
    pub fn map(&self, f: &mut impl FnMut(Ty) -> Ty) -> Ty {
        let t = match self {
            Ty::Tuple(ts) => Ty::Tuple(ts.iter().map(|t| t.map(f)).collect()),
            Ty::Adt(id, ts) => Ty::Adt(*id, ts.iter().map(|t| t.map(f)).collect()),
            Ty::List(t) => Ty::List(Box::new(t.map(f))),
            Ty::Set(t) => Ty::Set(Box::new(t.map(f))),
            Ty::Option(t) => Ty::Option(Box::new(t.map(f))),
            Ty::Task(t) => Ty::Task(Box::new(t.map(f))),
            Ty::Map(a, b) => Ty::Map(Box::new(a.map(f)), Box::new(b.map(f))),
            Ty::Result(a, b) => Ty::Result(Box::new(a.map(f)), Box::new(b.map(f))),
            Ty::Fn(ft) => Ty::Fn(Box::new(FnTy {
                params: ft.params.iter().map(|t| t.map(f)).collect(),
                ret: ft.ret.map(f),
                effects: ft.effects.clone(),
            })),
            other => other.clone(),
        };
        f(t)
    }

    /// Replaces generic parameters by `args[i]`.
    pub fn subst(&self, args: &[Ty]) -> Ty {
        if args.is_empty() {
            return self.clone();
        }
        self.map(&mut |t| match t {
            Ty::Param(i, _) => args.get(i as usize).cloned().unwrap_or(Ty::Error),
            t => t,
        })
    }

    /// True if the type mentions a generic parameter.
    pub fn has_param(&self) -> bool {
        let mut found = false;
        self.walk(&mut |t| found |= matches!(t, Ty::Param(..)));
        found
    }

    /// True if a `Task`, or a function type carrying `spawn`, appears inside
    /// (the escape check of §4.12).
    pub fn carries_spawn(&self) -> bool {
        let mut found = false;
        self.walk(&mut |t| match t {
            Ty::Task(_) => found = true,
            Ty::Fn(ft) if ft.effects.set.contains(Effect::Spawn) => found = true,
            _ => {}
        });
        found
    }

    /// The built-in type constructor, if any.
    pub fn builtin(&self) -> Option<Builtin> {
        Some(match self {
            Ty::Unit => Builtin::Unit,
            Ty::Bool => Builtin::Bool,
            Ty::Int => Builtin::Int,
            Ty::Float => Builtin::Float,
            Ty::Char => Builtin::Char,
            Ty::String => Builtin::String,
            Ty::Bytes => Builtin::Bytes,
            Ty::List(_) => Builtin::List,
            Ty::Map(..) => Builtin::Map,
            Ty::Set(_) => Builtin::Set,
            Ty::Option(_) => Builtin::Option,
            Ty::Result(..) => Builtin::Result,
            Ty::Task(_) => Builtin::Task,
            Ty::Range => Builtin::Range,
            _ => return None,
        })
    }

    /// The type arguments of a built-in constructor (`List[T]` gives `[T]`).
    pub fn builtin_args(&self) -> Vec<Ty> {
        match self {
            Ty::List(t) | Ty::Set(t) | Ty::Option(t) | Ty::Task(t) => vec![(**t).clone()],
            Ty::Map(a, b) | Ty::Result(a, b) => vec![(**a).clone(), (**b).clone()],
            _ => Vec::new(),
        }
    }

    /// Builds a built-in type from its constructor and arguments.
    pub fn from_builtin(b: Builtin, args: &[Ty]) -> Ty {
        let a = |i: usize| Box::new(args.get(i).cloned().unwrap_or(Ty::Error));
        match b {
            Builtin::Unit => Ty::Unit,
            Builtin::Bool => Ty::Bool,
            Builtin::Int => Ty::Int,
            Builtin::Float => Ty::Float,
            Builtin::Char => Ty::Char,
            Builtin::String => Ty::String,
            Builtin::Bytes => Ty::Bytes,
            Builtin::List => Ty::List(a(0)),
            Builtin::Map => Ty::Map(a(0), a(1)),
            Builtin::Set => Ty::Set(a(0)),
            Builtin::Option => Ty::Option(a(0)),
            Builtin::Result => Ty::Result(a(0), a(1)),
            Builtin::Task => Ty::Task(a(0)),
            Builtin::Range => Ty::Range,
        }
    }
}

/// The five compiler-known bounds (§4.2), as a bit set.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Bounds(pub u8);

impl Bounds {
    pub const EQ: Bounds = Bounds(1);
    pub const HASH: Bounds = Bounds(2);
    pub const ORD: Bounds = Bounds(4);
    pub const SHOW: Bounds = Bounds(8);
    pub const JSON: Bounds = Bounds(16);
    /// Internal: `Int` or `Float` (`List.sum`).
    pub const NUM: Bounds = Bounds(32);

    pub fn from_name(s: &str) -> Option<Bounds> {
        Some(match s {
            "Eq" => Bounds::EQ,
            "Hash" => Bounds::HASH,
            "Ord" => Bounds::ORD,
            "Show" => Bounds::SHOW,
            "Json" => Bounds::JSON,
            _ => return None,
        })
    }
    pub fn name(self) -> &'static str {
        match self {
            Bounds::EQ => "Eq",
            Bounds::HASH => "Hash",
            Bounds::ORD => "Ord",
            Bounds::SHOW => "Show",
            Bounds::JSON => "Json",
            Bounds::NUM => "Int or Float",
            _ => "?",
        }
    }
    pub fn contains(self, b: Bounds) -> bool {
        self.0 & b.0 == b.0
    }
    pub fn insert(&mut self, b: Bounds) {
        self.0 |= b.0;
    }
    /// What a declared bound set guarantees: `Hash` and `Ord` imply `Eq`.
    pub fn closure(self) -> Bounds {
        let mut b = self;
        if b.contains(Bounds::HASH) || b.contains(Bounds::ORD) {
            b.insert(Bounds::EQ);
        }
        b
    }
    pub fn iter(self) -> impl Iterator<Item = Bounds> {
        [Bounds::EQ, Bounds::HASH, Bounds::ORD, Bounds::SHOW, Bounds::JSON, Bounds::NUM]
            .into_iter()
            .filter(move |b| self.contains(*b))
    }
    pub fn names(self) -> Vec<&'static str> {
        self.iter().map(|b| b.name()).collect()
    }
}
