//! What is at a position, and where a symbol is used.
//!
//! Everything here reads the checker's side tables ([`Body::refs`],
//! [`Body::bindings`], [`Body::binding_uses`], [`Body::res`]) plus a few
//! syntactic walks the checker doesn't record: type names in signatures and
//! annotations, and the locals visible at a position.

use crate::analysis::Project;
use glass_check::{BindingId, BindingKind, Body, ItemId, ItemKind, ModId, Owner, Program, RefTarget, Res, ScopeEntry};
use glass_diag::Span;
use glass_syntax::ast::{self, Expr, ExprKind, Item, Pat};
use glass_syntax::visit::{self, Visitor};

/// A thing with a definition.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Sym {
    Item(ItemId),
    Variant(ItemId, u32),
    Field(ItemId, u32),
    /// A function parameter (declaration, named arguments, uses in the body).
    Param(ItemId, u32),
    /// A local binding of a body: (the body's item, the binding).
    Local(ItemId, BindingId),
    Module(ModId),
}

/// How a symbol occurs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Decl,
    Use,
    Import,
}

#[derive(Clone, Copy, Debug)]
pub struct Occurrence {
    /// Index into [`Project::files`].
    pub file: usize,
    pub span: Span,
    pub role: Role,
}

pub fn contains(s: Span, off: u32) -> bool {
    s.start <= off && off < s.end
}

/// Like [`contains`], but the end counts (a cursor right after a name).
pub fn touches(s: Span, off: u32) -> bool {
    s.start <= off && off <= s.end
}

/// User items of a module (methods included), in declaration order.
pub fn module_items(prog: &Program, m: ModId) -> impl Iterator<Item = ItemId> + '_ {
    (prog.std_items..prog.items.len()).map(|i| ItemId(i as u32)).filter(move |id| prog.item(*id).module == m)
}

/// The innermost item (an `impl` member rather than its block) whose
/// declaration contains `off`.
pub fn item_at(prog: &Program, m: ModId, off: u32) -> Option<ItemId> {
    let mut best: Option<(ItemId, Span)> = None;
    for id in module_items(prog, m) {
        let it = prog.item(id);
        // A doc comment belongs to its item too.
        let mut sp = it.span;
        if let Some(a) = prog.item_ast(id) {
            if let Some(d) = &a.docs {
                sp.start = sp.start.min(d.span.start);
            }
        }
        if touches(sp, off) && best.is_none_or(|(_, b)| sp.len() < b.len()) {
            best = Some((id, sp));
        }
    }
    best.map(|(id, _)| id)
}

pub fn body_at(p: &Project, m: ModId, off: u32) -> Option<(ItemId, &Body)> {
    let id = item_at(p.program(), m, off)?;
    Some((id, p.checked.bodies.get(&id)?))
}

/// The smallest expression of `item` whose span satisfies `pred`.
pub fn innermost_expr<'a>(item: &'a Item, pred: &dyn Fn(&Expr) -> bool) -> Option<&'a Expr> {
    struct Find<'a, 'f> {
        pred: &'f dyn Fn(&Expr) -> bool,
        best: Option<&'a Expr>,
    }
    impl<'a> Find<'a, '_> {
        fn consider(&mut self, e: &'a Expr) {
            if (self.pred)(e) && self.best.is_none_or(|b| e.span.len() <= b.span.len()) {
                self.best = Some(e);
            }
        }
    }
    // The visitor trait has no lifetime for nodes, so walk by hand.
    fn walk<'a>(f: &mut Find<'a, '_>, e: &'a Expr) {
        f.consider(e);
        for c in children(e) {
            walk(f, c);
        }
    }
    let mut f = Find { pred, best: None };
    for e in item_exprs(item) {
        walk(&mut f, e);
    }
    f.best
}

/// The top-level expressions of an item (contracts, defaults, body statements).
pub fn item_exprs(item: &Item) -> Vec<&Expr> {
    let mut out: Vec<&Expr> = Vec::new();
    match &item.kind {
        ast::ItemKind::Fn(f) => {
            for p in &f.params {
                if let Some(d) = &p.default {
                    out.push(d);
                }
            }
            out.extend(f.requires.iter());
            out.extend(f.ensures.iter());
            if let Some(b) = &f.body {
                block_exprs(b, &mut out);
            }
        }
        ast::ItemKind::Test(t) => {
            for i in &t.inputs {
                if let Some(r) = &i.range {
                    out.push(&r.start);
                    out.push(&r.end);
                }
            }
            out.extend(t.requires.iter());
            block_exprs(&t.body, &mut out);
        }
        ast::ItemKind::Struct(s) => {
            out.extend(s.invariants.iter());
            for f in &s.fields {
                if let Some(d) = &f.default {
                    out.push(d);
                }
            }
        }
        ast::ItemKind::Const(c) => out.extend(c.value.iter()),
        _ => {}
    }
    out
}

fn block_exprs<'a>(b: &'a ast::Block, out: &mut Vec<&'a Expr>) {
    for s in &b.stmts {
        match &s.kind {
            ast::StmtKind::Let { value, .. } => out.push(value),
            ast::StmtKind::Assign { target, value, .. } => {
                out.push(target);
                out.push(value);
            }
            ast::StmtKind::Expr(e) => out.push(e),
        }
    }
}

/// The direct sub-expressions of an expression (block statements included).
pub fn children(e: &Expr) -> Vec<&Expr> {
    let mut out: Vec<&Expr> = Vec::new();
    match &e.kind {
        ExprKind::Int { .. }
        | ExprKind::Float { .. }
        | ExprKind::Bool(_)
        | ExprKind::Char(_)
        | ExprKind::Name(_)
        | ExprKind::SelfValue
        | ExprKind::Result
        | ExprKind::Break
        | ExprKind::Continue
        | ExprKind::Error => {}
        ExprKind::Str(s) => {
            for p in &s.parts {
                if let ast::StrPart::Interp(x) = p {
                    out.push(x);
                }
            }
        }
        ExprKind::Old(x) | ExprKind::Paren(x) | ExprKind::Try(x) | ExprKind::Spawn(x) => out.push(x),
        ExprKind::Tuple(xs) | ExprKind::List(xs) => out.extend(xs.iter()),
        ExprKind::Map(es) => {
            for m in es {
                out.push(&m.key);
                out.push(&m.value);
            }
        }
        ExprKind::StructLit { fields, .. } => out.extend(fields.iter().filter_map(|f| f.value.as_ref())),
        ExprKind::Field { base, .. } | ExprKind::TupleField { base, .. } => out.push(base),
        ExprKind::Index { base, index } => {
            out.push(base);
            out.push(index);
        }
        ExprKind::Call { callee, args, .. } => {
            out.push(callee);
            out.extend(args.iter().map(|a| &a.value));
        }
        ExprKind::MethodCall { receiver, args, .. } => {
            out.push(receiver);
            out.extend(args.iter().map(|a| &a.value));
        }
        ExprKind::Unary { operand, .. } => out.push(operand),
        ExprKind::Binary { lhs, rhs, .. } => {
            out.push(lhs);
            out.push(rhs);
        }
        ExprKind::Range { start, end, .. } => {
            out.push(start);
            out.push(end);
        }
        ExprKind::If { cond, then_block, else_branch } => {
            out.push(cond);
            block_exprs(then_block, &mut out);
            if let Some(x) = else_branch {
                out.push(x);
            }
        }
        ExprKind::Match { scrutinee, arms, .. } => {
            out.push(scrutinee);
            for a in arms {
                if let Some(g) = &a.guard {
                    out.push(g);
                }
                out.push(&a.body);
            }
        }
        ExprKind::Block(b) | ExprKind::Scope(b) => block_exprs(b, &mut out),
        ExprKind::Lambda { body, .. } => out.push(body),
        ExprKind::For { iter, body, .. } => {
            out.push(iter);
            block_exprs(body, &mut out);
        }
        ExprKind::While { cond, body } => {
            out.push(cond);
            block_exprs(body, &mut out);
        }
        ExprKind::Return(x) => out.extend(x.iter().map(|b| &**b)),
    }
    out
}

/// Every expression of an item, outermost first.
pub fn all_exprs(item: &Item) -> Vec<&Expr> {
    let mut out = Vec::new();
    let mut stack: Vec<&Expr> = item_exprs(item);
    stack.reverse();
    while let Some(e) = stack.pop() {
        out.push(e);
        let mut cs = children(e);
        cs.reverse();
        stack.extend(cs);
    }
    out
}

/// What a value-less path (`json`, `Point`, `http.Response`, `Int`) denotes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Static {
    Module(ModId),
    Type(Owner),
}

/// Looks a name up at module level: the module's own items and imports,
/// then the prelude.
pub fn scope_lookup(prog: &Program, m: ModId, name: &str) -> Option<ScopeEntry> {
    if let Some(e) = prog.module(m).scope.get(name) {
        return Some(*e);
    }
    let p = prog.prelude?;
    prog.module(p).scope.get(name).copied()
}

/// Resolves a receiver that names a module or a type rather than a value.
pub fn static_of(prog: &Program, body: Option<&Body>, m: ModId, self_owner: Option<Owner>, e: &Expr) -> Option<Static> {
    if let Some(b) = body {
        match b.res.get(&e.id) {
            Some(Res::Module(md)) => return Some(Static::Module(*md)),
            Some(Res::Type(o)) => return Some(Static::Type(*o)),
            Some(_) => return None,
            None => {}
        }
    }
    match &e.kind {
        ExprKind::Name(n) => {
            if n.name == "Self" {
                return self_owner.map(Static::Type);
            }
            if is_local(body, &n.name) {
                return None;
            }
            match scope_lookup(prog, m, &n.name) {
                Some(ScopeEntry::Module(md)) => Some(Static::Module(md)),
                Some(ScopeEntry::Item(id)) if is_type_item(prog, id) => Some(Static::Type(Owner::Adt(id))),
                Some(_) => None,
                None => glass_check::stdlib::builtin_impl_target(&n.name).map(|b| Static::Type(Owner::Builtin(b))),
            }
        }
        ExprKind::Field { base, name } => match static_of(prog, body, m, self_owner, base)? {
            Static::Module(md) => match prog.module(md).scope.get(&name.name) {
                Some(ScopeEntry::Item(id)) if prog.item(*id).module == md && is_type_item(prog, *id) => Some(Static::Type(Owner::Adt(*id))),
                _ => None,
            },
            Static::Type(_) => None,
        },
        _ => None,
    }
}

fn is_local(body: Option<&Body>, name: &str) -> bool {
    body.is_some_and(|b| b.bindings.iter().any(|x| x.name == name))
}

pub fn is_type_item(prog: &Program, id: ItemId) -> bool {
    matches!(prog.item(id).kind, ItemKind::Struct(_) | ItemKind::Enum(_) | ItemKind::Opaque(_))
}

/// The owner (`impl` target) of a method item.
pub fn owner_of_item(prog: &Program, id: ItemId) -> Option<Owner> {
    match &prog.item(id).kind {
        ItemKind::Fn(f) => f.owner,
        ItemKind::Const(c) => c.owner,
        _ => None,
    }
}

// ---------------------------------------------------------------------------
// Type names in signatures and annotations
// ---------------------------------------------------------------------------

/// Every type name written in a module (signatures, annotations, `impl`
/// targets), resolved: `(span of the segment, what it names)`.
pub fn type_refs(prog: &Program, m: ModId) -> Vec<(Span, Sym)> {
    struct V<'p> {
        prog: &'p Program,
        m: ModId,
        out: Vec<(Span, Sym)>,
    }
    impl Visitor for V<'_> {
        fn visit_type(&mut self, ty: &ast::Type) {
            if let ast::TypeKind::Named { path, .. } = &ty.kind {
                resolve_type_path(self.prog, self.m, path, &mut self.out);
            }
            visit::walk_type(self, ty);
        }
    }
    let mut v = V { prog, m, out: Vec::new() };
    visit::walk_file(&mut v, &prog.module(m).ast);
    v.out
}

fn resolve_type_path(prog: &Program, m: ModId, path: &ast::Path, out: &mut Vec<(Span, Sym)>) {
    let segs = &path.segments;
    match segs.len() {
        1 => {
            if let Some(ScopeEntry::Item(id)) = scope_lookup(prog, m, &segs[0].name) {
                if is_type_item(prog, id) {
                    out.push((segs[0].span, Sym::Item(id)));
                }
            }
        }
        2 => {
            if let Some(ScopeEntry::Module(md)) = prog.module(m).scope.get(&segs[0].name) {
                out.push((segs[0].span, Sym::Module(*md)));
                if let Some(ScopeEntry::Item(id)) = prog.module(*md).scope.get(&segs[1].name) {
                    if prog.item(*id).module == *md {
                        out.push((segs[1].span, Sym::Item(*id)));
                    }
                }
            }
        }
        _ => {}
    }
}

// ---------------------------------------------------------------------------
// The symbol at a position
// ---------------------------------------------------------------------------

fn target_sym(t: RefTarget) -> Sym {
    match t {
        RefTarget::Item(id) => Sym::Item(id),
        RefTarget::Variant(id, v) => Sym::Variant(id, v),
        RefTarget::Field(id, f) => Sym::Field(id, f),
        RefTarget::Param(id, p) => Sym::Param(id, p),
    }
}

/// The symbol whose name is at `off` in file `idx`, and the name's span.
pub fn symbol_at(p: &Project, idx: usize, off: u32) -> Option<(Sym, Span)> {
    let prog = p.program();
    let m = p.files[idx].mod_id;
    if let Some((owner, body)) = body_at(p, m, off) {
        for (bi, b) in body.bindings.iter().enumerate() {
            if touches(b.span, off) && !b.span.is_empty() {
                return Some((Sym::Local(owner, BindingId(bi as u32)), b.span));
            }
        }
        for (bi, uses) in body.binding_uses.iter().enumerate() {
            if let Some(s) = uses.iter().find(|s| touches(**s, off)) {
                return Some((Sym::Local(owner, BindingId(bi as u32)), *s));
            }
        }
        if let Some((t, s)) = body.refs.iter().find(|(_, s)| touches(*s, off)) {
            return Some((target_sym(*t), *s));
        }
        if let Some(node) = prog.item_ast(owner) {
            let e = innermost_expr(node, &|e| touches(e.span, off) && matches!(e.kind, ExprKind::Name(_)));
            if let Some(e) = e {
                if let Some(Res::Module(md)) = body.res.get(&e.id) {
                    return Some((Sym::Module(*md), e.span));
                }
            }
        }
    }
    // Declarations.
    for id in module_items(prog, m) {
        let it = prog.item(id);
        if touches(it.name_span, off) && !it.name_span.is_empty() {
            return Some((Sym::Item(id), it.name_span));
        }
        let Some(node) = prog.item_ast(id) else { continue };
        match &node.kind {
            ast::ItemKind::Struct(s) => {
                for (i, f) in s.fields.iter().enumerate() {
                    if touches(f.name.span, off) {
                        return Some((Sym::Field(id, i as u32), f.name.span));
                    }
                }
            }
            ast::ItemKind::Enum(e) => {
                for (i, v) in e.variants.iter().enumerate() {
                    if touches(v.name.span, off) {
                        return Some((Sym::Variant(id, i as u32), v.name.span));
                    }
                }
            }
            ast::ItemKind::Fn(f) => {
                for (i, prm) in f.params.iter().enumerate() {
                    if touches(prm.name.span, off) {
                        return Some((Sym::Param(id, i as u32), prm.name.span));
                    }
                }
            }
            _ => {}
        }
    }
    for imp in &prog.module(m).imports {
        if touches(imp.span, off) {
            let sym = match imp.target {
                ScopeEntry::Item(id) => Sym::Item(id),
                ScopeEntry::Module(md) => Sym::Module(md),
            };
            // `use a.{x as y}`: the span may cover both names.
            return Some((sym, imp.span));
        }
    }
    type_refs(prog, m).into_iter().find(|(s, _)| touches(*s, off)).map(|(s, sym)| (sym, s))
}

/// The name a symbol is written with.
pub fn sym_name(p: &Project, sym: Sym) -> String {
    let prog = p.program();
    match sym {
        Sym::Item(id) => prog.item(id).name.clone(),
        Sym::Variant(id, v) => prog.enum_def(id).and_then(|e| e.variants.get(v as usize)).map(|v| v.name.clone()).unwrap_or_default(),
        Sym::Field(id, f) => prog.struct_def(id).and_then(|s| s.fields.get(f as usize)).map(|f| f.name.clone()).unwrap_or_default(),
        Sym::Param(id, i) => prog.fn_sig(id).and_then(|f| f.params.get(i as usize)).map(|p| p.name.clone()).unwrap_or_default(),
        Sym::Local(owner, b) => p.checked.bodies.get(&owner).map(|bd| bd.binding(b).name.clone()).unwrap_or_default(),
        Sym::Module(md) => prog.module(md).name.rsplit('.').next().unwrap_or("").to_string(),
    }
}

/// Where a symbol is declared: (module, span of the name).
pub fn definition(p: &Project, sym: Sym) -> Option<(ModId, Span)> {
    let prog = p.program();
    match sym {
        Sym::Item(id) => Some((prog.item(id).module, prog.item(id).name_span)),
        Sym::Variant(id, v) => match &prog.item_ast(id)?.kind {
            ast::ItemKind::Enum(e) => Some((prog.item(id).module, e.variants.get(v as usize)?.name.span)),
            _ => None,
        },
        Sym::Field(id, f) => match &prog.item_ast(id)?.kind {
            ast::ItemKind::Struct(s) => Some((prog.item(id).module, s.fields.get(f as usize)?.name.span)),
            _ => None,
        },
        Sym::Param(id, i) => {
            let f = prog.fn_ast(id)?;
            Some((prog.item(id).module, f.params.get(i as usize)?.name.span))
        }
        Sym::Local(owner, b) => {
            let body = p.checked.bodies.get(&owner)?;
            Some((prog.item(owner).module, body.binding(b).span))
        }
        Sym::Module(md) => Some((md, Span::empty(0))),
    }
}

/// For a parameter binding of a function body, the parameter symbol.
pub fn param_of_local(p: &Project, owner: ItemId, b: BindingId) -> Option<Sym> {
    let body = p.checked.bodies.get(&owner)?;
    match body.binding(b).kind {
        BindingKind::Param(i) if p.program().fn_sig(owner).is_some() => Some(Sym::Param(owner, i)),
        _ => None,
    }
}

/// The binding of parameter `i` in a function's own body.
fn param_binding(p: &Project, owner: ItemId, i: u32) -> Option<BindingId> {
    let body = p.checked.bodies.get(&owner)?;
    body.bindings.iter().position(|b| b.kind == BindingKind::Param(i)).map(|x| BindingId(x as u32))
}

/// Every occurrence of a symbol in the project's files, declaration
/// included, in file and position order. Occurrences whose text differs
/// from the symbol's name (a use through `as`) are left out.
pub fn occurrences(p: &Project, sym: Sym) -> Vec<Occurrence> {
    let prog = p.program();
    let name = sym_name(p, sym);
    let mut out: Vec<(ModId, Span, Role)> = Vec::new();
    let local_like = match sym {
        Sym::Local(owner, b) => match param_of_local(p, owner, b) {
            Some(ps) => ps,
            None => sym,
        },
        _ => sym,
    };
    match local_like {
        Sym::Local(owner, b) => {
            if let Some(body) = p.checked.bodies.get(&owner) {
                let m = prog.item(owner).module;
                out.push((m, body.binding(b).span, Role::Decl));
                for s in body.binding_uses.get(b.index()).into_iter().flatten() {
                    out.push((m, *s, Role::Use));
                }
            }
        }
        Sym::Param(fid, i) => {
            if let Some((m, s)) = definition(p, local_like) {
                out.push((m, s, Role::Decl));
            }
            if let (Some(b), Some(body)) = (param_binding(p, fid, i), p.checked.bodies.get(&fid)) {
                let m = prog.item(fid).module;
                for s in body.binding_uses.get(b.index()).into_iter().flatten() {
                    out.push((m, *s, Role::Use));
                }
            }
            refs_to(p, RefTarget::Param(fid, i), &mut out);
        }
        Sym::Item(id) => {
            if let Some((m, s)) = definition(p, sym) {
                out.push((m, s, Role::Decl));
            }
            refs_to(p, RefTarget::Item(id), &mut out);
            for f in &p.files {
                let module = prog.module(f.mod_id);
                for imp in &module.imports {
                    if imp.target == ScopeEntry::Item(id) {
                        // The original name inside the import's span.
                        let text = module.file.slice(imp.span);
                        if let Some(i) = find_word(text, &name) {
                            let s = imp.span.start + i as u32;
                            out.push((f.mod_id, Span { start: s, end: s + name.len() as u32 }, Role::Import));
                        }
                    }
                }
                if is_type_item(prog, id) {
                    for (s, t) in type_refs(prog, f.mod_id) {
                        if t == sym {
                            out.push((f.mod_id, s, Role::Use));
                        }
                    }
                }
            }
        }
        Sym::Variant(id, v) => {
            if let Some((m, s)) = definition(p, sym) {
                out.push((m, s, Role::Decl));
            }
            refs_to(p, RefTarget::Variant(id, v), &mut out);
        }
        Sym::Field(id, f) => {
            if let Some((m, s)) = definition(p, sym) {
                out.push((m, s, Role::Decl));
            }
            refs_to(p, RefTarget::Field(id, f), &mut out);
        }
        Sym::Module(md) => {
            for f in &p.files {
                let module = prog.module(f.mod_id);
                for imp in &module.imports {
                    if imp.target == ScopeEntry::Module(md) {
                        out.push((f.mod_id, imp.span, Role::Import));
                    }
                }
                for (s, t) in type_refs(prog, f.mod_id) {
                    if t == sym {
                        out.push((f.mod_id, s, Role::Use));
                    }
                }
            }
            for (owner, body) in &p.checked.bodies {
                let m = prog.item(*owner).module;
                let Some(node) = prog.item_ast(*owner) else { continue };
                for e in all_exprs(node) {
                    if matches!(e.kind, ExprKind::Name(_)) && body.res.get(&e.id) == Some(&Res::Module(md)) {
                        out.push((m, e.span, Role::Use));
                    }
                }
            }
        }
    }
    let mut occ: Vec<Occurrence> = Vec::new();
    for (m, span, role) in out {
        let Some(file) = p.files.iter().position(|f| f.mod_id == m) else { continue };
        let text = prog.module(m).file.slice(span);
        if role != Role::Import && !matches!(sym, Sym::Module(_)) && text != name {
            continue;
        }
        occ.push(Occurrence { file, span, role });
    }
    occ.sort_by_key(|o| (o.file, o.span.start, o.span.end));
    occ.dedup_by_key(|o| (o.file, o.span.start, o.span.end));
    occ
}

fn refs_to(p: &Project, t: RefTarget, out: &mut Vec<(ModId, Span, Role)>) {
    for body in p.checked.bodies.values() {
        let Some(m) = body.module else { continue };
        for (rt, s) in &body.refs {
            if *rt == t {
                out.push((m, *s, Role::Use));
            }
        }
    }
}

/// The byte index of `word` in `text` as a whole word.
fn find_word(text: &str, word: &str) -> Option<usize> {
    let mut from = 0;
    while let Some(i) = text[from..].find(word) {
        let s = from + i;
        let e = s + word.len();
        let before = text[..s].chars().next_back().is_none_or(|c| !crate::text::is_ident_char(c));
        let after = text[e..].chars().next().is_none_or(|c| !crate::text::is_ident_char(c));
        if before && after {
            return Some(s);
        }
        from = e;
    }
    None
}

// ---------------------------------------------------------------------------
// Locals in scope
// ---------------------------------------------------------------------------

/// The local names visible at `off` inside `item`, outermost first: the
/// parameters, then `let` bindings, `for`, `match` and lambda bindings on
/// the path to `off`.
pub fn visible_locals(item: &Item, off: u32) -> Vec<(String, Span)> {
    let mut out = Vec::new();
    match &item.kind {
        ast::ItemKind::Fn(f) => {
            if let Some(s) = &f.self_param {
                out.push(("self".to_string(), s.span));
            }
            for p in &f.params {
                out.push((p.name.name.clone(), p.name.span));
            }
            for e in f.requires.iter().chain(f.ensures.iter()) {
                scope_expr(e, off, &mut out);
            }
            if let Some(b) = &f.body {
                if touches(b.span, off) {
                    scope_block(b, off, &mut out);
                }
            }
        }
        ast::ItemKind::Test(t) => {
            for i in &t.inputs {
                out.push((i.name.name.clone(), i.name.span));
            }
            if touches(t.body.span, off) {
                scope_block(&t.body, off, &mut out);
            }
        }
        ast::ItemKind::Struct(s) => {
            for f in &s.fields {
                out.push((f.name.name.clone(), f.name.span));
            }
        }
        _ => {}
    }
    out.retain(|(n, _)| !n.is_empty() && n != "_");
    out
}

fn add_pat(p: &Pat, out: &mut Vec<(String, Span)>) {
    for id in visit::pattern_bindings(p) {
        out.push((id.name.clone(), id.span));
    }
}

fn scope_block(b: &ast::Block, off: u32, out: &mut Vec<(String, Span)>) {
    for s in &b.stmts {
        if s.span.start > off {
            break;
        }
        match &s.kind {
            ast::StmtKind::Let { pat, value, .. } => {
                if touches(value.span, off) && value.span.start <= off {
                    scope_expr(value, off, out);
                } else if s.span.end <= off {
                    add_pat(pat, out);
                }
            }
            ast::StmtKind::Assign { target, value, .. } => {
                scope_expr(target, off, out);
                scope_expr(value, off, out);
            }
            ast::StmtKind::Expr(e) => scope_expr(e, off, out),
        }
    }
}

fn scope_expr(e: &Expr, off: u32, out: &mut Vec<(String, Span)>) {
    if !touches(e.span, off) {
        return;
    }
    match &e.kind {
        ExprKind::Lambda { params, body } => {
            for p in params {
                out.push((p.name.name.clone(), p.name.span));
            }
            scope_expr(body, off, out);
        }
        ExprKind::For { pat, iter, body } => {
            if touches(body.span, off) {
                add_pat(pat, out);
                scope_block(body, off, out);
            } else {
                scope_expr(iter, off, out);
            }
        }
        ExprKind::Match { scrutinee, arms, .. } => {
            scope_expr(scrutinee, off, out);
            for a in arms {
                if touches(a.span, off) && off > a.pat.span.end {
                    add_pat(&a.pat, out);
                    if let Some(g) = &a.guard {
                        scope_expr(g, off, out);
                    }
                    scope_expr(&a.body, off, out);
                }
            }
        }
        ExprKind::If { cond, then_block, else_branch } => {
            scope_expr(cond, off, out);
            if touches(then_block.span, off) {
                scope_block(then_block, off, out);
            }
            if let Some(x) = else_branch {
                scope_expr(x, off, out);
            }
        }
        ExprKind::While { cond, body } => {
            scope_expr(cond, off, out);
            if touches(body.span, off) {
                scope_block(body, off, out);
            }
        }
        ExprKind::Block(b) | ExprKind::Scope(b) => scope_block(b, off, out),
        _ => {
            for c in children(e) {
                scope_expr(c, off, out);
            }
        }
    }
}

/// The binding of `body` declared at `span` (a name from [`visible_locals`]).
pub fn binding_at(body: &Body, span: Span) -> Option<BindingId> {
    body.bindings.iter().position(|b| b.span == span).map(|i| BindingId(i as u32))
}
