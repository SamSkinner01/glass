//! The five compiler-known bounds, checked structurally (§4.2):
//! `Eq`, `Hash`, `Ord`, `Show` and `Json` are automatic for every type whose
//! parts support them. Functions support none of them, `Float` isn't
//! `Hash`, and only `Int`, `Float`, `String`, `Char`, `Bool`, and tuples
//! and lists of those are `Ord`.

use crate::program::{Generic, ItemId, ItemKind, Program};
use crate::ty::{Bounds, Ty};

/// `None` if `ty` satisfies `bound`; otherwise the reason it doesn't.
pub fn lacks(prog: &Program, ty: &Ty, bound: Bounds, generics: &[Generic]) -> Option<String> {
    let mut seen = Vec::new();
    lacks_rec(prog, ty, bound, generics, &mut seen)
}

fn lacks_rec(prog: &Program, ty: &Ty, bound: Bounds, generics: &[Generic], seen: &mut Vec<ItemId>) -> Option<String> {
    let all = |ts: &[Ty], seen: &mut Vec<ItemId>| ts.iter().find_map(|t| lacks_rec(prog, t, bound, generics, seen));
    if bound == Bounds::NUM {
        return match ty {
            Ty::Int | Ty::Float | Ty::Error | Ty::Never | Ty::Var(_) => None,
            _ => Some(format!("`{}` isn't Int or Float", prog.ty_str(ty))),
        };
    }
    match ty {
        Ty::Error | Ty::Never | Ty::Var(_) => None,
        Ty::Param(i, name) => {
            let declared = generics.get(*i as usize).map(|g| g.bounds.closure()).unwrap_or_default();
            if declared.contains(bound) {
                None
            } else {
                Some(format!("the type parameter `{name}` isn't declared `{name}: {}`", bound.name()))
            }
        }
        Ty::Fn(_) => Some("functions can't be compared, hashed, ordered, printed or encoded".into()),
        Ty::Task(_) => Some("a `Task` can only be joined".into()),
        Ty::Float if bound == Bounds::HASH => Some("`Float` isn't hashable (NaN and -0.0 break hashing)".into()),
        Ty::Int | Ty::Float | Ty::Bool | Ty::Char | Ty::String | Ty::Unit => None,
        Ty::Bytes | Ty::Range => {
            if bound == Bounds::ORD {
                Some(format!("`{}` isn't ordered", prog.ty_str(ty)))
            } else {
                None
            }
        }
        Ty::Tuple(ts) => all(ts, seen),
        Ty::List(t) => lacks_rec(prog, t, bound, generics, seen),
        Ty::Set(_) | Ty::Map(..) | Ty::Option(_) | Ty::Result(..) if bound == Bounds::ORD => {
            Some(format!("`{}` isn't ordered: only Int, Float, String, Char, Bool, and tuples and lists of those are", prog.ty_str(ty)))
        }
        Ty::Set(t) | Ty::Option(t) => lacks_rec(prog, t, bound, generics, seen),
        Ty::Map(a, b) | Ty::Result(a, b) => lacks_rec(prog, a, bound, generics, seen).or_else(|| lacks_rec(prog, b, bound, generics, seen)),
        Ty::Adt(id, args) => {
            let item = prog.item(*id);
            match &item.kind {
                // An Instant prints as an ISO-8601 timestamp (the guide interpolates one).
                ItemKind::Opaque(_) if item.name == "Instant" && bound == Bounds::SHOW => None,
                ItemKind::Opaque(_) => Some(format!("`{}` values can't be compared, hashed, printed or encoded", item.name)),
                _ if bound == Bounds::ORD => Some(format!(
                    "`{}` isn't ordered: structs and enums have no built-in order; sort by a key, as in `sorted_by(fn(x) => x.name)`",
                    prog.ty_str(ty)
                )),
                ItemKind::Struct(s) => {
                    if seen.contains(id) {
                        return None;
                    }
                    seen.push(*id);
                    let r = s.fields.iter().find_map(|f| {
                        lacks_rec(prog, &f.ty.subst(args), bound, generics, seen).map(|why| format!("field `{}`: {why}", f.name))
                    });
                    seen.pop();
                    r
                }
                ItemKind::Enum(e) => {
                    if seen.contains(id) {
                        return None;
                    }
                    seen.push(*id);
                    let r = e.variants.iter().find_map(|v| {
                        v.field_list().iter().find_map(|f| {
                            lacks_rec(prog, &f.ty.subst(args), bound, generics, seen).map(|why| format!("`{}.{}`: {why}", item.name, f.name))
                        })
                    });
                    seen.pop();
                    r
                }
                _ => None,
            }
        }
    }
}

/// True if the type contains an `Atom` or a function (not allowed inside an `Atom`).
pub fn has_atom_or_fn(prog: &Program, ty: &Ty) -> bool {
    let mut seen = Vec::new();
    atom_rec(prog, ty, &mut seen)
}

fn atom_rec(prog: &Program, ty: &Ty, seen: &mut Vec<ItemId>) -> bool {
    match ty {
        Ty::Fn(_) => true,
        Ty::Adt(id, args) => {
            let item = prog.item(*id);
            if item.name == "Atom" && prog.module(item.module).is_std {
                return true;
            }
            if seen.contains(id) {
                return false;
            }
            seen.push(*id);
            let r = args.iter().any(|a| atom_rec(prog, a, seen))
                || match &item.kind {
                    ItemKind::Struct(s) => s.fields.iter().any(|f| atom_rec(prog, &f.ty.subst(args), seen)),
                    ItemKind::Enum(e) => e.variants.iter().any(|v| v.field_list().iter().any(|f| atom_rec(prog, &f.ty.subst(args), seen))),
                    _ => false,
                };
            seen.pop();
            r
        }
        Ty::Tuple(ts) => ts.iter().any(|t| atom_rec(prog, t, seen)),
        Ty::List(t) | Ty::Set(t) | Ty::Option(t) | Ty::Task(t) => atom_rec(prog, t, seen),
        Ty::Map(a, b) | Ty::Result(a, b) => atom_rec(prog, a, seen) || atom_rec(prog, b, seen),
        _ => false,
    }
}

/// True if a property test can generate values of this type (§4.9).
pub fn generatable(prog: &Program, ty: &Ty) -> Result<(), String> {
    let mut seen = Vec::new();
    gen_rec(prog, ty, &mut seen)
}

fn gen_rec(prog: &Program, ty: &Ty, seen: &mut Vec<ItemId>) -> Result<(), String> {
    match ty {
        Ty::Fn(_) => Err("functions can't be generated".into()),
        Ty::Task(_) => Err("tasks can't be generated".into()),
        Ty::Range | Ty::Never | Ty::Var(_) | Ty::Param(..) => Err(format!("`{}` can't be generated", prog.ty_str(ty))),
        Ty::Tuple(ts) => ts.iter().try_for_each(|t| gen_rec(prog, t, seen)),
        Ty::List(t) | Ty::Set(t) | Ty::Option(t) => gen_rec(prog, t, seen),
        Ty::Map(a, b) | Ty::Result(a, b) => gen_rec(prog, a, seen).and_then(|_| gen_rec(prog, b, seen)),
        Ty::Adt(id, args) => {
            if seen.contains(id) {
                return Ok(());
            }
            seen.push(*id);
            let item = prog.item(*id);
            let r = match &item.kind {
                ItemKind::Opaque(_) => Err(format!("`{}` values can't be generated", item.name)),
                ItemKind::Struct(s) => s.fields.iter().try_for_each(|f| gen_rec(prog, &f.ty.subst(args), seen)),
                ItemKind::Enum(e) => e.variants.iter().try_for_each(|v| v.field_list().iter().try_for_each(|f| gen_rec(prog, &f.ty.subst(args), seen))),
                _ => Ok(()),
            };
            seen.pop();
            r
        }
        _ => Ok(()),
    }
}
