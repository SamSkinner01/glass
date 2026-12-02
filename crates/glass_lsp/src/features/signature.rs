//! Signature help while typing arguments, marking the parameters that must
//! be named under the same-type rule (§4.4, E0207).

use super::Doc;
use crate::features::completion::{call_params, enclosing_call};
use crate::query;
use crate::text::utf16_len;
use glass_check::{Callee, Ty};
use glass_syntax::ast::ExprKind;
use serde_json::{json, Value};

/// Could two parameter types be the same type under some instantiation?
/// (The checker's rule: function types never collide; a type parameter
/// collides with any non-function type.)
pub fn collide(a: &Ty, b: &Ty) -> bool {
    if matches!(a, Ty::Fn(_)) || matches!(b, Ty::Fn(_)) {
        return false;
    }
    fn go(a: &Ty, b: &Ty) -> bool {
        match (a, b) {
            (Ty::Param(..), _) | (_, Ty::Param(..)) => true,
            (Ty::Error, _) | (_, Ty::Error) => false,
            (Ty::Tuple(xs), Ty::Tuple(ys)) if xs.len() == ys.len() => xs.iter().zip(ys).all(|(x, y)| go(x, y)),
            (Ty::Adt(i, xs), Ty::Adt(j, ys)) if xs.len() == ys.len() => i == j && xs.iter().zip(ys).all(|(x, y)| go(x, y)),
            (Ty::List(x), Ty::List(y)) | (Ty::Set(x), Ty::Set(y)) | (Ty::Option(x), Ty::Option(y)) | (Ty::Task(x), Ty::Task(y)) => go(x, y),
            (Ty::Map(a1, b1), Ty::Map(a2, b2)) | (Ty::Result(a1, b1), Ty::Result(a2, b2)) => go(a1, a2) && go(b1, b2),
            (Ty::Fn(f), Ty::Fn(g)) => {
                f.params.len() == g.params.len() && f.params.iter().zip(&g.params).all(|(x, y)| go(x, y)) && go(&f.ret, &g.ret)
            }
            _ => a == b,
        }
    }
    go(a, b)
}

/// For each parameter: must it be named when passed together with another
/// parameter it collides with?
pub fn must_name(params: &[(String, Ty)]) -> Vec<bool> {
    let mut out = vec![false; params.len()];
    for i in 0..params.len() {
        for j in i + 1..params.len() {
            if collide(&params[i].1, &params[j].1) {
                out[i] = true;
                out[j] = true;
            }
        }
    }
    out
}

pub fn signature_help(d: &Doc, off: u32) -> Option<Value> {
    let prog = d.prog();
    let (owner, body) = query::body_at(d.p, d.mid(), off)?;
    let node = prog.item_ast(owner)?;
    let call = enclosing_call(node, off)?;
    let args = match &call.kind {
        ExprKind::Call { args, .. } | ExprKind::MethodCall { args, .. } => args,
        _ => return None,
    };
    let self_owner = query::owner_of_item(prog, owner);
    // A call through a function value: positional, never named.
    if let Some(info) = body.calls.get(&call.id) {
        if let Callee::Value { .. } = info.callee {
            let callee_ty = match &call.kind {
                ExprKind::Call { callee, .. } => body.expr_ty(callee.id).clone(),
                _ => Ty::Error,
            };
            if let Ty::Fn(f) = &callee_ty {
                let label = prog.ty_str(&callee_ty);
                let mut params = Vec::new();
                let mut pos = 3u32; // after `fn(`
                for t in &f.params {
                    let s = prog.ty_str(t);
                    let l = utf16_len(&s);
                    params.push(json!({ "label": [pos, pos + l] }));
                    pos += l + 2;
                }
                let active = args.iter().take_while(|a| a.span.end < off).count();
                return Some(json!({
                    "signatures": [{ "label": label, "parameters": params, "documentation": "a call through a function value: arguments are positional" }],
                    "activeSignature": 0,
                    "activeParameter": active,
                }));
            }
        }
    }
    let (params, fid) = call_params(prog, body, d.mid(), self_owner, call)?;
    let label = match fid {
        Some(id) => prog.fn_signature(id),
        None => {
            let name = match &call.kind {
                ExprKind::MethodCall { receiver, method, .. } => format!("{}.{}", d.slice(receiver.span), method.name),
                ExprKind::Call { callee, .. } => d.slice(callee.span).to_string(),
                _ => String::new(),
            };
            let ps: Vec<String> = params.iter().map(|(n, t)| format!("{n}: {}", prog.ty_str(t))).collect();
            format!("{name}({})", ps.join(", "))
        }
    };
    let must = must_name(&params);
    // Parameter label ranges inside the label (UTF-16 offsets).
    let open = label.find('(').unwrap_or(0);
    let mut search = open;
    let mut infos = Vec::new();
    for (i, (n, t)) in params.iter().enumerate() {
        let needle = format!("{n}: {}", prog.ty_str(t));
        let (s, e) = match label[search..].find(&needle) {
            Some(k) => {
                let s = search + k;
                search = s + needle.len();
                (s, s + needle.len())
            }
            None => (0, 0),
        };
        let mut info = json!({ "label": [utf16_len(&label[..s]), utf16_len(&label[..e])] });
        if must[i] {
            let others: Vec<String> = (0..params.len()).filter(|j| *j != i && collide(&params[i].1, &params[*j].1)).map(|j| format!("`{}`", params[j].0)).collect();
            info["documentation"] = json!({
                "kind": "markdown",
                "value": format!("**must be named** (`{n}: ...`) when passed with {}: same type, so positional arguments could be swapped", others.join(", ")),
            });
        }
        infos.push(info);
    }
    // Which parameter the cursor is on.
    let named_here = args.iter().find(|a| query::touches(a.span, off)).and_then(|a| a.name.as_ref()).map(|n| n.name.clone());
    let active = match named_here {
        Some(n) => params.iter().position(|(p, _)| *p == n).unwrap_or(0),
        None => {
            let named: Vec<&str> = args.iter().filter_map(|a| a.name.as_ref().map(|n| n.name.as_str())).collect();
            let before = args.iter().filter(|a| a.name.is_none() && a.span.end < off && !query::touches(a.span, off)).count();
            let before = before.max(comma_count(d, call, off).saturating_sub(args.iter().filter(|a| a.name.is_some() && a.span.end < off).count()));
            params.iter().enumerate().filter(|(_, (p, _))| !named.contains(&p.as_str())).nth(before).map(|(i, _)| i).unwrap_or(params.len())
        }
    };
    let mut doc = String::new();
    if let Some(id) = fid {
        if let Some(dc) = &prog.item(id).docs {
            doc.push_str(dc);
        }
    }
    let named: Vec<String> = params.iter().zip(&must).filter(|(_, m)| **m).map(|((n, _), _)| format!("`{n}`")).collect();
    if !named.is_empty() {
        if !doc.is_empty() {
            doc.push_str("\n\n");
        }
        doc.push_str(&format!("Must be named when passed together: {} (same-type rule, E0207).", named.join(", ")));
    }
    let mut sig = json!({ "label": label, "parameters": infos, "activeParameter": active });
    if !doc.is_empty() {
        sig["documentation"] = json!({ "kind": "markdown", "value": doc });
    }
    Some(json!({ "signatures": [sig], "activeSignature": 0, "activeParameter": active }))
}

/// Commas at the call's own depth between `(` and the cursor.
fn comma_count(d: &Doc, call: &glass_syntax::ast::Expr, off: u32) -> usize {
    let args_span = match &call.kind {
        ExprKind::Call { args_span, .. } | ExprKind::MethodCall { args_span, .. } => *args_span,
        _ => return 0,
    };
    let start = args_span.start as usize + 1;
    let end = (off as usize).min(d.text.len());
    if start >= end {
        return 0;
    }
    let mut depth = 0i32;
    let mut n = 0;
    let mut in_str = false;
    let mut prev = ' ';
    for c in d.text[start..end].chars() {
        if in_str {
            if c == '"' && prev != '\\' {
                in_str = false;
            }
        } else {
            match c {
                '"' => in_str = true,
                '(' | '[' | '{' => depth += 1,
                ')' | ']' | '}' => depth -= 1,
                ',' if depth == 0 => n += 1,
                _ => {}
            }
        }
        prev = c;
    }
    n
}
