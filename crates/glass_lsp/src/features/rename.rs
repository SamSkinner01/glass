//! Rename (§5.2): always safe, because every use is resolved statically.
//!
//! Shorthand fields are expanded instead of renamed in place: renaming the
//! field `x` turns `Point { x }` into `Point { new: x }`, and renaming the
//! local `x` turns it into `Point { x: new }` (likewise for `Shape.Circle(radius)`
//! patterns).

use super::Doc;
use crate::analysis::Project;
use crate::query::{self, Role, Sym};
use glass_check::{AdtRef, BindingKind, ItemKind, PatRes};
use glass_diag::Span;
use glass_syntax::ast::{ExprKind, PatKind};
use rustc_hash::FxHashSet;
use serde_json::{json, Value};

/// What can be renamed at `off`, and the name's range.
pub fn prepare(d: &Doc, off: u32) -> Result<Value, String> {
    let (sym, span) = query::symbol_at(d.p, d.idx, off).ok_or("nothing to rename here")?;
    check_renamable(d.p, sym)?;
    let name = query::sym_name(d.p, sym);
    // The span of an import may be longer than the name.
    let span = if d.slice(span) == name { span } else { name_in(d, span, &name).unwrap_or(span) };
    Ok(json!({ "range": d.range(span), "placeholder": name }))
}

fn name_in(d: &Doc, span: Span, name: &str) -> Option<Span> {
    let i = d.slice(span).find(name)?;
    Some(Span { start: span.start + i as u32, end: span.start + (i + name.len()) as u32 })
}

fn check_renamable(p: &Project, sym: Sym) -> Result<(), String> {
    let prog = p.program();
    let item_of = |id| prog.item(id).module;
    let m = match sym {
        Sym::Item(id) | Sym::Variant(id, _) | Sym::Field(id, _) | Sym::Param(id, _) | Sym::Local(id, _) => item_of(id),
        Sym::Module(_) => return Err("modules are renamed by renaming their file".into()),
    };
    if prog.module(m).is_std {
        return Err("standard library names can't be renamed".into());
    }
    if !p.file_of_module(m).is_some_and(|f| f.meta.report) {
        return Err("this name is declared in a dependency".into());
    }
    if let Sym::Local(owner, b) = sym {
        if p.checked.bodies.get(&owner).is_some_and(|bd| bd.binding(b).kind == BindingKind::SelfParam) {
            return Err("`self` can't be renamed".into());
        }
    }
    if let Sym::Item(id) = sym {
        if matches!(prog.item(id).kind, ItemKind::Test(_)) {
            return Err("a test is named by its string".into());
        }
        if prog.item(id).as_fn().is_some_and(|f| f.is_main) {
            return Err("`main` is the entry point and can't be renamed".into());
        }
    }
    Ok(())
}

/// The naming case a symbol needs (E0116).
fn check_case(p: &Project, sym: Sym, new: &str) -> Result<(), String> {
    let prog = p.program();
    let is_snake = |s: &str| s.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_');
    let is_pascal = |s: &str| s.starts_with(|c: char| c.is_ascii_uppercase()) && !s.contains('_');
    let is_screaming = |s: &str| s.chars().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_');
    let (ok, want) = match sym {
        Sym::Item(id) => match &prog.item(id).kind {
            ItemKind::Struct(_) | ItemKind::Enum(_) | ItemKind::Opaque(_) => (is_pascal(new), "PascalCase"),
            ItemKind::Const(_) => (is_screaming(new), "SCREAMING_SNAKE_CASE"),
            _ => (is_snake(new), "snake_case"),
        },
        Sym::Variant(..) => (is_pascal(new), "PascalCase"),
        _ => (is_snake(new), "snake_case"),
    };
    if ok {
        Ok(())
    } else {
        Err(format!("`{new}` isn't {want}: naming case is part of Glass's syntax (E0116)"))
    }
}

fn valid_ident(s: &str) -> bool {
    let mut cs = s.chars();
    let first_ok = cs.next().is_some_and(|c| c.is_alphabetic() || c == '_');
    first_ok
        && s.chars().all(|c| c.is_alphanumeric() || c == '_')
        && !glass_syntax::token::KEYWORDS.iter().any(|(k, _)| *k == s)
        && !matches!(s, "Self" | "result" | "old")
}

/// Shorthand sites in a module: struct literal fields written `Point { x }`
/// and variant pattern fields written `Shape.Circle(radius)`.
fn shorthand_sites(p: &Project, file: usize) -> FxHashSet<(u32, u32)> {
    let prog = p.program();
    let m = p.files[file].mod_id;
    let mut out = FxHashSet::default();
    for id in query::module_items(prog, m) {
        let Some(node) = prog.item_ast(id) else { continue };
        let body = p.checked.bodies.get(&id);
        for e in query::all_exprs(node) {
            if let ExprKind::StructLit { fields, .. } = &e.kind {
                for f in fields.iter().filter(|f| f.value.is_none()) {
                    out.insert((f.name.span.start, f.name.span.end));
                }
            }
        }
        // Patterns: walk every pattern of the item.
        struct V<'a> {
            body: Option<&'a glass_check::Body>,
            out: &'a mut FxHashSet<(u32, u32)>,
        }
        impl glass_syntax::visit::Visitor for V<'_> {
            fn visit_pat(&mut self, pat: &glass_syntax::ast::Pat) {
                if let PatKind::Variant { args: Some(args), .. } = &pat.kind {
                    let user = matches!(self.body.and_then(|b| b.pat_res.get(&pat.id)), Some(PatRes::Variant { adt: AdtRef::Item(_), .. }));
                    if user {
                        for f in args.fields.iter().filter(|f| f.name.is_none()) {
                            if let PatKind::Binding(id) = &f.pat.kind {
                                self.out.insert((id.span.start, id.span.end));
                            }
                        }
                    }
                }
                glass_syntax::visit::walk_pat(self, pat);
            }
        }
        let mut v = V { body, out: &mut out };
        glass_syntax::visit::Visitor::visit_item(&mut v, node);
    }
    out
}

pub fn rename(d: &Doc, off: u32, new: &str) -> Result<Value, String> {
    let (sym, _) = query::symbol_at(d.p, d.idx, off).ok_or("nothing to rename here")?;
    check_renamable(d.p, sym)?;
    if !valid_ident(new) {
        return Err(format!("`{new}` isn't a valid name"));
    }
    check_case(d.p, sym, new)?;
    let old = query::sym_name(d.p, sym);
    let is_field = matches!(sym, Sym::Field(..));
    let is_local = matches!(sym, Sym::Local(..) | Sym::Param(..));
    let mut changes = serde_json::Map::new();
    let mut by_file: Vec<(usize, Vec<Value>)> = Vec::new();
    let mut sites_cache: Vec<Option<FxHashSet<(u32, u32)>>> = vec![None; d.p.files.len()];
    for o in query::occurrences(d.p, sym) {
        if !d.p.files[o.file].meta.report {
            continue;
        }
        let text = &d.p.source(o.file).text;
        let mut span = o.span;
        if o.role == Role::Import {
            // `use a.{old as x}`: only the original name changes.
            let s = &text[span.start as usize..span.end as usize];
            if s != old {
                continue;
            }
        }
        let sites = sites_cache[o.file].get_or_insert_with(|| shorthand_sites(d.p, o.file));
        let shorthand = sites.contains(&(span.start, span.end));
        let new_text = if shorthand && is_field {
            format!("{new}: {old}")
        } else if shorthand && is_local {
            format!("{old}: {new}")
        } else {
            new.to_string()
        };
        if span.is_empty() {
            span = Span { start: span.start, end: span.start + old.len() as u32 };
        }
        let lines = &d.p.files[o.file].lines;
        let edit = json!({ "range": lines.range(text, span.start as usize, span.end as usize), "newText": new_text });
        match by_file.iter_mut().find(|(f, _)| *f == o.file) {
            Some((_, v)) => v.push(edit),
            None => by_file.push((o.file, vec![edit])),
        }
    }
    for (f, edits) in by_file {
        changes.insert(d.p.files[f].meta.uri.clone(), Value::Array(edits));
    }
    Ok(json!({ "changes": changes }))
}
