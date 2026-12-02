//! Patterns: types, bindings and the constructor form used by the
//! exhaustiveness checker.

use crate::body::*;
use crate::exhaust::{Ctor, DPat};
use crate::output::*;
use crate::program::*;
use crate::ty::*;
use glass_diag::{Edit, Fix, Span};
use glass_syntax::ast::{self, LitPat, Pat, PatKind};

/// Bindings of the first alternative of an or-pattern, reused by the others.
pub(crate) struct OrEnv {
    pub names: Vec<(String, BindingId, bool)>,
}

impl<'p> BodyChecker<'p> {
    /// Checks a pattern against the type of the value it matches, binds its
    /// names, and returns its constructor form.
    pub fn check_pat(&mut self, p: &'p Pat, ty: &Ty, kind: BindingKind, is_var: bool) -> DPat {
        let dp = self.pat_inner(p, ty, kind, is_var);
        self.record_pat(p.id, ty.clone());
        dp
    }

    fn pat_mismatch(&mut self, span: Span, what: &str, ty: &Ty) {
        let z = self.zonk(ty);
        if z.has_error() {
            return;
        }
        let ts = self.prog.ty_str(&z);
        let d = self.err("E0402", span, format!("{what} can't match a value of type `{ts}`"));
        self.report(d);
    }

    fn pat_inner(&mut self, p: &'p Pat, ty: &Ty, kind: BindingKind, is_var: bool) -> DPat {
        match &p.kind {
            PatKind::Wildcard | PatKind::Error => DPat::Wild,
            PatKind::Binding(id) => {
                let b = self.bind_pat_name(id, ty, kind, is_var);
                self.body.pat_res.insert(p.id, PatRes::Binding(b));
                DPat::Wild
            }
            PatKind::Lit(l) => self.lit_pat(p, l, ty),
            PatKind::Tuple(ps) => {
                if ps.is_empty() {
                    if !self.unify(ty, &Ty::Unit) {
                        self.pat_mismatch(p.span, "`()`", ty);
                    }
                    return DPat::Ctor(Ctor::Single, Vec::new());
                }
                let r = self.resolve(ty);
                let elems: Vec<Ty> = match r {
                    Ty::Tuple(ts) if ts.len() == ps.len() => ts,
                    Ty::Var(_) => {
                        let ts: Vec<Ty> = ps.iter().map(|_| self.fresh()).collect();
                        self.unify(&r, &Ty::Tuple(ts.clone()));
                        ts
                    }
                    Ty::Tuple(ts) => {
                        let d = self.err("E0404", p.span, format!("this pattern has {} elements, but the tuple has {}", ps.len(), ts.len()));
                        self.report(d);
                        vec![Ty::Error; ps.len()]
                    }
                    Ty::Error | Ty::Never => vec![Ty::Error; ps.len()],
                    other => {
                        self.pat_mismatch(p.span, "a tuple pattern", &other);
                        vec![Ty::Error; ps.len()]
                    }
                };
                let subs = ps.iter().zip(&elems).map(|(sp, t)| self.check_pat(sp, t, kind, is_var)).collect();
                DPat::Ctor(Ctor::Single, subs)
            }
            PatKind::Or(alts) => {
                let mut out = Vec::new();
                let saved = self.or_env.take();
                for (i, a) in alts.iter().enumerate() {
                    if i == 0 {
                        let start = self.body.bindings.len();
                        out.push(self.check_pat(a, ty, kind, is_var));
                        let names = (start..self.body.bindings.len())
                            .map(|b| (self.body.bindings[b].name.clone(), BindingId(b as u32), false))
                            .collect();
                        self.or_env = Some(OrEnv { names });
                    } else {
                        if let Some(env) = &mut self.or_env {
                            for n in env.names.iter_mut() {
                                n.2 = false;
                            }
                        }
                        out.push(self.check_pat(a, ty, kind, is_var));
                        let missing: Vec<String> =
                            self.or_env.as_ref().map(|e| e.names.iter().filter(|n| !n.2).map(|n| format!("`{}`", n.0)).collect()).unwrap_or_default();
                        if !missing.is_empty() {
                            let d = self
                                .err("E0406", a.span, format!("this alternative doesn't bind {}", missing.join(", ")))
                                .note("every alternative of `p | q` must bind the same names");
                            self.report(d);
                        }
                    }
                }
                self.or_env = saved;
                DPat::Or(out)
            }
            PatKind::Variant { path, args } => self.variant_pat(p, path, args.as_ref(), ty, kind, is_var),
        }
    }

    fn bind_pat_name(&mut self, id: &ast::Ident, ty: &Ty, kind: BindingKind, is_var: bool) -> BindingId {
        if let Some(env) = &mut self.or_env {
            if let Some(n) = env.names.iter_mut().find(|n| n.0 == id.name) {
                n.2 = true;
                let b = n.1;
                let bt = self.body.bindings[b.index()].ty.clone();
                if !self.try_unify(&bt, ty) {
                    let a = self.prog.ty_str(&self.zonk(&bt));
                    let c = self.prog.ty_str(&self.zonk(ty));
                    let d = self.err("E0406", id.span, format!("`{}` has type `{a}` in the first alternative but `{c}` here", id.name));
                    self.report(d);
                }
                return b;
            } else {
                let d = self
                    .err("E0406", id.span, format!("`{}` isn't bound by the first alternative", id.name))
                    .note("every alternative of `p | q` must bind the same names");
                self.report(d);
                let b = self.new_binding(&id.name, ty.clone(), is_var, id.span, kind);
                self.meta[b.index()].used = true;
                return b;
            }
        }
        self.new_binding(&id.name, ty.clone(), is_var, id.span, kind)
    }

    fn lit_pat(&mut self, p: &Pat, l: &LitPat, ty: &Ty) -> DPat {
        let (lty, ctor) = match l {
            LitPat::Int { value, negative } => {
                let v = match value {
                    Some(v) if *v <= i64::MAX as u64 => {
                        if *negative {
                            -(*v as i64)
                        } else {
                            *v as i64
                        }
                    }
                    Some(v) if *negative && *v == 1u64 << 63 => i64::MIN,
                    Some(v) => {
                        let text = self.src(p.span).to_ascii_lowercase();
                        if text.contains("0x") || text.contains("0b") || text.contains("0o") {
                            let x = *v as i64;
                            if *negative {
                                x.wrapping_neg()
                            } else {
                                x
                            }
                        } else {
                            let d = self.err("E0309", p.span, "integer literal doesn't fit in a 64-bit Int");
                            self.report(d);
                            0
                        }
                    }
                    None => {
                        let d = self.err("E0309", p.span, "integer literal doesn't fit in a 64-bit Int");
                        self.report(d);
                        0
                    }
                };
                (Ty::Int, Ctor::Int(v))
            }
            LitPat::Float { value, negative } => {
                let v = if *negative { -*value } else { *value };
                (Ty::Float, Ctor::Float(v.to_bits()))
            }
            LitPat::Str(s) => match s.as_plain() {
                Some(t) => (Ty::String, Ctor::Str(t)),
                None => {
                    let d = self.err("E0402", p.span, "string patterns can't interpolate").note("match the string with a guard instead: `s if s == \"${x}\"`");
                    self.report(d);
                    (Ty::String, Ctor::Str(String::new()))
                }
            },
            LitPat::Char(c) => (Ty::Char, Ctor::Char(*c)),
            LitPat::Bool(b) => (Ty::Bool, Ctor::Bool(*b)),
        };
        if !self.unify(ty, &lty) {
            let what = format!("the {} literal `{}`", self.prog.ty_str(&lty), self.src(p.span));
            self.pat_mismatch(p.span, &what, ty);
            return DPat::Wild;
        }
        DPat::Ctor(ctor, Vec::new())
    }

    fn variant_pat(&mut self, p: &'p Pat, path: &ast::Path, args: Option<&'p ast::VariantPatArgs>, ty: &Ty, kind: BindingKind, is_var: bool) -> DPat {
        let segs: Vec<String> = path.segments.iter().map(|s| s.name.clone()).collect();
        let check_sub_wild = |this: &mut Self| {
            if let Some(a) = args {
                for f in &a.fields {
                    let t = this.fresh();
                    this.check_pat(&f.pat, &t, kind, is_var);
                }
            }
        };
        // Resolve the variant.
        let resolved: Option<(AdtRef, u32)> = if segs.len() == 1 {
            match segs[0].as_str() {
                "None" => Some((AdtRef::Option, 0)),
                "Some" => Some((AdtRef::Option, 1)),
                "Ok" => Some((AdtRef::Result, 0)),
                "Err" => Some((AdtRef::Result, 1)),
                name => {
                    // A variant written without its enum: fix from the expected type.
                    let mut d = self.err("E0107", path.span, format!("unknown variant `{name}`: variants are written with their enum"));
                    if let Ty::Adt(id, _) = self.resolve(ty) {
                        if self.prog.enum_def(id).is_some_and(|e| e.variants.iter().any(|v| v.name == name)) {
                            let full = format!("{}.{name}", self.type_written(id));
                            d = d.fix(Fix::replace(format!("write `{full}`"), path.span, full));
                        }
                    }
                    self.report(d);
                    check_sub_wild(self);
                    return DPat::Wild;
                }
            }
        } else {
            let (tpath, vname) = segs.split_at(segs.len() - 1);
            let tid = if tpath == ["Self"] {
                match &self.self_ty {
                    Some(Ty::Adt(id, _)) => Some(*id),
                    _ => None,
                }
            } else {
                for s in tpath.iter().take(1) {
                    let _ = self.scope_lookup(s);
                }
                crate::collect::lookup_type_path(self.prog, self.m, tpath)
            };
            match tid {
                Some(id) => match self.prog.enum_def(id) {
                    Some(en) => match en.variants.iter().position(|v| v.name == vname[0]) {
                        Some(vi) => {
                            self.body.refs.push((RefTarget::Variant(id, vi as u32), path.last().span));
                            if tpath.len() == 1 && tpath[0] != "Self" {
                                self.body.refs.push((RefTarget::Item(id), path.segments[0].span));
                            }
                            Some((AdtRef::Item(id), vi as u32))
                        }
                        None => {
                            let names: Vec<String> = en.variants.iter().map(|v| v.name.clone()).collect();
                            let tn = self.prog.type_name(id);
                            let mut d = self.err("E0107", path.last().span, format!("`{tn}` has no variant `{}`", vname[0]));
                            if let Some(c) = crate::suggest::closest(&vname[0], names.iter().map(|s| s.as_str())).first() {
                                d.message = format!("`{tn}` has no variant `{}`: did you mean `{c}`?", vname[0]);
                                d = d.fix(Fix::maybe(format!("use `{c}`"), vec![Edit { span: path.last().span, replacement: c.to_string() }]));
                            }
                            d = crate::suggest::list_available(d, "variants", &names);
                            self.report(d);
                            check_sub_wild(self);
                            return DPat::Wild;
                        }
                    },
                    None => {
                        let d = self.err("E0402", path.span, format!("`{}` isn't an enum, so it has no variants to match", tpath.join(".")));
                        self.report(d);
                        check_sub_wild(self);
                        return DPat::Wild;
                    }
                },
                None => {
                    let d = self.err("E0106", path.span, format!("unknown enum `{}`", tpath.join(".")));
                    self.report(d);
                    check_sub_wild(self);
                    return DPat::Wild;
                }
            }
        };
        let (adt, vi) = resolved.unwrap();
        // The pattern's type.
        let (n, mk): (usize, Box<dyn Fn(&[Ty]) -> Ty>) = match adt {
            AdtRef::Option => (1, Box::new(|t: &[Ty]| Ty::option(t[0].clone()))),
            AdtRef::Result => (2, Box::new(|t: &[Ty]| Ty::result(t[0].clone(), t[1].clone()))),
            AdtRef::Item(id) => {
                let n = self.prog.type_generics(id).len();
                (n, Box::new(move |t: &[Ty]| Ty::Adt(id, t.to_vec())))
            }
        };
        // Matching a value whose type is already an error: no cascades.
        let targs = if matches!(self.resolve(ty), Ty::Error) { vec![Ty::Error; n] } else { self.instantiate(n) };
        let pty = mk(&targs);
        if !self.unify(ty, &pty) {
            let what = format!("the `{}` pattern", self.prog.variant_path(adt, vi));
            self.pat_mismatch(path.span, &what, ty);
            check_sub_wild(self);
            return DPat::Wild;
        }
        let vpath = self.prog.variant_path(adt, vi);
        // Payload fields.
        let fields: Option<Vec<(String, Ty)>> = match adt {
            AdtRef::Option if vi == 0 => None,
            AdtRef::Option => Some(vec![("value".into(), targs[0].clone())]),
            AdtRef::Result => Some(vec![("value".into(), targs[vi as usize].clone())]),
            AdtRef::Item(id) => {
                let v = &self.prog.enum_def(id).unwrap().variants[vi as usize];
                v.fields.as_ref().map(|fs| fs.iter().map(|f| (f.name.clone(), f.ty.subst(&targs))).collect())
            }
        };
        let ctor = Ctor::Variant(vi);
        let Some(fields) = fields else {
            if let Some(a) = args {
                let d = self
                    .err("E0404", a.span, format!("`{vpath}` has no fields"))
                    .fix(Fix::certain("remove the parentheses", vec![Edit { span: a.span, replacement: String::new() }]));
                self.report(d);
                check_sub_wild(self);
            }
            self.body.pat_res.insert(p.id, PatRes::Variant { adt, variant: vi, fields: Vec::new() });
            return DPat::Ctor(ctor, Vec::new());
        };
        let Some(a) = args else {
            let d = self
                .err("E0404", path.span, format!("`{vpath}` has fields: write `{vpath}(..)` to ignore them"))
                .fix(Fix::certain("ignore the fields", vec![Edit { span: Span::empty(path.span.end as usize), replacement: "(..)".into() }]));
            self.report(d);
            self.body.pat_res.insert(p.id, PatRes::Variant { adt, variant: vi, fields: Vec::new() });
            return DPat::Ctor(ctor, vec![DPat::Wild; fields.len()]);
        };
        let mut subs = vec![DPat::Wild; fields.len()];
        let mut given = vec![false; fields.len()];
        let mut fres = Vec::new();
        let builtin = matches!(adt, AdtRef::Option | AdtRef::Result);
        if builtin {
            if a.fields.is_empty() && a.rest.is_some() {
                // `Err(..)`, by analogy with `Type.Variant(..)`: these hold one value, not fields.
                let d = self
                    .err("E0404", a.span, format!("`{vpath}` holds one value, not fields: write `{vpath}(_)` to ignore it"))
                    .fix(Fix::certain("ignore the value", vec![Edit { span: a.span, replacement: "(_)".into() }]));
                self.report(d);
            } else if a.fields.len() != 1 || a.rest.is_some() {
                let d = self.err("E0404", a.span, format!("`{vpath}(p)` takes exactly one pattern"));
                self.report(d);
            }
            for (i, f) in a.fields.iter().enumerate() {
                if let Some(n) = &f.name {
                    let d = self
                        .err("E0402", n.span, format!("`{vpath}`'s value is positional: write `{vpath}(p)`"))
                        .fix(Fix::certain("remove the name", vec![Edit { span: Span::new(n.span.start as usize, f.pat.span.start as usize), replacement: String::new() }]));
                    self.report(d);
                }
                if i == 0 {
                    subs[0] = self.check_pat(&f.pat, &fields[0].1, kind, is_var);
                    given[0] = true;
                    fres.push((0u32, f.pat.id));
                } else {
                    let t = self.fresh();
                    self.check_pat(&f.pat, &t, kind, is_var);
                }
            }
        } else {
            for (pos, f) in a.fields.iter().enumerate() {
                let (idx, shorthand) = match &f.name {
                    Some(n) => match fields.iter().position(|x| x.0 == n.name) {
                        Some(i) => (Some(i), false),
                        None => {
                            let names: Vec<String> = fields.iter().map(|x| x.0.clone()).collect();
                            let mut d = self.err("E0102", n.span, format!("`{vpath}` has no field `{}`", n.name));
                            if let Some(c) = crate::suggest::closest(&n.name, names.iter().map(|s| s.as_str())).first() {
                                d = d.fix(Fix::maybe(format!("use `{c}`"), vec![Edit { span: n.span, replacement: c.to_string() }]));
                            }
                            d = crate::suggest::list_available(d, "fields", &names);
                            self.report(d);
                            (None, false)
                        }
                    },
                    None => {
                        let by_name = match &f.pat.kind {
                            PatKind::Binding(b) => fields.iter().position(|x| x.0 == b.name),
                            _ => None,
                        };
                        match by_name {
                            Some(i) => (Some(i), true),
                            None => {
                                let text = self.src(f.pat.span).to_string();
                                let mut d = self
                                    .err("E0405", f.pat.span, format!("payload fields are matched by name, and `{vpath}` has no field `{text}`"))
                                    .note(format!("fields: {}", fields.iter().map(|x| x.0.as_str()).collect::<Vec<_>>().join(", ")))
                                    .note("write `field: pattern`, or the field's own name to bind it");
                                if let Some(fd) = fields.get(pos) {
                                    if !given[pos] {
                                        d = d.fix(Fix::certain(format!("match field `{}`", fd.0), vec![Edit { span: Span::empty(f.pat.span.start as usize), replacement: format!("{}: ", fd.0) }]));
                                    }
                                }
                                self.report(d);
                                (fields.get(pos).map(|_| pos).filter(|p| !given[*p]), false)
                            }
                        }
                    }
                };
                match idx {
                    Some(i) if given[i] => {
                        let d = self.err("E0112", f.span, format!("field `{}` is matched twice", fields[i].0));
                        self.report(d);
                        let t = self.fresh();
                        self.check_pat(&f.pat, &t, kind, is_var);
                    }
                    Some(i) => {
                        given[i] = true;
                        let start = self.body.bindings.len();
                        subs[i] = self.check_pat(&f.pat, &fields[i].1, kind, is_var);
                        if shorthand && self.body.bindings.len() > start {
                            self.meta[start].shorthand = true;
                        }
                        // The variant itself is referenced at its name (`check_variant_path`);
                        // a payload field name is not a use of the variant, and recording it as
                        // one made rename rewrite `radius` in `Circle(radius)`.
                        fres.push((i as u32, f.pat.id));
                    }
                    None => {
                        let t = self.fresh();
                        self.check_pat(&f.pat, &t, kind, is_var);
                    }
                }
            }
            if a.rest.is_none() {
                let missing: Vec<&str> = fields.iter().enumerate().filter(|(i, _)| !given[*i]).map(|(_, f)| f.0.as_str()).collect();
                if !missing.is_empty() && !a.fields.is_empty() {
                    let close = Span::empty(a.span.end as usize - 1);
                    let d = self
                        .err("E0404", a.span, format!("this pattern doesn't mention {} of `{vpath}`", missing.iter().map(|m| format!("`{m}`")).collect::<Vec<_>>().join(", ")))
                        .note("list every field, or end with `..` to ignore the rest")
                        .fix(Fix::certain("ignore the other fields", vec![Edit { span: close, replacement: ", ..".into() }]));
                    self.report(d);
                } else if !missing.is_empty() {
                    let inner = Span::new(a.span.start as usize + 1, a.span.end as usize - 1);
                    let d = self
                        .err("E0404", a.span, format!("`{vpath}()` lists no fields: write `{vpath}(..)` to ignore them"))
                        .fix(Fix::certain("ignore the fields", vec![Edit { span: inner, replacement: "..".into() }]));
                    self.report(d);
                }
            }
        }
        self.body.pat_res.insert(p.id, PatRes::Variant { adt, variant: vi, fields: fres });
        DPat::Ctor(ctor, subs)
    }

    /// How an enum is written from this module (`Shape`, `http.HttpError`).
    fn type_written(&self, id: ItemId) -> String {
        let module = self.prog.module(self.m);
        if let Some((n, _)) = module.scope.iter().find(|(_, e)| **e == ScopeEntry::Item(id)) {
            return n.clone();
        }
        self.prog.type_name(id)
    }
}
