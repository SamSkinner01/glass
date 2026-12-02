//! Concrete (monomorphized) types and the metadata the runtime needs about them.
//!
//! Every type is interned in a [`TypeTable`] and named by a [`TypeId`]. Primitive types have
//! fixed ids ([`TypeId::INT`], ...). Structs and enums are nominal: each monomorphized
//! instance (`Pair[Int, String]`) is its own [`StructId`]/[`EnumId`] with its own
//! [`StructDef`]/[`EnumDef`], which carry everything Show, `==`, hashing, JSON, CSV,
//! `cli.parse` and property-test generation need: names, fields, wire names, defaults, docs,
//! variants and invariants.
//!
//! `Option[T]` and `Result[T, E]` are ordinary enums with a fixed layout (see
//! [`OPTION_NONE`], [`RESULT_OK`], ...) created by [`TypeTable::option`] and
//! [`TypeTable::result`]. The stdlib's structs and error enums are created on demand by
//! [`TypeTable::std`].

use crate::ir::{Const, FuncId};
use std::collections::HashMap;

/// An interned type.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, PartialOrd, Ord)]
pub struct TypeId(pub u32);

impl TypeId {
    pub const UNIT: TypeId = TypeId(0);
    pub const BOOL: TypeId = TypeId(1);
    pub const INT: TypeId = TypeId(2);
    pub const FLOAT: TypeId = TypeId(3);
    pub const CHAR: TypeId = TypeId(4);
    pub const STRING: TypeId = TypeId(5);
    pub const BYTES: TypeId = TypeId(6);
    /// The internal type of a `scope { ... }` handle (see `InstKind::ScopeEnter`).
    pub const SCOPE: TypeId = TypeId(7);

    pub fn index(self) -> usize {
        self.0 as usize
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, PartialOrd, Ord)]
pub struct StructId(pub u32);

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, PartialOrd, Ord)]
pub struct EnumId(pub u32);

/// Opaque runtime handles from the stdlib.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum HandleKind {
    /// `regex.Regex`
    Regex,
    /// `net.Conn`
    Conn,
    /// `time.Instant`
    Instant,
    /// `http.Server`: a bound socket (ADR-252)
    Server,
    /// `net.Listener`: a bound socket (ADR-252)
    Listener,
}

impl HandleKind {
    pub fn name(self) -> &'static str {
        match self {
            HandleKind::Regex => "Regex",
            HandleKind::Conn => "Conn",
            HandleKind::Instant => "Instant",
            HandleKind::Server => "Server",
            HandleKind::Listener => "Listener",
        }
    }
}

/// A concrete type. Interned: compare [`TypeId`]s, not `Type`s.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub enum Type {
    Unit,
    Bool,
    Int,
    Float,
    Char,
    String,
    Bytes,
    Scope,
    List(TypeId),
    Map(TypeId, TypeId),
    Set(TypeId),
    Tuple(Vec<TypeId>),
    Struct(StructId),
    Enum(EnumId),
    /// A function value: a top-level function or a closure (one representation for both).
    Fn { params: Vec<TypeId>, ret: TypeId },
    Task(TypeId),
    Atom(TypeId),
    Handle(HandleKind),
}

/// The layout of `Option[T]`: tag 0 is `None`, tag 1 is `Some(value: T)`.
pub const OPTION_NONE: u32 = 0;
pub const OPTION_SOME: u32 = 1;
/// The layout of `Result[T, E]`: tag 0 is `Ok(value: T)`, tag 1 is `Err(error: E)`.
pub const RESULT_OK: u32 = 0;
pub const RESULT_ERR: u32 = 1;

/// A struct field or an enum payload field.
#[derive(Clone, Debug, PartialEq)]
pub struct FieldDef {
    pub name: String,
    pub ty: TypeId,
    /// `as "createdAt"`: the name used by JSON, CSV headers and command-line flags.
    pub wire: Option<String>,
    /// The literal default (`= 3`, `= []`), used by JSON/CSV decoding and `cli.parse`.
    /// Struct literals get their defaults from the lowering, not from here.
    pub default: Option<Const>,
    /// The `///` doc comment (shown by `--help` in `cli.parse`).
    pub doc: Option<String>,
}

impl FieldDef {
    pub fn new(name: impl Into<String>, ty: TypeId) -> FieldDef {
        FieldDef { name: name.into(), ty, wire: None, default: None, doc: None }
    }

    pub fn wire(mut self, wire: impl Into<String>) -> FieldDef {
        self.wire = Some(wire.into());
        self
    }

    pub fn default(mut self, value: Const) -> FieldDef {
        self.default = Some(value);
        self
    }

    pub fn doc(mut self, doc: impl Into<String>) -> FieldDef {
        self.doc = Some(doc.into());
        self
    }

    /// The name used on the wire: the `as` name, else the field name.
    pub fn wire_name(&self) -> &str {
        self.wire.as_deref().unwrap_or(&self.name)
    }
}

/// One clause of a struct invariant: `func` is a `fn(T) -> Bool` returning whether the clause
/// holds. `clause` is its source text, shown when it fails.
#[derive(Clone, Debug, PartialEq)]
pub struct Invariant {
    pub clause: String,
    pub func: FuncId,
}

/// Stdlib structs the runtime builds or reads.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum BuiltinStruct {
    /// `Entry[K, V] { key, value }` (prelude)
    Entry,
    /// `proc.Output`
    ProcOutput,
    /// `http.Request`
    HttpRequest,
    /// `http.Response`
    HttpResponse,
    /// `regex.Match`
    RegexMatch,
}

/// Stdlib enums the runtime builds or reads.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum BuiltinEnum {
    Option,
    Result,
    /// `json.Value`
    JsonValue,
    JsonError,
    FsError,
    CsvError,
    CliError,
    HttpError,
    NetError,
    ProcError,
    RegexError,
}

#[derive(Clone, Debug, PartialEq)]
pub struct StructDef {
    /// The name Show prints: `Point`, `Entry`, `Response` (no module path, no type args).
    pub name: String,
    /// Type arguments of a monomorphized generic struct, for display only.
    pub args: Vec<TypeId>,
    pub fields: Vec<FieldDef>,
    pub invariants: Vec<Invariant>,
    pub doc: Option<String>,
    pub builtin: Option<BuiltinStruct>,
    pub defined: bool,
}

impl StructDef {
    pub fn field_index(&self, name: &str) -> Option<usize> {
        self.fields.iter().position(|f| f.name == name)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct VariantDef {
    pub name: String,
    pub fields: Vec<FieldDef>,
    /// `Circle(radius: Float) as "circle"`: the tag value in JSON.
    pub wire: Option<String>,
    pub doc: Option<String>,
}

impl VariantDef {
    pub fn new(name: impl Into<String>, fields: Vec<FieldDef>) -> VariantDef {
        VariantDef { name: name.into(), fields, wire: None, doc: None }
    }

    pub fn wire(mut self, wire: impl Into<String>) -> VariantDef {
        self.wire = Some(wire.into());
        self
    }

    pub fn wire_name(&self) -> &str {
        self.wire.as_deref().unwrap_or(&self.name)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct EnumDef {
    /// The name Show prints before the variant: `Shape` in `Shape.Circle(radius: 1.0)`.
    pub name: String,
    pub args: Vec<TypeId>,
    pub variants: Vec<VariantDef>,
    pub doc: Option<String>,
    pub builtin: Option<BuiltinEnum>,
    pub defined: bool,
}

impl EnumDef {
    pub fn variant_index(&self, name: &str) -> Option<usize> {
        self.variants.iter().position(|v| v.name == name)
    }
}

/// Stdlib types created on demand by [`TypeTable::std`].
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum StdType {
    JsonValue,
    JsonError,
    FsError,
    CsvError,
    CliError,
    HttpError,
    NetError,
    ProcError,
    RegexError,
    ProcOutput,
    HttpRequest,
    HttpResponse,
    RegexMatch,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
enum CacheKey {
    Option(TypeId),
    Result(TypeId, TypeId),
    Entry(TypeId, TypeId),
    Std(StdType),
}

/// All types of a module, interned.
#[derive(Clone, Debug)]
pub struct TypeTable {
    types: Vec<Type>,
    map: HashMap<Type, TypeId>,
    pub structs: Vec<StructDef>,
    pub enums: Vec<EnumDef>,
    cache: HashMap<CacheKey, TypeId>,
}

impl Default for TypeTable {
    fn default() -> Self {
        TypeTable::new()
    }
}

impl TypeTable {
    pub fn new() -> TypeTable {
        let mut t = TypeTable {
            types: Vec::new(),
            map: HashMap::new(),
            structs: Vec::new(),
            enums: Vec::new(),
            cache: HashMap::new(),
        };
        for (ty, id) in [
            (Type::Unit, TypeId::UNIT),
            (Type::Bool, TypeId::BOOL),
            (Type::Int, TypeId::INT),
            (Type::Float, TypeId::FLOAT),
            (Type::Char, TypeId::CHAR),
            (Type::String, TypeId::STRING),
            (Type::Bytes, TypeId::BYTES),
            (Type::Scope, TypeId::SCOPE),
        ] {
            let got = t.intern(ty);
            debug_assert_eq!(got, id);
        }
        t
    }

    /// Interns `ty`, returning its id (the same id for equal types).
    pub fn intern(&mut self, ty: Type) -> TypeId {
        if let Some(&id) = self.map.get(&ty) {
            return id;
        }
        let id = TypeId(self.types.len() as u32);
        self.types.push(ty.clone());
        self.map.insert(ty, id);
        id
    }

    /// The id of `ty` if it was interned.
    pub fn lookup(&self, ty: &Type) -> Option<TypeId> {
        self.map.get(ty).copied()
    }

    pub fn get(&self, id: TypeId) -> &Type {
        &self.types[id.index()]
    }

    pub fn len(&self) -> usize {
        self.types.len()
    }

    pub fn is_empty(&self) -> bool {
        self.types.is_empty()
    }

    pub fn list(&mut self, elem: TypeId) -> TypeId {
        self.intern(Type::List(elem))
    }

    pub fn map(&mut self, key: TypeId, value: TypeId) -> TypeId {
        self.intern(Type::Map(key, value))
    }

    pub fn set(&mut self, elem: TypeId) -> TypeId {
        self.intern(Type::Set(elem))
    }

    pub fn tuple(&mut self, elems: Vec<TypeId>) -> TypeId {
        if elems.is_empty() {
            return TypeId::UNIT;
        }
        self.intern(Type::Tuple(elems))
    }

    pub fn func(&mut self, params: Vec<TypeId>, ret: TypeId) -> TypeId {
        self.intern(Type::Fn { params, ret })
    }

    pub fn task(&mut self, t: TypeId) -> TypeId {
        self.intern(Type::Task(t))
    }

    pub fn atom(&mut self, t: TypeId) -> TypeId {
        self.intern(Type::Atom(t))
    }

    pub fn handle(&mut self, kind: HandleKind) -> TypeId {
        self.intern(Type::Handle(kind))
    }

    // ---- structs and enums ----

    /// Declares a struct (so recursive types can refer to it); give its fields with
    /// [`TypeTable::define_struct`].
    pub fn declare_struct(&mut self, name: impl Into<String>) -> TypeId {
        let id = StructId(self.structs.len() as u32);
        self.structs.push(StructDef {
            name: name.into(),
            args: Vec::new(),
            fields: Vec::new(),
            invariants: Vec::new(),
            doc: None,
            builtin: None,
            defined: false,
        });
        self.intern(Type::Struct(id))
    }

    pub fn define_struct(&mut self, ty: TypeId, fields: Vec<FieldDef>) {
        let def = self.struct_def_mut(ty);
        def.fields = fields;
        def.defined = true;
    }

    /// Declares and defines a struct in one step.
    pub fn new_struct(&mut self, name: impl Into<String>, fields: Vec<FieldDef>) -> TypeId {
        let ty = self.declare_struct(name);
        self.define_struct(ty, fields);
        ty
    }

    /// Declares an enum (so recursive types can refer to it); give its variants with
    /// [`TypeTable::define_enum`].
    pub fn declare_enum(&mut self, name: impl Into<String>) -> TypeId {
        let id = EnumId(self.enums.len() as u32);
        self.enums.push(EnumDef {
            name: name.into(),
            args: Vec::new(),
            variants: Vec::new(),
            doc: None,
            builtin: None,
            defined: false,
        });
        self.intern(Type::Enum(id))
    }

    pub fn define_enum(&mut self, ty: TypeId, variants: Vec<VariantDef>) {
        let def = self.enum_def_mut(ty);
        def.variants = variants;
        def.defined = true;
    }

    /// Declares and defines an enum in one step.
    pub fn new_enum(&mut self, name: impl Into<String>, variants: Vec<VariantDef>) -> TypeId {
        let ty = self.declare_enum(name);
        self.define_enum(ty, variants);
        ty
    }

    pub fn struct_id(&self, ty: TypeId) -> Option<StructId> {
        match self.get(ty) {
            Type::Struct(s) => Some(*s),
            _ => None,
        }
    }

    pub fn enum_id(&self, ty: TypeId) -> Option<EnumId> {
        match self.get(ty) {
            Type::Enum(e) => Some(*e),
            _ => None,
        }
    }

    /// The definition of struct type `ty`. Panics if `ty` isn't a struct.
    pub fn struct_def(&self, ty: TypeId) -> &StructDef {
        let id = self.struct_id(ty).unwrap_or_else(|| panic!("{} is not a struct", self.display(ty)));
        &self.structs[id.0 as usize]
    }

    pub fn struct_def_mut(&mut self, ty: TypeId) -> &mut StructDef {
        let id = self.struct_id(ty).unwrap_or_else(|| panic!("{} is not a struct", self.display(ty)));
        &mut self.structs[id.0 as usize]
    }

    /// The definition of enum type `ty`. Panics if `ty` isn't an enum.
    pub fn enum_def(&self, ty: TypeId) -> &EnumDef {
        let id = self.enum_id(ty).unwrap_or_else(|| panic!("{} is not an enum", self.display(ty)));
        &self.enums[id.0 as usize]
    }

    pub fn enum_def_mut(&mut self, ty: TypeId) -> &mut EnumDef {
        let id = self.enum_id(ty).unwrap_or_else(|| panic!("{} is not an enum", self.display(ty)));
        &mut self.enums[id.0 as usize]
    }

    /// Adds an invariant clause (`requires` on a struct) to struct `ty`.
    pub fn add_invariant(&mut self, ty: TypeId, clause: impl Into<String>, func: FuncId) {
        self.struct_def_mut(ty).invariants.push(Invariant { clause: clause.into(), func });
    }

    pub fn builtin_enum(&self, ty: TypeId) -> Option<BuiltinEnum> {
        self.enum_id(ty).and_then(|e| self.enums[e.0 as usize].builtin)
    }

    pub fn builtin_struct(&self, ty: TypeId) -> Option<BuiltinStruct> {
        self.struct_id(ty).and_then(|s| self.structs[s.0 as usize].builtin)
    }

    pub fn is_option(&self, ty: TypeId) -> bool {
        self.builtin_enum(ty) == Some(BuiltinEnum::Option)
    }

    pub fn is_result(&self, ty: TypeId) -> bool {
        self.builtin_enum(ty) == Some(BuiltinEnum::Result)
    }

    /// `T` of `Option[T]`.
    pub fn option_inner(&self, ty: TypeId) -> Option<TypeId> {
        if self.is_option(ty) {
            Some(self.enum_def(ty).variants[OPTION_SOME as usize].fields[0].ty)
        } else {
            None
        }
    }

    /// `(T, E)` of `Result[T, E]`.
    pub fn result_parts(&self, ty: TypeId) -> Option<(TypeId, TypeId)> {
        if self.is_result(ty) {
            let d = self.enum_def(ty);
            Some((d.variants[RESULT_OK as usize].fields[0].ty, d.variants[RESULT_ERR as usize].fields[0].ty))
        } else {
            None
        }
    }

    /// `Option[T]`: `None` (tag [`OPTION_NONE`]) or `Some(value: T)` (tag [`OPTION_SOME`]).
    pub fn option(&mut self, inner: TypeId) -> TypeId {
        if let Some(&t) = self.cache.get(&CacheKey::Option(inner)) {
            return t;
        }
        let ty = self.declare_enum("Option");
        self.define_enum(
            ty,
            vec![VariantDef::new("None", vec![]), VariantDef::new("Some", vec![FieldDef::new("value", inner)])],
        );
        let d = self.enum_def_mut(ty);
        d.builtin = Some(BuiltinEnum::Option);
        d.args = vec![inner];
        self.cache.insert(CacheKey::Option(inner), ty);
        ty
    }

    /// `Result[T, E]`: `Ok(value: T)` (tag [`RESULT_OK`]) or `Err(error: E)` (tag [`RESULT_ERR`]).
    pub fn result(&mut self, ok: TypeId, err: TypeId) -> TypeId {
        if let Some(&t) = self.cache.get(&CacheKey::Result(ok, err)) {
            return t;
        }
        let ty = self.declare_enum("Result");
        self.define_enum(
            ty,
            vec![
                VariantDef::new("Ok", vec![FieldDef::new("value", ok)]),
                VariantDef::new("Err", vec![FieldDef::new("error", err)]),
            ],
        );
        let d = self.enum_def_mut(ty);
        d.builtin = Some(BuiltinEnum::Result);
        d.args = vec![ok, err];
        self.cache.insert(CacheKey::Result(ok, err), ty);
        ty
    }

    /// The prelude's `Entry[K, V] { key: K, value: V }`.
    pub fn entry(&mut self, key: TypeId, value: TypeId) -> TypeId {
        if let Some(&t) = self.cache.get(&CacheKey::Entry(key, value)) {
            return t;
        }
        let ty = self.new_struct("Entry", vec![FieldDef::new("key", key), FieldDef::new("value", value)]);
        let d = self.struct_def_mut(ty);
        d.builtin = Some(BuiltinStruct::Entry);
        d.args = vec![key, value];
        self.cache.insert(CacheKey::Entry(key, value), ty);
        ty
    }

    /// A stdlib struct or enum, exactly as `STDLIB.md` declares it.
    pub fn std(&mut self, which: StdType) -> TypeId {
        if let Some(&t) = self.cache.get(&CacheKey::Std(which)) {
            return t;
        }
        let s = TypeId::STRING;
        let i = TypeId::INT;
        let f = |n: &str, t: TypeId| FieldDef::new(n, t);
        let v = |n: &str, fields: Vec<FieldDef>| VariantDef::new(n, fields);
        let ty = match which {
            StdType::JsonValue => {
                let ty = self.declare_enum("Value");
                self.cache.insert(CacheKey::Std(which), ty);
                let items = self.list(ty);
                let fields = self.map(s, ty);
                self.define_enum(
                    ty,
                    vec![
                        v("Null", vec![]),
                        v("Bool", vec![f("value", TypeId::BOOL)]),
                        v("Number", vec![f("value", TypeId::FLOAT)]),
                        v("Text", vec![f("value", s)]),
                        v("Array", vec![f("items", items)]),
                        v("Object", vec![f("fields", fields)]),
                    ],
                );
                self.enum_def_mut(ty).builtin = Some(BuiltinEnum::JsonValue);
                return ty;
            }
            StdType::JsonError => {
                let ty = self.new_enum(
                    "JsonError",
                    vec![
                        v("Syntax", vec![f("line", i), f("col", i), f("detail", s)]),
                        v("Shape", vec![f("path", s), f("expected", s), f("found", s)]),
                        v("Invariant", vec![f("path", s), f("detail", s)]),
                    ],
                );
                self.enum_def_mut(ty).builtin = Some(BuiltinEnum::JsonError);
                ty
            }
            StdType::FsError => {
                let ty = self.new_enum(
                    "FsError",
                    vec![
                        v("NotFound", vec![f("path", s)]),
                        v("PermissionDenied", vec![f("path", s)]),
                        v("AlreadyExists", vec![f("path", s)]),
                        v("Other", vec![f("path", s), f("detail", s)]),
                    ],
                );
                self.enum_def_mut(ty).builtin = Some(BuiltinEnum::FsError);
                ty
            }
            StdType::CsvError => {
                let ty = self.new_enum(
                    "CsvError",
                    vec![
                        v("Syntax", vec![f("line", i), f("detail", s)]),
                        v("Field", vec![f("line", i), f("column", s), f("detail", s)]),
                    ],
                );
                self.enum_def_mut(ty).builtin = Some(BuiltinEnum::CsvError);
                ty
            }
            StdType::CliError => {
                let ty = self.new_enum(
                    "CliError",
                    vec![
                        v("Unknown", vec![f("flag", s)]),
                        v("Missing", vec![f("flag", s)]),
                        v("Invalid", vec![f("flag", s), f("detail", s)]),
                    ],
                );
                self.enum_def_mut(ty).builtin = Some(BuiltinEnum::CliError);
                ty
            }
            StdType::HttpError => {
                let ty = self.new_enum(
                    "HttpError",
                    vec![
                        v("InvalidUrl", vec![f("url", s)]),
                        v("Connect", vec![f("detail", s)]),
                        v("Timeout", vec![]),
                        v("Tls", vec![f("detail", s)]),
                        v("Protocol", vec![f("detail", s)]),
                    ],
                );
                self.enum_def_mut(ty).builtin = Some(BuiltinEnum::HttpError);
                ty
            }
            StdType::NetError => {
                let ty = self.new_enum(
                    "NetError",
                    vec![
                        v("Refused", vec![]),
                        v("Timeout", vec![]),
                        v("Closed", vec![]),
                        v("Dns", vec![f("host", s)]),
                        v("Io", vec![f("detail", s)]),
                    ],
                );
                self.enum_def_mut(ty).builtin = Some(BuiltinEnum::NetError);
                ty
            }
            StdType::ProcError => {
                let ty = self.new_enum(
                    "ProcError",
                    vec![v("NotFound", vec![f("program", s)]), v("Failed", vec![f("detail", s)])],
                );
                self.enum_def_mut(ty).builtin = Some(BuiltinEnum::ProcError);
                ty
            }
            StdType::RegexError => {
                let ty = self.new_enum("RegexError", vec![v("Invalid", vec![f("pattern", s), f("detail", s)])]);
                self.enum_def_mut(ty).builtin = Some(BuiltinEnum::RegexError);
                ty
            }
            StdType::ProcOutput => {
                let ty = self.new_struct("Output", vec![f("status", i), f("stdout", s), f("stderr", s)]);
                self.struct_def_mut(ty).builtin = Some(BuiltinStruct::ProcOutput);
                ty
            }
            StdType::HttpRequest => {
                let ss = self.map(s, s);
                let ty = self.new_struct(
                    "Request",
                    vec![
                        f("method", s).default(Const::Str("GET".into())),
                        f("path", s).default(Const::Str("/".into())),
                        f("query", ss).default(Const::EmptyMap),
                        f("headers", ss).default(Const::EmptyMap),
                        f("body", s).default(Const::Str(String::new())),
                    ],
                );
                self.struct_def_mut(ty).builtin = Some(BuiltinStruct::HttpRequest);
                ty
            }
            StdType::HttpResponse => {
                let ss = self.map(s, s);
                let ty = self.new_struct(
                    "Response",
                    vec![
                        f("status", i),
                        f("headers", ss).default(Const::EmptyMap),
                        f("body", s).default(Const::Str(String::new())),
                    ],
                );
                self.struct_def_mut(ty).builtin = Some(BuiltinStruct::HttpResponse);
                ty
            }
            StdType::RegexMatch => {
                let ty = self.new_struct("Match", vec![f("text", s), f("start", i), f("end", i)]);
                self.struct_def_mut(ty).builtin = Some(BuiltinStruct::RegexMatch);
                ty
            }
        };
        self.cache.insert(CacheKey::Std(which), ty);
        ty
    }

    // ---- queries ----

    /// The element type of `List[T]`.
    pub fn list_elem(&self, ty: TypeId) -> Option<TypeId> {
        match self.get(ty) {
            Type::List(e) => Some(*e),
            _ => None,
        }
    }

    /// `(K, V)` of `Map[K, V]`.
    pub fn map_parts(&self, ty: TypeId) -> Option<(TypeId, TypeId)> {
        match self.get(ty) {
            Type::Map(k, v) => Some((*k, *v)),
            _ => None,
        }
    }

    pub fn set_elem(&self, ty: TypeId) -> Option<TypeId> {
        match self.get(ty) {
            Type::Set(e) => Some(*e),
            _ => None,
        }
    }

    /// `(params, ret)` of a function type.
    pub fn fn_parts(&self, ty: TypeId) -> Option<(&[TypeId], TypeId)> {
        match self.get(ty) {
            Type::Fn { params, ret } => Some((params, *ret)),
            _ => None,
        }
    }

    /// Whether values of `ty` contain no heap data that could reach back to `ty` itself:
    /// used by generators to stop recursion. Returns true if `target` occurs inside `ty`.
    pub fn mentions(&self, ty: TypeId, target: TypeId) -> bool {
        let mut seen = std::collections::HashSet::new();
        let mut stack = vec![ty];
        while let Some(t) = stack.pop() {
            if t == target {
                return true;
            }
            if !seen.insert(t) {
                continue;
            }
            match self.get(t) {
                Type::List(e) | Type::Set(e) | Type::Task(e) | Type::Atom(e) => stack.push(*e),
                Type::Map(k, v) => {
                    stack.push(*k);
                    stack.push(*v);
                }
                Type::Tuple(es) => stack.extend(es.iter().copied()),
                Type::Struct(s) => stack.extend(self.structs[s.0 as usize].fields.iter().map(|f| f.ty)),
                Type::Enum(e) => {
                    for v in &self.enums[e.0 as usize].variants {
                        stack.extend(v.fields.iter().map(|f| f.ty));
                    }
                }
                Type::Fn { params, ret } => {
                    stack.extend(params.iter().copied());
                    stack.push(*ret);
                }
                _ => {}
            }
        }
        false
    }

    /// The type as Glass writes it: `List[Int]`, `Map[String, Int]`, `(Int, Bool)`,
    /// `fn(Int) -> Int`, `Option[String]`, `Pair[Int, String]`.
    pub fn display(&self, ty: TypeId) -> String {
        let mut out = String::new();
        self.write_type(&mut out, ty, 0);
        out
    }

    fn write_type(&self, out: &mut String, ty: TypeId, depth: usize) {
        if depth > 20 {
            out.push_str("...");
            return;
        }
        let args = |out: &mut String, args: &[TypeId], this: &TypeTable| {
            for (i, a) in args.iter().enumerate() {
                if i > 0 {
                    out.push_str(", ");
                }
                this.write_type(out, *a, depth + 1);
            }
        };
        match self.get(ty) {
            Type::Unit => out.push_str("()"),
            Type::Bool => out.push_str("Bool"),
            Type::Int => out.push_str("Int"),
            Type::Float => out.push_str("Float"),
            Type::Char => out.push_str("Char"),
            Type::String => out.push_str("String"),
            Type::Bytes => out.push_str("Bytes"),
            Type::Scope => out.push_str("Scope"),
            Type::List(e) => {
                out.push_str("List[");
                self.write_type(out, *e, depth + 1);
                out.push(']');
            }
            Type::Map(k, v) => {
                out.push_str("Map[");
                args(out, &[*k, *v], self);
                out.push(']');
            }
            Type::Set(e) => {
                out.push_str("Set[");
                self.write_type(out, *e, depth + 1);
                out.push(']');
            }
            Type::Tuple(es) => {
                out.push('(');
                args(out, es, self);
                if es.len() == 1 {
                    out.push(',');
                }
                out.push(')');
            }
            Type::Struct(s) => {
                let d = &self.structs[s.0 as usize];
                out.push_str(&d.name);
                if !d.args.is_empty() {
                    out.push('[');
                    args(out, &d.args, self);
                    out.push(']');
                }
            }
            Type::Enum(e) => {
                let d = &self.enums[e.0 as usize];
                if d.builtin == Some(BuiltinEnum::JsonValue) {
                    out.push_str("json.Value");
                } else {
                    out.push_str(&d.name);
                }
                if !d.args.is_empty() {
                    out.push('[');
                    args(out, &d.args, self);
                    out.push(']');
                }
            }
            Type::Fn { params, ret } => {
                out.push_str("fn(");
                args(out, params, self);
                out.push_str(") -> ");
                self.write_type(out, *ret, depth + 1);
            }
            Type::Task(t) => {
                out.push_str("Task[");
                self.write_type(out, *t, depth + 1);
                out.push(']');
            }
            Type::Atom(t) => {
                out.push_str("Atom[");
                self.write_type(out, *t, depth + 1);
                out.push(']');
            }
            Type::Handle(k) => out.push_str(k.name()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn interning_and_display() {
        let mut t = TypeTable::new();
        let l = t.list(TypeId::INT);
        assert_eq!(l, t.list(TypeId::INT));
        let m = t.map(TypeId::STRING, l);
        assert_eq!(t.display(m), "Map[String, List[Int]]");
        let o = t.option(TypeId::STRING);
        assert_eq!(o, t.option(TypeId::STRING));
        assert_eq!(t.display(o), "Option[String]");
        assert_eq!(t.option_inner(o), Some(TypeId::STRING));
        let r = t.result(TypeId::INT, TypeId::STRING);
        assert_eq!(t.result_parts(r), Some((TypeId::INT, TypeId::STRING)));
        let f = t.func(vec![TypeId::INT, TypeId::BOOL], TypeId::UNIT);
        assert_eq!(t.display(f), "fn(Int, Bool) -> ()");
        let tup = t.tuple(vec![TypeId::INT, TypeId::STRING]);
        assert_eq!(t.display(tup), "(Int, String)");
        let jv = t.std(StdType::JsonValue);
        assert_eq!(t.display(jv), "json.Value");
        assert!(t.mentions(jv, jv));
        assert!(!t.mentions(TypeId::INT, jv));
    }
}
