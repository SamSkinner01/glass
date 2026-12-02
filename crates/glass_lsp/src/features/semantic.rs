//! Semantic tokens for names: what each identifier denotes, plus the
//! `effectful` modifier on calls that perform effects (network, disk,
//! clock, ...) so themes can highlight them. Keywords, literals and
//! comments are left to the TextMate / tree-sitter grammars.

use super::Doc;
use crate::query::{self, Sym};
use glass_check::{BindingKind, Body, Callee, ItemId, ItemKind, Program, ScopeEntry};
use glass_diag::Span;
use glass_syntax::ast::{self, ExprKind};
use rustc_hash::FxHashMap;
use serde_json::{json, Value};

pub const TOKEN_TYPES: &[&str] =
    &["namespace", "type", "struct", "enum", "enumMember", "function", "method", "property", "parameter", "variable", "typeParameter"];
pub const TOKEN_MODIFIERS: &[&str] = &["declaration", "readonly", "defaultLibrary", "effectful", "mutable"];

mod ty {
    pub const NAMESPACE: u32 = 0;
    pub const TYPE: u32 = 1;
    pub const STRUCT: u32 = 2;
    pub const ENUM: u32 = 3;
    pub const ENUM_MEMBER: u32 = 4;
    pub const FUNCTION: u32 = 5;
    pub const METHOD: u32 = 6;
    pub const PROPERTY: u32 = 7;
    pub const PARAMETER: u32 = 8;
    pub const VARIABLE: u32 = 9;
    pub const TYPE_PARAMETER: u32 = 10;
}
mod modi {
    pub const DECLARATION: u32 = 1;
    pub const READONLY: u32 = 2;
    pub const DEFAULT_LIBRARY: u32 = 4;
    pub const EFFECTFUL: u32 = 8;
    pub const MUTABLE: u32 = 16;
}

pub fn legend() -> Value {
    json!({ "tokenTypes": TOKEN_TYPES, "tokenModifiers": TOKEN_MODIFIERS })
}

struct Toks {
    map: FxHashMap<(u32, u32), (u32, u32)>,
}

impl Toks {
    fn add(&mut self, s: Span, t: u32, m: u32) {
        if s.is_empty() {
            return;
        }
        let e = self.map.entry((s.start, s.end)).or_insert((t, 0));
        e.1 |= m;
    }
    /// Adds a modifier to an existing token (or creates one).
    fn modify(&mut self, s: Span, t: u32, m: u32) {
        self.add(s, t, m);
    }
}

fn item_type(prog: &Program, id: ItemId) -> (u32, u32) {
    let std = if prog.is_std_item(id) { modi::DEFAULT_LIBRARY } else { 0 };
    match &prog.item(id).kind {
        ItemKind::Fn(f) => (if f.self_param.is_some() { ty::METHOD } else { ty::FUNCTION }, std),
        ItemKind::Struct(_) => (ty::STRUCT, std),
        ItemKind::Enum(_) => (ty::ENUM, std),
        ItemKind::Opaque(_) => (ty::TYPE, std),
        ItemKind::Const(_) => (ty::VARIABLE, std | modi::READONLY),
        ItemKind::Test(_) => (ty::FUNCTION, std),
    }
}

fn sym_type(prog: &Program, sym: Sym) -> (u32, u32) {
    match sym {
        Sym::Item(id) => item_type(prog, id),
        Sym::Variant(id, _) => (ty::ENUM_MEMBER, if prog.is_std_item(id) { modi::DEFAULT_LIBRARY } else { 0 }),
        Sym::Field(..) => (ty::PROPERTY, 0),
        Sym::Param(..) => (ty::PARAMETER, 0),
        Sym::Local(..) => (ty::VARIABLE, 0),
        Sym::Module(_) => (ty::NAMESPACE, 0),
    }
}

pub fn semantic_tokens(d: &Doc) -> Value {
    let prog = d.prog();
    let m = d.mid();
    let mut t = Toks { map: FxHashMap::default() };
    // Declarations.
    for id in query::module_items(prog, m) {
        let it = prog.item(id);
        if !matches!(it.kind, ItemKind::Test(_)) {
            let (k, md) = item_type(prog, id);
            t.add(it.name_span, k, md | modi::DECLARATION);
        }
        let Some(node) = prog.item_ast(id) else { continue };
        let generics: &[ast::GenericParam] = match &node.kind {
            ast::ItemKind::Fn(f) => &f.generics,
            ast::ItemKind::Struct(s) => &s.generics,
            ast::ItemKind::Enum(e) => &e.generics,
            _ => &[],
        };
        for g in generics {
            t.add(g.name.span, ty::TYPE_PARAMETER, modi::DECLARATION);
        }
        match &node.kind {
            ast::ItemKind::Struct(s) => s.fields.iter().for_each(|f| t.add(f.name.span, ty::PROPERTY, modi::DECLARATION)),
            ast::ItemKind::Enum(e) => {
                for v in &e.variants {
                    t.add(v.name.span, ty::ENUM_MEMBER, modi::DECLARATION);
                    for f in v.fields.iter().flatten() {
                        t.add(f.name.span, ty::PROPERTY, modi::DECLARATION);
                    }
                }
            }
            ast::ItemKind::Fn(f) => f.params.iter().for_each(|p| t.add(p.name.span, ty::PARAMETER, modi::DECLARATION)),
            _ => {}
        }
        if let Some(body) = d.p.checked.bodies.get(&id) {
            body_tokens(prog, body, node, &mut t);
        }
    }
    // `use` lines.
    let ast = d.p.ast(d.idx);
    for item in &ast.items {
        if let ast::ItemKind::Use(u) = &item.kind {
            for s in &u.path.segments {
                t.add(s.span, ty::NAMESPACE, 0);
            }
            for ui in u.items.iter().flatten() {
                let local = ui.alias.as_ref().unwrap_or(&ui.name);
                if let Some(ScopeEntry::Item(id)) = prog.module(m).scope.get(&local.name) {
                    let (k, md) = item_type(prog, *id);
                    t.add(ui.name.span, k, md);
                    if let Some(a) = &ui.alias {
                        t.add(a.span, k, md);
                    }
                }
            }
        }
    }
    // Type names in signatures and annotations.
    for (s, sym) in query::type_refs(prog, m) {
        let (k, md) = sym_type(prog, sym);
        t.add(s, k, md);
    }
    encode(d, t)
}

fn body_tokens(prog: &Program, body: &Body, node: &ast::Item, t: &mut Toks) {
    for b in &body.bindings {
        if b.kind == BindingKind::SelfParam || b.span.is_empty() {
            continue;
        }
        let k = if matches!(b.kind, BindingKind::Param(_) | BindingKind::LambdaParam | BindingKind::TestInput) { ty::PARAMETER } else { ty::VARIABLE };
        let m = if b.is_var { modi::MUTABLE } else { 0 };
        t.add(b.span, k, m | modi::DECLARATION);
    }
    for (bi, uses) in body.binding_uses.iter().enumerate() {
        let b = &body.bindings[bi];
        if b.kind == BindingKind::SelfParam {
            continue;
        }
        let k = if matches!(b.kind, BindingKind::Param(_) | BindingKind::LambdaParam | BindingKind::TestInput) { ty::PARAMETER } else { ty::VARIABLE };
        let m = if b.is_var { modi::MUTABLE } else { 0 };
        for s in uses {
            t.add(*s, k, m);
        }
    }
    for (rt, s) in &body.refs {
        let sym = match rt {
            glass_check::RefTarget::Item(id) => Sym::Item(*id),
            glass_check::RefTarget::Variant(id, v) => Sym::Variant(*id, *v),
            glass_check::RefTarget::Field(id, f) => Sym::Field(*id, *f),
            glass_check::RefTarget::Param(id, p) => Sym::Param(*id, *p),
        };
        let (k, m) = sym_type(prog, sym);
        t.add(*s, k, m);
    }
    for e in query::all_exprs(node) {
        match &e.kind {
            ExprKind::Name(n) => {
                if let Some(glass_check::Res::Module(_)) = body.res.get(&e.id) {
                    t.add(n.span, ty::NAMESPACE, 0);
                }
            }
            ExprKind::Call { callee, .. } => {
                let Some(info) = body.calls.get(&e.id) else { continue };
                let name = match &callee.kind {
                    ExprKind::Name(n) => n.span,
                    _ => continue,
                };
                call_token(prog, info, name, t);
            }
            ExprKind::MethodCall { method, .. } => {
                if let Some(info) = body.calls.get(&e.id) {
                    call_token(prog, info, method.span, t);
                }
            }
            _ => {}
        }
    }
}

fn call_token(prog: &Program, info: &glass_check::CallInfo, name: Span, t: &mut Toks) {
    let effectful = !info.effects.user().is_empty();
    let (k, m) = match &info.callee {
        Callee::Fn(id) => item_type(prog, *id),
        Callee::Variant { .. } => (ty::ENUM_MEMBER, 0),
        Callee::Value { field: Some(_) } => (ty::PROPERTY, 0),
        Callee::Value { field: None } => (ty::VARIABLE, 0),
    };
    t.modify(name, k, m | if effectful { modi::EFFECTFUL } else { 0 });
}

fn encode(d: &Doc, t: Toks) -> Value {
    let mut toks: Vec<((u32, u32), (u32, u32))> = t.map.into_iter().collect();
    toks.sort_by_key(|((s, e), _)| (*s, std::cmp::Reverse(*e)));
    let mut data: Vec<u32> = Vec::with_capacity(toks.len() * 5);
    let (mut pl, mut pc) = (0u32, 0u32);
    let mut last_end = 0u32;
    for ((s, e), (k, m)) in toks {
        if s < last_end {
            continue; // overlapping (e.g. an import span); keep the first
        }
        let (sl, sc) = d.lines.position(d.text, s as usize);
        let (el, ec) = d.lines.position(d.text, e as usize);
        if sl != el || ec <= sc {
            continue;
        }
        let dl = sl - pl;
        let dc = if dl == 0 { sc - pc } else { sc };
        data.extend_from_slice(&[dl, dc, ec - sc, k, m]);
        pl = sl;
        pc = sc;
        last_end = e;
    }
    json!({ "data": data })
}
