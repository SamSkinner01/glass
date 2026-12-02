//! Building the signature tables (§5.2): declare every item, resolve
//! imports, then lower item headers to types. Bodies are never read here,
//! so a module's signature table depends only on item headers.

use crate::program::*;
use crate::stdlib::{self, StdModule};
use crate::suggest;
use crate::ty::*;
use glass_diag::{Diagnostic, Fix, SourceFile, Span};
use glass_syntax::ast::{self, Expr, ExprKind, TypeKind};
use rustc_hash::FxHashMap;
use std::sync::Arc;

/// A user source file to check.
pub struct SourceModule {
    /// The module's import path (`main`, `net.client`, `csvx.reader`).
    pub name: String,
    /// Package index (0 is the root package).
    pub package: usize,
    pub file: Arc<SourceFile>,
    pub ast: Arc<ast::File>,
    /// Report this module's diagnostics.
    pub report: bool,
}

/// How a `use` path resolves, as answered by the driver.
pub enum UseResolution {
    Std,
    /// Index into the user module list.
    Module(usize),
    /// The path names a dependency, not one of its modules.
    PackageOnly,
    /// No module; the message says where its file would be.
    NotFound(String),
}

/// Resolves `use` paths: (user module index, path segments).
pub type Resolver<'a> = dyn Fn(usize, &[String]) -> UseResolution + 'a;

/// Builds the program's signature tables from the std listing and the user modules.
pub fn build(user: Vec<SourceModule>, resolve: &Resolver, diags: &mut Vec<Diagnostic>) -> Program {
    let mut prog = Program::default();
    let std_mods = stdlib::load();
    let std_count = std_mods.len();
    for StdModule { name, file, ast, .. } in std_mods {
        let id = ModId(prog.modules.len() as u32);
        if name == "std.prelude" {
            prog.prelude = Some(id);
        } else if let Some(short) = name.strip_prefix("std.") {
            prog.std_modules.insert(short.to_string(), id);
        }
        prog.modules.push(Module {
            id,
            name,
            package: None,
            file,
            ast,
            is_std: true,
            items: Vec::new(),
            scope: FxHashMap::default(),
            imports: Vec::new(),
            report: false,
        });
    }
    for sm in user {
        let id = ModId(prog.modules.len() as u32);
        prog.modules.push(Module {
            id,
            name: sm.name,
            package: Some(sm.package),
            file: sm.file,
            ast: sm.ast,
            is_std: false,
            items: Vec::new(),
            scope: FxHashMap::default(),
            imports: Vec::new(),
            report: sm.report,
        });
    }
    let mut cx = Collector { prog, diags: Vec::new(), std_count };
    let n = cx.prog.modules.len();
    for m in 0..n {
        cx.declare(ModId(m as u32));
        if m + 1 == std_count {
            cx.prog.std_items = cx.prog.items.len();
        }
    }
    cx.prog.entry = cx.prog.prelude.and_then(|p| match cx.prog.module(p).scope.get("Entry") {
        Some(ScopeEntry::Item(i)) => Some(*i),
        _ => None,
    });
    for m in 0..n {
        cx.imports(ModId(m as u32), resolve);
    }
    // Enums first, then structs (whose field defaults may name enum
    // variants), then everything else, so declaration order never matters.
    for stage in [Stage::Enums, Stage::Structs, Stage::Rest] {
        for m in 0..n {
            cx.signatures(ModId(m as u32), stage);
        }
    }
    diags.extend(cx.diags);
    let prog = cx.prog;
    prog
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Stage {
    Enums,
    Structs,
    Rest,
}

struct Collector {
    prog: Program,
    diags: Vec<Diagnostic>,
    std_count: usize,
}

impl Collector {
    fn file(&self, m: ModId) -> Arc<SourceFile> {
        self.prog.module(m).file.clone()
    }

    fn qualified(&self, m: ModId, name: &str) -> String {
        let module = self.prog.module(m);
        if module.name == "std.prelude" {
            name.to_string()
        } else {
            format!("{}.{}", module.name, name)
        }
    }

    fn add_item(&mut self, _m: ModId, item: Item) -> ItemId {
        let id = ItemId(self.prog.items.len() as u32);
        let mut item = item;
        item.id = id;
        self.prog.items.push(item);
        id
    }

    fn add_scope(&mut self, m: ModId, name: &str, entry: ScopeEntry, span: Span) {
        if name.is_empty() {
            return;
        }
        let file = self.file(m);
        let module = &mut self.prog.modules[m.index()];
        if let Some(prev) = module.scope.get(name) {
            let prev_span = match prev {
                ScopeEntry::Item(i) => self.prog.items[i.index()].name_span,
                ScopeEntry::Module(_) => module.imports.iter().find(|i| i.name == name).map(|i| i.span).unwrap_or_default(),
            };
            let line = file.position(prev_span.start).line;
            self.diags.push(
                Diagnostic::new("E0105", format!("`{name}` is defined twice in this module"))
                    .at(&file, span)
                    .label(prev_span, "first defined here")
                    .note(format!("the first definition is at line {line}; rename one of them")),
            );
            return;
        }
        module.scope.insert(name.to_string(), entry);
    }

    // ---- pass 1: declare ----

    fn declare(&mut self, m: ModId) {
        let ast = self.prog.module(m).ast.clone();
        let is_std = self.prog.module(m).is_std;
        for (idx, item) in ast.items.iter().enumerate() {
            let docs = item.docs.as_ref().map(|d| d.text.clone());
            // Generic parameters are known from the start (bounds come in
            // pass 3), so types can refer to each other, and to themselves,
            // in any order.
            let early = |gs: &[ast::GenericParam]| -> Vec<Generic> {
                gs.iter().map(|g| Generic { name: intern(&g.name.name), bounds: Bounds::default(), span: g.span }).collect()
            };
            let (name, name_span, kind) = match &item.kind {
                ast::ItemKind::Fn(f) => (f.name.name.clone(), f.name.span, ItemKind::Fn(placeholder_sig())),
                ast::ItemKind::Struct(s) => (
                    s.name.name.clone(),
                    s.name.span,
                    ItemKind::Struct(StructDef { generics: early(&s.generics), fields: Vec::new(), has_invariants: !s.invariants.is_empty() }),
                ),
                ast::ItemKind::Enum(e) => {
                    (e.name.name.clone(), e.name.span, ItemKind::Enum(EnumDef { generics: early(&e.generics), variants: Vec::new() }))
                }
                ast::ItemKind::Const(c) => (c.name.name.clone(), c.name.span, ItemKind::Const(ConstDef { owner: None, ty: Ty::Error, value: None })),
                ast::ItemKind::Test(t) => (t.name.clone(), t.name_span, ItemKind::Test(TestDef { inputs: Vec::new() })),
                _ => continue,
            };
            let is_test = matches!(kind, ItemKind::Test(_));
            let qualified = if is_test { format!("{}.test {:?}", self.prog.module(m).name, name) } else { self.qualified(m, &name) };
            let id = self.add_item(
                m,
                Item {
                    id: ItemId(0),
                    module: m,
                    name: name.clone(),
                    qualified,
                    is_pub: item.is_pub || is_std,
                    docs,
                    name_span,
                    span: item.span,
                    kind,
                    ast_index: (idx, None),
                },
            );
            self.prog.modules[m.index()].items.push(id);
            if !is_test {
                self.add_scope(m, &name, ScopeEntry::Item(id), name_span);
            }
        }
        if is_std {
            // `impl X` without a declaration of X: an opaque std type.
            for (idx, item) in ast.items.iter().enumerate() {
                let ast::ItemKind::Impl(imp) = &item.kind else { continue };
                let TypeKind::Named { path, args } = &imp.target.kind else { continue };
                let name = path.to_dotted();
                if stdlib::builtin_impl_target(&name).is_some() || self.prog.module(m).scope.contains_key(&name) {
                    continue;
                }
                let generics = args
                    .iter()
                    .map(|a| Generic { name: intern(&glass_syntax::type_to_string(a)), bounds: Bounds::default(), span: a.span })
                    .collect();
                let id = self.add_item(
                    m,
                    Item {
                        id: ItemId(0),
                        module: m,
                        name: name.clone(),
                        qualified: self.qualified(m, &name),
                        is_pub: true,
                        docs: None,
                        name_span: path.span,
                        span: item.span,
                        kind: ItemKind::Opaque(OpaqueDef { generics }),
                        ast_index: (idx, None),
                    },
                );
                self.prog.modules[m.index()].items.push(id);
                self.add_scope(m, &name, ScopeEntry::Item(id), path.span);
            }
        }
    }

    // ---- pass 2: imports ----

    fn imports(&mut self, m: ModId, resolve: &Resolver) {
        if self.prog.module(m).is_std {
            return;
        }
        let ast = self.prog.module(m).ast.clone();
        let file = self.file(m);
        let user_index = m.index() - self.std_count;
        for (idx, item) in ast.items.iter().enumerate() {
            let ast::ItemKind::Use(u) = &item.kind else { continue };
            let segs: Vec<String> = u.path.segments.iter().map(|s| s.name.clone()).collect();
            if segs.iter().any(|s| s.is_empty()) {
                continue;
            }
            let target = match resolve(user_index, &segs) {
                UseResolution::Std => {
                    let rest = segs[1..].join(".");
                    if segs.len() == 1 {
                        self.diags.push(
                            Diagnostic::new("E0104", "`use std` imports nothing: name a module, such as `use std.json`")
                                .at(&file, u.path.span)
                                .note(format!("standard modules: {}", self.std_names().join(", "))),
                        );
                        continue;
                    }
                    match self.prog.std_modules.get(&rest) {
                        Some(id) => *id,
                        None => {
                            let names = self.std_names();
                            let short: Vec<String> = self.prog.std_modules.keys().filter(|k| *k != "prelude").cloned().collect();
                            let mut d = Diagnostic::new("E0104", format!("there is no module `std.{rest}`")).at(&file, u.path.span);
                            let close = suggest::closest(&rest, short.iter().map(|s| s.as_str()));
                            if let Some(c) = close.first() {
                                let last = u.path.segments.last().unwrap();
                                let span = Span::new(u.path.segments[1].span.start as usize, last.span.end as usize);
                                d = d.fix(Fix::replace(format!("use `std.{c}`"), span, *c));
                            }
                            d = d.note(format!("standard modules: {}", names.join(", ")));
                            self.diags.push(d);
                            continue;
                        }
                    }
                }
                UseResolution::Module(i) => ModId((self.std_count + i) as u32),
                UseResolution::PackageOnly => {
                    self.diags.push(
                        Diagnostic::new("E0104", format!("`{}` is a package, not a module: import one of its modules, such as `use {}.NAME`", segs[0], segs[0]))
                            .at(&file, u.path.span),
                    );
                    continue;
                }
                UseResolution::NotFound(expected) => {
                    let mut d = Diagnostic::new("E0104", format!("there is no module `{}`", segs.join("."))).at(&file, u.path.span).note(expected);
                    if self.prog.std_modules.contains_key(&segs[0]) {
                        let fixed = format!("std.{}", segs.join("."));
                        d = d.fix(Fix::replace(format!("use `{fixed}`"), u.path.span, fixed));
                    }
                    self.diags.push(d);
                    continue;
                }
            };
            if target == m {
                self.diags.push(Diagnostic::new("E0109", "a module can't import itself").at(&file, u.path.span));
                continue;
            }
            match &u.items {
                None => {
                    let name = segs.last().unwrap().clone();
                    let span = u.path.span;
                    self.prog.modules[m.index()].imports.push(Import {
                        name: name.clone(),
                        target: ScopeEntry::Module(target),
                        span,
                        remove_span: line_span(&file, item.span),
                        use_index: idx,
                        renamed_from: None,
                    });
                    self.add_scope(m, &name, ScopeEntry::Module(target), span);
                }
                Some(list) => {
                    for (k, ui) in list.iter().enumerate() {
                        if ui.name.is_missing() {
                            continue;
                        }
                        let tm = self.prog.module(target);
                        let found = tm.scope.get(&ui.name.name).copied().filter(|e| matches!(e, ScopeEntry::Item(i) if self.prog.item(*i).module == target));
                        let Some(ScopeEntry::Item(it)) = found else {
                            let own: Vec<String> = tm
                                .items
                                .iter()
                                .map(|i| self.prog.item(*i))
                                .filter(|i| i.is_pub && !matches!(i.kind, ItemKind::Test(_)))
                                .map(|i| i.name.clone())
                                .collect();
                            let mut d = Diagnostic::new("E0101", format!("module `{}` has no item `{}`", tm.name, ui.name.name)).at(&file, ui.name.span);
                            if let Some(c) = suggest::closest(&ui.name.name, own.iter().map(|s| s.as_str())).first() {
                                d = d.fix(Fix::replace(format!("import `{c}`"), ui.name.span, *c));
                            }
                            d = suggest::list_available(d, "its public items", &own);
                            self.diags.push(d);
                            continue;
                        };
                        if !self.prog.item(it).is_pub {
                            let decl = self.prog.item_location(it);
                            self.diags.push(
                                Diagnostic::new("E0108", format!("`{}` is private to module `{}`", ui.name.name, tm.name))
                                    .at(&file, ui.name.span)
                                    .note(format!("declared at {decl}; mark it `pub` to use it from other modules")),
                            );
                            // Still bind the name, so its uses don't cascade into E0101.
                        }
                        let local = ui.alias.as_ref().map(|a| a.name.clone()).unwrap_or_else(|| ui.name.name.clone());
                        let span = ui.alias.as_ref().map(|a| a.span).unwrap_or(ui.name.span);
                        let remove_span = if list.len() == 1 {
                            line_span(&file, item.span)
                        } else if k + 1 < list.len() {
                            Span::new(ui.span.start as usize, list[k + 1].span.start as usize)
                        } else {
                            Span::new(list[k - 1].span.end as usize, ui.span.end as usize)
                        };
                        self.prog.modules[m.index()].imports.push(Import {
                            name: local.clone(),
                            target: ScopeEntry::Item(it),
                            span,
                            remove_span,
                            use_index: idx,
                            renamed_from: ui.alias.as_ref().map(|_| ui.name.name.clone()),
                        });
                        self.add_scope(m, &local, ScopeEntry::Item(it), span);
                    }
                }
            }
        }
    }

    fn std_names(&self) -> Vec<String> {
        self.prog.std_modules.keys().map(|k| format!("std.{k}")).collect()
    }

    // ---- pass 3: signatures ----

    fn signatures(&mut self, m: ModId, stage: Stage) {
        let ast = self.prog.module(m).ast.clone();
        let items = self.prog.module(m).items.clone();
        for id in items {
            let (idx, _) = self.prog.item(id).ast_index;
            let node = &ast.items[idx];
            let this_stage = match &node.kind {
                ast::ItemKind::Enum(_) => Stage::Enums,
                ast::ItemKind::Struct(_) => Stage::Structs,
                _ => Stage::Rest,
            };
            if this_stage != stage {
                continue;
            }
            match &node.kind {
                ast::ItemKind::Fn(f) => {
                    let sig = self.fn_sig(m, f, None, &[], None, node.span);
                    self.prog.items[id.index()].kind = ItemKind::Fn(sig);
                }
                ast::ItemKind::Struct(s) => {
                    let generics = self.generics(m, &s.generics);
                    let fields = self.fields(m, &s.fields, &generics, true);
                    self.prog.items[id.index()].kind =
                        ItemKind::Struct(StructDef { generics, fields, has_invariants: !s.invariants.is_empty() });
                }
                ast::ItemKind::Enum(e) => {
                    let generics = self.generics(m, &e.generics);
                    let mut variants: Vec<VariantDef> = Vec::new();
                    for v in &e.variants {
                        if variants.iter().any(|x| x.name == v.name.name) {
                            let f = self.file(m);
                            self.diags.push(Diagnostic::new("E0105", format!("variant `{}` is defined twice", v.name.name)).at(&f, v.name.span));
                            continue;
                        }
                        let fields = v.fields.as_ref().map(|fs| self.fields(m, fs, &generics, false));
                        variants.push(VariantDef {
                            name: v.name.name.clone(),
                            fields,
                            wire: v.wire_name.as_ref().map(|w| w.value.clone()),
                            docs: v.docs.as_ref().map(|d| d.text.clone()),
                            span: v.span,
                        });
                    }
                    self.prog.items[id.index()].kind = ItemKind::Enum(EnumDef { generics, variants });
                }
                ast::ItemKind::Const(c) => {
                    let def = self.const_def(m, c, None);
                    self.prog.items[id.index()].kind = ItemKind::Const(def);
                }
                ast::ItemKind::Test(t) => {
                    let mut inputs = Vec::new();
                    for i in &t.inputs {
                        let ty = TyCx::new(self, m, &[], None, false).lower(&i.ty);
                        inputs.push((i.name.name.clone(), ty));
                    }
                    self.prog.items[id.index()].kind = ItemKind::Test(TestDef { inputs });
                }
                _ => {}
            }
        }
        if stage != Stage::Rest {
            return;
        }
        // Impl blocks.
        for (idx, node) in ast.items.iter().enumerate() {
            if let ast::ItemKind::Impl(imp) = &node.kind {
                self.impl_block(m, idx, imp);
            }
        }
        // Opaque std types get their generics' names fixed up already.
    }

    fn generics(&mut self, m: ModId, gs: &[ast::GenericParam]) -> Vec<Generic> {
        let file = self.file(m);
        let mut out: Vec<Generic> = Vec::new();
        for g in gs {
            let mut bounds = Bounds::default();
            for b in &g.bounds {
                match Bounds::from_name(&b.name) {
                    Some(x) => bounds.insert(x),
                    None => {
                        let mut d = Diagnostic::new("E0106", format!("unknown bound `{}`: bounds are Eq, Hash, Ord, Show and Json", b.name)).at(&file, b.span);
                        if let Some(c) = suggest::closest(&b.name, ["Eq", "Hash", "Ord", "Show", "Json"]).first() {
                            d = d.fix(Fix::replace(format!("use `{c}`"), b.span, *c));
                        }
                        self.diags.push(d.note("Glass has no user-defined traits; the five bounds are built in"));
                    }
                }
            }
            if out.iter().any(|o| o.name == g.name.name) {
                self.diags.push(Diagnostic::new("E0105", format!("generic parameter `{}` is declared twice", g.name.name)).at(&file, g.name.span));
            }
            out.push(Generic { name: intern(&g.name.name), bounds, span: g.span });
        }
        out
    }

    fn fields(&mut self, m: ModId, fs: &[ast::FieldDecl], generics: &[Generic], is_struct: bool) -> Vec<FieldDef> {
        let file = self.file(m);
        let mut out: Vec<FieldDef> = Vec::new();
        for f in fs {
            if out.iter().any(|o| o.name == f.name.name) {
                self.diags.push(Diagnostic::new("E0112", format!("field `{}` is declared twice", f.name.name)).at(&file, f.name.span));
                continue;
            }
            let ty = TyCx::new(self, m, generics, None, true).lower(&f.ty);
            self.check_no_task(m, &ty, f.ty.span, "a field type");
            let default = f.default.as_ref().and_then(|d| self.default_value(m, d, &ty));
            let _ = is_struct;
            out.push(FieldDef {
                has_default: f.default.is_some(),
                name: f.name.name.clone(),
                ty,
                wire: f.wire_name.as_ref().map(|w| w.value.clone()),
                default,
                docs: f.docs.as_ref().map(|d| d.text.clone()),
                span: f.span,
            });
        }
        out
    }

    fn check_no_task(&mut self, m: ModId, ty: &Ty, span: Span, what: &str) {
        let mut has = false;
        ty.walk(&mut |t| has |= matches!(t, Ty::Task(_)));
        if has && !self.prog.module(m).is_std {
            let file = self.file(m);
            self.diags.push(
                Diagnostic::new("E0803", format!("`Task` can't appear in {what}"))
                    .at(&file, span)
                    .note("a task must be joined inside the `scope` that spawned it; return or store the joined result instead"),
            );
        }
    }

    fn const_def(&mut self, m: ModId, c: &ast::ConstDecl, owner: Option<Owner>) -> ConstDef {
        let declared = c.ty.as_ref().map(|t| TyCx::new(self, m, &[], None, true).lower(t));
        let value = c.value.as_ref().and_then(|v| match &declared {
            Some(t) => self.default_value(m, v, t),
            None => self.const_eval(m, v),
        });
        let ty = match (declared, &value) {
            (Some(t), _) => t,
            (None, Some(v)) => const_ty(v).unwrap_or(Ty::Error),
            (None, None) => {
                if c.value.is_some() {
                    Ty::Error
                } else {
                    let file = self.file(m);
                    self.diags.push(Diagnostic::new("E0110", format!("constant `{}` needs a type", c.name.name)).at(&file, c.name.span));
                    Ty::Error
                }
            }
        };
        ConstDef { owner, ty, value }
    }

    /// Evaluates a default or constant value and checks it against `ty`.
    fn default_value(&mut self, m: ModId, e: &Expr, ty: &Ty) -> Option<ConstValue> {
        let v = self.const_eval(m, e)?;
        if !ty.has_error() && !const_fits(&self.prog, &v, ty) {
            let file = self.file(m);
            let found = const_ty(&v).map(|t| self.prog.ty_str(&t)).unwrap_or_else(|| "this value".into());
            self.diags.push(
                Diagnostic::new("E0301", format!("expected `{}` because of the declared type, found `{found}`", self.prog.ty_str(ty))).at(&file, e.span),
            );
            return None;
        }
        Some(v)
    }

    /// A literal constant (§4.4: defaults and constants must be literals).
    fn const_eval(&mut self, m: ModId, e: &Expr) -> Option<ConstValue> {
        let file = self.file(m);
        let bad = |this: &mut Self, span: Span| {
            this.diags.push(
                Diagnostic::new("E0117", "default values and constants must be literal constants")
                    .at(&file, span)
                    .note("allowed: numbers, strings without interpolation, chars, `true`/`false`, `[]`, `[:]`, `None`, `Some(literal)`, unit variants, and lists, maps and tuples of those"),
            );
            None
        };
        Some(match &e.kind {
            ExprKind::Int { value } => match value.and_then(|v| i64::try_from(v).ok()) {
                Some(v) => ConstValue::Int(v),
                None => {
                    self.diags.push(Diagnostic::new("E0309", "integer literal doesn't fit in a 64-bit Int").at(&file, e.span));
                    return None;
                }
            },
            ExprKind::Float { value } => ConstValue::Float(*value),
            ExprKind::Bool(b) => ConstValue::Bool(*b),
            ExprKind::Char(c) => ConstValue::Char(*c),
            ExprKind::Str(s) => match s.as_plain() {
                Some(t) => ConstValue::Str(t),
                None => return bad(self, e.span),
            },
            ExprKind::Paren(inner) => return self.const_eval(m, inner),
            ExprKind::Tuple(xs) if xs.is_empty() => ConstValue::Unit,
            ExprKind::Tuple(xs) => ConstValue::Tuple(xs.iter().map(|x| self.const_eval(m, x)).collect::<Option<_>>()?),
            ExprKind::List(xs) => ConstValue::List(xs.iter().map(|x| self.const_eval(m, x)).collect::<Option<_>>()?),
            ExprKind::Map(es) => {
                let mut out = Vec::new();
                for en in es {
                    out.push((self.const_eval(m, &en.key)?, self.const_eval(m, &en.value)?));
                }
                ConstValue::Map(out)
            }
            ExprKind::Unary { op: ast::UnaryOp::Neg, operand } => match &operand.kind {
                ExprKind::Int { value: Some(v) } => {
                    if *v == 1u64 << 63 {
                        ConstValue::Int(i64::MIN)
                    } else if let Ok(x) = i64::try_from(*v) {
                        ConstValue::Int(-x)
                    } else {
                        self.diags.push(Diagnostic::new("E0309", "integer literal doesn't fit in a 64-bit Int").at(&file, e.span));
                        return None;
                    }
                }
                ExprKind::Float { value } => ConstValue::Float(-value),
                _ => return bad(self, e.span),
            },
            ExprKind::Name(id) if id.name == "None" => ConstValue::None,
            ExprKind::Call { callee, args, .. } if matches!(&callee.kind, ExprKind::Name(n) if n.name == "Some") && args.len() == 1 => {
                ConstValue::Some(Box::new(self.const_eval(m, &args[0].value)?))
            }
            ExprKind::Field { base, name } => {
                // A unit variant: `Mode.Fast`, `http.Method.Get`.
                let mut path = vec![name.name.clone()];
                let mut b = base.as_ref();
                loop {
                    match &b.kind {
                        ExprKind::Field { base, name } => {
                            path.push(name.name.clone());
                            b = base;
                        }
                        ExprKind::Name(n) => {
                            path.push(n.name.clone());
                            break;
                        }
                        _ => return bad(self, e.span),
                    }
                }
                path.reverse();
                match self.resolve_variant_path(m, &path) {
                    Some((adt, variant)) => ConstValue::Variant { adt, variant },
                    None => return bad(self, e.span),
                }
            }
            ExprKind::Error => return None,
            _ => return bad(self, e.span),
        })
    }

    fn resolve_variant_path(&self, m: ModId, path: &[String]) -> Option<(ItemId, u32)> {
        let (ty_path, vname) = path.split_at(path.len() - 1);
        let ty = lookup_type_path(&self.prog, m, ty_path)?;
        let e = self.prog.enum_def(ty)?;
        let idx = e.variants.iter().position(|v| v.name == vname[0] && v.fields.is_none())?;
        Some((ty, idx as u32))
    }

    fn fn_sig(&mut self, m: ModId, f: &ast::FnDecl, owner: Option<Owner>, impl_generics: &[Generic], self_ty: Option<Ty>, _span: Span) -> FnSig {
        let file = self.file(m);
        let is_std = self.prog.module(m).is_std;
        let mut generics: Vec<Generic> = impl_generics.to_vec();
        let own = self.generics(m, &f.generics);
        for g in &own {
            if impl_generics.iter().any(|i| i.name == g.name) {
                self.diags.push(Diagnostic::new("E0105", format!("generic parameter `{}` shadows the impl's", g.name)).at(&file, g.span));
            }
        }
        generics.extend(own);
        let mut params: Vec<ParamSig> = Vec::new();
        let mut fn_params: Vec<u32> = Vec::new();
        let mut param_bounds = Vec::new();
        for (i, p) in f.params.iter().enumerate() {
            if params.iter().any(|q| q.name == p.name.name) {
                self.diags.push(Diagnostic::new("E0105", format!("parameter `{}` is declared twice", p.name.name)).at(&file, p.name.span));
            }
            let mut ty = TyCx::new(self, m, &generics, self_ty.clone(), true).lower(&p.ty);
            let mut bound = None;
            if let Ty::Fn(ft) = &mut ty {
                // Implicit effect polymorphism (§4.7): the effects of the
                // function passed here flow to the caller.
                if !ft.effects.set.is_empty() {
                    bound = Some((ft.effects.set, format!("parameter `{}`", p.name.name)));
                }
                ft.effects = Effects { set: EffectSet::EMPTY, vars: vec![i as u32] };
                fn_params.push(i as u32);
            }
            param_bounds.push(bound);
            self.check_no_task(m, &ty, p.ty.span, "a function signature");
            let default = p.default.as_ref().and_then(|d| self.default_value(m, d, &ty));
            params.push(ParamSig { name: p.name.name.clone(), ty, default, has_default: p.default.is_some(), span: p.span });
        }
        let mut ret = match &f.ret {
            Some(t) => TyCx::new(self, m, &generics, self_ty.clone(), true).lower(t),
            None => Ty::Unit,
        };
        if let Ty::Fn(ft) = &mut ret {
            ft.effects.vars = fn_params.clone();
        }
        if let Some(t) = &f.ret {
            self.check_no_task(m, &ret, t.span, "a function signature");
        }
        let mut uses = EffectSet::EMPTY;
        for u in &f.uses {
            match Effect::from_name(&u.name) {
                Some(e) => {
                    if uses.contains(e) {
                        self.diags.push(Diagnostic::new("E0602", format!("effect `{}` is listed twice", u.name)).at(&file, u.span));
                    }
                    uses.insert(e);
                }
                None => {
                    let mut d = if u.name == "spawn" {
                        Diagnostic::new("E0602", "`spawn` is internal and can't be written in `uses`: `scope` discharges it").at(&file, u.span)
                    } else {
                        Diagnostic::new("E0602", format!("unknown effect `{}`", u.name)).at(&file, u.span)
                    };
                    let names: Vec<&str> = Effect::USER.iter().map(|e| e.as_str()).collect();
                    if let Some(c) = suggest::closest(&u.name, names.iter().copied()).first() {
                        d = d.fix(Fix::replace(format!("use `{c}`"), u.span, *c));
                    }
                    self.diags.push(d.note("the effects are io, fs, net, env, clock, random, proc and state"));
                }
            }
        }
        let insert_end = f.ret.as_ref().map(|t| t.span.end).unwrap_or(f.params_span.end);
        let is_main = owner.is_none() && f.name.name == "main" && !is_std;
        FnSig {
            owner,
            impl_generics: impl_generics.len(),
            generics,
            self_param: f.self_param.as_ref().map(|s| s.is_var),
            params,
            ret,
            uses,
            param_bounds,
            has_body: f.body.is_some(),
            is_main,
            uses_insert_at: Span::empty(insert_end as usize),
            uses_last: f.uses.last().map(|u| u.span),
        }
    }

    fn impl_block(&mut self, m: ModId, idx: usize, imp: &ast::ImplDecl) {
        let file = self.file(m);
        let is_std = self.prog.module(m).is_std;
        let TypeKind::Named { path, args } = &imp.target.kind else {
            if !matches!(imp.target.kind, TypeKind::Error) {
                self.diags.push(Diagnostic::new("E0119", "`impl` needs a struct or enum name").at(&file, imp.target.span));
            }
            return;
        };
        let name = path.to_dotted();
        // Resolve the owner.
        let owner = if is_std {
            if let Some(b) = stdlib::builtin_impl_target(&name) {
                Owner::Builtin(b)
            } else if let Some(ScopeEntry::Item(id)) = self.prog.module(m).scope.get(&name) {
                Owner::Adt(*id)
            } else {
                return;
            }
        } else {
            match self.prog.module(m).scope.get(&name).copied() {
                Some(ScopeEntry::Item(id))
                    if matches!(self.prog.item(id).kind, ItemKind::Struct(_) | ItemKind::Enum(_)) && self.prog.item(id).module == m =>
                {
                    Owner::Adt(id)
                }
                Some(ScopeEntry::Item(id)) if matches!(self.prog.item(id).kind, ItemKind::Struct(_) | ItemKind::Enum(_) | ItemKind::Opaque(_)) => {
                    let decl = self.prog.item_location(id);
                    self.diags.push(
                        Diagnostic::new("E0119", format!("`impl {name}` must be in the module that declares `{name}`"))
                            .at(&file, imp.target.span)
                            .note(format!("`{name}` is declared at {decl}; all of a type's methods live in its own file"))
                            .note("to add behavior here, write a free function that takes the value"),
                    );
                    return;
                }
                _ if Builtin::from_name(&name).is_some() => {
                    self.diags.push(
                        Diagnostic::new("E0119", format!("can't add methods to the built-in type `{name}`"))
                            .at(&file, imp.target.span)
                            .note("write a free function that takes the value instead"),
                    );
                    return;
                }
                _ => {
                    let candidates = self.type_names(m);
                    let mut d = Diagnostic::new("E0106", format!("unknown type `{name}`")).at(&file, imp.target.span);
                    if let Some(c) = suggest::closest(&name, candidates.iter().map(|s| s.as_str())).first() {
                        d = d.fix(Fix::replace(format!("use `{c}`"), path.span, *c));
                    }
                    self.diags.push(d);
                    return;
                }
            }
        };
        let arity = self.prog.owner_arity(owner);
        let mut impl_generics: Vec<Generic> = Vec::new();
        for a in args {
            let n = glass_syntax::type_to_string(a);
            if !n.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
                self.diags.push(Diagnostic::new("E0111", "an `impl` target's type arguments must be plain parameter names: `impl Pair[A, B]`").at(&file, a.span));
            }
            impl_generics.push(Generic { name: intern(&n), bounds: Bounds::default(), span: a.span });
        }
        if impl_generics.len() != arity {
            self.diags.push(
                Diagnostic::new("E0111", format!("`{name}` takes {arity} type parameter(s), but the `impl` names {}", impl_generics.len()))
                    .at(&file, imp.target.span),
            );
            impl_generics.truncate(arity);
            while impl_generics.len() < arity {
                impl_generics.push(Generic { name: intern("_"), bounds: Bounds::default(), span: imp.target.span });
            }
        }
        // The type's own bounds carry over (a struct's `[K: Hash]`).
        if let Owner::Adt(id) = owner {
            let decl = self.prog.type_generics(id).to_vec();
            for (g, d) in impl_generics.iter_mut().zip(decl) {
                g.bounds = d.bounds;
            }
        }
        let self_args: Vec<Ty> = impl_generics.iter().enumerate().map(|(i, g)| Ty::Param(i as u32, g.name)).collect();
        let self_ty = self.prog.owner_ty(owner, &self_args);
        let owner_name = match owner {
            Owner::Builtin(b) => b.name().to_string(),
            Owner::Adt(id) => self.prog.item(id).qualified.clone(),
        };
        for (j, member) in imp.members.iter().enumerate() {
            let docs = member.docs.as_ref().map(|d| d.text.clone());
            let (mname, mspan, kind) = match &member.kind {
                ast::ItemKind::Fn(f) => {
                    let sig = self.fn_sig(m, f, Some(owner), &impl_generics, Some(self_ty.clone()), member.span);
                    (f.name.name.clone(), f.name.span, ItemKind::Fn(sig))
                }
                ast::ItemKind::Const(c) => {
                    let def = self.const_def(m, c, Some(owner));
                    (c.name.name.clone(), c.name.span, ItemKind::Const(def))
                }
                _ => continue,
            };
            if mname.is_empty() {
                continue;
            }
            let id = self.add_item(
                m,
                Item {
                    id: ItemId(0),
                    module: m,
                    name: mname.clone(),
                    qualified: format!("{owner_name}.{mname}"),
                    is_pub: member.is_pub || is_std,
                    docs,
                    name_span: mspan,
                    span: member.span,
                    kind,
                    ast_index: (idx, Some(j)),
                },
            );
            let table = self.prog.members.entry(owner).or_default();
            if table.contains_key(&mname) {
                self.diags.push(Diagnostic::new("E0105", format!("`{mname}` is defined twice for this type")).at(&file, mspan));
                continue;
            }
            table.insert(mname.clone(), id);
            if let Owner::Adt(adt) = owner {
                if let Some(e) = self.prog.enum_def(adt) {
                    if e.variants.iter().any(|v| v.name == mname) {
                        self.diags.push(Diagnostic::new("E0105", format!("`{mname}` is both a variant and a member of this enum")).at(&file, mspan));
                    }
                }
            }
        }
    }

    fn type_names(&self, m: ModId) -> Vec<String> {
        let mut out: Vec<String> = ["Int", "Float", "Bool", "Char", "String", "Bytes", "List", "Map", "Set", "Option", "Result"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        for (n, e) in &self.prog.module(m).scope {
            if let ScopeEntry::Item(i) = e {
                if matches!(self.prog.item(*i).kind, ItemKind::Struct(_) | ItemKind::Enum(_) | ItemKind::Opaque(_)) {
                    out.push(n.clone());
                }
            }
        }
        out
    }
}

/// The span of a whole line (including its newline) containing `span`.
pub fn line_span(file: &SourceFile, span: Span) -> Span {
    let text = &file.text;
    let start = text[..span.start as usize].rfind('\n').map(|i| i + 1).unwrap_or(0);
    let mut end = text[span.end as usize..].find('\n').map(|i| span.end as usize + i + 1).unwrap_or(text.len());
    // Don't leave a blank line at the top of the file or a double blank line.
    if (start == 0 || text[..start].ends_with("\n\n")) && text[end..].starts_with('\n') {
        end += 1;
    }
    Span::new(start, end)
}

fn placeholder_sig() -> FnSig {
    FnSig {
        owner: None,
        generics: Vec::new(),
        impl_generics: 0,
        self_param: None,
        params: Vec::new(),
        ret: Ty::Error,
        uses: EffectSet::EMPTY,
        param_bounds: Vec::new(),
        has_body: false,
        is_main: false,
        uses_insert_at: Span::default(),
        uses_last: None,
    }
}

/// Looks a name up in a module's scope, then the prelude.
pub fn lookup(prog: &Program, m: ModId, name: &str) -> Option<ScopeEntry> {
    if let Some(e) = prog.module(m).scope.get(name) {
        return Some(*e);
    }
    let p = prog.prelude?;
    prog.module(p).scope.get(name).copied()
}

/// Resolves a type path (`Point`, `http.Response`) to a type item.
pub fn lookup_type_path(prog: &Program, m: ModId, path: &[String]) -> Option<ItemId> {
    match path {
        [one] => match lookup(prog, m, one)? {
            ScopeEntry::Item(i) if matches!(prog.item(i).kind, ItemKind::Struct(_) | ItemKind::Enum(_) | ItemKind::Opaque(_)) => Some(i),
            _ => None,
        },
        [first, second] => {
            let ScopeEntry::Module(md) = lookup(prog, m, first)? else { return None };
            match prog.module(md).scope.get(second)? {
                ScopeEntry::Item(i)
                    if prog.item(*i).module == md
                        && matches!(prog.item(*i).kind, ItemKind::Struct(_) | ItemKind::Enum(_) | ItemKind::Opaque(_)) =>
                {
                    Some(*i)
                }
                _ => None,
            }
        }
        _ => None,
    }
}

/// The type of a constant value, when it's determined by the value alone.
pub fn const_ty(v: &ConstValue) -> Option<Ty> {
    Some(match v {
        ConstValue::Unit => Ty::Unit,
        ConstValue::Int(_) => Ty::Int,
        ConstValue::Float(_) => Ty::Float,
        ConstValue::Bool(_) => Ty::Bool,
        ConstValue::Char(_) => Ty::Char,
        ConstValue::Str(_) => Ty::String,
        ConstValue::List(xs) => Ty::list(const_ty(xs.first()?)?),
        ConstValue::Map(xs) => {
            let (k, v) = xs.first()?;
            Ty::Map(Box::new(const_ty(k)?), Box::new(const_ty(v)?))
        }
        ConstValue::Tuple(xs) => Ty::Tuple(xs.iter().map(const_ty).collect::<Option<_>>()?),
        ConstValue::None => return None,
        ConstValue::Some(x) => Ty::option(const_ty(x)?),
        ConstValue::Variant { adt, .. } => Ty::Adt(*adt, Vec::new()),
    })
}

/// Whether a constant fits a declared type.
pub fn const_fits(prog: &Program, v: &ConstValue, ty: &Ty) -> bool {
    match (v, ty) {
        (_, Ty::Error) => true,
        (ConstValue::Unit, Ty::Unit) => true,
        (ConstValue::Int(_), Ty::Int) => true,
        (ConstValue::Float(_), Ty::Float) => true,
        (ConstValue::Bool(_), Ty::Bool) => true,
        (ConstValue::Char(_), Ty::Char) => true,
        (ConstValue::Str(_), Ty::String) => true,
        (ConstValue::List(xs), Ty::List(t)) => xs.iter().all(|x| const_fits(prog, x, t)),
        (ConstValue::Map(xs), Ty::Map(k, v)) => xs.iter().all(|(a, b)| const_fits(prog, a, k) && const_fits(prog, b, v)),
        (ConstValue::Tuple(xs), Ty::Tuple(ts)) => xs.len() == ts.len() && xs.iter().zip(ts).all(|(x, t)| const_fits(prog, x, t)),
        (ConstValue::None, Ty::Option(_)) => true,
        (ConstValue::Some(x), Ty::Option(t)) => const_fits(prog, x, t),
        (ConstValue::Variant { adt, .. }, Ty::Adt(id, _)) => adt == id,
        _ => false,
    }
}

/// Lowers syntax types to [`Ty`] in a module's scope.
pub struct TyCx<'a> {
    prog: &'a Program,
    diags: &'a mut Vec<Diagnostic>,
    module: ModId,
    generics: &'a [Generic],
    self_ty: Option<Ty>,
    /// In an item signature (where `Task` is reported separately).
    in_sig: bool,
    report: bool,
}

impl<'a> TyCx<'a> {
    fn new(c: &'a mut Collector, module: ModId, generics: &'a [Generic], self_ty: Option<Ty>, in_sig: bool) -> TyCx<'a> {
        TyCx { prog: &c.prog, diags: &mut c.diags, module, generics, self_ty, in_sig, report: true }
    }

    /// For the body checker: lowers annotation types inside a body.
    pub fn for_body(prog: &'a Program, diags: &'a mut Vec<Diagnostic>, module: ModId, generics: &'a [Generic], self_ty: Option<Ty>) -> TyCx<'a> {
        TyCx { prog, diags, module, generics, self_ty, in_sig: false, report: true }
    }

    fn file(&self) -> Arc<SourceFile> {
        self.prog.module(self.module).file.clone()
    }

    fn err(&mut self, d: Diagnostic) {
        if self.report {
            self.diags.push(d);
        }
    }

    pub fn lower(&mut self, t: &ast::Type) -> Ty {
        match &t.kind {
            TypeKind::Error => Ty::Error,
            TypeKind::Paren(inner) => self.lower(inner),
            TypeKind::Tuple(ts) if ts.is_empty() => Ty::Unit,
            TypeKind::Tuple(ts) => Ty::Tuple(ts.iter().map(|x| self.lower(x)).collect()),
            TypeKind::Fn { params, ret, uses } => {
                let params = params.iter().map(|x| self.lower(x)).collect();
                let ret = ret.as_ref().map(|r| self.lower(r)).unwrap_or(Ty::Unit);
                let mut set = EffectSet::EMPTY;
                for u in uses {
                    match Effect::from_name(&u.name) {
                        Some(e) => set.insert(e),
                        None => {
                            let f = self.file();
                            let msg = if u.name == "spawn" {
                                "`spawn` is internal and can't be written in a type".to_string()
                            } else {
                                format!("unknown effect `{}`", u.name)
                            };
                            self.err(Diagnostic::new("E0602", msg).at(&f, u.span).note("the effects are io, fs, net, env, clock, random, proc and state"));
                        }
                    }
                }
                Ty::func(params, ret, Effects::concrete(set))
            }
            TypeKind::Named { path, args } => self.named(t, path, args),
        }
    }

    fn named(&mut self, t: &ast::Type, path: &ast::Path, args: &[ast::Type]) -> Ty {
        let file = self.file();
        let segs: Vec<&str> = path.segments.iter().map(|s| s.name.as_str()).collect();
        if segs.iter().any(|s| s.is_empty()) {
            return Ty::Error;
        }
        let lowered: Vec<Ty> = args.iter().map(|a| self.lower(a)).collect();
        let arity_err = |this: &mut Self, name: &str, want: usize| {
            this.err(
                Diagnostic::new("E0111", format!("`{name}` takes {want} type argument(s), found {}", lowered.len()))
                    .at(&file, t.span)
                    .note(match want {
                        0 => format!("write `{name}`"),
                        1 => format!("write `{name}[T]`"),
                        _ => format!("write `{name}[K, V]`"),
                    }),
            );
        };
        if segs.len() == 1 {
            let name = segs[0];
            if let Some((i, g)) = self.generics.iter().enumerate().find(|(_, g)| g.name == name) {
                if !lowered.is_empty() {
                    arity_err(self, name, 0);
                }
                return Ty::Param(i as u32, g.name);
            }
            if name == "Self" {
                return match &self.self_ty {
                    Some(s) => s.clone(),
                    None => {
                        self.err(Diagnostic::new("E0114", "`Self` is only available inside an `impl` block").at(&file, t.span));
                        Ty::Error
                    }
                };
            }
            if let Some((b, n)) = Builtin::from_name(name) {
                if lowered.len() != n {
                    arity_err(self, name, n);
                    return Ty::Error;
                }
                let ty = Ty::from_builtin(b, &lowered);
                if let (Ty::Map(k, _) | Ty::Set(k), true) = (&ty, !self.prog.module(self.module).is_std) {
                    if let Some(why) = crate::traits::lacks(self.prog, k, Bounds::HASH, self.generics) {
                        self.err(
                            Diagnostic::new("E0303", format!("`{}` can't be a {} key: {why}", self.prog.ty_str(k), if matches!(ty, Ty::Map(..)) { "map" } else { "set" }))
                                .at(&file, t.span)
                                .note("map keys and set members need `Hash`; Floats and functions aren't hashable"),
                        );
                        // Reported once here; every use of the map would report it again.
                        return Ty::Error;
                    }
                }
                return ty;
            }
            if name == "Range" && self.prog.module(self.module).is_std {
                return Ty::Range;
            }
        }
        let owned: Vec<String> = segs.iter().map(|s| s.to_string()).collect();
        if let Some(id) = lookup_type_path(self.prog, self.module, &owned) {
            let item = self.prog.item(id);
            if item.module != self.module && !item.is_pub {
                let loc = self.prog.item_location(id);
                self.err(Diagnostic::new("E0108", format!("`{}` is private", path.to_dotted())).at(&file, t.span).note(format!("declared at {loc}")));
            }
            let want = self.prog.type_generics(id).len();
            if lowered.len() != want {
                arity_err(self, &path.to_dotted(), want);
                return Ty::Error;
            }
            return Ty::Adt(id, lowered);
        }
        // Unknown type: suggest.
        let full = path.to_dotted();
        let mut d = Diagnostic::new("E0106", format!("unknown type `{full}`")).at(&file, path.span);
        if segs.len() == 1 {
            if let Some(alias) = suggest::type_alias(segs[0]) {
                d.message = format!("unknown type `{full}`: Glass writes `{alias}`");
                d = d.fix(Fix::replace(format!("write `{alias}`"), path.span, alias));
                self.err(d);
                return Ty::Error;
            }
            let mut candidates: Vec<String> = ["Int", "Float", "Bool", "Char", "String", "Bytes", "List", "Map", "Set", "Option", "Result"]
                .iter()
                .map(|s| s.to_string())
                .collect();
            candidates.extend(self.generics.iter().map(|g| g.name.to_string()));
            for (n, e) in &self.prog.module(self.module).scope {
                if let ScopeEntry::Item(i) = e {
                    if matches!(self.prog.item(*i).kind, ItemKind::Struct(_) | ItemKind::Enum(_) | ItemKind::Opaque(_)) {
                        candidates.push(n.clone());
                    }
                }
            }
            if let Some(c) = suggest::closest(segs[0], candidates.iter().map(|s| s.as_str())).first() {
                d = d.fix(Fix::replace(format!("use `{c}`"), path.span, *c));
            }
            // A std type that needs an import.
            for (short, mid) in &self.prog.std_modules {
                if self.prog.module(*mid).scope.contains_key(segs[0]) {
                    d = d.note(format!("`{}` is in `std.{short}`: add `use std.{short}` and write `{short}.{}`", segs[0], segs[0]));
                    break;
                }
            }
        } else if let Some(ScopeEntry::Module(md)) = lookup(self.prog, self.module, segs[0]) {
            let names: Vec<String> = self
                .prog
                .module(md)
                .items
                .iter()
                .map(|i| self.prog.item(*i))
                .filter(|i| matches!(i.kind, ItemKind::Struct(_) | ItemKind::Enum(_) | ItemKind::Opaque(_)) && i.is_pub)
                .map(|i| i.name.clone())
                .collect();
            d.message = format!("module `{}` has no type `{}`", segs[0], segs[1..].join("."));
            d = suggest::list_available(d, "its types", &names);
        } else if self.prog.std_modules.contains_key(segs[0]) {
            d = d.note(format!("add `use std.{}` to use `{full}`", segs[0]));
        }
        self.err(d);
        let _ = self.in_sig;
        Ty::Error
    }
}
