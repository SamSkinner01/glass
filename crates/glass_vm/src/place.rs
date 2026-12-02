//! Places: reading and writing `a.b[i].c[k]` with copy-on-write at every level.
//!
//! Writing goes through `Rc::make_mut` at each step: a container held only by this place is
//! changed in place, and a shared one is copied first (so other holders keep the old value).
//! This is what makes `m[k].push(x)` O(1) amortized while keeping value semantics.

use crate::bytecode::{CPlace, CProj};
use crate::report::Fault;
use crate::show::show_quoted;
use crate::value::{type_confusion, Value};
use crate::vm::{concat, index_fault};
use glass_ir::{BinOp, TypeId, TypeTable};
use glass_runtime::num::{float, int};
use glass_runtime::RtResult;
use std::rc::Rc;

fn missing_key(types: &TypeTable, k: &Value, kty: TypeId) -> Fault {
    Fault::new(
        "R0004",
        format!("key {} is not in the map", show_quoted(types, k, kty)),
    )
    .note("use `.get(key)` for an Option, or check `contains_key` first")
}

/// Reads the value at a place (a clone of it).
pub(crate) fn read_place(
    regs: &[Value],
    base: usize,
    place: &CPlace,
    types: &TypeTable,
) -> Result<Value, Fault> {
    let mut cur = &regs[base + place.base as usize];
    for step in &place.proj {
        cur = match *step {
            CProj::Field(i) | CProj::VField(i) => &cur.fields()[i as usize],
            CProj::Index(r) => {
                let i = regs[base + r as usize].as_int();
                let items = cur.as_list();
                match usize::try_from(i).ok().and_then(|u| items.get(u)) {
                    Some(v) => v,
                    None => return Err(index_fault(i, items.len())),
                }
            }
            CProj::Key(r, kty) => {
                let k = &regs[base + r as usize];
                match cur.as_map().get(k) {
                    Some(v) => v,
                    None => return Err(missing_key(types, k, kty)),
                }
            }
        };
    }
    Ok(cur.clone())
}

/// A mutable reference to the value at a place, making every container on the way unique.
/// With `insert`, a final map key that is missing is inserted (holding `Uninit`).
pub(crate) fn place_mut<'a>(
    regs: &'a mut [Value],
    base: usize,
    place: &CPlace,
    types: &TypeTable,
    insert: bool,
) -> Result<&'a mut Value, Fault> {
    // Keys and indices are read first: the walk below holds `regs` mutably.
    let mut keys: Vec<Value> = Vec::new();
    for step in &place.proj {
        if let CProj::Index(r) | CProj::Key(r, _) = *step {
            keys.push(regs[base + r as usize].clone());
        }
    }
    let n = place.proj.len();
    let mut ki = 0;
    let mut cur: &'a mut Value = &mut regs[base + place.base as usize];
    for (si, step) in place.proj.iter().enumerate() {
        let last = si + 1 == n;
        cur = match *step {
            CProj::Field(i) | CProj::VField(i) => match cur {
                Value::Record(rc) | Value::Enum(_, Some(rc)) => &mut Rc::make_mut(rc).0[i as usize],
                other => type_confusion("a struct, tuple or enum", other),
            },
            CProj::Index(_) => {
                let i = keys[ki].as_int();
                ki += 1;
                match cur {
                    Value::List(rc) => {
                        let len = rc.0.len();
                        match usize::try_from(i).ok().filter(|u| *u < len) {
                            Some(u) => &mut Rc::make_mut(rc).0[u],
                            None => return Err(index_fault(i, len)),
                        }
                    }
                    other => type_confusion("List", other),
                }
            }
            CProj::Key(_, kty) => {
                let k = &keys[ki];
                ki += 1;
                match cur {
                    Value::Map(rc) => {
                        if !rc.contains_key(k) && !(insert && last) {
                            return Err(missing_key(types, k, kty));
                        }
                        let m = Rc::make_mut(rc);
                        m.entry(k.clone()).or_insert(Value::Uninit)
                    }
                    other => type_confusion("Map", other),
                }
            }
        };
    }
    Ok(cur)
}

/// `a op b` for any operator (used by `place op= value`).
pub(crate) fn eval_binop(op: BinOp, a: Value, b: Value) -> RtResult<Value> {
    use crate::bytecode::ConcatKind;
    use BinOp::*;
    Ok(match op {
        AddInt => Value::Int(int::add(a.as_int(), b.as_int())?),
        SubInt => Value::Int(int::sub(a.as_int(), b.as_int())?),
        MulInt => Value::Int(int::mul(a.as_int(), b.as_int())?),
        DivInt => Value::Int(int::div(a.as_int(), b.as_int())?),
        RemInt => Value::Int(int::rem(a.as_int(), b.as_int())?),
        Shl => Value::Int(int::shl(a.as_int(), b.as_int())?),
        Shr => Value::Int(int::shr(a.as_int(), b.as_int())?),
        BitAnd => Value::Int(a.as_int() & b.as_int()),
        BitOr => Value::Int(a.as_int() | b.as_int()),
        BitXor => Value::Int(a.as_int() ^ b.as_int()),
        EqInt => Value::Bool(a.as_int() == b.as_int()),
        NeInt => Value::Bool(a.as_int() != b.as_int()),
        LtInt => Value::Bool(a.as_int() < b.as_int()),
        LeInt => Value::Bool(a.as_int() <= b.as_int()),
        GtInt => Value::Bool(a.as_int() > b.as_int()),
        GeInt => Value::Bool(a.as_int() >= b.as_int()),
        AddFloat => Value::Float(a.as_float() + b.as_float()),
        SubFloat => Value::Float(a.as_float() - b.as_float()),
        MulFloat => Value::Float(a.as_float() * b.as_float()),
        DivFloat => Value::Float(a.as_float() / b.as_float()),
        RemFloat => Value::Float(float::rem(a.as_float(), b.as_float())),
        EqFloat => Value::Bool(a.as_float() == b.as_float()),
        NeFloat => Value::Bool(a.as_float() != b.as_float()),
        LtFloat => Value::Bool(a.as_float() < b.as_float()),
        LeFloat => Value::Bool(a.as_float() <= b.as_float()),
        GtFloat => Value::Bool(a.as_float() > b.as_float()),
        GeFloat => Value::Bool(a.as_float() >= b.as_float()),
        Eq => Value::Bool(a == b),
        Ne => Value::Bool(a != b),
        Lt | Le | Gt | Ge => {
            let o = crate::value::compare(&a, &b, false);
            Value::Bool(match (op, o) {
                (_, None) => false,
                (Lt, Some(o)) => o.is_lt(),
                (Le, Some(o)) => o.is_le(),
                (Gt, Some(o)) => o.is_gt(),
                (_, Some(o)) => o.is_ge(),
            })
        }
        ConcatStr => concat(ConcatKind::Str, a, &b),
        ConcatList => concat(ConcatKind::List, a, &b),
        ConcatBytes => concat(ConcatKind::Bytes, a, &b),
    })
}
