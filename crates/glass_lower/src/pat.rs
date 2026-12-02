//! Patterns: refutable tests for `match`, and irrefutable destructuring for `let` and
//! `for`.

use crate::func::FnCx;
use glass_check::{AdtRef, PatRes};
use glass_ir::{BinOp, BlockId, Local, Operand, TypeId};
use glass_syntax::ast::{LitPat, Pat, PatKind};

impl<'a, 'c, 'm> FnCx<'a, 'c, 'm> {
    fn pat_ty(&mut self, p: &Pat) -> TypeId {
        let t = self.body.pat_ty(p.id).clone();
        self.lower(&t)
    }

    /// Whether a pattern matches every value of its type without binding anything.
    fn is_wild(p: &Pat) -> bool {
        matches!(p.kind, PatKind::Wildcard | PatKind::Error)
    }

    /// Tests `v` against `p`: falls through (with the bindings set) on a match, jumps to
    /// `fail` otherwise.
    pub fn test_pat(&mut self, p: &'c Pat, v: Local, fail: BlockId) {
        self.b.at(p.span);
        match &p.kind {
            PatKind::Wildcard | PatKind::Error => {}
            PatKind::Binding(_) => {
                if let Some(PatRes::Binding(b)) = self.body.pat_res.get(&p.id) {
                    let l = self.binding_local(*b);
                    self.b.copy(l, Operand::Copy(v));
                }
            }
            PatKind::Lit(lit) => {
                let ok = self.b.new_block();
                match lit {
                    LitPat::Bool(true) => self.b.branch(Operand::Copy(v), ok, fail),
                    LitPat::Bool(false) => self.b.branch(Operand::Copy(v), fail, ok),
                    LitPat::Int { value, negative } => {
                        let n = value.unwrap_or(0) as i64;
                        let n = if *negative { n.wrapping_neg() } else { n };
                        let c = self.b.binary(BinOp::EqInt, v, n);
                        self.b.branch(Operand::Move(c), ok, fail);
                    }
                    LitPat::Float { value, negative } => {
                        let x = if *negative { -value } else { *value };
                        let c = self.b.binary(BinOp::EqFloat, v, x);
                        self.b.branch(Operand::Move(c), ok, fail);
                    }
                    LitPat::Char(ch) => {
                        let c = self.b.binary(BinOp::Eq, v, Operand::char(*ch));
                        self.b.branch(Operand::Move(c), ok, fail);
                    }
                    LitPat::Str(s) => {
                        let text = s.as_plain().unwrap_or_default();
                        let c = self.b.binary(BinOp::Eq, v, Operand::str(text));
                        self.b.branch(Operand::Move(c), ok, fail);
                    }
                }
                self.b.switch_to(ok);
            }
            PatKind::Tuple(ps) => {
                for (i, sp) in ps.iter().enumerate() {
                    if Self::is_wild(sp) {
                        continue;
                    }
                    let f = self.b.field(v, i as u32);
                    self.test_pat(sp, f, fail);
                }
            }
            PatKind::Or(alts) => {
                let ok = self.b.new_block();
                for alt in alts {
                    let next = self.b.new_block();
                    self.test_pat(alt, v, next);
                    self.b.goto(ok);
                    self.b.switch_to(next);
                }
                self.b.goto(fail);
                self.b.switch_to(ok);
            }
            PatKind::Variant { .. } => {
                let Some(PatRes::Variant { adt, variant, fields }) = self.body.pat_res.get(&p.id) else {
                    self.fail("internal error: unresolved variant pattern", p.span);
                    return;
                };
                let (adt, variant) = (*adt, *variant);
                let nvariants = match adt {
                    AdtRef::Option | AdtRef::Result => 2,
                    AdtRef::Item(id) => self.st.c.program.enum_def(id).map(|e| e.variants.len()).unwrap_or(1),
                };
                if nvariants > 1 {
                    let ok = self.b.new_block();
                    self.b.switch(Operand::Copy(v), vec![(variant, ok)], Some(fail));
                    self.b.switch_to(ok);
                }
                for (fi, sp) in fields {
                    let sp: &'c Pat = self.find_pat(p, *sp);
                    if Self::is_wild(sp) {
                        continue;
                    }
                    let f = self.b.variant_field(v, variant, *fi);
                    self.test_pat(sp, f, fail);
                }
            }
        }
    }

    /// The sub-pattern of `p` with id `id` (a variant pattern's field pattern).
    fn find_pat(&self, p: &'c Pat, id: glass_syntax::ast::PatId) -> &'c Pat {
        if let PatKind::Variant { args: Some(a), .. } = &p.kind {
            for f in &a.fields {
                if f.pat.id == id {
                    return &f.pat;
                }
            }
        }
        p
    }

    /// Destructures `v` with a pattern that always matches (`let`, `for`).
    pub fn bind_irrefutable(&mut self, p: &'c Pat, v: Operand, is_var: bool) {
        match &p.kind {
            PatKind::Wildcard | PatKind::Error | PatKind::Lit(_) => {}
            PatKind::Binding(_) => {
                let Some(PatRes::Binding(b)) = self.body.pat_res.get(&p.id) else { return };
                let b = *b;
                match v {
                    Operand::Move(t) if !self.locals.contains_key(&b) => {
                        self.locals.insert(b, t);
                        if is_var || self.body.binding(b).is_var {
                            self.mutable.insert(t);
                        }
                    }
                    other => {
                        let l = self.binding_local(b);
                        self.b.copy(l, other);
                    }
                }
            }
            PatKind::Tuple(ps) => {
                if ps.is_empty() {
                    return;
                }
                let ty = self.pat_ty(p);
                let l = self.local_of(v, ty);
                for (i, sp) in ps.iter().enumerate() {
                    if Self::is_wild(sp) {
                        continue;
                    }
                    let f = self.b.field(l, i as u32);
                    self.bind_irrefutable(sp, Operand::Move(f), is_var);
                }
            }
            PatKind::Variant { .. } => {
                let Some(PatRes::Variant { variant, fields, .. }) = self.body.pat_res.get(&p.id) else { return };
                let variant = *variant;
                let ty = self.pat_ty(p);
                let l = self.local_of(v, ty);
                for (fi, sp) in fields {
                    let sp: &'c Pat = self.find_pat(p, *sp);
                    if Self::is_wild(sp) {
                        continue;
                    }
                    let f = self.b.variant_field(l, variant, *fi);
                    self.bind_irrefutable(sp, Operand::Move(f), is_var);
                }
            }
            PatKind::Or(_) => {
                let ty = self.pat_ty(p);
                let l = self.local_of(v, ty);
                let fail = self.b.new_block();
                self.test_pat(p, l, fail);
                let cont = self.b.new_block();
                self.b.goto(cont);
                self.b.switch_to(fail);
                self.b.unreachable();
                self.b.switch_to(cont);
            }
        }
    }
}
