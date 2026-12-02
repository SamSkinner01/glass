//! `Show`: printing values the way Glass writes them (LANGUAGE.md §3 "Printing"), driven by
//! the IR's type metadata. Iterative, so deep recursive values print without recursion.

use crate::value::{Handle, Value};
use glass_ir::{BuiltinEnum, Type, TypeId, TypeTable};
use glass_runtime::show as rshow;
use std::fmt::Write as _;

enum W<'a> {
    V(&'a Value, TypeId),
    S(&'static str),
    N(&'a str),
}

/// `"${v}"`: a top-level `String` or `Char` prints as itself; everything else as written.
pub fn show(types: &TypeTable, v: &Value, ty: TypeId) -> String {
    let mut out = String::new();
    write_show(&mut out, types, v, ty, true, usize::MAX);
    out
}

/// The nested form: strings and chars quoted (`"a"`, `'b'`), as inside a list.
pub fn show_quoted(types: &TypeTable, v: &Value, ty: TypeId) -> String {
    let mut out = String::new();
    write_show(&mut out, types, v, ty, false, usize::MAX);
    out
}

/// The nested form, cut at about `max` bytes with `…` (stack traces, power-assert).
pub fn show_limited(types: &TypeTable, v: &Value, ty: TypeId, max: usize) -> String {
    let mut out = String::new();
    write_show(&mut out, types, v, ty, false, max);
    out
}

/// Writes `v` (of type `ty`) to `out`. `top` makes a top-level String or Char print bare.
pub fn write_show(
    out: &mut String,
    types: &TypeTable,
    v: &Value,
    ty: TypeId,
    top: bool,
    max: usize,
) {
    if top {
        match v {
            Value::Str(s) => {
                out.push_str(s.as_str());
                return;
            }
            Value::Char(c) => {
                out.push(*c);
                return;
            }
            _ => {}
        }
    }
    let start = out.len();
    let mut stack: Vec<W> = vec![W::V(v, ty)];
    while let Some(w) = stack.pop() {
        if out.len() - start > max {
            let mut cut = start + max;
            while !out.is_char_boundary(cut) {
                cut -= 1;
            }
            out.truncate(cut);
            out.push('…');
            return;
        }
        match w {
            W::S(s) => out.push_str(s),
            W::N(s) => out.push_str(s),
            W::V(v, ty) => one(out, types, v, ty, &mut stack),
        }
    }
}

/// Pushes `items` separated by ", " (in order) onto the work stack.
fn push_seq<'a>(
    stack: &mut Vec<W<'a>>,
    items: impl DoubleEndedIterator<Item = W<'a>> + ExactSizeIterator,
) {
    let n = items.len();
    for (i, it) in items.rev().enumerate() {
        stack.push(it);
        if i + 1 < n {
            stack.push(W::S(", "));
        }
    }
}

fn one<'a>(
    out: &mut String,
    types: &'a TypeTable,
    v: &'a Value,
    ty: TypeId,
    stack: &mut Vec<W<'a>>,
) {
    match v {
        Value::Uninit => out.push_str("<not evaluated>"),
        Value::Unit => out.push_str("()"),
        Value::Bool(b) => out.push_str(rshow::bool(*b)),
        Value::Int(i) => {
            let _ = write!(out, "{i}");
        }
        Value::Float(f) => rshow::write_float(out, *f),
        Value::Char(c) => rshow::write_quoted_char(out, *c),
        Value::Str(s) => rshow::write_quoted_str(out, s.as_str()),
        Value::Bytes(b) => {
            out.push_str("Bytes.from([");
            for (i, x) in b.as_slice().iter().enumerate() {
                if i > 0 {
                    out.push_str(", ");
                }
                let _ = write!(out, "{x}");
            }
            out.push_str("])");
        }
        Value::List(o) => {
            let elem = match types.get(ty) {
                Type::List(e) => *e,
                _ => ty,
            };
            out.push('[');
            stack.push(W::S("]"));
            push_seq(stack, o.0.iter().map(|x| W::V(x, elem)));
        }
        Value::Set(s) => {
            let elem = match types.get(ty) {
                Type::Set(e) => *e,
                _ => ty,
            };
            out.push_str("Set.from([");
            stack.push(W::S("])"));
            push_seq(stack, s.iter().map(|x| W::V(x, elem)));
        }
        Value::Map(m) => {
            let (kt, vt) = match types.get(ty) {
                Type::Map(k, v) => (*k, *v),
                _ => (ty, ty),
            };
            if m.is_empty() {
                out.push_str("[:]");
                return;
            }
            out.push('[');
            stack.push(W::S("]"));
            let n = m.len();
            for (i, (k, v)) in m.iter().enumerate().rev() {
                stack.push(W::V(v, vt));
                stack.push(W::S(": "));
                stack.push(W::V(k, kt));
                if i > 0 && i < n {
                    stack.push(W::S(", "));
                }
            }
        }
        Value::Record(o) => match types.get(ty) {
            Type::Tuple(es) => {
                out.push('(');
                stack.push(W::S(if es.len() == 1 { ",)" } else { ")" }));
                push_seq(stack, o.0.iter().zip(es.iter()).map(|(x, t)| W::V(x, *t)));
            }
            Type::Struct(_) => {
                let d = types.struct_def(ty);
                out.push_str(&d.name);
                if d.fields.is_empty() {
                    out.push_str(" {}");
                    return;
                }
                out.push_str(" { ");
                stack.push(W::S(" }"));
                let n = d.fields.len();
                for (i, (x, f)) in o.0.iter().zip(d.fields.iter()).enumerate().rev() {
                    stack.push(W::V(x, f.ty));
                    stack.push(W::S(": "));
                    stack.push(W::N(&f.name));
                    if i > 0 && i < n {
                        stack.push(W::S(", "));
                    }
                }
            }
            _ => out.push_str("<record>"),
        },
        Value::Enum(tag, payload) => {
            if types.enum_id(ty).is_none() {
                out.push_str("<enum>");
                return;
            }
            let d = types.enum_def(ty);
            let Some(var) = d.variants.get(*tag as usize) else {
                out.push_str("<bad variant>");
                return;
            };
            let fields = payload.as_ref().map_or(&[][..], |p| &p.0[..]);
            match d.builtin {
                Some(BuiltinEnum::Option) | Some(BuiltinEnum::Result) => {
                    out.push_str(&var.name);
                    if let (Some(x), Some(f)) = (fields.first(), var.fields.first()) {
                        out.push('(');
                        stack.push(W::S(")"));
                        stack.push(W::V(x, f.ty));
                    }
                }
                _ => {
                    out.push_str(&d.name);
                    out.push('.');
                    out.push_str(&var.name);
                    if var.fields.is_empty() {
                        return;
                    }
                    out.push('(');
                    stack.push(W::S(")"));
                    let n = var.fields.len();
                    for (i, (x, f)) in fields.iter().zip(var.fields.iter()).enumerate().rev() {
                        stack.push(W::V(x, f.ty));
                        stack.push(W::S(": "));
                        stack.push(W::N(&f.name));
                        if i > 0 && i < n {
                            stack.push(W::S(", "));
                        }
                    }
                }
            }
        }
        Value::Closure(_) => out.push_str("<fn>"),
        Value::Task(_) => out.push_str("<task>"),
        Value::Scope(_) => out.push_str("<scope>"),
        Value::Atom(a) => {
            let inner = match types.get(ty) {
                Type::Atom(t) => *t,
                _ => ty,
            };
            let snapshot = a.borrow().clone();
            let mut s = String::new();
            write_show(&mut s, types, &snapshot, inner, false, 200);
            let _ = write!(out, "Atom.new({s})");
        }
        Value::Handle(h) => match &**h {
            Handle::Regex(r) => {
                out.push_str("Regex(");
                rshow::write_quoted_str(out, r.as_str());
                out.push(')');
            }
            Handle::Conn(c) => {
                let _ = write!(out, "Conn({})", c.peer_addr().unwrap_or_default());
            }
            Handle::Instant(i) => {
                let _ = write!(out, "Instant({}ns)", i.nanos);
            }
            Handle::Server(s) => {
                let _ = write!(out, "Server(port: {})", s.port());
            }
            Handle::Listener(l) => {
                let _ = write!(out, "Listener(port: {})", l.port());
            }
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use glass_ir::{FieldDef, VariantDef};

    #[test]
    fn shows_like_glass() {
        let mut t = TypeTable::new();
        let point = t.new_struct(
            "Point",
            vec![
                FieldDef::new("x", TypeId::FLOAT),
                FieldDef::new("y", TypeId::FLOAT),
            ],
        );
        let p = Value::record(vec![Value::Float(1.0), Value::Float(2.0)]);
        assert_eq!(show(&t, &p, point), "Point { x: 1.0, y: 2.0 }");
        let shape = t.new_enum(
            "Shape",
            vec![
                VariantDef::new("Circle", vec![FieldDef::new("radius", TypeId::FLOAT)]),
                VariantDef::new("Empty", vec![]),
            ],
        );
        assert_eq!(
            show(&t, &Value::variant(0, vec![Value::Float(1.5)]), shape),
            "Shape.Circle(radius: 1.5)"
        );
        assert_eq!(show(&t, &Value::variant(1, vec![]), shape), "Shape.Empty");
        let os = t.option(TypeId::STRING);
        assert_eq!(show(&t, &Value::some(Value::str("hi")), os), "Some(\"hi\")");
        assert_eq!(show(&t, &Value::none(), os), "None");
        let m = t.map(TypeId::STRING, TypeId::INT);
        let mut mo = crate::value::MapObj::default();
        mo.insert(Value::str("a"), Value::Int(1));
        mo.insert(Value::str("b"), Value::Int(2));
        assert_eq!(show(&t, &Value::map(mo), m), "[\"a\": 1, \"b\": 2]");
        assert_eq!(show(&t, &Value::map(Default::default()), m), "[:]");
        let lc = t.list(TypeId::CHAR);
        assert_eq!(show(&t, &Value::list(vec![Value::Char('a')]), lc), "['a']");
        assert_eq!(show(&t, &Value::str("top"), TypeId::STRING), "top");
        let tup = t.tuple(vec![TypeId::INT, TypeId::STRING]);
        assert_eq!(
            show(
                &t,
                &Value::record(vec![Value::Int(1), Value::str("a")]),
                tup
            ),
            "(1, \"a\")"
        );
        let long = Value::list((0..1000).map(Value::Int).collect());
        let li = t.list(TypeId::INT);
        assert!(show_limited(&t, &long, li, 20).ends_with('…'));
    }
}
