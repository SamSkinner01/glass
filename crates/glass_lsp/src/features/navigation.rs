//! Go to definition, find references and document highlights.

use super::{file_of, location, Doc};
use crate::query::{self, Role};
use serde_json::{json, Value};

pub fn definition(d: &Doc, off: u32) -> Value {
    let Some((sym, _)) = query::symbol_at(d.p, d.idx, off) else { return Value::Null };
    let Some((m, span)) = query::definition(d.p, sym) else { return Value::Null };
    match file_of(d.p, m) {
        Some(f) => location(d.p, f, span),
        None => Value::Null,
    }
}

pub fn references(d: &Doc, off: u32, include_decl: bool) -> Value {
    let Some((sym, _)) = query::symbol_at(d.p, d.idx, off) else { return Value::Null };
    let locs: Vec<Value> = query::occurrences(d.p, sym)
        .into_iter()
        .filter(|o| include_decl || o.role != Role::Decl)
        .map(|o| location(d.p, o.file, o.span))
        .collect();
    Value::Array(locs)
}

pub fn highlight(d: &Doc, off: u32) -> Value {
    let Some((sym, _)) = query::symbol_at(d.p, d.idx, off) else { return Value::Null };
    let hs: Vec<Value> = query::occurrences(d.p, sym)
        .into_iter()
        .filter(|o| o.file == d.idx)
        .map(|o| json!({ "range": d.range(o.span), "kind": if o.role == Role::Decl { 3 } else { 2 } }))
        .collect();
    Value::Array(hs)
}
