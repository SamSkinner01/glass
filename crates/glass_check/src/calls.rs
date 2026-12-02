//! Names, paths, calls, method calls, variant constructors and struct
//! literals, including the named-argument rule (E0207).

use crate::body::*;
use crate::collect::lookup;
use crate::output::*;
use crate::program::*;
use crate::stdlib;
use crate::suggest::{self, FnAliasFix, MethodAlias};
use crate::traits;
use crate::ty::*;
use glass_diag::{Diagnostic, Edit, Fix, Span};
use glass_syntax::ast::{self, Arg, Expr, ExprKind, Ident};

/// A path segment that isn't a value.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Static {
    Module(ModId),
    Type(Owner),
}

/// A parameter as the argument matcher sees it.
struct ParamDesc {
    name: String,
    ty: Ty,
    has_default: bool,
}

impl<'p> BodyChecker<'p> {
    // ---------------------------------------------------------------
    // Scope lookups
    // ---------------------------------------------------------------

    /// Looks a module-level name up and notes the use of imports.
    pub fn scope_lookup(&mut self, name: &str) -> Option<ScopeEntry> {
        let r = lookup(self.prog, self.m, name);
        if r.is_some() && self.prog.module(self.m).scope.contains_key(name) && !self.body.used_scope_names.iter().any(|n| n == name) {
            self.body.used_scope_names.push(name.to_string());
        }
        r
    }

    fn is_prelude_item(&self, id: ItemId) -> bool {
        Some(self.prog.item(id).module) == self.prog.prelude
    }

    fn check_private(&mut self, id: ItemId, span: Span) {
        let item = self.prog.item(id);
        let imported = self.prog.module(self.m).imports.iter().any(|i| i.target == ScopeEntry::Item(id));
        if item.module != self.m && !item.is_pub && !self.prog.module(item.module).is_std && !imported {
            let loc = self.prog.item_location(id);
            let d = self
                .err("E0108", span, format!("`{}` is private to module `{}`", item.name, self.prog.module(item.module).name))
                .note(format!("declared at {loc}; mark it `pub` to use it from other modules"));
            self.report(d);
        }
    }

    fn add_ref(&mut self, t: RefTarget, span: Span) {
        self.body.refs.push((t, span));
    }

    /// Resolves a `Name`/`Field` chain that denotes a module or a type.
    pub fn static_path(&mut self, e: &Expr) -> Option<Static> {
        let s = match &e.kind {
            ExprKind::Name(n) => {
                if self.lookup_local(&n.name).is_some() {
                    return None;
                }
                if n.name == "Self" {
                    let st = self.self_ty.clone()?;
                    Static::Type(self.prog.owner_of(&st)?)
                } else {
                    match self.scope_lookup(&n.name) {
                        Some(ScopeEntry::Module(md)) => Static::Module(md),
                        Some(ScopeEntry::Item(id)) if matches!(self.prog.item(id).kind, ItemKind::Struct(_) | ItemKind::Enum(_) | ItemKind::Opaque(_)) => {
                            self.check_private(id, n.span);
                            self.add_ref(RefTarget::Item(id), n.span);
                            Static::Type(Owner::Adt(id))
                        }
                        Some(_) => return None,
                        None => match crate::stdlib::builtin_impl_target(&n.name) {
                            Some(b) if n.name != "Range" => Static::Type(Owner::Builtin(b)),
                            _ => return None,
                        },
                    }
                }
            }
            ExprKind::Field { base, name } => match self.static_path(base)? {
                Static::Module(md) => match self.prog.module(md).scope.get(&name.name) {
                    Some(ScopeEntry::Item(id))
                        if self.prog.item(*id).module == md
                            && matches!(self.prog.item(*id).kind, ItemKind::Struct(_) | ItemKind::Enum(_) | ItemKind::Opaque(_)) =>
                    {
                        let id = *id;
                        self.check_private(id, name.span);
                        self.add_ref(RefTarget::Item(id), name.span);
                        Static::Type(Owner::Adt(id))
                    }
                    _ => return None,
                },
                Static::Type(_) => return None,
            },
            _ => return None,
        };
        let res = match s {
            Static::Module(md) => Res::Module(md),
            Static::Type(o) => Res::Type(o),
        };
        self.body.res.insert(e.id, res);
        self.record(e.id, Ty::Unit);
        Some(s)
    }

    /// Fresh type arguments for `n` generics.
    pub fn instantiate(&mut self, n: usize) -> Vec<Ty> {
        (0..n).map(|_| self.fresh()).collect()
    }

    // ---------------------------------------------------------------
    // Names
    // ---------------------------------------------------------------

    pub fn self_expr(&mut self, e: &Expr) -> Ty {
        match self.lookup_local("self") {
            Some(b) => {
                self.use_binding(b, e.span);
                self.body.res.insert(e.id, Res::Local(b));
                self.body.bindings[b.index()].ty.clone()
            }
            None => {
                let msg = if self.self_ty.is_some() {
                    "`self` isn't available in a static function: add `self` as the first parameter to make it a method"
                } else {
                    "`self` is only available in methods"
                };
                let d = self.err("E0101", e.span, msg);
                self.report(d);
                Ty::Error
            }
        }
    }

    pub fn name_expr(&mut self, e: &Expr, id: &Ident, exp: &Exp) -> Ty {
        if id.name.is_empty() {
            return Ty::Error;
        }
        if let Some(b) = self.lookup_local(&id.name) {
            self.use_binding(b, id.span);
            self.body.res.insert(e.id, Res::Local(b));
            return self.body.bindings[b.index()].ty.clone();
        }
        if id.name == "None" {
            let t = match exp {
                Exp::Ty(t, _) => match self.resolve(t) {
                    Ty::Option(x) => *x,
                    _ => self.fresh(),
                },
                _ => self.fresh(),
            };
            self.body.res.insert(e.id, Res::Variant { adt: AdtRef::Option, variant: 0, type_args: vec![t.clone()] });
            return Ty::option(t);
        }
        if matches!(id.name.as_str(), "Some" | "Ok" | "Err") {
            let n = &id.name;
            let d = self
                .err("E0209", e.span, format!("`{n}` is a constructor, not a function value"))
                .fix(Fix::replace("wrap it in a lambda", e.span, format!("fn(x) => {n}(x)")));
            self.report(d);
            return Ty::Error;
        }
        match self.scope_lookup(&id.name) {
            Some(ScopeEntry::Item(item)) => self.item_value(e, item, id.span),
            Some(ScopeEntry::Module(md)) => {
                let d = self
                    .err("E0101", e.span, format!("`{}` is a module, not a value", id.name))
                    .note(format!("use one of its items: `{}.NAME`", self.prog.module(md).name.rsplit('.').next().unwrap_or("")));
                self.report(d);
                Ty::Error
            }
            None => {
                self.unknown_name(e.span, &id.name, false);
                Ty::Error
            }
        }
    }

    /// An item used as a value.
    fn item_value(&mut self, e: &Expr, item: ItemId, span: Span) -> Ty {
        self.check_private(item, span);
        self.add_ref(RefTarget::Item(item), span);
        match &self.prog.item(item).kind {
            ItemKind::Fn(f) => {
                if f.self_param.is_some() {
                    let d = self.err("E0103", span, "a method can't be used as a value; wrap it in a lambda: `fn(x) => x.method()`");
                    self.report(d);
                    return Ty::Error;
                }
                let targs = self.instantiate(f.generics.len());
                let params = f.params.iter().map(|p| strip_param_vars(&p.ty).subst(&targs)).collect();
                let ret = strip_param_vars(&f.ret).subst(&targs);
                for (i, g) in f.generics.iter().enumerate() {
                    for b in g.bounds.iter() {
                        self.obligations.push((targs[i].clone(), b, span, format!("`{}`", self.prog.item(item).name)));
                    }
                }
                self.body.res.insert(e.id, Res::Fn { item, type_args: targs });
                if !self.prog.is_std_item(item) {
                    self.effect_info.fn_refs.push((item, span));
                }
                Ty::func(params, ret, Effects::concrete(f.uses))
            }
            ItemKind::Const(c) => {
                self.body.res.insert(e.id, Res::Const(item));
                c.ty.clone()
            }
            ItemKind::Struct(_) | ItemKind::Enum(_) | ItemKind::Opaque(_) => {
                let name = self.prog.item(item).name.clone();
                let msg = if matches!(self.prog.item(item).kind, ItemKind::Struct(_)) {
                    format!("`{name}` is a type; build a value with `{name} {{ field: value, ... }}`")
                } else if matches!(self.prog.item(item).kind, ItemKind::Enum(_)) {
                    format!("`{name}` is a type; use one of its variants, such as `{name}.{}`", self.first_variant(item))
                } else {
                    format!("`{name}` is a type, not a value")
                };
                let d = self.err("E0101", span, msg);
                self.report(d);
                Ty::Error
            }
            ItemKind::Test(_) => Ty::Error,
        }
    }

    fn first_variant(&self, id: ItemId) -> String {
        self.prog.enum_def(id).and_then(|e| e.variants.first()).map(|v| v.name.clone()).unwrap_or_default()
    }

    /// E0101 with suggestions. `as_fn`: the name is being called.
    fn unknown_name(&mut self, span: Span, name: &str, as_fn: bool) {
        if name == "result" {
            let d = self.err("E0702", span, "`result` is only available in `ensures` clauses, where it is the return value");
            self.report(d);
            return;
        }
        if name == "old" && as_fn {
            let d = self.err("E0703", span, "`old(expr)` is only available in `ensures` clauses");
            self.report(d);
            return;
        }
        let mut d = self.err("E0101", span, format!("unknown name `{name}`"));
        // A variant written without its enum.
        if name.starts_with(|c: char| c.is_ascii_uppercase()) {
            let mut hits = Vec::new();
            for (n, e) in &self.prog.module(self.m).scope {
                if let ScopeEntry::Item(id) = e {
                    if let Some(en) = self.prog.enum_def(*id) {
                        if en.variants.iter().any(|v| v.name == name) {
                            hits.push(format!("{n}.{name}"));
                        }
                    }
                }
            }
            hits.sort();
            if hits.len() == 1 {
                d.message = format!("unknown name `{name}`: variants are always written with their enum");
                d = d.fix(Fix::replace(format!("write `{}`", hits[0]), span, hits[0].clone()));
                self.report(d);
                return;
            } else if !hits.is_empty() {
                d = d.note(format!("variants are written with their enum: {}", hits.join(", ")));
            }
        }
        if let Some((hint, _)) = suggest::function_alias(name) {
            d = d.note(hint);
        }
        let mut candidates: Vec<String> = self.visible_bindings().iter().map(|b| self.body.bindings[b.index()].name.clone()).collect();
        let mut scope: Vec<String> = self.prog.module(self.m).scope.keys().cloned().collect();
        scope.sort();
        candidates.extend(scope);
        if let Some(p) = self.prog.prelude {
            let mut pre: Vec<String> = self.prog.module(p).scope.keys().cloned().collect();
            pre.sort();
            candidates.extend(pre);
        }
        if let Some(c) = suggest::closest(name, candidates.iter().map(|s| s.as_str())).first() {
            d = d.fix(Fix::maybe(format!("use `{c}`"), vec![Edit { span, replacement: c.to_string() }]));
            d.message = format!("unknown name `{name}`: did you mean `{c}`?");
        }
        if self.prog.std_modules.contains_key(name) {
            // A std module used without its `use` line: the import is the only sensible fix.
            d.fixes.retain(|f| f.certain);
            d = d.fix(Fix::certain(format!("add `use std.{name}`"), vec![self.std_import_edit(name)]));
            d.message = format!("unknown name `{name}`: the standard module `std.{name}` isn't imported");
        }
        if name == "std" {
            // `std.json.encode(x)`: a module is named by its last segment once imported.
            let after = &self.file.text[span.end as usize..];
            if after.starts_with("::") {
                // The parser reported `::` (E0008); its fix leads to the case below.
                return;
            }
            let module: String = after.strip_prefix('.').unwrap_or("").chars().take_while(|c| c.is_alphanumeric() || *c == '_').collect();
            if self.prog.std_modules.contains_key(&module) {
                let imported = self.file.text.lines().any(|l| l.trim() == format!("use std.{module}"));
                let mut edits = vec![Edit { span: Span::new(span.start as usize, span.end as usize + 1), replacement: String::new() }];
                if !imported {
                    edits.insert(0, self.std_import_edit(&module));
                }
                d.fixes.clear();
                d.message = format!("`std.{module}` is an import path, not a value: after `use std.{module}`, write `{module}.`");
                d = d.fix(Fix::certain(format!("write `{module}.`{}", if imported { "" } else { " and import it" }), edits));
            }
        }
        self.report(d);
    }

    /// An edit adding `use std.{module}` after the file's last `use` line (or at the top).
    fn std_import_edit(&self, module: &str) -> Edit {
        let text = &self.file.text;
        let mut at = 0usize;
        let mut pos = 0usize;
        for line in text.split_inclusive('\n') {
            pos += line.len();
            if line.starts_with("use ") {
                at = pos;
            }
        }
        let line = if at == 0 { format!("use std.{module}\n\n") } else { format!("use std.{module}\n") };
        if at > 0 && !text[..at].ends_with('\n') {
            at = text.len();
        }
        Edit { span: Span::new(at, at), replacement: line }
    }

    // ---------------------------------------------------------------
    // Field access
    // ---------------------------------------------------------------

    pub fn field_expr(&mut self, e: &'p Expr, base: &'p Expr, name: &Ident, exp: &Exp) -> Ty {
        if name.is_missing() {
            // A dangling `json.` or `Point.` (the parser reported it): record
            // the module or type quietly instead of "is a module, not a value".
            if self.static_path(base).is_none() {
                self.infer_expr(base);
            }
            return Ty::Error;
        }
        // `sys.argv` / `os.Args` / `process.argv`: arguments are `main`'s parameter in Glass.
        if let ExprKind::Name(id) = &base.kind {
            let habit = matches!((id.name.as_str(), name.name.as_str()), ("sys", "argv") | ("os", "Args") | ("process", "argv"));
            if habit && self.lookup_local(&id.name).is_none() && self.scope_lookup(&id.name).is_none() {
                let mut d = self
                    .err("E0101", e.span, format!("`{}.{}` doesn't exist in Glass: command-line arguments are a parameter of `main`", id.name, name.name))
                    .note("declare `fn main(args: List[String])`; `args` excludes the program name, so `sys.argv[1]` is `args[0]`");
                if self.lookup_local("args").is_some() {
                    d = d.fix(Fix::maybe("use `args` (indexes shift by one)", vec![Edit { span: e.span, replacement: "args".into() }]));
                }
                self.report(d);
                return Ty::List(Box::new(Ty::String));
            }
        }
        if let Some(s) = self.static_path(base) {
            return self.static_member(e, s, name, exp);
        }
        let bt = self.infer_expr(base);
        let r = self.resolve(&bt);
        match &r {
            Ty::Error | Ty::Never => Ty::Error,
            Ty::Var(_) => self.need_known(base.span, &format!("access `.{}`", name.name)),
            Ty::Adt(id, args) if self.prog.struct_def(*id).is_some() => {
                let s = self.prog.struct_def(*id).unwrap();
                match s.fields.iter().position(|f| f.name == name.name) {
                    Some(i) => {
                        self.body.res.insert(e.id, Res::Field { adt: *id, index: i as u32 });
                        self.add_ref(RefTarget::Field(*id, i as u32), name.span);
                        s.fields[i].ty.subst(args)
                    }
                    None => {
                        self.unknown_field(e, &r, name);
                        Ty::Error
                    }
                }
            }
            _ => {
                self.unknown_field(e, &r, name);
                Ty::Error
            }
        }
    }

    fn unknown_field(&mut self, e: &Expr, ty: &Ty, name: &Ident) {
        let ts = self.prog.ty_str(&self.zonk(ty));
        let fields: Vec<String> = match ty {
            Ty::Adt(id, _) => self.prog.struct_def(*id).map(|s| s.fields.iter().map(|f| f.name.clone()).collect()).unwrap_or_default(),
            _ => Vec::new(),
        };
        let has_method = self.prog.owner_of(ty).and_then(|o| self.prog.members_of(o)).is_some_and(|m| m.contains_key(&name.name));
        let mut d = self.err("E0102", name.span, format!("`{ts}` has no field `{}`", name.name));
        if has_method {
            d.message = format!("`{}` is a method of `{ts}`, not a field: call it with `()`", name.name);
            d = d.fix(Fix::replace("call the method", Span::empty(e.span.end as usize), "()"));
        } else if let Some(c) = suggest::closest(&name.name, fields.iter().map(|s| s.as_str())).first() {
            d = d.fix(Fix::maybe(format!("use `{c}`"), vec![Edit { span: name.span, replacement: c.to_string() }]));
            d.message = format!("`{ts}` has no field `{}`: did you mean `{c}`?", name.name);
        } else if let Some(MethodAlias::Rename(to)) = suggest::method_alias(&name.name) {
            if self.prog.owner_of(ty).and_then(|o| self.prog.members_of(o)).is_some_and(|m| m.contains_key(to)) {
                d = d.fix(Fix::replace(format!("call `{to}()`"), name.span, format!("{to}()")));
            }
        }
        if matches!(ty, Ty::Tuple(_)) {
            d = d.note("tuple elements are `.0`, `.1`, ...");
        }
        d = suggest::list_available(d, "fields", &fields);
        self.report(d);
    }

    /// `module.item`, `Type.CONST`, `Enum.Variant`, `Type.static_fn` (not called).
    fn static_member(&mut self, e: &Expr, s: Static, name: &Ident, exp: &Exp) -> Ty {
        match s {
            Static::Module(md) => {
                let found = self.prog.module(md).scope.get(&name.name).copied();
                match found {
                    Some(ScopeEntry::Item(id)) if self.prog.item(id).module == md => self.item_value(e, id, name.span),
                    _ => {
                        self.unknown_module_item(md, name, false);
                        Ty::Error
                    }
                }
            }
            Static::Type(owner) => {
                if let Owner::Adt(id) = owner {
                    if let Some(en) = self.prog.enum_def(id) {
                        if let Some(vi) = en.variants.iter().position(|v| v.name == name.name) {
                            let v = &en.variants[vi];
                            self.add_ref(RefTarget::Variant(id, vi as u32), name.span);
                            if let Some(fields) = &v.fields {
                                let path = self.prog.variant_path(AdtRef::Item(id), vi as u32);
                                let example = fields.iter().map(|f| format!("{}: ...", f.name)).collect::<Vec<_>>().join(", ");
                                let d = self.err("E0107", e.span, format!("`{path}` has fields; construct it with `{path}({example})`"));
                                self.report(d);
                                return Ty::Error;
                            }
                            let n = self.prog.type_generics(id).len();
                            let targs = self.instantiate(n);
                            let ty = Ty::Adt(id, targs.clone());
                            if let Exp::Ty(t, _) = exp {
                                self.try_unify(&ty, t);
                            }
                            self.body.res.insert(e.id, Res::Variant { adt: AdtRef::Item(id), variant: vi as u32, type_args: targs });
                            return ty;
                        }
                    }
                }
                let member = self.prog.members_of(owner).and_then(|m| m.get(&name.name)).copied();
                match member {
                    Some(id) => self.item_value(e, id, name.span),
                    None => {
                        self.unknown_member(owner, name, e.span);
                        Ty::Error
                    }
                }
            }
        }
    }

    fn unknown_module_item(&mut self, md: ModId, name: &Ident, called: bool) {
        let module = self.prog.module(md);
        let short = module.name.strip_prefix("std.").unwrap_or(&module.name).to_string();
        let items: Vec<String> = module
            .items
            .iter()
            .map(|i| self.prog.item(*i))
            .filter(|i| i.is_pub && !matches!(i.kind, ItemKind::Test(_)))
            .map(|i| i.name.clone())
            .collect();
        let what = if called { "function" } else { "item" };
        let mut d = self.err("E0101", name.span, format!("module `{short}` has no {what} `{}`", name.name));
        if let Some(c) = suggest::closest(&name.name, items.iter().map(|s| s.as_str())).first() {
            d.message = format!("module `{short}` has no {what} `{}`: did you mean `{c}`?", name.name);
            d = d.fix(Fix::maybe(format!("use `{c}`"), vec![Edit { span: name.span, replacement: c.to_string() }]));
        }
        d = suggest::list_available(d, "available", &items);
        self.report(d);
    }

    fn unknown_member(&mut self, owner: Owner, name: &Ident, _span: Span) {
        let tname = match owner {
            Owner::Adt(id) => self.prog.type_name(id),
            Owner::Builtin(b) => b.name().to_string(),
        };
        let mut avail: Vec<String> = Vec::new();
        let mut code = "E0103";
        if let Owner::Adt(id) = owner {
            if let Some(en) = self.prog.enum_def(id) {
                avail.extend(en.variants.iter().map(|v| v.name.clone()));
                code = "E0107";
            }
        }
        if let Some(ms) = self.prog.members_of(owner) {
            avail.extend(ms.keys().cloned());
        }
        let what = if code == "E0107" { "variant or member" } else { "member" };
        let mut d = self.err(code, name.span, format!("`{tname}` has no {what} `{}`", name.name));
        if let Some(c) = suggest::closest(&name.name, avail.iter().map(|s| s.as_str())).first() {
            d.message = format!("`{tname}` has no {what} `{}`: did you mean `{c}`?", name.name);
            d = d.fix(Fix::maybe(format!("use `{c}`"), vec![Edit { span: name.span, replacement: c.to_string() }]));
        }
        d = suggest::list_available(d, "available", &avail);
        self.report(d);
    }

    // ---------------------------------------------------------------
    // Calls
    // ---------------------------------------------------------------

    /// Checks arguments when the callee couldn't be resolved, so errors
    /// inside them are still reported and bindings count as used.
    fn check_args_loose(&mut self, args: &'p [Arg]) {
        for a in args {
            // A lambda's parameters get the error type, so its body reports
            // nothing that only follows from the unresolved call.
            if let ExprKind::Lambda { params, .. } = &a.value.kind {
                let ft = FnTy { params: vec![Ty::Error; params.len()], ret: Ty::Error, effects: Effects::default() };
                self.check_expr(&a.value, &Exp::Ty(Ty::Fn(Box::new(ft)), Why::None));
            } else {
                self.infer_expr(&a.value);
            }
        }
    }

    pub fn call_expr(&mut self, e: &'p Expr, callee: &'p Expr, args: &'p [Arg], args_span: Span, exp: &Exp) -> Ty {
        match &callee.kind {
            ExprKind::Name(n) => {
                if let Some(b) = self.lookup_local(&n.name) {
                    self.use_binding(b, n.span);
                    self.body.res.insert(callee.id, Res::Local(b));
                    let t = self.body.bindings[b.index()].ty.clone();
                    self.record(callee.id, t.clone());
                    return self.call_value(e, callee, &t, args, exp, None);
                }
                let builtin_variant = match n.name.as_str() {
                    "Some" => Some((AdtRef::Option, 1)),
                    "Ok" => Some((AdtRef::Result, 0)),
                    "Err" => Some((AdtRef::Result, 1)),
                    _ => None,
                };
                if let Some((adt, variant)) = builtin_variant {
                    let t = self.call_variant(e, adt, variant, args, args_span, exp, callee.span);
                    let type_args = self.body.calls.get(&e.id).map(|c| c.type_args.clone()).unwrap_or_default();
                    self.record(callee.id, Ty::Unit);
                    self.body.res.insert(callee.id, Res::Variant { adt, variant, type_args });
                    return t;
                }
                match n.name.as_str() {
                    "None" => {
                        let d = self.err("E0205", e.span, "`None` takes no arguments").fix(Fix::replace("write `None`", e.span, "None"));
                        self.report(d);
                        self.check_args_loose(args);
                        return Ty::Error;
                    }
                    _ => {}
                }
                match self.scope_lookup(&n.name) {
                    Some(ScopeEntry::Item(id)) => {
                        self.record(callee.id, Ty::Unit);
                        match &self.prog.item(id).kind {
                            ItemKind::Fn(_) => {
                                self.body.res.insert(callee.id, Res::Fn { item: id, type_args: Vec::new() });
                                self.add_ref(RefTarget::Item(id), n.span);
                                self.check_private(id, n.span);
                                self.call_fn(e, id, None, args, args_span, exp, n.span)
                            }
                            ItemKind::Struct(_) => {
                                let name = n.name.clone();
                                let d = self.err("E0205", e.span, format!("`{name}` is a struct: build it with `{name} {{ field: value, ... }}`, not a call"));
                                self.report(d);
                                self.check_args_loose(args);
                                Ty::Error
                            }
                            _ => {
                                let ty = self.item_value(callee, id, n.span);
                                self.call_value(e, callee, &ty, args, exp, None)
                            }
                        }
                    }
                    Some(ScopeEntry::Module(_)) => {
                        let d = self.err("E0205", callee.span, format!("`{}` is a module and can't be called", n.name));
                        self.report(d);
                        self.check_args_loose(args);
                        Ty::Error
                    }
                    None => {
                        self.unknown_fn(e, n, args);
                        self.check_args_loose(args);
                        Ty::Error
                    }
                }
            }
            ExprKind::Index { base, index } => {
                // `f[Int](x)`: explicit type arguments.
                if let ExprKind::Name(n) = &base.kind {
                    if self.lookup_local(&n.name).is_none() {
                        if let Some(ScopeEntry::Item(id)) = self.scope_lookup(&n.name) {
                            if self.prog.fn_sig(id).is_some() {
                                let d = self
                                    .err("E0208", Span::new(base.span.end as usize, callee.span.end as usize), "Glass never takes type arguments at a call site")
                                    .note("they are inferred; if inference needs help, annotate the `let` binding: `let xs: List[Int] = ...`")
                                    .fix(Fix::replace("remove the type arguments", Span::new(base.span.end as usize, callee.span.end as usize), ""));
                                self.report(d);
                                let _ = index;
                                self.record(callee.id, Ty::Unit);
                                self.record(base.id, Ty::Unit);
                                self.body.res.insert(base.id, Res::Fn { item: id, type_args: Vec::new() });
                                return self.call_fn(e, id, None, args, args_span, exp, n.span);
                            }
                        }
                    }
                }
                let t = self.infer_expr(callee);
                self.call_value(e, callee, &t, args, exp, None)
            }
            _ => {
                let t = self.infer_expr(callee);
                self.call_value(e, callee, &t, args, exp, None)
            }
        }
    }

    fn unknown_fn(&mut self, e: &Expr, n: &Ident, args: &[Arg]) {
        if let Some((hint, fix)) = suggest::function_alias(&n.name) {
            if self.lookup_local(&n.name).is_none() {
                let mut d = self.err("E0101", n.span, format!("unknown function `{}`: {hint}", n.name));
                let arg_text = |i: usize| self.src(args[i].value.span).to_string();
                let arg_paren = |i: usize| paren_if_needed(&args[i].value, &self.src(args[i].value.span).to_string());
                match fix {
                    Some(FnAliasFix::RenameTo(to)) => d = d.fix(Fix::replace(format!("call `{to}`"), n.span, to)),
                    Some(FnAliasFix::ToMethod(m)) if args.len() == 1 => {
                        d = d.fix(Fix::replace(format!("call `.{m}()`"), e.span, format!("{}.{m}()", arg_paren(0))))
                    }
                    Some(FnAliasFix::Interpolate) if args.len() == 1 => {
                        d = d.fix(Fix::replace("interpolate", e.span, format!("\"${{{}}}\"", arg_text(0))))
                    }
                    Some(FnAliasFix::AssertEq) if args.len() == 2 => {
                        d = d.fix(Fix::replace("write `assert(a == b)`", e.span, format!("assert({} == {})", arg_text(0), arg_text(1))))
                    }
                    _ => {}
                }
                self.report(d);
                return;
            }
        }
        self.unknown_name(n.span, &n.name, true);
    }

    /// A call through a function value (exempt from the naming rule).
    fn call_value(&mut self, e: &'p Expr, callee: &Expr, t: &Ty, args: &'p [Arg], exp: &Exp, field: Option<(ItemId, u32)>) -> Ty {
        let r = self.resolve(t);
        let ft = match r {
            Ty::Fn(ft) => *ft,
            Ty::Error | Ty::Never => {
                self.check_args_loose(args);
                return Ty::Error;
            }
            Ty::Var(_) => {
                // Infer a function type from the call.
                let params: Vec<Ty> = args.iter().map(|_| self.fresh()).collect();
                let ret = match exp {
                    Exp::Ty(x, _) => x.clone(),
                    _ => self.fresh(),
                };
                let ft = FnTy { params, ret, effects: Effects::default() };
                self.unify(&r, &Ty::Fn(Box::new(ft.clone())));
                ft
            }
            other => {
                let ts = self.prog.ty_str(&self.zonk(&other));
                let d = self.err("E0205", callee.span, format!("`{ts}` isn't a function and can't be called"));
                self.report(d);
                self.check_args_loose(args);
                return Ty::Error;
            }
        };
        if args.len() != ft.params.len() {
            let d = self.err("E0201", e.span, format!("this function takes {} argument(s), but {} were given", ft.params.len(), args.len()));
            let ts = self.prog.ty_str(&self.zonk(&Ty::Fn(Box::new(ft.clone()))));
            self.report(d.note(format!("its type: {ts}")));
        }
        let mut slots = Vec::new();
        for (i, a) in args.iter().enumerate() {
            if let Some(n) = &a.name {
                let d = self
                    .err("E0202", n.span, "function values have no parameter names, so their arguments are positional")
                    .fix(Fix::replace("remove the name", Span::new(n.span.start as usize, a.value.span.start as usize), ""));
                self.report(d);
            }
            match ft.params.get(i) {
                Some(p) => {
                    self.check_expr(&a.value, &Exp::Ty(p.clone(), Why::ValueParam));
                }
                None => {
                    self.infer_expr(&a.value);
                }
            }
            slots.push(ArgSlot::Expr(a.value.id));
        }
        let name = self.src(callee.span).to_string();
        let tstr = self.prog.ty_str(&self.zonk(&Ty::Fn(Box::new(ft.clone()))));
        self.perform(&ft.effects, e.span, &|| format!("calling `{name}` (type `{tstr}`)"));
        let effects = ft.effects.set.user();
        self.body.calls.insert(e.id, CallInfo { callee: Callee::Value { field }, type_args: Vec::new(), args: slots, receiver: None, effects });
        ft.ret
    }

    pub fn method_call(&mut self, e: &'p Expr, receiver: &'p Expr, method: &Ident, args: &'p [Arg], args_span: Span, exp: &Exp) -> Ty {
        if method.is_missing() {
            if self.static_path(receiver).is_none() {
                self.infer_expr(receiver);
            }
            self.check_args_loose(args);
            return Ty::Error;
        }
        if let Some(s) = self.static_path(receiver) {
            if let Static::Module(md) = s {
                if self.replaced_server_call(e, receiver, md, method, args) {
                    return Ty::Error;
                }
            }
            return self.static_call(e, s, method, args, args_span, exp);
        }
        let rt = self.infer_expr(receiver);
        let r = self.resolve(&rt);
        match &r {
            Ty::Error | Ty::Never => {
                self.check_args_loose(args);
                return Ty::Error;
            }
            Ty::Var(_) => {
                self.check_args_loose(args);
                return self.need_known(receiver.span, &format!("call `.{}()`", method.name));
            }
            Ty::Param(_, n) => {
                let d = self
                    .err("E0103", method.span, format!("`{n}` is a type parameter, so values of it have no methods"))
                    .note("a generic function can only compare, hash, order, print or encode values of a type parameter, as its bounds allow");
                self.report(d);
                self.check_args_loose(args);
                return Ty::Error;
            }
            _ => {}
        }
        if let Some(owner) = self.prog.owner_of(&r) {
            if let Some(id) = self.prog.members_of(owner).and_then(|m| m.get(&method.name)).copied() {
                if let ItemKind::Fn(f) = &self.prog.item(id).kind {
                    if f.self_param.is_some() {
                        self.check_private(id, method.span);
                        self.add_ref(RefTarget::Item(id), method.span);
                        return self.call_fn(e, id, Some((receiver, r.clone())), args, args_span, exp, method.span);
                    }
                    let tname = self.prog.ty_str(&self.zonk(&r));
                    let owner_name = match owner {
                        Owner::Adt(i) => self.prog.type_name(i),
                        Owner::Builtin(b) => b.name().to_string(),
                    };
                    let d = self.err(
                        "E0103",
                        method.span,
                        format!("`{}` is a static function of `{tname}`: call it on the type, as `{owner_name}.{}(...)`", method.name, method.name),
                    );
                    self.report(d);
                    self.check_args_loose(args);
                    return Ty::Error;
                }
            }
        }
        // A function-typed field called with method syntax.
        if let Ty::Adt(id, targs) = &r {
            if let Some(s) = self.prog.struct_def(*id) {
                if let Some(i) = s.fields.iter().position(|f| f.name == method.name) {
                    let ft = s.fields[i].ty.subst(targs);
                    if matches!(ft, Ty::Fn(_)) {
                        self.add_ref(RefTarget::Field(*id, i as u32), method.span);
                        return self.call_value(e, receiver, &ft, args, exp, Some((*id, i as u32)));
                    }
                }
            }
        }
        self.unknown_method(e, receiver, &r, method, args, matches!(exp, Exp::Discard));
        // The unknown method may have been meant to change the receiver:
        // don't also report its `var` as never mutated.
        if let Some(p) = self.place_of(receiver) {
            self.meta[p.root.index()].mutated = true;
        }
        self.check_args_loose(args);
        Ty::Error
    }

    fn unknown_method(&mut self, e: &Expr, receiver: &Expr, ty: &Ty, method: &Ident, args: &[Arg], discard: bool) {
        let ts = self.prog.ty_str(&self.zonk(ty));
        let owner = self.prog.owner_of(ty);
        let methods: Vec<String> = owner
            .and_then(|o| self.prog.members_of(o))
            .map(|m| {
                m.iter()
                    .filter(|(_, id)| self.prog.fn_sig(**id).is_some_and(|f| f.self_param.is_some()))
                    .map(|(n, _)| n.clone())
                    .collect()
            })
            .unwrap_or_default();
        let mut d = self.err("E0103", method.span, format!("`{ts}` has no method `{}`", method.name));
        let mut fixed = false;
        let after_receiver = Span::new(receiver.span.end as usize, e.span.end as usize);
        match suggest::method_alias(&method.name) {
            Some(MethodAlias::Rename(to)) if methods.iter().any(|m| m == to) => {
                d.message = format!("`{ts}` has no method `{}`: Glass calls it `{to}`", method.name);
                d = d.fix(Fix::replace(format!("call `{to}`"), method.span, to));
                fixed = true;
            }
            Some(MethodAlias::Pure(to)) if methods.iter().any(|m| m == to) => {
                let r = self.src(receiver.span).to_string();
                let rest = self.src(Span::new(method.span.end as usize, e.span.end as usize)).to_string();
                d.message = format!("`{ts}` has no method `{}`: `{to}` returns a new value and leaves `{r}` unchanged", method.name);
                if discard && is_simple_place(receiver) {
                    d = d.fix(Fix::replace(format!("assign `{r}.{to}(...)` to `{r}`"), e.span, format!("{r} = {r}.{to}{rest}")));
                } else {
                    d = d.fix(Fix::replace(format!("call `{to}`"), method.span, to));
                }
                fixed = true;
            }
            Some(MethodAlias::Interpolate) if args.is_empty() => {
                let text = self.src(receiver.span).to_string();
                d.message = format!("`{ts}` has no method `{}`: Glass converts values to strings with interpolation", method.name);
                d = d.fix(Fix::replace("interpolate", e.span, format!("\"${{{text}}}\"")));
                fixed = true;
            }
            Some(MethodAlias::Remove(why)) if args.is_empty() => {
                d.message = format!("`{ts}` has no method `{}`: {why}", method.name);
                d = d.fix(Fix::replace(format!("remove `.{}()`", method.name), after_receiver, ""));
                fixed = true;
            }
            Some(MethodAlias::Explain(why)) => {
                d = d.note(why);
                if method.name == "sort" && args.is_empty() && is_simple_place(receiver) {
                    let r = self.src(receiver.span).to_string();
                    d = d.fix(Fix::maybe("sort into a new list", vec![Edit { span: e.span, replacement: format!("{r} = {r}.sorted()") }]));
                }
                if method.name == "unwrap" && args.is_empty() {
                    d = d.fix(Fix::maybe("use `expect`", vec![Edit { span: after_receiver, replacement: ".expect(\"TODO: why this can't fail\")".into() }]));
                }
                fixed = true;
            }
            _ => {}
        }
        if !fixed {
            if let Some(c) = suggest::closest(&method.name, methods.iter().map(|s| s.as_str())).first() {
                d.message = format!("`{ts}` has no method `{}`: did you mean `{c}`?", method.name);
                d = d.fix(Fix::maybe(format!("call `{c}`"), vec![Edit { span: method.span, replacement: c.to_string() }]));
            }
        }
        if let Ty::Adt(id, _) = ty {
            if let Some(s) = self.prog.struct_def(*id) {
                if s.fields.iter().any(|f| f.name == method.name) {
                    d = d.note(format!("`{}` is a field: read it without parentheses", method.name));
                }
            }
        }
        d = suggest::list_available(d, "methods", &methods);
        self.report(d);
    }

    /// `module.f(...)`, `Type.f(...)`, `Enum.Variant(...)`.
    /// Whether `e` is plainly a function: a lambda, or the name of a function item.
    fn is_fn_expr(&mut self, e: &Expr) -> bool {
        match &e.kind {
            ExprKind::Lambda { .. } => true,
            ExprKind::Name(n) => {
                self.lookup_local(&n.name).is_none()
                    && matches!(self.scope_lookup(&n.name), Some(ScopeEntry::Item(id)) if matches!(self.prog.item(id).kind, ItemKind::Fn(_)))
            }
            _ => false,
        }
    }

    /// `http.serve(port, handler)` and `net.listen(port, handler)`, which ADR-252 replaced
    /// with `listen` (bind) and `serve`: an error whose fix is the same call in the new API,
    /// with the same type. Returns whether the call was one of them.
    fn replaced_server_call(&mut self, e: &'p Expr, receiver: &Expr, md: ModId, method: &Ident, args: &'p [Arg]) -> bool {
        let named = |a: &Arg, n: &str| a.name.as_ref().is_some_and(|x| x.name == n);
        let (handle, kind) = match (self.prog.module(md).name.as_str(), method.name.as_str()) {
            ("std.http", "serve") => ("server", "Server"),
            ("std.net", "listen") if args.len() == 2 && args.iter().any(|a| named(a, "handler") || (a.name.is_none() && self.is_fn_expr(&a.value))) => {
                ("listener", "Listener")
            }
            _ => return false,
        };
        let arg = |n: &str, pos: usize| args.iter().find(|a| named(a, n)).or_else(|| args.get(pos).filter(|a| a.name.is_none()));
        let m = self.src(receiver.span).to_string();
        let fix = match (arg("port", 0), arg("handler", 1), args.len()) {
            (Some(p), Some(h), 2) => {
                let (port, handler) = (self.src(p.value.span).to_string(), self.src(h.value.span).to_string());
                // The lambda's parameter must not shadow a name the handler uses.
                let mut name = handle.to_string();
                while handler.contains(name.as_str()) {
                    name.push('_');
                }
                Some(format!("{m}.listen({port}).and_then(fn({name}) => {name}.serve({handler}))"))
            }
            _ => None,
        };
        let mut d = self
            .err(
                "E0101",
                e.span,
                format!("`{m}.{}(port, handler)` was replaced: `{m}.listen(port)` binds and returns a `{kind}`, and its `serve(handler)` serves", method.name),
            )
            .note("`listen` binds 127.0.0.1 unless given `host:`, and `.port()` is the bound port (the OS's choice for port 0)");
        if let Some(new) = fix {
            d = d.fix(Fix::replace(format!("use `{m}.listen` and `serve`"), e.span, new));
        }
        self.report(d);
        self.check_args_loose(args);
        true
    }

    fn static_call(&mut self, e: &'p Expr, s: Static, method: &Ident, args: &'p [Arg], args_span: Span, exp: &Exp) -> Ty {
        match s {
            Static::Module(md) => {
                let found = self.prog.module(md).scope.get(&method.name).copied();
                match found {
                    Some(ScopeEntry::Item(id)) if self.prog.item(id).module == md => match &self.prog.item(id).kind {
                        ItemKind::Fn(_) => {
                            self.check_private(id, method.span);
                            self.add_ref(RefTarget::Item(id), method.span);
                            self.call_fn(e, id, None, args, args_span, exp, method.span)
                        }
                        ItemKind::Struct(_) => {
                            let d = self.err("E0205", e.span, format!("`{}` is a struct: build it with `{{ field: value, ... }}`, not a call", method.name));
                            self.report(d);
                            self.check_args_loose(args);
                            Ty::Error
                        }
                        _ => {
                            let d = self.err("E0205", e.span, format!("`{}` can't be called", method.name));
                            self.report(d);
                            self.check_args_loose(args);
                            Ty::Error
                        }
                    },
                    _ => {
                        self.unknown_module_item(md, method, true);
                        self.check_args_loose(args);
                        Ty::Error
                    }
                }
            }
            Static::Type(owner) => {
                if let Owner::Adt(id) = owner {
                    if let Some(en) = self.prog.enum_def(id) {
                        if let Some(vi) = en.variants.iter().position(|v| v.name == method.name) {
                            self.add_ref(RefTarget::Variant(id, vi as u32), method.span);
                            return self.call_variant(e, AdtRef::Item(id), vi as u32, args, args_span, exp, method.span);
                        }
                    }
                }
                let member = self.prog.members_of(owner).and_then(|m| m.get(&method.name)).copied();
                match member {
                    Some(id) => match &self.prog.item(id).kind {
                        ItemKind::Fn(f) if f.self_param.is_none() => {
                            self.check_private(id, method.span);
                            self.add_ref(RefTarget::Item(id), method.span);
                            self.call_fn(e, id, None, args, args_span, exp, method.span)
                        }
                        ItemKind::Fn(_) => {
                            let d = self.err(
                                "E0103",
                                method.span,
                                format!("`{}` is a method: call it on a value, as `value.{}(...)`", method.name, method.name),
                            );
                            self.report(d);
                            self.check_args_loose(args);
                            Ty::Error
                        }
                        _ => {
                            let d = self.err("E0205", e.span, format!("`{}` is a constant and can't be called", method.name));
                            self.report(d);
                            self.check_args_loose(args);
                            Ty::Error
                        }
                    },
                    None => {
                        self.unknown_member(owner, method, e.span);
                        self.check_args_loose(args);
                        Ty::Error
                    }
                }
            }
        }
    }

    /// Matches arguments to parameters: named ones by name, then
    /// positional ones fill the remaining parameters in order.
    fn match_args(&mut self, call: &Expr, params: &[ParamDesc], args: &'p [Arg], sig_note: &dyn Fn() -> String) -> Vec<Option<usize>> {
        let mut slots: Vec<Option<usize>> = vec![None; params.len()];
        let mut bad_names = 0;
        for (ai, a) in args.iter().enumerate() {
            let Some(n) = &a.name else { continue };
            match params.iter().position(|p| p.name == n.name) {
                Some(pi) if slots[pi].is_none() => slots[pi] = Some(ai),
                Some(_) => {
                    let d = self.err("E0203", n.span, format!("`{}` is given twice", n.name)).note(sig_note());
                    self.report(d);
                }
                None => {
                    bad_names += 1;
                    let names: Vec<&str> = params.iter().map(|p| p.name.as_str()).collect();
                    let mut d = self.err("E0202", n.span, format!("no parameter is named `{}`", n.name)).note(sig_note());
                    if let Some(c) = suggest::closest(&n.name, names.iter().copied()).first() {
                        d.message = format!("no parameter is named `{}`: did you mean `{c}`?", n.name);
                        d = d.fix(Fix::maybe(format!("use `{c}`"), vec![Edit { span: n.span, replacement: c.to_string() }]));
                    } else {
                        let unfilled: Vec<&ParamDesc> = params.iter().enumerate().filter(|(i, _)| slots[*i].is_none()).map(|(_, p)| p).collect();
                        if unfilled.len() == 1 {
                            d = d.fix(Fix::maybe(format!("use `{}`", unfilled[0].name), vec![Edit { span: n.span, replacement: unfilled[0].name.clone() }]));
                        }
                    }
                    self.report(d);
                }
            }
        }
        let mut next = 0;
        for (ai, a) in args.iter().enumerate() {
            if a.name.is_some() {
                continue;
            }
            while next < params.len() && slots[next].is_some() {
                next += 1;
            }
            if next >= params.len() {
                let d = self
                    .err("E0201", a.span, format!("too many arguments: this takes {} argument(s)", params.len()))
                    .note(sig_note())
                    .fix(Fix::maybe("remove the extra argument", vec![Edit { span: a.span, replacement: String::new() }]));
                self.report(d);
                break;
            }
            slots[next] = Some(ai);
            next += 1;
        }
        let missing: Vec<&ParamDesc> = params.iter().enumerate().filter(|(i, p)| slots[*i].is_none() && !p.has_default).map(|(_, p)| p).collect();
        if !missing.is_empty() && bad_names == 0 {
            let names = missing.iter().map(|p| format!("`{}`", p.name)).collect::<Vec<_>>().join(", ");
            let types = missing.iter().map(|p| format!("{}: {}", p.name, self.prog.ty_str(&p.ty))).collect::<Vec<_>>().join(", ");
            let at = Span::new(call.span.end.saturating_sub(1) as usize, call.span.end as usize);
            let d = self.err("E0206", at, format!("missing argument{} {names}", if missing.len() > 1 { "s" } else { "" })).note(format!("needs {types}")).note(sig_note());
            self.report(d);
        }
        slots
    }

    /// The named-argument rule (§4.4, E0207).
    fn named_rule(&mut self, params: &[ParamDesc], args: &'p [Arg], slots: &[Option<usize>], sig_note: &dyn Fn() -> String) {
        let passed: Vec<(usize, usize)> = slots.iter().enumerate().filter_map(|(pi, s)| s.map(|ai| (pi, ai))).collect();
        let mut marked = vec![false; params.len()];
        for (i, (p, _)) in passed.iter().enumerate() {
            for (q, _) in passed.iter().skip(i + 1) {
                if collide(&params[*p].ty, &params[*q].ty) {
                    marked[*p] = true;
                    marked[*q] = true;
                }
            }
        }
        let violators: Vec<(usize, usize)> = passed.iter().copied().filter(|(p, a)| marked[*p] && args[*a].name.is_none()).collect();
        if violators.is_empty() {
            return;
        }
        let colliding: Vec<usize> = (0..params.len()).filter(|p| marked[*p]).collect();
        let names = colliding.iter().map(|p| format!("`{}`", params[*p].name)).collect::<Vec<_>>();
        let names = join_and(&names);
        let types: Vec<String> = colliding.iter().map(|p| self.prog.ty_str(&params[*p].ty)).collect();
        let reason = if types.iter().all(|t| *t == types[0]) {
            if colliding.len() == 2 {
                format!("both parameters have type {}", types[0])
            } else {
                format!("all of these parameters have type {}", types[0])
            }
        } else {
            let parts: Vec<String> = colliding.iter().map(|p| format!("{}: {}", params[*p].name, self.prog.ty_str(&params[*p].ty))).collect();
            format!("their types can be equal ({}; a type parameter matches any type)", parts.join(", "))
        };
        let first = args[violators.first().unwrap().1].span;
        let last = args[violators.last().unwrap().1].span;
        let span = first.to(last);
        let edits: Vec<Edit> = violators.iter().map(|(p, a)| Edit { span: Span::empty(args[*a].span.start as usize), replacement: format!("{}: ", params[*p].name) }).collect();
        let d = self
            .err("E0207", span, format!("arguments for {names} must be named: {reason}"))
            .note(sig_note())
            .note("positional arguments of the same type can be swapped without a type error")
            .fix(Fix::certain("name the arguments", edits));
        self.report(d);
    }

    /// A call to a function item (user or std), with an optional receiver.
    pub fn call_fn(&mut self, e: &'p Expr, item: ItemId, receiver: Option<(&'p Expr, Ty)>, args: &'p [Arg], _args_span: Span, exp: &Exp, name_span: Span) -> Ty {
        let prog = self.prog;
        let it = prog.item(item);
        let Some(sig) = it.as_fn() else { return Ty::Error };
        let is_prelude = self.is_prelude_item(item);
        let targs = self.instantiate(sig.generics.len());
        let mut recv_info = None;
        if let Some((rexpr, rty)) = &receiver {
            if let Some(st) = sig.self_ty(prog) {
                let st = st.subst(&targs);
                self.unify(&st, rty);
            }
            let mut place = None;
            if sig.self_param == Some(true) {
                match self.place_of(rexpr) {
                    Some(p) => {
                        if self.mutate_place(&p, rexpr.span, &format!("call the `var self` method `{}` on", it.name)) {
                            place = Some(p);
                        }
                    }
                    None => {
                        let d = self
                            .err("E0502", rexpr.span, format!("`{}` changes its receiver (`var self`), so it must be called on a `var` place", it.name))
                            .note("store the value in a `var` first: `var xs = ...` then `xs.push(x)`");
                        self.report(d);
                    }
                }
            }
            recv_info = Some(Receiver { expr: rexpr.id, place });
        }
        let params: Vec<ParamDesc> = sig.params.iter().map(|p| ParamDesc { name: p.name.clone(), ty: p.ty.clone(), has_default: p.has_default }).collect();
        let loc = prog.item_location(item);
        let sig_text = prog.fn_signature(item);
        let sig_note = move || format!("signature: {sig_text}  ({loc})");
        let slots = self.match_args(e, &params, args, &sig_note);
        self.named_rule(&params, args, &slots, &sig_note);
        if !prog.is_std_item(item) {
            for (pi, s) in slots.iter().enumerate() {
                if let Some(n) = s.and_then(|ai| args[ai].name.as_ref()) {
                    self.add_ref(RefTarget::Param(item, pi as u32), n.span);
                }
            }
        }
        // The expected type steers inference (`json.decode`, `[]` arguments).
        let ret_raw = sig.ret.subst(&targs);
        if let Exp::Ty(t, _) = exp {
            if is_prelude && matches!(it.name.as_str(), "todo" | "panic") {
                self.unify(&ret_raw, t);
            } else {
                self.try_unify(&ret_raw, t);
            }
        }
        // Non-lambda arguments first, so lambdas see their parameter types.
        let mut order: Vec<usize> = (0..params.len()).collect();
        order.sort_by_key(|pi| slots[*pi].map(|ai| matches!(args[ai].value.kind, ExprKind::Lambda { .. })).unwrap_or(false));
        for pi in order {
            if let Some(ai) = slots[pi] {
                let pty = sig.params[pi].ty.subst(&targs);
                self.check_expr(&args[ai].value, &Exp::Ty(pty, Why::Param { callee: item, idx: pi as u32 }));
            }
        }
        for (ai, a) in args.iter().enumerate() {
            if !slots.contains(&Some(ai)) {
                self.infer_expr(&a.value);
            }
        }
        // Effects: the declared ones, plus those of the functions passed in.
        let mut call_eff = Effects::concrete(sig.uses);
        let mut arg_effects: Vec<Option<Effects>> = vec![None; params.len()];
        let mut lambda_sites = Vec::new();
        for (pi, p) in sig.params.iter().enumerate() {
            let Ty::Fn(pf) = &p.ty else { continue };
            if !pf.effects.vars.contains(&(pi as u32)) {
                continue;
            }
            let Some(ai) = slots[pi] else { continue };
            let at = self.expr_ty(args[ai].value.id);
            if let Ty::Fn(af) = at {
                if it.qualified.starts_with("std.sync.Atom.update") && !af.effects.set.user().is_empty() {
                    let d = self
                        .err("E0603", args[ai].value.span, format!("`Atom.{}` needs a pure function, but this one uses {}", it.name, af.effects.set.user().to_list()))
                        .note("the update runs while the Atom is locked, so it can't perform effects; do the I/O before or after");
                    self.report(d);
                }
                call_eff.add(&af.effects);
                if !prog.is_std_item(item) && !af.effects.set.user().is_empty() {
                    self.effect_info.poly_args.push((item, pi as u32, af.effects.set.user(), args[ai].value.span));
                } else if let Some(Some((bound, _))) = sig.param_bounds.get(pi) {
                    let extra = af.effects.set.user().minus(*bound);
                    if !extra.is_empty() {
                        let d = self.err(
                            "E0606",
                            args[ai].value.span,
                            format!("this function uses {}, but parameter `{}` of `{}` allows only {}", extra.to_list(), p.name, it.name, bound.to_list()),
                        );
                        self.report(d);
                    }
                }
                if let ExprKind::Lambda { .. } = &args[ai].value.kind {
                    if let Some(sites) = self.lambda_sites.get(&args[ai].value.id) {
                        lambda_sites.extend(sites.iter().cloned());
                    }
                }
                arg_effects[pi] = Some(af.effects.clone());
            }
        }
        let display = display_fn_name(prog, item);
        let uses = sig.uses;
        // Where effects and references point: the call as written, without
        // the receiver (`fs.read_text(path)`, `print(text)`, `push(x)`), or
        // just the name when the call spans several lines.
        let call_span = {
            let s = if receiver.is_some() { Span::new(name_span.start as usize, e.span.end as usize) } else { e.span };
            if self.src(s).contains('\n') { name_span } else { s }
        };
        if !call_eff.is_empty() {
            let set = call_eff.set;
            // Prefer the sites inside lambdas (they show the real source).
            for (eff, span, desc) in lambda_sites {
                if !uses.contains(eff) {
                    let one = Effects::concrete(EffectSet::single(eff));
                    self.perform(&one, span, &|| desc.clone());
                }
            }
            let d2 = display.clone();
            self.perform(&call_eff, call_span, &|| {
                if uses.is_empty() || !set.minus(uses).is_empty() && !set.minus(uses).user().is_empty() {
                    format!("`{d2}` is called with a function that uses {}", set.minus(uses).user().to_list())
                } else {
                    format!("`{d2}` uses {}", uses.to_list())
                }
            });
        }
        if !prog.is_std_item(item) {
            self.effect_info.fn_refs.push((item, call_span));
        }
        // Bounds.
        for (i, g) in sig.generics.iter().enumerate() {
            for b in g.bounds.iter() {
                self.obligations.push((targs[i].clone(), b, e.span, format!("`{display}`")));
            }
        }
        if let Some(Owner::Builtin(b)) = sig.owner {
            for (gi, bound) in stdlib::method_bounds(b, &it.name) {
                if let Some(t) = targs.get(*gi) {
                    self.obligations.push((t.clone(), *bound, e.span, format!("`{display}`")));
                }
            }
        }
        // Std special cases.
        if is_prelude {
            match it.name.as_str() {
                "todo" => {
                    let ty = self.resolve(&ret_raw);
                    if matches!(ty, Ty::Var(_)) && !matches!(exp, Exp::Ty(..)) {
                        self.unify(&ret_raw, &Ty::Never);
                    }
                    let note = args.first().and_then(|a| match &a.value.kind {
                        ExprKind::Str(s) => s.as_plain(),
                        _ => None,
                    });
                    let visible = self.visible_bindings();
                    self.holes.push(Hole { span: e.span, ty: ret_raw.clone(), visible, note: note.filter(|n| !n.is_empty()) });
                }
                "panic" => {
                    if matches!(self.resolve(&ret_raw), Ty::Var(_)) && !matches!(exp, Exp::Ty(..)) {
                        self.unify(&ret_raw, &Ty::Never);
                    }
                }
                "dbg" => {
                    let d = if self.opts.strict || self.opts.dependency || self.opts.release {
                        let why = if self.opts.dependency {
                            "dependencies"
                        } else if self.opts.strict {
                            "`--strict`"
                        } else {
                            "release builds"
                        };
                        self.err("E0605", e.span, format!("`dbg` isn't allowed in {why}")).note("remove the `dbg` call")
                    } else {
                        Diagnostic::new("W0102", "`dbg` call: remove it before committing").at(&self.file, e.span).note("`--strict` and release builds reject `dbg`")
                    };
                    let inner = args.first().map(|a| self.src(a.value.span).to_string());
                    let d = match inner {
                        Some(t) => d.fix(Fix::maybe("remove the `dbg` call", vec![Edit { span: e.span, replacement: t }])),
                        None => d,
                    };
                    self.report(d);
                }
                _ => {}
            }
        }
        if it.qualified == "std.sync.Atom.new" {
            if let Some(t) = targs.first() {
                let z = self.zonk(t);
                if !z.has_var() && traits::has_atom_or_fn(prog, &z) {
                    let d = self.err("E0303", e.span, format!("an `Atom` can't hold `{}`: values in an Atom can't contain an Atom or a function", prog.ty_str(&z)));
                    self.report(d);
                }
            }
        }
        // The return type, with effects of passed functions substituted.
        let ret = subst_effect_vars(&ret_raw, &arg_effects);
        let arg_slots = slots.iter().map(|s| match s {
            Some(ai) => ArgSlot::Expr(args[*ai].value.id),
            None => ArgSlot::Default,
        });
        let info = CallInfo { callee: Callee::Fn(item), type_args: targs, args: arg_slots.collect(), receiver: recv_info, effects: call_eff.set.user() };
        self.body.calls.insert(e.id, info);
        ret
    }

    /// A variant constructor call: `Some(x)`, `Shape.Circle(radius: 1.0)`.
    #[allow(clippy::too_many_arguments)]
    fn call_variant(&mut self, e: &'p Expr, adt: AdtRef, variant: u32, args: &'p [Arg], _args_span: Span, exp: &Exp, name_span: Span) -> Ty {
        let (n, result_ty_of): (usize, Box<dyn Fn(&[Ty]) -> Ty>) = match adt {
            AdtRef::Option => (1, Box::new(|t: &[Ty]| Ty::option(t[0].clone()))),
            AdtRef::Result => (2, Box::new(|t: &[Ty]| Ty::result(t[0].clone(), t[1].clone()))),
            AdtRef::Item(id) => {
                let n = self.prog.type_generics(id).len();
                (n, Box::new(move |t: &[Ty]| Ty::Adt(id, t.to_vec())))
            }
        };
        let targs = self.instantiate(n);
        let ty = result_ty_of(&targs);
        if let Exp::Ty(t, _) = exp {
            self.try_unify(&ty, t);
        }
        let path = self.prog.variant_path(adt, variant);
        let fields: Vec<(String, Ty)> = match adt {
            AdtRef::Option => vec![("value".into(), targs[0].clone())],
            AdtRef::Result => vec![("value".into(), targs[variant as usize].clone())],
            AdtRef::Item(id) => {
                let en = self.prog.enum_def(id).unwrap();
                let v = &en.variants[variant as usize];
                if v.fields.is_none() {
                    let d = self
                        .err("E0201", e.span, format!("`{path}` has no fields, so it isn't called"))
                        .fix(Fix::replace(format!("write `{path}`"), Span::new(name_span.end as usize, e.span.end as usize), ""));
                    self.report(d);
                    self.check_args_loose(args);
                    self.body.res.insert(e.id, Res::Variant { adt, variant, type_args: targs });
                    return ty;
                }
                v.field_list().iter().map(|f| (f.name.clone(), f.ty.subst(&targs))).collect()
            }
        };
        let slots: Vec<Option<usize>> = match adt {
            AdtRef::Option | AdtRef::Result => {
                if args.len() != 1 {
                    let d = self.err("E0201", e.span, format!("`{path}` takes exactly one value"));
                    self.report(d);
                    self.check_args_loose(args);
                    return ty;
                }
                if let Some(nm) = &args[0].name {
                    let d = self
                        .err("E0202", nm.span, format!("`{path}`'s value is positional"))
                        .fix(Fix::replace("remove the name", Span::new(nm.span.start as usize, args[0].value.span.start as usize), ""));
                    self.report(d);
                }
                vec![Some(0)]
            }
            AdtRef::Item(_) => {
                let params: Vec<ParamDesc> = fields.iter().map(|(n, t)| ParamDesc { name: n.clone(), ty: t.clone(), has_default: false }).collect();
                let decl: Vec<ParamDesc> = match adt {
                    AdtRef::Item(id) => self.prog.enum_def(id).unwrap().variants[variant as usize]
                        .field_list()
                        .iter()
                        .map(|f| ParamDesc { name: f.name.clone(), ty: f.ty.clone(), has_default: false })
                        .collect(),
                    _ => Vec::new(),
                };
                let sig = format!("{path}({})", decl.iter().map(|p| format!("{}: {}", p.name, self.prog.ty_str(&p.ty))).collect::<Vec<_>>().join(", "));
                let sig_note = move || format!("variant: {sig}");
                let slots = self.match_args(e, &params, args, &sig_note);
                self.named_rule(&decl, args, &slots, &sig_note);
                slots
            }
        };
        let mut order: Vec<usize> = (0..fields.len()).collect();
        order.sort_by_key(|pi| slots[*pi].map(|ai| matches!(args[ai].value.kind, ExprKind::Lambda { .. })).unwrap_or(false));
        for pi in order {
            if let Some(ai) = slots[pi] {
                let why = Why::VariantField { adt, variant, idx: pi as u32 };
                let t = self.check_expr(&args[ai].value, &Exp::Ty(fields[pi].1.clone(), why));
                if matches!(adt, AdtRef::Item(_)) && self.zonk(&t).carries_spawn() {
                    let d = self.err("E0802", args[ai].value.span, "a `Task` or a function that spawns can't be stored in an enum value");
                    self.report(d);
                }
            }
        }
        for (ai, a) in args.iter().enumerate() {
            if !slots.contains(&Some(ai)) {
                self.infer_expr(&a.value);
            }
        }
        let arg_slots = slots
            .iter()
            .map(|s| match s {
                Some(ai) => ArgSlot::Expr(args[*ai].value.id),
                None => ArgSlot::Default,
            })
            .collect();
        self.body.calls.insert(e.id, CallInfo { callee: Callee::Variant { adt, variant }, type_args: targs, args: arg_slots, receiver: None, effects: EffectSet::EMPTY });
        ty
    }

    // ---------------------------------------------------------------
    // Struct literals
    // ---------------------------------------------------------------

    pub fn struct_lit(&mut self, e: &'p Expr, path: &ast::Path, fields: &'p [ast::FieldInit], fields_span: Span, exp: &Exp) -> Ty {
        let segs: Vec<String> = path.segments.iter().map(|s| s.name.clone()).collect();
        let check_values = |this: &mut Self| {
            for f in fields {
                if let Some(v) = &f.value {
                    this.infer_expr(v);
                }
            }
        };
        let id = if segs == ["Self"] {
            match &self.self_ty {
                Some(Ty::Adt(id, _)) => Some(*id),
                _ => None,
            }
        } else {
            for (i, s) in path.segments.iter().enumerate() {
                if i + 1 < path.segments.len() {
                    let _ = self.scope_lookup(&s.name);
                } else if path.segments.len() == 1 {
                    let _ = self.scope_lookup(&s.name);
                }
            }
            crate::collect::lookup_type_path(self.prog, self.m, &segs)
        };
        let Some(id) = id else {
            // An enum variant with braces?
            if segs.len() >= 2 {
                let ty_path = &segs[..segs.len() - 1];
                if let Some(en_id) = crate::collect::lookup_type_path(self.prog, self.m, ty_path) {
                    if let Some(en) = self.prog.enum_def(en_id) {
                        if en.variants.iter().any(|v| v.name == *segs.last().unwrap()) {
                            let open = Span::new(fields_span.start as usize, fields_span.start as usize + 1);
                            let close = Span::new(fields_span.end as usize - 1, fields_span.end as usize);
                            let d = self
                                .err("E0106", path.span, format!("`{}` is an enum variant: its fields go in parentheses", segs.join(".")))
                                .fix(Fix::certain("use parentheses", vec![Edit { span: open, replacement: "(".into() }, Edit { span: close, replacement: ")".into() }]));
                            self.report(d);
                            check_values(self);
                            return Ty::Error;
                        }
                    }
                }
            }
            let mut d = self.err("E0106", path.span, format!("unknown struct `{}`", segs.join(".")));
            if segs.len() == 1 {
                let mut names: Vec<String> = Vec::new();
                for (n, en) in &self.prog.module(self.m).scope {
                    if let ScopeEntry::Item(i) = en {
                        if self.prog.struct_def(*i).is_some() {
                            names.push(n.clone());
                        }
                    }
                }
                names.sort();
                if let Some(c) = suggest::closest(&segs[0], names.iter().map(|s| s.as_str())).first() {
                    d = d.fix(Fix::maybe(format!("use `{c}`"), vec![Edit { span: path.span, replacement: c.to_string() }]));
                }
            }
            self.report(d);
            check_values(self);
            return Ty::Error;
        };
        self.add_ref(RefTarget::Item(id), path.last().span);
        self.check_private(id, path.span);
        let Some(sdef) = self.prog.struct_def(id) else {
            let name = segs.join(".");
            let msg = if self.prog.enum_def(id).is_some() {
                format!("`{name}` is an enum: build one of its variants, such as `{name}.{}(...)`", self.first_variant(id))
            } else {
                format!("`{name}` can't be built with a literal")
            };
            let d = self.err("E0106", path.span, msg);
            self.report(d);
            check_values(self);
            return Ty::Error;
        };
        let targs = self.instantiate(sdef.generics.len());
        let ty = Ty::Adt(id, targs.clone());
        if let Exp::Ty(t, _) = exp {
            self.try_unify(&ty, t);
        }
        let mut given = vec![false; sdef.fields.len()];
        for (fi, f) in fields.iter().enumerate() {
            let Some(idx) = sdef.fields.iter().position(|d| d.name == f.name.name) else {
                let names: Vec<String> = sdef.fields.iter().map(|d| d.name.clone()).collect();
                let mut d = self.err("E0102", f.name.span, format!("`{}` has no field `{}`", self.prog.item(id).name, f.name.name));
                let unset: Vec<&str> = sdef.fields.iter().enumerate().filter(|(i, _)| !given[*i]).map(|(_, d)| d.name.as_str()).collect();
                if let Some(c) = suggest::closest(&f.name.name, unset.iter().copied()).first() {
                    d.message = format!("`{}` has no field `{}`: did you mean `{c}`?", self.prog.item(id).name, f.name.name);
                    if f.value.is_some() {
                        d = d.fix(Fix::maybe(format!("use `{c}`"), vec![Edit { span: f.name.span, replacement: c.to_string() }]));
                    }
                }
                d = suggest::list_available(d, "fields", &names);
                self.report(d);
                if let Some(v) = &f.value {
                    self.infer_expr(v);
                }
                continue;
            };
            if given[idx] {
                let d = self.err("E0112", f.name.span, format!("field `{}` is set twice", f.name.name));
                self.report(d);
            }
            given[idx] = true;
            self.add_ref(RefTarget::Field(id, idx as u32), f.name.span);
            let fty = sdef.fields[idx].ty.subst(&targs);
            let why = Why::Field { adt: id, idx: idx as u32 };
            let vt = match &f.value {
                Some(v) => self.check_expr(v, &Exp::Ty(fty.clone(), why)),
                None => match self.lookup_local(&f.name.name) {
                    Some(b) => {
                        self.use_binding(b, f.name.span);
                        self.body.shorthand.insert((e.id, fi as u32), b);
                        let bt = self.body.bindings[b.index()].ty.clone();
                        if !self.try_unify(&bt, &fty) {
                            let bz = self.prog.ty_str(&self.zonk(&bt));
                            let fz = self.prog.ty_str(&self.zonk(&fty));
                            if !bz.contains("{unknown}") && !fz.contains("{unknown}") {
                                let d = self.err("E0301", f.name.span, format!("expected `{fz}`{}, found `{bz}`", self.why_text(why)));
                                self.report(d);
                            }
                        }
                        bt
                    }
                    None => {
                        let d = self
                            .err("E0101", f.name.span, format!("no variable named `{}` for the shorthand field", f.name.name))
                            .note(format!("`{0}` alone means `{0}: {0}`; give the value explicitly: `{0}: value`", f.name.name));
                        self.report(d);
                        Ty::Error
                    }
                },
            };
            if self.zonk(&vt).carries_spawn() {
                let d = self.err("E0802", f.span, "a `Task` or a function that spawns can't be stored in a struct field");
                self.report(d);
            }
        }
        let missing: Vec<&FieldDef> = sdef.fields.iter().enumerate().filter(|(i, f)| !given[*i] && !f.has_default).map(|(_, f)| f).collect();
        if !missing.is_empty() {
            let names = missing.iter().map(|f| format!("`{}`", f.name)).collect::<Vec<_>>();
            let file = self.file.clone();
            let text = &file.text;
            let close = fields_span.end.saturating_sub(1) as usize;
            let before = text[..close].trim_end();
            let sep = if before.ends_with(',') || before.ends_with('{') { " " } else { ", " };
            let ins = missing.iter().map(|f| format!("{}: todo()", f.name)).collect::<Vec<_>>().join(", ");
            let d = self
                .err("E0113", path.span, format!("missing field{} {} in `{}`", if missing.len() > 1 { "s" } else { "" }, join_and(&names), self.prog.item(id).name))
                .note("every field without a default must be given")
                .fix(Fix::maybe("add the missing fields", vec![Edit { span: Span::new(before.len(), close), replacement: format!("{sep}{ins} ") }]));
            self.report(d);
        }
        ty
    }
}

/// Removes effect variables from a signature's function types (for a
/// function used as a value: its parameters' effects become fixed).
fn strip_param_vars(t: &Ty) -> Ty {
    t.map(&mut |x| match x {
        Ty::Fn(mut f) => {
            f.effects.vars.clear();
            Ty::Fn(f)
        }
        x => x,
    })
}

/// Replaces effect variables in function types by the effects of the
/// functions passed for those parameters.
fn subst_effect_vars(t: &Ty, args: &[Option<Effects>]) -> Ty {
    if args.iter().all(|a| a.is_none()) {
        return strip_param_vars(t);
    }
    t.map(&mut |x| match x {
        Ty::Fn(mut f) => {
            let vars = std::mem::take(&mut f.effects.vars);
            for v in vars {
                if let Some(Some(e)) = args.get(v as usize) {
                    f.effects.add(e);
                }
            }
            Ty::Fn(f)
        }
        x => x,
    })
}

/// Could two parameter types be the same type under some instantiation?
/// Function types never count; a type parameter matches any non-function type.
pub(crate) fn collide(a: &Ty, b: &Ty) -> bool {
    if matches!(a, Ty::Fn(_)) || matches!(b, Ty::Fn(_)) {
        return false;
    }
    fn go(a: &Ty, b: &Ty) -> bool {
        match (a, b) {
            (Ty::Param(..), _) | (_, Ty::Param(..)) => true,
            (Ty::Error, _) | (_, Ty::Error) => false,
            (Ty::Tuple(xs), Ty::Tuple(ys)) | (Ty::Adt(_, xs), Ty::Adt(_, ys)) if xs.len() == ys.len() => {
                (match (a, b) {
                    (Ty::Adt(i, _), Ty::Adt(j, _)) => i == j,
                    _ => true,
                }) && xs.iter().zip(ys).all(|(x, y)| go(x, y))
            }
            (Ty::List(x), Ty::List(y)) | (Ty::Set(x), Ty::Set(y)) | (Ty::Option(x), Ty::Option(y)) | (Ty::Task(x), Ty::Task(y)) => go(x, y),
            (Ty::Map(a1, b1), Ty::Map(a2, b2)) | (Ty::Result(a1, b1), Ty::Result(a2, b2)) => go(a1, a2) && go(b1, b2),
            (Ty::Fn(f), Ty::Fn(g)) => f.params.len() == g.params.len() && f.params.iter().zip(&g.params).all(|(x, y)| go(x, y)) && go(&f.ret, &g.ret),
            _ => a == b,
        }
    }
    go(a, b)
}

/// How a function is named in messages: `http.get`, `List.map`, `area`.
pub(crate) fn display_fn_name(prog: &Program, id: ItemId) -> String {
    let item = prog.item(id);
    let m = prog.module(item.module);
    if m.is_std {
        return item.intrinsic_name();
    }
    match item.as_fn().and_then(|f| f.owner) {
        Some(Owner::Adt(t)) => format!("{}.{}", prog.item(t).name, item.name),
        _ => item.name.clone(),
    }
}

fn join_and(xs: &[String]) -> String {
    match xs.len() {
        0 => String::new(),
        1 => xs[0].clone(),
        2 => format!("{} and {}", xs[0], xs[1]),
        n => format!("{} and {}", xs[..n - 1].join(", "), xs[n - 1]),
    }
}
