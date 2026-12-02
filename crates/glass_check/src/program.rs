//! The program: modules, items and their signatures (the signature tables
//! of §5.2), plus the lookups every later pass uses.

use crate::ty::{Bounds, Builtin, EffectSet, Name, Ty};
use glass_diag::{SourceFile, Span};
use glass_syntax::ast;
use indexmap::IndexMap;
use rustc_hash::FxHashMap;
use std::sync::Arc;

/// Index of a module (one file) in [`Program::modules`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ModId(pub u32);

/// Index of an item in [`Program::items`]. Std items come first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ItemId(pub u32);

impl ModId {
    pub fn index(self) -> usize {
        self.0 as usize
    }
}
impl ItemId {
    pub fn index(self) -> usize {
        self.0 as usize
    }
}

/// One module: a `.gls` file, or a std module from `docs/STDLIB.md`.
#[derive(Debug)]
pub struct Module {
    pub id: ModId,
    /// The import path: `main`, `net.client`, `csvx.reader` (a dependency's
    /// module, prefixed with its import name), `std.json`, `std.prelude`.
    pub name: String,
    /// Index into the package list of the check (`None` for std).
    pub package: Option<usize>,
    pub file: Arc<SourceFile>,
    pub ast: Arc<ast::File>,
    pub is_std: bool,
    /// Top-level items in source order (methods are reached through their type).
    pub items: Vec<ItemId>,
    /// Names visible at module level: own items, then imports.
    pub scope: FxHashMap<String, ScopeEntry>,
    pub imports: Vec<Import>,
    /// Diagnostics should be reported for this module (false for dependencies'
    /// files only when the caller asks).
    pub report: bool,
}

/// What a module-level name refers to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScopeEntry {
    Item(ItemId),
    Module(ModId),
}

/// One name brought in by a `use` line.
#[derive(Clone, Debug)]
pub struct Import {
    /// The local name (after `as`).
    pub name: String,
    pub target: ScopeEntry,
    /// The span of the name (or of the whole path for module imports).
    pub span: Span,
    /// The span to delete when the import is unused.
    pub remove_span: Span,
    /// Index of the `use` item in the module's AST.
    pub use_index: usize,
    /// The original name when renamed with `as`.
    pub renamed_from: Option<String>,
}

/// Where a method or static function lives.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Owner {
    Adt(ItemId),
    Builtin(Builtin),
}

/// A declared item.
#[derive(Debug)]
pub struct Item {
    pub id: ItemId,
    pub module: ModId,
    pub name: String,
    /// Stable qualified name: `shapes.area`, `shapes.Point.distance`,
    /// `std.json.decode`, `List.map`, `print`, `std.sync.Atom.new`.
    pub qualified: String,
    pub is_pub: bool,
    pub docs: Option<String>,
    /// The name's span.
    pub name_span: Span,
    /// The whole declaration.
    pub span: Span,
    pub kind: ItemKind,
    /// Index of the declaration in its module's `ast.items`, and of the member
    /// inside an `impl` block.
    pub ast_index: (usize, Option<usize>),
}

impl Item {
    /// The name `glass_ir` uses for a std function (`json.decode`, `List.map`,
    /// `Atom.new`, `print`): the qualified name without `std.` and, for
    /// methods of std types, without the module.
    pub fn intrinsic_name(&self) -> String {
        let q = self.qualified.strip_prefix("std.").unwrap_or(&self.qualified);
        if let ItemKind::Fn(f) = &self.kind {
            if f.owner.is_some() {
                let parts: Vec<&str> = q.split('.').collect();
                if parts.len() >= 2 {
                    return parts[parts.len() - 2..].join(".");
                }
            }
        }
        q.to_string()
    }
    pub fn as_fn(&self) -> Option<&FnSig> {
        match &self.kind {
            ItemKind::Fn(f) => Some(f),
            _ => None,
        }
    }
    pub fn kind_name(&self) -> &'static str {
        match &self.kind {
            ItemKind::Fn(f) if f.owner.is_some() && f.self_param.is_some() => "method",
            ItemKind::Fn(_) => "fn",
            ItemKind::Struct(_) => "struct",
            ItemKind::Enum(_) => "enum",
            ItemKind::Const(_) => "const",
            ItemKind::Opaque(_) => "type",
            ItemKind::Test(_) => "test",
        }
    }
}

/// The kinds of item.
#[derive(Debug)]
pub enum ItemKind {
    Fn(FnSig),
    Struct(StructDef),
    Enum(EnumDef),
    Const(ConstDef),
    /// A std type with methods but no declared representation (`Atom[T]`,
    /// `Conn`, `Regex`, `Instant`).
    Opaque(OpaqueDef),
    Test(TestDef),
}

/// A generic parameter and its declared bounds.
#[derive(Clone, Debug)]
pub struct Generic {
    pub name: Name,
    pub bounds: Bounds,
    pub span: Span,
}

/// A function, method or static function signature.
#[derive(Clone, Debug)]
pub struct FnSig {
    pub owner: Option<Owner>,
    /// Impl generics first (`T` of `impl List[T]`), then the function's own.
    pub generics: Vec<Generic>,
    pub impl_generics: usize,
    /// `Some(true)` for `var self`.
    pub self_param: Option<bool>,
    pub params: Vec<ParamSig>,
    pub ret: Ty,
    /// The `uses` clause.
    pub uses: EffectSet,
    /// Effects a function-typed parameter may have when the function stores
    /// it in data (§4.7), or that its declared type allows; filled in after
    /// bodies are checked.
    pub param_bounds: Vec<Option<(EffectSet, String)>>,
    pub has_body: bool,
    pub is_main: bool,
    /// Span to insert ` uses x` after (end of return type or parameter list),
    /// and the span of the last effect in `uses` (to append `, x`).
    pub uses_insert_at: Span,
    pub uses_last: Option<Span>,
}

impl FnSig {
    /// The receiver type for methods (owner type applied to impl generics).
    pub fn self_ty(&self, prog: &Program) -> Option<Ty> {
        let owner = self.owner?;
        let args: Vec<Ty> =
            self.generics[..self.impl_generics].iter().enumerate().map(|(i, g)| Ty::Param(i as u32, g.name)).collect();
        Some(prog.owner_ty(owner, &args))
    }
}

/// A function parameter.
#[derive(Clone, Debug)]
pub struct ParamSig {
    pub name: String,
    pub ty: Ty,
    pub default: Option<ConstValue>,
    /// A default is written (even if it was invalid and reported).
    pub has_default: bool,
    pub span: Span,
}

/// A struct field or enum payload field.
#[derive(Clone, Debug)]
pub struct FieldDef {
    pub name: String,
    pub ty: Ty,
    /// `as "wireName"`.
    pub wire: Option<String>,
    pub default: Option<ConstValue>,
    /// A default is written (even if it was invalid and reported).
    pub has_default: bool,
    pub docs: Option<String>,
    pub span: Span,
}

/// A struct: fields in declaration order. Invariants are checked in the
/// struct's [`crate::Body`] (field names bound as locals).
#[derive(Clone, Debug)]
pub struct StructDef {
    pub generics: Vec<Generic>,
    pub fields: Vec<FieldDef>,
    pub has_invariants: bool,
}

/// An enum: variants in declaration order (the variant index is the tag).
#[derive(Clone, Debug)]
pub struct EnumDef {
    pub generics: Vec<Generic>,
    pub variants: Vec<VariantDef>,
}

#[derive(Clone, Debug)]
pub struct VariantDef {
    pub name: String,
    /// `None` for a variant without parentheses.
    pub fields: Option<Vec<FieldDef>>,
    pub wire: Option<String>,
    pub docs: Option<String>,
    pub span: Span,
}

impl VariantDef {
    pub fn field_list(&self) -> &[FieldDef] {
        self.fields.as_deref().unwrap_or(&[])
    }
}

/// A constant: `const NAME: Type = literal`.
#[derive(Clone, Debug)]
pub struct ConstDef {
    pub owner: Option<Owner>,
    pub ty: Ty,
    /// `None` for std constants (values come from the runtime) or invalid values.
    pub value: Option<ConstValue>,
}

#[derive(Clone, Debug)]
pub struct OpaqueDef {
    pub generics: Vec<Generic>,
}

/// A test block.
#[derive(Clone, Debug)]
pub struct TestDef {
    /// Property inputs: name and type.
    pub inputs: Vec<(String, Ty)>,
}

/// A literal constant value (defaults, `const` values).
#[derive(Clone, Debug, PartialEq)]
pub enum ConstValue {
    Unit,
    Int(i64),
    Float(f64),
    Bool(bool),
    Char(char),
    Str(String),
    List(Vec<ConstValue>),
    Map(Vec<(ConstValue, ConstValue)>),
    Tuple(Vec<ConstValue>),
    None,
    Some(Box<ConstValue>),
    /// A unit variant of a user or std enum.
    Variant { adt: ItemId, variant: u32 },
}

/// Everything the checker knows about the program's declarations.
#[derive(Debug, Default)]
pub struct Program {
    pub modules: Vec<Module>,
    pub items: Vec<Item>,
    /// Methods and static functions (and constants) of each type, in declaration order.
    pub members: FxHashMap<Owner, IndexMap<String, ItemId>>,
    /// The prelude module and its well-known items.
    pub prelude: Option<ModId>,
    /// `std.X` modules by name (`json`, `http`).
    pub std_modules: IndexMap<String, ModId>,
    /// The prelude `Entry[K, V]` struct.
    pub entry: Option<ItemId>,
    /// Number of std items (`items[..std_items]`).
    pub std_items: usize,
}

impl Program {
    pub fn item(&self, id: ItemId) -> &Item {
        &self.items[id.index()]
    }
    pub fn module(&self, id: ModId) -> &Module {
        &self.modules[id.index()]
    }
    pub fn is_std_item(&self, id: ItemId) -> bool {
        self.module(self.item(id).module).is_std
    }
    pub fn fn_sig(&self, id: ItemId) -> Option<&FnSig> {
        self.item(id).as_fn()
    }

    /// The members (methods, statics, consts) of a type.
    pub fn members_of(&self, owner: Owner) -> Option<&IndexMap<String, ItemId>> {
        self.members.get(&owner)
    }

    /// The owner for a type, if it can have members.
    pub fn owner_of(&self, ty: &Ty) -> Option<Owner> {
        match ty {
            Ty::Adt(id, _) => Some(Owner::Adt(*id)),
            t => t.builtin().map(Owner::Builtin),
        }
    }

    /// The type an owner denotes, given its type arguments.
    pub fn owner_ty(&self, owner: Owner, args: &[Ty]) -> Ty {
        match owner {
            Owner::Adt(id) => Ty::Adt(id, args.to_vec()),
            Owner::Builtin(b) => Ty::from_builtin(b, args),
        }
    }

    /// Generic parameters of a type item.
    pub fn type_generics(&self, id: ItemId) -> &[Generic] {
        match &self.item(id).kind {
            ItemKind::Struct(s) => &s.generics,
            ItemKind::Enum(e) => &e.generics,
            ItemKind::Opaque(o) => &o.generics,
            _ => &[],
        }
    }

    /// Number of type parameters of an owner.
    pub fn owner_arity(&self, owner: Owner) -> usize {
        match owner {
            Owner::Adt(id) => self.type_generics(id).len(),
            Owner::Builtin(b) => match b {
                Builtin::List | Builtin::Set | Builtin::Option | Builtin::Task => 1,
                Builtin::Map | Builtin::Result => 2,
                _ => 0,
            },
        }
    }

    pub fn struct_def(&self, id: ItemId) -> Option<&StructDef> {
        match &self.item(id).kind {
            ItemKind::Struct(s) => Some(s),
            _ => None,
        }
    }
    pub fn enum_def(&self, id: ItemId) -> Option<&EnumDef> {
        match &self.item(id).kind {
            ItemKind::Enum(e) => Some(e),
            _ => None,
        }
    }

    /// How a type is written for a user: `List[Int]`, `http.Response`, `Point`.
    pub fn ty_str(&self, ty: &Ty) -> String {
        let mut s = String::new();
        self.write_ty(&mut s, ty);
        s
    }

    fn write_ty(&self, s: &mut String, ty: &Ty) {
        let list = |s: &mut String, ts: &[Ty]| {
            for (i, t) in ts.iter().enumerate() {
                if i > 0 {
                    s.push_str(", ");
                }
                self.write_ty(s, t);
            }
        };
        match ty {
            Ty::Unit => s.push_str("()"),
            Ty::Bool => s.push_str("Bool"),
            Ty::Int => s.push_str("Int"),
            Ty::Float => s.push_str("Float"),
            Ty::Char => s.push_str("Char"),
            Ty::String => s.push_str("String"),
            Ty::Bytes => s.push_str("Bytes"),
            Ty::Range => s.push_str("Range"),
            Ty::Never => s.push_str("Never"),
            Ty::Error => s.push_str("{unknown}"),
            Ty::Var(_) => s.push('_'),
            Ty::Param(_, n) => s.push_str(n),
            Ty::Tuple(ts) => {
                s.push('(');
                list(s, ts);
                if ts.len() == 1 {
                    s.push(',');
                }
                s.push(')');
            }
            Ty::List(t) => {
                s.push_str("List[");
                self.write_ty(s, t);
                s.push(']');
            }
            Ty::Set(t) => {
                s.push_str("Set[");
                self.write_ty(s, t);
                s.push(']');
            }
            Ty::Option(t) => {
                s.push_str("Option[");
                self.write_ty(s, t);
                s.push(']');
            }
            Ty::Task(t) => {
                s.push_str("Task[");
                self.write_ty(s, t);
                s.push(']');
            }
            Ty::Map(a, b) => {
                s.push_str("Map[");
                self.write_ty(s, a);
                s.push_str(", ");
                self.write_ty(s, b);
                s.push(']');
            }
            Ty::Result(a, b) => {
                s.push_str("Result[");
                self.write_ty(s, a);
                s.push_str(", ");
                self.write_ty(s, b);
                s.push(']');
            }
            Ty::Fn(ft) => {
                s.push_str("fn(");
                list(s, &ft.params);
                s.push(')');
                if ft.ret != Ty::Unit {
                    s.push_str(" -> ");
                    if let Ty::Fn(inner) = &ft.ret {
                        if !inner.effects.set.user().is_empty() {
                            s.push('(');
                            self.write_ty(s, &ft.ret);
                            s.push(')');
                        } else {
                            self.write_ty(s, &ft.ret);
                        }
                    } else {
                        self.write_ty(s, &ft.ret);
                    }
                } else {
                    s.push_str(" -> ()");
                }
                let eff = ft.effects.set;
                if !eff.is_empty() {
                    s.push_str(" uses ");
                    s.push_str(&eff.to_list());
                }
            }
            Ty::Adt(id, args) => {
                s.push_str(&self.type_name(*id));
                if !args.is_empty() {
                    s.push('[');
                    list(s, args);
                    s.push(']');
                }
            }
        }
    }

    /// The name a type item is written with: `Point`, `http.Response`, `Entry`.
    pub fn type_name(&self, id: ItemId) -> String {
        let item = self.item(id);
        let m = self.module(item.module);
        if m.is_std {
            if let Some(short) = m.name.strip_prefix("std.") {
                if short != "prelude" {
                    return format!("{short}.{}", item.name);
                }
            }
        }
        item.name.clone()
    }

    /// A variant's display path: `Shape.Circle`, `http.HttpError.Timeout`, `Some`.
    pub fn variant_path(&self, adt: AdtRef, variant: u32) -> String {
        match adt {
            AdtRef::Option => if variant == 0 { "None" } else { "Some" }.to_string(),
            AdtRef::Result => if variant == 0 { "Ok" } else { "Err" }.to_string(),
            AdtRef::Item(id) => {
                let v = self.enum_def(id).and_then(|e| e.variants.get(variant as usize)).map(|v| v.name.as_str()).unwrap_or("?");
                format!("{}.{}", self.type_name(id), v)
            }
        }
    }

    /// One-line signature of a function item: `fn resize(img: Image, width: Int) -> Image uses io`.
    pub fn fn_signature(&self, id: ItemId) -> String {
        let item = self.item(id);
        let Some(f) = item.as_fn() else { return item.name.clone() };
        let mut s = String::from("fn ");
        s.push_str(&item.name);
        let own: Vec<&Generic> = f.generics[f.impl_generics..].iter().collect();
        if !own.is_empty() {
            s.push('[');
            let gs: Vec<String> = own
                .iter()
                .map(|g| if g.bounds.0 == 0 { g.name.to_string() } else { format!("{}: {}", g.name, g.bounds.names().join(" + ")) })
                .collect();
            s.push_str(&gs.join(", "));
            s.push(']');
        }
        s.push('(');
        let mut parts = Vec::new();
        if let Some(v) = f.self_param {
            parts.push(if v { "var self".to_string() } else { "self".to_string() });
        }
        for p in &f.params {
            let mut ps = format!("{}: {}", p.name, self.ty_str(&p.ty));
            if let Some(d) = &p.default {
                ps.push_str(" = ");
                ps.push_str(&self.const_str(d));
            }
            parts.push(ps);
        }
        s.push_str(&parts.join(", "));
        s.push(')');
        if f.ret != Ty::Unit {
            s.push_str(" -> ");
            let r = self.ty_str(&f.ret);
            if matches!(f.ret, Ty::Fn(_)) {
                s.push_str(&format!("({r})"));
            } else {
                s.push_str(&r);
            }
        }
        if !f.uses.is_empty() {
            s.push_str(" uses ");
            s.push_str(&f.uses.to_list());
        }
        s
    }

    /// Where an item is declared, for notes: `src/image.gls:3` or `std.json`.
    pub fn item_location(&self, id: ItemId) -> String {
        let item = self.item(id);
        let m = self.module(item.module);
        if m.is_std {
            return m.name.clone();
        }
        let p = m.file.position(item.name_span.start);
        format!("{}:{}", m.file.name, p.line)
    }

    pub fn const_str(&self, v: &ConstValue) -> String {
        match v {
            ConstValue::Unit => "()".into(),
            ConstValue::Int(i) => i.to_string(),
            ConstValue::Float(f) => {
                let s = format!("{f:?}");
                s
            }
            ConstValue::Bool(b) => b.to_string(),
            ConstValue::Char(c) => format!("{c:?}"),
            ConstValue::Str(s) => format!("{s:?}"),
            ConstValue::List(xs) => format!("[{}]", xs.iter().map(|x| self.const_str(x)).collect::<Vec<_>>().join(", ")),
            ConstValue::Map(xs) => {
                if xs.is_empty() {
                    "[:]".into()
                } else {
                    format!(
                        "[{}]",
                        xs.iter().map(|(k, v)| format!("{}: {}", self.const_str(k), self.const_str(v))).collect::<Vec<_>>().join(", ")
                    )
                }
            }
            ConstValue::Tuple(xs) => format!("({})", xs.iter().map(|x| self.const_str(x)).collect::<Vec<_>>().join(", ")),
            ConstValue::None => "None".into(),
            ConstValue::Some(x) => format!("Some({})", self.const_str(x)),
            ConstValue::Variant { adt, variant } => self.variant_path(AdtRef::Item(*adt), *variant),
        }
    }

    /// The AST of a function item (top-level or `impl` member).
    pub fn fn_ast(&self, id: ItemId) -> Option<&ast::FnDecl> {
        let item = self.item(id);
        let m = self.module(item.module);
        let top = m.ast.items.get(item.ast_index.0)?;
        let node = match (item.ast_index.1, &top.kind) {
            (Some(j), ast::ItemKind::Impl(imp)) => imp.members.get(j)?,
            (None, _) => top,
            _ => return None,
        };
        match &node.kind {
            ast::ItemKind::Fn(f) => Some(f),
            _ => None,
        }
    }

    /// The AST node of any item.
    pub fn item_ast(&self, id: ItemId) -> Option<&ast::Item> {
        let item = self.item(id);
        let m = self.module(item.module);
        let top = m.ast.items.get(item.ast_index.0)?;
        match (item.ast_index.1, &top.kind) {
            (Some(j), ast::ItemKind::Impl(imp)) => imp.members.get(j),
            (None, _) => Some(top),
            _ => None,
        }
    }
}

/// An enum that has variants: a user/std enum item, or the built-in
/// `Option` (`None` = 0, `Some` = 1) and `Result` (`Ok` = 0, `Err` = 1),
/// matching `glass_ir`'s tags.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum AdtRef {
    Item(ItemId),
    Option,
    Result,
}
