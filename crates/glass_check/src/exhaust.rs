//! Exhaustiveness and reachability of `match` arms: the usefulness
//! algorithm of Maranget ("Warnings for pattern matching", JFP 2007), with
//! witness generation for the missing patterns.

use crate::program::{AdtRef, ItemKind, Program};
use crate::ty::Ty;

/// A pattern reduced to constructors.
#[derive(Clone, Debug)]
pub enum DPat {
    Wild,
    Ctor(Ctor, Vec<DPat>),
    Or(Vec<DPat>),
}

/// A constructor. Variant indices follow [`AdtRef`] tags.
#[derive(Clone, Debug, PartialEq)]
pub enum Ctor {
    Variant(u32),
    /// The one constructor of a tuple or `()`.
    Single,
    Bool(bool),
    Int(i64),
    Float(u64),
    Str(String),
    Char(char),
}

/// A missing pattern, for the E0410 message and fix.
#[derive(Clone, Debug)]
pub enum Witness {
    Wild,
    Ctor(Ctor, Ty, Vec<Witness>),
}

enum Sig {
    /// Every constructor of the type with its field types.
    Finite(Vec<(Ctor, Vec<Ty>)>),
    /// Literals only (Int, String, ...) or no constructors at all (structs).
    Infinite,
}

pub struct Matcher<'p> {
    pub prog: &'p Program,
    /// Stop collecting witnesses after this many.
    pub limit: usize,
}

impl<'p> Matcher<'p> {
    pub fn new(prog: &'p Program) -> Matcher<'p> {
        Matcher { prog, limit: 16 }
    }

    fn sig(&self, ty: &Ty) -> Sig {
        match ty {
            Ty::Bool => Sig::Finite(vec![(Ctor::Bool(true), vec![]), (Ctor::Bool(false), vec![])]),
            Ty::Unit => Sig::Finite(vec![(Ctor::Single, vec![])]),
            Ty::Tuple(ts) => Sig::Finite(vec![(Ctor::Single, ts.clone())]),
            Ty::Option(t) => Sig::Finite(vec![(Ctor::Variant(0), vec![]), (Ctor::Variant(1), vec![(**t).clone()])]),
            Ty::Result(t, e) => Sig::Finite(vec![(Ctor::Variant(0), vec![(**t).clone()]), (Ctor::Variant(1), vec![(**e).clone()])]),
            Ty::Adt(id, args) => match &self.prog.item(*id).kind {
                ItemKind::Enum(e) => Sig::Finite(
                    e.variants
                        .iter()
                        .enumerate()
                        .map(|(i, v)| (Ctor::Variant(i as u32), v.field_list().iter().map(|f| f.ty.subst(args)).collect()))
                        .collect(),
                ),
                _ => Sig::Infinite,
            },
            _ => Sig::Infinite,
        }
    }

    fn arity(&self, ty: &Ty, c: &Ctor) -> Vec<Ty> {
        match self.sig(ty) {
            Sig::Finite(cs) => cs.into_iter().find(|(x, _)| x == c).map(|(_, ts)| ts).unwrap_or_default(),
            Sig::Infinite => Vec::new(),
        }
    }

    /// Rows with their first column expanded (or-patterns flattened).
    fn expand(rows: &[Vec<DPat>]) -> Vec<Vec<DPat>> {
        let mut out = Vec::new();
        for r in rows {
            if let Some(DPat::Or(alts)) = r.first() {
                for a in alts {
                    let mut nr = vec![a.clone()];
                    nr.extend_from_slice(&r[1..]);
                    out.extend(Self::expand(&[nr]));
                }
            } else {
                out.push(r.clone());
            }
        }
        out
    }

    fn specialize(rows: &[Vec<DPat>], c: &Ctor, arity: usize) -> Vec<Vec<DPat>> {
        let mut out = Vec::new();
        for r in Self::expand(rows) {
            match &r[0] {
                DPat::Wild => {
                    let mut nr = vec![DPat::Wild; arity];
                    nr.extend_from_slice(&r[1..]);
                    out.push(nr);
                }
                DPat::Ctor(rc, args) if rc == c => {
                    let mut nr = args.clone();
                    nr.resize(arity, DPat::Wild);
                    nr.extend_from_slice(&r[1..]);
                    out.push(nr);
                }
                _ => {}
            }
        }
        out
    }

    fn default_rows(rows: &[Vec<DPat>]) -> Vec<Vec<DPat>> {
        Self::expand(rows).into_iter().filter(|r| matches!(r[0], DPat::Wild)).map(|r| r[1..].to_vec()).collect()
    }

    fn head_ctors(rows: &[Vec<DPat>]) -> Vec<Ctor> {
        let mut out: Vec<Ctor> = Vec::new();
        for r in Self::expand(rows) {
            if let DPat::Ctor(c, _) = &r[0] {
                if !out.contains(c) {
                    out.push(c.clone());
                }
            }
        }
        out
    }

    /// Is the pattern vector `v` useful with respect to `rows`?
    pub fn useful(&self, rows: &[Vec<DPat>], v: &[DPat], tys: &[Ty]) -> bool {
        if v.is_empty() {
            return rows.is_empty();
        }
        let ty = &tys[0];
        match &v[0] {
            DPat::Or(alts) => alts.iter().any(|a| {
                let mut nv = vec![a.clone()];
                nv.extend_from_slice(&v[1..]);
                self.useful(rows, &nv, tys)
            }),
            DPat::Ctor(c, args) => {
                let sub = self.arity(ty, c);
                let arity = if matches!(self.sig(ty), Sig::Finite(_)) { sub.len() } else { args.len() };
                let mut ntys = if sub.len() == arity { sub } else { vec![Ty::Error; arity] };
                ntys.extend_from_slice(&tys[1..]);
                let mut nv = args.clone();
                nv.resize(arity, DPat::Wild);
                nv.extend_from_slice(&v[1..]);
                self.useful(&Self::specialize(rows, c, arity), &nv, &ntys)
            }
            DPat::Wild => match self.sig(ty) {
                Sig::Finite(cs) if Self::head_ctors(rows).len() == cs.len() && !cs.is_empty() => cs.iter().any(|(c, sub)| {
                    let mut ntys = sub.clone();
                    ntys.extend_from_slice(&tys[1..]);
                    let mut nv = vec![DPat::Wild; sub.len()];
                    nv.extend_from_slice(&v[1..]);
                    self.useful(&Self::specialize(rows, c, sub.len()), &nv, &ntys)
                }),
                _ => self.useful(&Self::default_rows(rows), &v[1..], &tys[1..]),
            },
        }
    }

    /// Value vectors not matched by any row (empty when exhaustive).
    pub fn missing(&self, rows: &[Vec<DPat>], tys: &[Ty]) -> Vec<Vec<Witness>> {
        if tys.is_empty() {
            return if rows.is_empty() { vec![Vec::new()] } else { Vec::new() };
        }
        let ty = &tys[0];
        let heads = Self::head_ctors(rows);
        match self.sig(ty) {
            Sig::Finite(cs) if heads.len() == cs.len() && !cs.is_empty() => {
                let mut out = Vec::new();
                for (c, sub) in cs {
                    let mut ntys = sub.clone();
                    ntys.extend_from_slice(&tys[1..]);
                    for w in self.missing(&Self::specialize(rows, &c, sub.len()), &ntys) {
                        let (args, rest) = w.split_at(sub.len());
                        let mut nw = vec![Witness::Ctor(c.clone(), ty.clone(), args.to_vec())];
                        nw.extend_from_slice(rest);
                        out.push(nw);
                        if out.len() >= self.limit {
                            return out;
                        }
                    }
                }
                out
            }
            sig => {
                let rest = self.missing(&Self::default_rows(rows), &tys[1..]);
                if rest.is_empty() {
                    return rest;
                }
                let mut out = Vec::new();
                let missing_ctors: Vec<(Ctor, Vec<Ty>)> = match sig {
                    Sig::Finite(cs) if !heads.is_empty() => cs.into_iter().filter(|(c, _)| !heads.contains(c)).collect(),
                    _ => Vec::new(),
                };
                for w in rest {
                    if missing_ctors.is_empty() {
                        let mut nw = vec![Witness::Wild];
                        nw.extend(w);
                        out.push(nw);
                    } else {
                        for (c, sub) in &missing_ctors {
                            let mut nw = vec![Witness::Ctor(c.clone(), ty.clone(), vec![Witness::Wild; sub.len()])];
                            nw.extend(w.clone());
                            out.push(nw);
                        }
                    }
                    if out.len() >= self.limit {
                        break;
                    }
                }
                out
            }
        }
    }

    /// Renders a witness as Glass pattern syntax.
    pub fn render(&self, w: &Witness) -> String {
        match w {
            Witness::Wild => "_".into(),
            Witness::Ctor(c, ty, args) => match (c, ty) {
                (Ctor::Bool(b), _) => b.to_string(),
                (Ctor::Single, Ty::Unit) => "()".into(),
                (Ctor::Single, _) => {
                    let parts: Vec<String> = args.iter().map(|a| self.render(a)).collect();
                    if parts.len() == 1 {
                        format!("({},)", parts[0])
                    } else {
                        format!("({})", parts.join(", "))
                    }
                }
                (Ctor::Variant(i), Ty::Option(_)) => {
                    if *i == 0 {
                        "None".into()
                    } else {
                        format!("Some({})", args.first().map(|a| self.render(a)).unwrap_or_else(|| "_".into()))
                    }
                }
                (Ctor::Variant(i), Ty::Result(..)) => {
                    let inner = args.first().map(|a| self.render(a)).unwrap_or_else(|| "_".into());
                    if *i == 0 {
                        format!("Ok({inner})")
                    } else {
                        format!("Err({inner})")
                    }
                }
                (Ctor::Variant(i), Ty::Adt(id, _)) => {
                    let path = self.prog.variant_path(AdtRef::Item(*id), *i);
                    let v = self.prog.enum_def(*id).and_then(|e| e.variants.get(*i as usize));
                    match v.and_then(|v| v.fields.as_ref()) {
                        None => path,
                        Some(fields) => {
                            if args.iter().all(|a| matches!(a, Witness::Wild)) {
                                format!("{path}(..)")
                            } else {
                                let parts: Vec<String> = fields
                                    .iter()
                                    .zip(args)
                                    .filter(|(_, a)| !matches!(a, Witness::Wild))
                                    .map(|(f, a)| format!("{}: {}", f.name, self.render(a)))
                                    .collect();
                                format!("{path}({}, ..)", parts.join(", "))
                            }
                        }
                    }
                }
                _ => "_".into(),
            },
        }
    }
}
