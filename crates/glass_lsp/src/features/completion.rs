//! Completion (§5.2): after `.` the receiver's fields and methods (or a
//! module's items, or a type's variants and static functions); module names
//! in `use` paths; argument names in calls and field names in struct
//! literals; missing variants in `match`; and everywhere else the names in
//! scope and keywords.

use super::{code_block, Doc};
use crate::query::{self, contains, touches, Static};
use crate::text::{is_ident_char, word_end, word_start};
use glass_check::{AdtRef, Body, Callee, ItemId, ItemKind, Owner, PatRes, Program, ScopeEntry, Ty};
use glass_diag::Span;
use glass_syntax::ast::{self, Expr, ExprKind, PatKind};
use serde_json::{json, Value};
use std::collections::HashSet;

/// LSP `CompletionItemKind`s.
mod kind {
    pub const METHOD: u32 = 2;
    pub const FUNCTION: u32 = 3;
    pub const FIELD: u32 = 5;
    pub const VARIABLE: u32 = 6;
    pub const MODULE: u32 = 9;
    pub const PROPERTY: u32 = 10;
    pub const ENUM: u32 = 13;
    pub const KEYWORD: u32 = 14;
    pub const SNIPPET: u32 = 15;
    pub const ENUM_MEMBER: u32 = 20;
    pub const CONSTANT: u32 = 21;
    pub const STRUCT: u32 = 22;
    pub const TYPE_PARAMETER: u32 = 25;
}

#[derive(Clone, Copy, Default)]
pub struct Options {
    /// The client accepts snippet syntax in `insertText`.
    pub snippets: bool,
}

const EXPR_KEYWORDS: &[&str] = &[
    "let", "var", "if", "else", "match", "for", "in", "while", "break", "continue", "return", "true", "false", "fn", "scope", "spawn",
    "self",
];
const ITEM_KEYWORDS: &[&str] = &["fn", "pub", "struct", "enum", "impl", "use", "const", "test"];
const HEADER_KEYWORDS: &[&str] = &["uses", "requires", "ensures"];
const BUILTIN_TYPES: &[&str] = &["Int", "Float", "Bool", "Char", "String", "Bytes", "List", "Map", "Set", "Option", "Result"];

struct Out {
    items: Vec<Value>,
    seen: HashSet<String>,
}

impl Out {
    fn push(&mut self, v: Value) {
        let label = v["label"].as_str().unwrap_or("").to_string();
        if self.seen.insert(label) {
            self.items.push(v);
        }
    }
}

pub fn completion(d: &Doc, off: u32, opts: Options) -> Value {
    let mut out = Out { items: Vec::new(), seen: HashSet::new() };
    run(d, off as usize, opts, &mut out);
    json!({ "isIncomplete": false, "items": out.items })
}

fn run(d: &Doc, off: usize, opts: Options, out: &mut Out) {
    let text = d.text;
    let ast = d.p.ast(d.idx);
    if ast.comments.iter().any(|c| c.span.start as usize <= off && off <= c.span.end as usize && (c.span.start as usize) < off) {
        return;
    }
    let line_start = text[..off].rfind('\n').map(|i| i + 1).unwrap_or(0);
    let line_prefix = &text[line_start..off];
    let trimmed = line_prefix.trim_start();
    if let Some(rest) = trimmed.strip_prefix("use ") {
        use_paths(d, rest, out);
        return;
    }
    let ws = word_start(text, off);
    let item = query::item_at(d.prog(), d.mid(), off as u32);
    let node = item.and_then(|id| d.prog().item_ast(id));
    if let Some(n) = node {
        if in_string_text(n, off as u32) {
            return;
        }
    }
    let body = item.and_then(|id| d.p.checked.bodies.get(&id));
    if ws > 0 && text.as_bytes()[ws - 1] == b'.' && !(ws > 1 && text.as_bytes()[ws - 2] == b'.') {
        members(d, item, body, ws - 1, ws, off, opts, out);
        return;
    }
    let in_body = node.is_some_and(|n| in_code(n, off as u32));
    if let (Some(n), Some(b)) = (node, body) {
        if in_body {
            call_args(d, n, b, ws, off, out);
            struct_fields(d, n, b, ws, off, out);
            match_arms(d, n, b, line_start, off, opts, out);
        }
    }
    if in_body {
        if let (Some(n), Some(b)) = (node, body) {
            locals(d, n, b, off as u32, out);
        }
        scope_names(d, false, out);
        std_modules(d, out);
        for k in EXPR_KEYWORDS {
            out.push(json!({ "label": k, "kind": kind::KEYWORD, "sortText": format!("9{k}") }));
        }
        // The built-in constructors are names, not items in any scope.
        for (c, detail) in [("Some", "Option[T]"), ("None", "Option[T]"), ("Ok", "Result[T, E]"), ("Err", "Result[T, E]")] {
            out.push(json!({ "label": c, "kind": kind::ENUM_MEMBER, "detail": detail, "sortText": format!("5{c}") }));
        }
        builtin_types(out);
    } else {
        // Signatures, top level: types and item keywords.
        scope_names(d, true, out);
        builtin_types(out);
        if let Some(id) = item {
            if let Some(f) = d.prog().fn_sig(id) {
                for g in &f.generics {
                    out.push(json!({ "label": g.name, "kind": kind::TYPE_PARAMETER, "sortText": format!("1{}", g.name) }));
                }
            }
            for k in HEADER_KEYWORDS {
                out.push(json!({ "label": k, "kind": kind::KEYWORD, "sortText": format!("9{k}") }));
            }
        }
        if trimmed.chars().all(|c| is_ident_char(c) || c == ' ') {
            for k in ITEM_KEYWORDS {
                out.push(json!({ "label": k, "kind": kind::KEYWORD, "sortText": format!("9{k}") }));
            }
        }
    }
}

/// Is `off` in code (a body, a contract, a default) rather than a signature?
fn in_code(n: &ast::Item, off: u32) -> bool {
    match &n.kind {
        ast::ItemKind::Fn(f) => {
            f.body.as_ref().is_some_and(|b| touches(b.span, off) && off > b.span.start)
                || f.requires.iter().chain(f.ensures.iter()).any(|e| touches(e.span, off))
        }
        ast::ItemKind::Test(t) => touches(t.body.span, off) && off > t.body.span.start || t.requires.iter().any(|e| touches(e.span, off)),
        ast::ItemKind::Struct(s) => s.invariants.iter().any(|e| touches(e.span, off)),
        _ => false,
    }
}

/// Inside the literal text of a string (not an interpolation)?
fn in_string_text(n: &ast::Item, off: u32) -> bool {
    let Some(e) = query::innermost_expr(n, &|e| matches!(e.kind, ExprKind::Str(_)) && contains(e.span, off) && off > e.span.start) else {
        return false;
    };
    let ExprKind::Str(s) = &e.kind else { return false };
    !s.parts.iter().any(|p| match p {
        ast::StrPart::Interp(x) => touches(x.span, off) || (x.span.start <= off + 2 && off <= x.span.end + 1),
        _ => false,
    })
}

fn sort(prefix: char, label: &str) -> String {
    format!("{prefix}{label}")
}

// ---------------------------------------------------------------------------
// After `.`
// ---------------------------------------------------------------------------

#[allow(clippy::too_many_arguments)]
fn members(d: &Doc, item: Option<ItemId>, body: Option<&Body>, dot: usize, ws: usize, off: usize, opts: Options, out: &mut Out) {
    let prog = d.prog();
    let m = d.mid();
    let self_owner = item.and_then(|id| query::owner_of_item(prog, id));
    let call_follows = d.text[word_end(d.text, off)..].starts_with('(');
    let node = item.and_then(|id| prog.item_ast(id));
    let base = node.and_then(|n| {
        query::innermost_expr(n, &|e| match &e.kind {
            ExprKind::Field { base, name } | ExprKind::MethodCall { receiver: base, method: name, .. } => {
                (base.span.end as usize) <= dot && (name.span.start as usize) > dot && (name.span.start as usize) <= ws.max(dot + 1)
            }
            _ => false,
        })
    });
    let base: Option<&Expr> = base.map(|e| match &e.kind {
        ExprKind::Field { base, .. } | ExprKind::MethodCall { receiver: base, .. } => &**base,
        _ => e,
    });
    if let Some(b) = base {
        if let Some(st) = query::static_of(prog, body, m, self_owner, b) {
            return static_members(d, st, call_follows, opts, out);
        }
        if let Some(bd) = body {
            let ty = bd.expr_ty(b.id).clone();
            if !ty.is_error() {
                return value_members(prog, &ty, call_follows, opts, out);
            }
            // The base itself didn't type-check: try a local of that name.
            if let ExprKind::Name(n) = &b.kind {
                if let Some(t) = local_type(bd, &n.name, b.span.start) {
                    return value_members(prog, &t, call_follows, opts, out);
                }
            }
        }
        return;
    }
    // No tree node (unusual recovery): use the name before the dot.
    let ns = word_start(d.text, dot);
    let name = &d.text[ns..dot];
    if name.is_empty() {
        return;
    }
    if let Some(bd) = body {
        if let Some(t) = local_type(bd, name, ns as u32) {
            return value_members(prog, &t, call_follows, opts, out);
        }
    }
    let st = match query::scope_lookup(prog, m, name) {
        Some(ScopeEntry::Module(md)) => Some(Static::Module(md)),
        Some(ScopeEntry::Item(id)) if query::is_type_item(prog, id) => Some(Static::Type(Owner::Adt(id))),
        _ => glass_check::stdlib::builtin_impl_target(name).map(|b| Static::Type(Owner::Builtin(b))),
    };
    if let Some(st) = st {
        static_members(d, st, call_follows, opts, out);
    }
}

/// The type of the last local named `name` declared before `before`.
fn local_type(body: &Body, name: &str, before: u32) -> Option<Ty> {
    body.bindings.iter().rfind(|b| b.name == name && b.span.start < before && !b.ty.is_error()).map(|b| b.ty.clone())
}

fn call_snippet(name: &str, has_params: bool, call_follows: bool, opts: Options) -> (String, Option<u32>) {
    if call_follows {
        return (name.to_string(), None);
    }
    if !opts.snippets {
        return (name.to_string(), None);
    }
    if has_params {
        (format!("{name}($0)"), Some(2))
    } else {
        (format!("{name}()"), Some(2))
    }
}

fn fn_item(prog: &Program, id: ItemId, k: u32, sort_prefix: char, call_follows: bool, opts: Options) -> Value {
    let item = prog.item(id);
    let f = item.as_fn();
    let (insert, fmt) = call_snippet(&item.name, f.is_some_and(|f| !f.params.is_empty()), call_follows, opts);
    let mut v = json!({
        "label": item.name,
        "kind": k,
        "detail": prog.fn_signature(id),
        "sortText": sort(sort_prefix, &item.name),
        "insertText": insert,
    });
    if let Some(fmt) = fmt {
        v["insertTextFormat"] = json!(fmt);
        v["command"] = json!({ "title": "signature help", "command": "editor.action.triggerParameterHints" });
    }
    if let Some(doc) = &item.docs {
        v["documentation"] = json!({ "kind": "markdown", "value": doc });
    }
    if f.is_some_and(|f| !f.uses.user().is_empty()) {
        v["labelDetails"] = json!({ "description": format!("uses {}", f.unwrap().uses.user().to_list()) });
    }
    v
}

fn value_members(prog: &Program, ty: &Ty, call_follows: bool, opts: Options, out: &mut Out) {
    match ty {
        Ty::Tuple(ts) => {
            for (i, t) in ts.iter().enumerate() {
                out.push(json!({ "label": i.to_string(), "kind": kind::FIELD, "detail": prog.ty_str(t), "sortText": sort('0', &i.to_string()) }));
            }
        }
        Ty::Adt(id, args) => {
            if let Some(s) = prog.struct_def(*id) {
                for f in &s.fields {
                    let mut v = json!({
                        "label": f.name,
                        "kind": kind::FIELD,
                        "detail": prog.ty_str(&f.ty.subst(args)),
                        "sortText": sort('0', &f.name),
                    });
                    if let Some(doc) = &f.docs {
                        v["documentation"] = json!({ "kind": "markdown", "value": doc });
                    }
                    out.push(v);
                }
            }
        }
        _ => {}
    }
    let Some(owner) = prog.owner_of(ty) else { return };
    let Some(members) = prog.members_of(owner) else { return };
    for id in members.values() {
        if let Some(f) = prog.fn_sig(*id) {
            if f.self_param.is_some() {
                out.push(fn_item(prog, *id, kind::METHOD, '1', call_follows, opts));
            }
        }
    }
}

fn static_members(d: &Doc, st: Static, call_follows: bool, opts: Options, out: &mut Out) {
    let prog = d.prog();
    match st {
        Static::Module(md) => {
            let module = prog.module(md);
            let own = md == d.mid();
            for id in &module.items {
                let it = prog.item(*id);
                if (!it.is_pub && !own) || matches!(it.kind, ItemKind::Test(_)) {
                    continue;
                }
                out.push(item_completion(prog, *id, '1', call_follows, opts));
            }
        }
        Static::Type(owner) => {
            if let Owner::Adt(id) = owner {
                if let Some(e) = prog.enum_def(id) {
                    for v in &e.variants {
                        let mut item = json!({
                            "label": v.name,
                            "kind": kind::ENUM_MEMBER,
                            "detail": format!("{}.{}", prog.type_name(id), v.name),
                            "sortText": sort('0', &v.name),
                        });
                        if let Some(fs) = &v.fields {
                            let parts: Vec<String> = fs.iter().map(|f| format!("{}: {}", f.name, prog.ty_str(&f.ty))).collect();
                            item["detail"] = json!(format!("{}.{}({})", prog.type_name(id), v.name, parts.join(", ")));
                            if opts.snippets && !call_follows {
                                let args: Vec<String> = fs.iter().enumerate().map(|(i, f)| format!("{}: ${{{}}}", f.name, i + 1)).collect();
                                item["insertText"] = json!(format!("{}({})", v.name, args.join(", ")));
                                item["insertTextFormat"] = json!(2);
                            }
                        }
                        if let Some(doc) = &v.docs {
                            item["documentation"] = json!({ "kind": "markdown", "value": doc });
                        }
                        out.push(item);
                    }
                }
            }
            if let Some(members) = prog.members_of(owner) {
                for id in members.values() {
                    let it = prog.item(*id);
                    match &it.kind {
                        ItemKind::Fn(f) if f.self_param.is_none() => out.push(fn_item(prog, *id, kind::FUNCTION, '1', call_follows, opts)),
                        ItemKind::Const(c) => out.push(json!({
                            "label": it.name,
                            "kind": kind::CONSTANT,
                            "detail": prog.ty_str(&c.ty),
                            "sortText": sort('1', &it.name),
                        })),
                        _ => {}
                    }
                }
            }
        }
    }
}

/// A completion for a module-level item.
fn item_completion(prog: &Program, id: ItemId, sort_prefix: char, call_follows: bool, opts: Options) -> Value {
    let it = prog.item(id);
    let (k, detail) = match &it.kind {
        ItemKind::Fn(_) => return fn_item(prog, id, kind::FUNCTION, sort_prefix, call_follows, opts),
        ItemKind::Struct(_) => (kind::STRUCT, format!("struct {}", prog.type_name(id))),
        ItemKind::Enum(_) => (kind::ENUM, format!("enum {}", prog.type_name(id))),
        ItemKind::Opaque(_) => (kind::STRUCT, format!("type {}", prog.type_name(id))),
        ItemKind::Const(c) => (kind::CONSTANT, format!("const {}: {}", it.name, prog.ty_str(&c.ty))),
        ItemKind::Test(_) => (kind::FUNCTION, String::new()),
    };
    let mut v = json!({ "label": it.name, "kind": k, "detail": detail, "sortText": sort(sort_prefix, &it.name) });
    if let Some(doc) = &it.docs {
        v["documentation"] = json!({ "kind": "markdown", "value": doc });
    }
    v
}

// ---------------------------------------------------------------------------
// Names in scope
// ---------------------------------------------------------------------------

fn locals(d: &Doc, node: &ast::Item, body: &Body, off: u32, out: &mut Out) {
    let prog = d.prog();
    let names = query::visible_locals(node, off);
    // Innermost first, so shadowing picks the right type.
    for (name, span) in names.iter().rev() {
        let ty = query::binding_at(body, *span).map(|b| prog.ty_str(&body.binding(b).ty)).unwrap_or_default();
        out.push(json!({ "label": name, "kind": kind::VARIABLE, "detail": ty, "sortText": sort('0', name) }));
    }
}

fn scope_names(d: &Doc, types_only: bool, out: &mut Out) {
    let prog = d.prog();
    let m = d.mid();
    let mut names: Vec<(&String, &ScopeEntry, char)> = prog.module(m).scope.iter().map(|(n, e)| (n, e, '2')).collect();
    if let Some(p) = prog.prelude {
        names.extend(prog.module(p).scope.iter().map(|(n, e)| (n, e, '3')));
    }
    names.sort_by(|a, b| (a.2, a.0).cmp(&(b.2, b.0)));
    for (name, e, prefix) in names {
        match e {
            ScopeEntry::Item(id) => {
                let it = prog.item(*id);
                if matches!(it.kind, ItemKind::Test(_)) {
                    continue;
                }
                if types_only && !query::is_type_item(prog, *id) {
                    continue;
                }
                let mut v = item_completion(prog, *id, prefix, false, Options::default());
                v["label"] = json!(name);
                out.push(v);
            }
            ScopeEntry::Module(md) => {
                out.push(json!({ "label": name, "kind": kind::MODULE, "detail": format!("module {}", prog.module(*md).name), "sortText": sort(prefix, name) }));
            }
        }
    }
}

fn builtin_types(out: &mut Out) {
    for t in BUILTIN_TYPES {
        out.push(json!({ "label": t, "kind": kind::STRUCT, "detail": "built-in type", "sortText": sort('4', t) }));
    }
}

/// Standard modules that aren't imported yet: completing one adds the `use` line.
fn std_modules(d: &Doc, out: &mut Out) {
    let prog = d.prog();
    let module = prog.module(d.mid());
    let ast = d.p.ast(d.idx);
    // Insert after the last `use`, or at the top.
    let at = ast
        .items
        .iter()
        .filter(|i| matches!(i.kind, ast::ItemKind::Use(_)))
        .map(|i| i.span.end as usize)
        .max()
        .map(|e| d.text[e..].find('\n').map(|n| e + n + 1).unwrap_or(d.text.len()))
        .unwrap_or(0);
    for name in prog.std_modules.keys() {
        if module.scope.contains_key(name) || name.contains('.') {
            continue;
        }
        out.push(json!({
            "label": name,
            "kind": kind::MODULE,
            "detail": format!("std.{name} (adds `use std.{name}`)"),
            "sortText": sort('5', name),
            "additionalTextEdits": [{ "range": d.range(Span::empty(at)), "newText": format!("use std.{name}\n") }],
        }));
    }
}

// ---------------------------------------------------------------------------
// `use` paths
// ---------------------------------------------------------------------------

fn use_paths(d: &Doc, rest: &str, out: &mut Out) {
    let prog = d.prog();
    if let Some(brace) = rest.find('{') {
        // `use a.b.{x, |`: the module's public items.
        let path = rest[..brace].trim().trim_end_matches('.');
        let md = if let Some(s) = path.strip_prefix("std.") {
            prog.std_modules.get(s).copied()
        } else {
            d.p.files.iter().find(|f| f.meta.name == path).map(|f| f.mod_id)
        };
        if let Some(md) = md {
            for id in &prog.module(md).items {
                let it = prog.item(*id);
                if it.is_pub && !matches!(it.kind, ItemKind::Test(_)) {
                    out.push(item_completion(prog, *id, '1', true, Options::default()));
                }
            }
        }
        return;
    }
    let typed = rest.trim();
    let parent = match typed.rfind('.') {
        Some(i) => &typed[..i],
        None => "",
    };
    let mut names: Vec<(String, String)> = Vec::new();
    if parent.is_empty() {
        names.push(("std".into(), "the standard library".into()));
        if let Some(g) = &d.p.graph {
            for dep in g.root().deps.keys() {
                names.push((dep.clone(), "dependency".into()));
            }
        }
    }
    if parent == "std" {
        for n in prog.std_modules.keys() {
            names.push((n.clone(), format!("std.{n}")));
        }
    } else {
        // The package's own modules (and a dependency's, after its name).
        let dep = d.p.graph.as_ref().and_then(|g| g.root().deps.get(parent.split('.').next().unwrap_or("")).copied());
        for f in &d.p.files {
            let (full, base) = match dep {
                Some(pid) if f.meta.package == pid => (format!("{}.{}", parent.split('.').next().unwrap_or(""), f.meta.pkg_module), parent),
                _ if f.meta.report && f.mod_id != d.mid() => (f.meta.name.clone(), parent),
                _ => continue,
            };
            let rem = if base.is_empty() {
                full.as_str()
            } else {
                match full.strip_prefix(base).and_then(|r| r.strip_prefix('.')) {
                    Some(r) => r,
                    None => continue,
                }
            };
            let seg = rem.split('.').next().unwrap_or("");
            if !seg.is_empty() && d.p.files.iter().any(|_| true) {
                names.push((seg.to_string(), full.clone()));
            }
        }
    }
    for (n, detail) in names {
        out.push(json!({ "label": n, "kind": kind::MODULE, "detail": detail, "sortText": sort('1', &n) }));
    }
}

// ---------------------------------------------------------------------------
// Argument names, struct literal fields, match arms
// ---------------------------------------------------------------------------

/// Is `ws` the start of an argument or field: the previous non-space
/// character is one of `open`?
fn at_list_start(text: &str, ws: usize, open: &[char]) -> bool {
    text[..ws].trim_end().chars().next_back().is_some_and(|c| open.contains(&c))
}

/// A call's parameters (name, type) and the function called, if it is one.
pub type CallParams = (Vec<(String, Ty)>, Option<ItemId>);

/// The parameters (name, type) a call takes, for argument completion and
/// signature help. Resolved from the checker's call info, or from the
/// callee's name when the call didn't check.
pub fn call_params(prog: &Program, body: &Body, m: glass_check::ModId, self_owner: Option<Owner>, call: &Expr) -> Option<CallParams> {
    if let Some(info) = body.calls.get(&call.id) {
        match &info.callee {
            Callee::Fn(id) => {
                let f = prog.fn_sig(*id)?;
                return Some((f.params.iter().map(|p| (p.name.clone(), p.ty.clone())).collect(), Some(*id)));
            }
            Callee::Variant { adt: AdtRef::Item(id), variant } => {
                let v = prog.enum_def(*id)?.variants.get(*variant as usize)?;
                return Some((v.field_list().iter().map(|f| (f.name.clone(), f.ty.clone())).collect(), None));
            }
            _ => return None,
        }
    }
    let id = match &call.kind {
        ExprKind::Call { callee, .. } => match &callee.kind {
            ExprKind::Name(n) => match query::scope_lookup(prog, m, &n.name) {
                Some(ScopeEntry::Item(id)) => id,
                _ => return None,
            },
            _ => return None,
        },
        ExprKind::MethodCall { receiver, method, .. } => match query::static_of(prog, Some(body), m, self_owner, receiver) {
            Some(Static::Module(md)) => match prog.module(md).scope.get(&method.name) {
                Some(ScopeEntry::Item(id)) => *id,
                _ => return None,
            },
            Some(Static::Type(o)) => {
                if let Owner::Adt(t) = o {
                    if let Some(v) = prog.enum_def(t).and_then(|e| e.variants.iter().find(|v| v.name == method.name)) {
                        return Some((v.field_list().iter().map(|f| (f.name.clone(), f.ty.clone())).collect(), None));
                    }
                }
                *prog.members_of(o)?.get(&method.name)?
            }
            None => {
                let rt = body.expr_ty(receiver.id);
                let o = prog.owner_of(rt)?;
                *prog.members_of(o)?.get(&method.name)?
            }
        },
        _ => return None,
    };
    let f = prog.fn_sig(id)?;
    Some((f.params.iter().map(|p| (p.name.clone(), p.ty.clone())).collect(), Some(id)))
}

/// The innermost call whose argument list contains `off`.
pub fn enclosing_call(node: &ast::Item, off: u32) -> Option<&Expr> {
    query::innermost_expr(node, &|e| match &e.kind {
        ExprKind::Call { args_span, .. } | ExprKind::MethodCall { args_span, .. } => args_span.start < off && (off < args_span.end || args_span.is_empty()),
        _ => false,
    })
}

fn call_args(d: &Doc, node: &ast::Item, body: &Body, ws: usize, off: usize, out: &mut Out) {
    if !at_list_start(d.text, ws, &['(', ',']) {
        return;
    }
    let Some(call) = enclosing_call(node, off as u32) else { return };
    let prog = d.prog();
    let self_owner = body.item.and_then(|id| query::owner_of_item(prog, id));
    let Some((params, fid)) = call_params(prog, body, d.mid(), self_owner, call) else { return };
    let args = match &call.kind {
        ExprKind::Call { args, .. } | ExprKind::MethodCall { args, .. } => args,
        _ => return,
    };
    let mut filled: HashSet<String> = args.iter().filter_map(|a| a.name.as_ref().map(|n| n.name.clone())).collect();
    let positional = args.iter().filter(|a| a.name.is_none() && !touches(a.span, off as u32)).count();
    let mut left = positional;
    for (n, _) in &params {
        if left == 0 {
            break;
        }
        if !filled.contains(n) {
            filled.insert(n.clone());
            left -= 1;
        }
    }
    let must = super::signature::must_name(&params);
    for (i, (n, t)) in params.iter().enumerate() {
        if filled.contains(n) {
            continue;
        }
        let mut detail = prog.ty_str(t);
        if must[i] {
            detail.push_str(" (must be named)");
        }
        let mut v = json!({
            "label": format!("{n}:"),
            "kind": kind::PROPERTY,
            "detail": detail,
            "insertText": format!("{n}: "),
            "filterText": n,
            "sortText": format!("0{i:03}"),
            "preselect": i == 0,
        });
        if let Some(id) = fid {
            v["documentation"] = json!({ "kind": "markdown", "value": code_block(&prog.fn_signature(id)) });
        }
        out.push(v);
    }
}

fn struct_fields(d: &Doc, node: &ast::Item, body: &Body, ws: usize, off: usize, out: &mut Out) {
    if !at_list_start(d.text, ws, &['{', ',']) {
        return;
    }
    let Some(lit) = query::innermost_expr(node, &|e| matches!(&e.kind, ExprKind::StructLit { fields_span, .. } if fields_span.start < off as u32 && off as u32 <= fields_span.end))
    else {
        return;
    };
    let ExprKind::StructLit { path, fields, .. } = &lit.kind else { return };
    let prog = d.prog();
    let sid = match body.expr_ty(lit.id) {
        Ty::Adt(id, _) => Some(*id),
        _ => None,
    }
    .or_else(|| {
        body.refs.iter().find(|(_, s)| *s == path.last().span).and_then(|(t, _)| match t {
            glass_check::RefTarget::Item(id) => Some(*id),
            _ => None,
        })
    })
    .or_else(|| match query::scope_lookup(prog, d.mid(), &path.last().name) {
        Some(ScopeEntry::Item(id)) => Some(id),
        _ => None,
    });
    let Some(def) = sid.and_then(|id| prog.struct_def(id)) else { return };
    let given: HashSet<&str> = fields.iter().filter(|f| !touches(f.span, off as u32)).map(|f| f.name.name.as_str()).collect();
    for (i, f) in def.fields.iter().enumerate() {
        if given.contains(f.name.as_str()) {
            continue;
        }
        let mut detail = prog.ty_str(&f.ty);
        if f.has_default {
            detail.push_str(" (has a default)");
        }
        out.push(json!({
            "label": format!("{}:", f.name),
            "kind": kind::FIELD,
            "detail": detail,
            "insertText": format!("{}: ", f.name),
            "filterText": f.name,
            "sortText": format!("0{i:03}"),
        }));
    }
}

/// The variants a `match` doesn't handle yet, as arm patterns.
pub fn missing_arms(prog: &Program, body: &Body, scrutinee_ty: &Ty, arms: &[ast::MatchArm]) -> Vec<String> {
    let all: Vec<(String, u32)> = match scrutinee_ty {
        Ty::Adt(id, _) => match prog.enum_def(*id) {
            Some(e) => e
                .variants
                .iter()
                .enumerate()
                .map(|(i, v)| {
                    let path = format!("{}.{}", prog.type_name(*id), v.name);
                    let pat = match &v.fields {
                        Some(fs) => format!("{path}({})", fs.iter().map(|f| f.name.as_str()).collect::<Vec<_>>().join(", ")),
                        None => path,
                    };
                    (pat, i as u32)
                })
                .collect(),
            None => return Vec::new(),
        },
        Ty::Option(_) => vec![("None".into(), 0), ("Some(value)".into(), 1)],
        Ty::Result(_, _) => vec![("Ok(value)".into(), 0), ("Err(error)".into(), 1)],
        Ty::Bool => vec![("true".into(), 1), ("false".into(), 0)],
        _ => return Vec::new(),
    };
    let mut covered: HashSet<u32> = HashSet::new();
    fn cover(p: &ast::Pat, body: &Body, covered: &mut HashSet<u32>, n: u32) {
        match &p.kind {
            PatKind::Wildcard | PatKind::Binding(_) => {
                for i in 0..n {
                    covered.insert(i);
                }
            }
            PatKind::Or(ps) => ps.iter().for_each(|q| cover(q, body, covered, n)),
            PatKind::Lit(ast::LitPat::Bool(b)) => {
                covered.insert(u32::from(*b));
            }
            PatKind::Variant { args, .. } => {
                // Only a variant whose payload is matched in full covers it.
                let full = args.as_ref().is_none_or(|a| {
                    a.rest.is_some() || a.fields.iter().all(|f| matches!(f.pat.kind, PatKind::Wildcard | PatKind::Binding(_)))
                });
                if let (true, Some(PatRes::Variant { variant, .. })) = (full, body.pat_res.get(&p.id)) {
                    covered.insert(*variant);
                }
            }
            _ => {}
        }
    }
    for a in arms.iter().filter(|a| a.guard.is_none()) {
        cover(&a.pat, body, &mut covered, all.len() as u32);
    }
    all.into_iter().filter(|(_, i)| !covered.contains(i)).map(|(p, _)| p).collect()
}

#[allow(clippy::too_many_arguments)]
fn match_arms(d: &Doc, node: &ast::Item, body: &Body, line_start: usize, off: usize, opts: Options, out: &mut Out) {
    let o = off as u32;
    let Some(m) = query::innermost_expr(node, &|e| matches!(&e.kind, ExprKind::Match { body_span, .. } if body_span.start < o && o < body_span.end))
    else {
        return;
    };
    let ExprKind::Match { scrutinee, arms, .. } = &m.kind else { return };
    // Inside an arm's guard or body: not a pattern position.
    if arms.iter().any(|a| o > a.pat.span.end && o <= a.span.end) {
        return;
    }
    // The pattern typed so far (`Shape.Re`).
    let mut ps = off;
    while ps > line_start {
        let c = d.text[..ps].chars().next_back().unwrap();
        if is_ident_char(c) || c == '.' {
            ps -= c.len_utf8();
        } else {
            break;
        }
    }
    if !d.text[line_start..ps].trim().is_empty() {
        return;
    }
    let prog = d.prog();
    let ty = body.expr_ty(scrutinee.id);
    let missing = missing_arms(prog, body, ty, arms);
    let range = d.range(Span::new(ps, off));
    for (i, pat) in missing.iter().enumerate() {
        let new_text = if opts.snippets { format!("{pat} => ${{0:todo()}},") } else { format!("{pat} => todo(),") };
        let mut v = json!({
            "label": pat,
            "kind": kind::ENUM_MEMBER,
            "detail": format!("missing arm of the match on `{}`", prog.ty_str(ty)),
            "filterText": pat,
            "sortText": format!("0{i:03}"),
            "textEdit": { "range": range, "newText": new_text },
            "preselect": i == 0,
        });
        if opts.snippets {
            v["insertTextFormat"] = json!(2);
        }
        out.push(v);
    }
    if missing.len() > 1 {
        let indent: String = d.text[line_start..ps].to_string();
        let all: Vec<String> = missing.iter().map(|p| format!("{p} => todo(),")).collect();
        out.push(json!({
            "label": "all missing arms",
            "kind": kind::SNIPPET,
            "detail": format!("{} arms", missing.len()),
            "filterText": d.text[ps..off].to_string(),
            "sortText": "0zzz",
            "textEdit": { "range": range, "newText": all.join(&format!("\n{indent}")) },
        }));
    }
}
