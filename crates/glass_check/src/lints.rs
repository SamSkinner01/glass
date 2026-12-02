//! Module-level rules that need the whole program: naming case (E0116),
//! doc comments on `pub` items (W0104), unused imports (E0115) and import
//! cycles (E0109).

use crate::items::BodyResult;
use crate::output::{BindingKind, RefTarget};
use crate::program::*;
use crate::suggest;
use glass_diag::{Diagnostic, Edit, Fix, Span};
use glass_syntax::ast::{self, Expr, ExprKind, PatKind, TypeKind};
use glass_syntax::visit::{self, Visitor};
use rustc_hash::{FxHashMap, FxHashSet};

pub struct LintInput<'a> {
    pub prog: &'a Program,
    pub results: &'a FxHashMap<ItemId, BodyResult>,
}

pub fn run(inp: &LintInput, report: &dyn Fn(ModId) -> bool) -> Vec<Diagnostic> {
    let mut out = Vec::new();
    let prog = inp.prog;
    for module in &prog.modules {
        if module.is_std || !report(module.id) {
            continue;
        }
        unused_imports(prog, module, &mut out);
        docs(prog, module, &mut out);
        naming(inp, module, &mut out);
    }
    cycles(prog, report, &mut out);
    out
}

// ---------------------------------------------------------------------------
// Unused imports
// ---------------------------------------------------------------------------

/// First segments of every name, path and type in a file.
#[derive(Default)]
struct NameUses {
    names: FxHashSet<String>,
    /// Spans of single-segment type names and path heads, by name.
    type_spans: FxHashMap<String, Vec<Span>>,
}

impl Visitor for NameUses {
    fn visit_expr(&mut self, e: &Expr) {
        match &e.kind {
            ExprKind::Name(n) => {
                self.names.insert(n.name.clone());
            }
            // `std.json.x` (reported as E0101 with a fix to `json.x`) uses the `json` import.
            ExprKind::Field { base, name } if matches!(&base.kind, ExprKind::Name(n) if n.name == "std") => {
                self.names.insert(name.name.clone());
            }
            ExprKind::StructLit { path, .. } => {
                if let Some(f) = path.segments.first() {
                    self.names.insert(f.name.clone());
                }
            }
            _ => {}
        }
        visit::walk_expr(self, e);
    }
    fn visit_pat(&mut self, p: &ast::Pat) {
        if let PatKind::Variant { path, .. } = &p.kind {
            if path.segments.len() > 1 {
                let f = &path.segments[0];
                self.names.insert(f.name.clone());
                self.type_spans.entry(f.name.clone()).or_default().push(f.span);
            }
        }
        visit::walk_pat(self, p);
    }
    fn visit_type(&mut self, t: &ast::Type) {
        if let TypeKind::Named { path, .. } = &t.kind {
            if let Some(f) = path.segments.first() {
                self.names.insert(f.name.clone());
                if path.segments.len() == 1 {
                    self.type_spans.entry(f.name.clone()).or_default().push(f.span);
                }
            }
        }
        visit::walk_type(self, t);
    }
}

fn name_uses(ast: &ast::File) -> NameUses {
    let mut v = NameUses::default();
    for item in &ast.items {
        if !matches!(item.kind, ast::ItemKind::Use(_)) {
            v.visit_item(item);
        }
    }
    v
}

fn unused_imports(prog: &Program, module: &Module, out: &mut Vec<Diagnostic>) {
    if module.imports.is_empty() {
        return;
    }
    let uses = name_uses(&module.ast);
    // Group removals per `use` line: when every name of a line is unused,
    // remove the whole line once.
    let mut by_use: FxHashMap<usize, (usize, Vec<&Import>)> = FxHashMap::default();
    for imp in &module.imports {
        let e = by_use.entry(imp.use_index).or_insert((0, Vec::new()));
        e.0 += 1;
        if !uses.names.contains(&imp.name) {
            e.1.push(imp);
        }
    }
    let mut keys: Vec<usize> = by_use.keys().copied().collect();
    keys.sort();
    for k in keys {
        let (total, unused) = &by_use[&k];
        if unused.is_empty() {
            continue;
        }
        if unused.len() == *total && *total > 1 {
            let item = &module.ast.items[k];
            let names = unused.iter().map(|i| format!("`{}`", i.name)).collect::<Vec<_>>().join(", ");
            let d = Diagnostic::new("E0115", format!("unused imports {names}"))
                .at(&module.file, item.span)
                .fix(Fix::certain("remove the `use` line", vec![Edit { span: crate::collect::line_span(&module.file, item.span), replacement: String::new() }]));
            out.push(d);
            continue;
        }
        for imp in unused {
            let what = match imp.target {
                ScopeEntry::Module(m) => format!("module `{}`", prog.module(m).name),
                ScopeEntry::Item(_) => format!("`{}`", imp.name),
            };
            let d = Diagnostic::new("E0115", format!("unused import: {what} is never used"))
                .at(&module.file, imp.span)
                .fix(Fix::certain("remove the import", vec![Edit { span: imp.remove_span, replacement: String::new() }]));
            out.push(d);
        }
    }
}

// ---------------------------------------------------------------------------
// Doc comments
// ---------------------------------------------------------------------------

fn docs(prog: &Program, module: &Module, out: &mut Vec<Diagnostic>) {
    for id in all_items(prog, module) {
        let item = prog.item(id);
        if !item.is_pub || item.docs.is_some() || matches!(item.kind, ItemKind::Test(_)) {
            continue;
        }
        let d = Diagnostic::new("W0104", format!("`pub` {} `{}` has no `///` doc comment", item.kind_name(), item.name))
            .at(&module.file, item.name_span)
            .note("say what it is for in one line, above the declaration");
        out.push(d);
    }
}

/// Top-level items and `impl` members of a module, in source order.
fn all_items(prog: &Program, module: &Module) -> Vec<ItemId> {
    let mut v: Vec<ItemId> = module.items.clone();
    for (owner, members) in &prog.members {
        if let Owner::Adt(t) = owner {
            if prog.item(*t).module == module.id {
                v.extend(members.values().copied().filter(|m| prog.item(*m).module == module.id));
            }
        }
    }
    v.sort_by_key(|i| prog.item(*i).span.start);
    v.dedup();
    v
}

// ---------------------------------------------------------------------------
// Naming case
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq)]
enum Case {
    Snake,
    Pascal,
    Screaming,
}

impl Case {
    fn ok(self, s: &str) -> bool {
        match self {
            Case::Snake => suggest::is_snake(s),
            Case::Pascal => suggest::is_pascal(s),
            Case::Screaming => suggest::is_screaming(s),
        }
    }
    fn convert(self, s: &str) -> String {
        match self {
            Case::Snake => suggest::to_snake(s),
            Case::Pascal => suggest::to_pascal(s),
            Case::Screaming => suggest::to_screaming(s),
        }
    }
    fn name(self) -> &'static str {
        match self {
            Case::Snake => "snake_case",
            Case::Pascal => "PascalCase",
            Case::Screaming => "SCREAMING_SNAKE_CASE",
        }
    }
}

fn naming(inp: &LintInput, module: &Module, out: &mut Vec<Diagnostic>) {
    let prog = inp.prog;
    let uses = name_uses(&module.ast);
    let refs_in = |target: RefTarget| -> (Vec<Span>, bool) {
        let mut same = Vec::new();
        let mut other = false;
        for r in inp.results.values() {
            for (t, s) in &r.body.refs {
                if *t == target {
                    if r.body.module == Some(module.id) {
                        same.push(*s);
                    } else {
                        other = true;
                    }
                }
            }
        }
        (same, other)
    };
    let mut emit = |kind: &str, old: &str, case: Case, decl: Span, mut spans: Vec<Span>, certain: bool| {
        let new = case.convert(old);
        if new.is_empty() || new == old {
            return;
        }
        spans.push(decl);
        spans.sort_by_key(|s| s.start);
        spans.dedup();
        let edits: Vec<Edit> = spans
            .into_iter()
            .filter(|s| module.file.slice(*s) == old)
            .map(|s| Edit { span: s, replacement: new.clone() })
            .collect();
        let title = format!("rename to `{new}`");
        let fix = if certain { Fix::certain(title, edits) } else { Fix::maybe(title, edits) };
        let mut d = Diagnostic::new("E0116", format!("{kind} names are {}: `{old}` should be `{new}`", case.name())).at(&module.file, decl).fix(fix);
        if !certain {
            d = d.note("it is also used from other files or by name at call sites; rename those too");
        }
        out.push(d);
    };
    for id in all_items(prog, module) {
        let item = prog.item(id);
        let (kind, case) = match &item.kind {
            ItemKind::Fn(_) => ("function", Case::Snake),
            ItemKind::Struct(_) => ("type", Case::Pascal),
            ItemKind::Enum(_) => ("type", Case::Pascal),
            ItemKind::Const(_) => ("constant", Case::Screaming),
            _ => continue,
        };
        if !case.ok(&item.name) {
            let (mut spans, other) = refs_in(RefTarget::Item(id));
            let imported_elsewhere = prog.modules.iter().any(|m| m.id != module.id && m.imports.iter().any(|i| i.target == ScopeEntry::Item(id)));
            if case == Case::Pascal {
                spans.extend(uses.type_spans.get(&item.name).cloned().unwrap_or_default());
            }
            emit(kind, &item.name, case, item.name_span, spans, !other && !imported_elsewhere);
        }
        match &item.kind {
            ItemKind::Struct(s) => {
                for (i, f) in s.fields.iter().enumerate() {
                    if !suggest::is_snake(&f.name) {
                        let (spans, other) = refs_in(RefTarget::Field(id, i as u32));
                        let decl = field_name_span(&module.file, f.span, &f.name);
                        emit("field", &f.name, Case::Snake, decl, spans, !other);
                    }
                }
            }
            ItemKind::Enum(e) => {
                for (vi, v) in e.variants.iter().enumerate() {
                    if !suggest::is_pascal(&v.name) {
                        let (spans, other) = refs_in(RefTarget::Variant(id, vi as u32));
                        let decl = field_name_span(&module.file, v.span, &v.name);
                        emit("variant", &v.name, Case::Pascal, decl, spans, !other);
                    }
                    for f in v.field_list() {
                        if !suggest::is_snake(&f.name) {
                            let decl = field_name_span(&module.file, f.span, &f.name);
                            emit("field", &f.name, Case::Snake, decl, Vec::new(), false);
                        }
                    }
                }
            }
            _ => {}
        }
    }
    // Local bindings.
    let mut ids: Vec<&ItemId> = inp.results.keys().collect();
    ids.sort();
    for id in ids {
        let r = &inp.results[id];
        if r.body.module != Some(module.id) {
            continue;
        }
        for (bi, b) in r.body.bindings.iter().enumerate() {
            if matches!(b.kind, BindingKind::SelfParam | BindingKind::Field(_)) || suggest::is_snake(&b.name) {
                continue;
            }
            let mut spans = r.body.binding_uses.get(bi).cloned().unwrap_or_default();
            let mut certain = true;
            let mut kind = "variable";
            if let BindingKind::Param(pi) = b.kind {
                // Callers that name the argument are renamed too.
                let (named, other) = refs_in(RefTarget::Param(*id, pi));
                spans.extend(named);
                certain = !other;
                kind = "parameter";
            }
            emit(kind, &b.name, Case::Snake, b.span, spans, certain);
        }
    }
}

/// The span of a declared name at the start of a field or variant declaration.
fn field_name_span(file: &glass_diag::SourceFile, decl: Span, name: &str) -> Span {
    let text = file.slice(decl);
    match text.find(name) {
        Some(i) => Span::new(decl.start as usize + i, decl.start as usize + i + name.len()),
        None => decl,
    }
}

// ---------------------------------------------------------------------------
// Import cycles
// ---------------------------------------------------------------------------

fn cycles(prog: &Program, report: &dyn Fn(ModId) -> bool, out: &mut Vec<Diagnostic>) {
    let n = prog.modules.len();
    let mut edges: Vec<Vec<(ModId, Span)>> = vec![Vec::new(); n];
    for m in &prog.modules {
        if m.is_std {
            continue;
        }
        for imp in &m.imports {
            let target = match imp.target {
                ScopeEntry::Module(t) => t,
                ScopeEntry::Item(i) => prog.item(i).module,
            };
            if !prog.module(target).is_std && target != m.id && !edges[m.id.index()].iter().any(|(t, _)| *t == target) {
                edges[m.id.index()].push((target, imp.span));
            }
        }
    }
    // Iterative DFS with colors; report each cycle once at its first edge.
    let mut color = vec![0u8; n];
    let mut reported: FxHashSet<Vec<usize>> = FxHashSet::default();
    for start in 0..n {
        if color[start] != 0 || prog.modules[start].is_std {
            continue;
        }
        let mut stack: Vec<(usize, usize)> = vec![(start, 0)];
        color[start] = 1;
        while let Some(&mut (node, ref mut next)) = stack.last_mut() {
            if *next < edges[node].len() {
                let (t, _) = edges[node][*next];
                *next += 1;
                let t = t.index();
                if color[t] == 0 {
                    color[t] = 1;
                    stack.push((t, 0));
                } else if color[t] == 1 {
                    // Cycle: from t to node along the stack.
                    let pos = stack.iter().position(|(x, _)| *x == t).unwrap();
                    let cyc: Vec<usize> = stack[pos..].iter().map(|(x, _)| *x).collect();
                    let mut key = cyc.clone();
                    key.sort();
                    if reported.insert(key) {
                        let first = cyc[0];
                        let second = *cyc.get(1).unwrap_or(&first);
                        let span = edges[first].iter().find(|(x, _)| x.index() == second).map(|(_, s)| *s).unwrap_or_default();
                        let mut names: Vec<String> = cyc.iter().map(|x| prog.modules[*x].name.clone()).collect();
                        names.push(prog.modules[first].name.clone());
                        if report(ModId(first as u32)) {
                            let d = Diagnostic::new("E0109", format!("import cycle: {}", names.join(" → ")))
                                .at(&prog.modules[first].file, span)
                                .note("move the shared declarations into a module that both can import");
                            out.push(d);
                        }
                    }
                }
            } else {
                color[node] = 2;
                stack.pop();
            }
        }
    }
}
