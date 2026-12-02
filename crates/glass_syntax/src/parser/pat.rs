//! Patterns.

use super::Parser;
use crate::ast::*;
use crate::token::{TokenKind as T, TokenValue};
use glass_diag::Span;

impl<'a> Parser<'a> {
    /// A pattern, including `p | q` alternatives.
    pub(crate) fn parse_pattern(&mut self) -> Pat {
        let first = self.parse_pat_primary();
        if !self.at(T::Pipe) {
            return first;
        }
        let mut alts = vec![first];
        while self.eat(T::Pipe) {
            alts.push(self.parse_pat_primary());
        }
        let span = alts[0].span.to(alts.last().unwrap().span);
        self.mk_pat(PatKind::Or(alts), span)
    }

    fn parse_pat_primary(&mut self) -> Pat {
        if self.peek() == T::Newline {
            self.expected("a pattern");
            return self.mk_pat(PatKind::Error, Span::empty(self.prev_end()));
        }
        let start = self.start();
        let t = self.tok().clone();
        match t.kind {
            T::Ident => {
                let text = self.text(t.span);
                if text == "_" {
                    self.bump();
                    return self.mk_pat(PatKind::Wildcard, t.span);
                }
                if text == "null" || text == "nil" {
                    self.bump();
                    self.foreign(format!("Glass has no `{text}`: absence is `None`, an `Option`"), t.span, "write `None`", "None");
                    let path = Path { segments: vec![Ident { name: "None".to_string(), span: t.span }], span: t.span };
                    return self.mk_pat(PatKind::Variant { path, args: None }, t.span);
                }
                if text == "mut" && self.peek_at(1) == T::Ident {
                    let span = Span::new(start, self.tok_at(1).unwrap().span.start as usize);
                    self.bump();
                    let d = self.diag("E0005", "patterns don't take `mut`; bind with `var` instead", span).fix(glass_diag::Fix::maybe("remove `mut`", vec![glass_diag::Edit { span, replacement: String::new() }]));
                    self.report(d);
                    return self.parse_pat_primary();
                }
                self.bump();
                let first = Ident { name: text.to_string(), span: t.span };
                let path = self.path_rest(first);
                if self.at(T::LParen) {
                    let args = self.variant_args();
                    let span = self.span_from(start);
                    return self.mk_pat(PatKind::Variant { path, args: Some(args) }, span);
                }
                if path.segments.len() == 1 && !text.starts_with(|c: char| c.is_ascii_uppercase()) {
                    let id = path.segments.into_iter().next().unwrap();
                    return self.mk_pat(PatKind::Binding(id), t.span);
                }
                let span = path.span;
                self.mk_pat(PatKind::Variant { path, args: None }, span)
            }
            T::Minus => {
                self.bump();
                match self.peek() {
                    T::Int | T::Float => {
                        let n = self.bump();
                        let lit = match n.value {
                            TokenValue::Int(v) => LitPat::Int { value: v, negative: true },
                            TokenValue::Float(v) => LitPat::Float { value: v, negative: true },
                            _ => LitPat::Int { value: Some(0), negative: true },
                        };
                        let span = self.span_from(start);
                        self.mk_pat(PatKind::Lit(lit), span)
                    }
                    _ => {
                        self.expected("a number after `-` in a pattern");
                        let span = self.span_from(start);
                        self.mk_pat(PatKind::Error, span)
                    }
                }
            }
            T::Int => {
                self.bump();
                let v = if let TokenValue::Int(v) = t.value { v } else { None };
                self.mk_pat(PatKind::Lit(LitPat::Int { value: v, negative: false }), t.span)
            }
            T::Float => {
                self.bump();
                let v = if let TokenValue::Float(v) = t.value { v } else { 0.0 };
                self.mk_pat(PatKind::Lit(LitPat::Float { value: v, negative: false }), t.span)
            }
            T::Char => {
                self.bump();
                let c = if let TokenValue::Char(c) = t.value { c } else { '\0' };
                self.mk_pat(PatKind::Lit(LitPat::Char(c)), t.span)
            }
            T::Str => {
                self.bump();
                let lit = self.str_lit(&t);
                if lit.parts.iter().any(|p| matches!(p, StrPart::Interp(_))) {
                    let d = self.diag("E0005", "a string pattern can't use interpolation", t.span);
                    self.report(d);
                }
                self.mk_pat(PatKind::Lit(LitPat::Str(lit)), t.span)
            }
            T::KwTrue | T::KwFalse => {
                self.bump();
                self.mk_pat(PatKind::Lit(LitPat::Bool(t.kind == T::KwTrue)), t.span)
            }
            T::LParen => {
                let open = self.bump().span;
                if self.eat(T::RParen) {
                    let span = self.span_from(start);
                    return self.mk_pat(PatKind::Tuple(Vec::new()), span);
                }
                let saved = self.enter_brackets();
                let first = self.parse_pattern();
                if self.eat(T::RParen) {
                    // `(p)` is just `p`.
                    self.set_ctx(saved);
                    return first;
                }
                let mut elems = vec![first];
                if self.eat(T::Comma) {
                    let (mut rest, _) = self.comma_list(open, T::RParen, "tuple elements", |p| Some(p.parse_pattern()));
                    elems.append(&mut rest);
                } else {
                    self.expected("`,` or `)`");
                    self.skip_until_in_list(T::RParen);
                    self.eat(T::RParen);
                }
                self.set_ctx(saved);
                let span = self.span_from(start);
                self.mk_pat(PatKind::Tuple(elems), span)
            }
            T::Error => {
                self.bump();
                self.panicking = true;
                self.mk_pat(PatKind::Error, t.span)
            }
            _ => {
                self.expected("a pattern");
                let span = self.here();
                self.mk_pat(PatKind::Error, span)
            }
        }
    }

    /// `(field, name: pat, ..)` after a variant path.
    fn variant_args(&mut self) -> VariantPatArgs {
        let open = self.bump().span;
        let mut rest: Option<Span> = None;
        let (fields, span) = self.comma_list(open, T::RParen, "fields", |p| {
            let start = p.start();
            if p.at(T::DotDot) {
                let s = p.bump().span;
                if rest.is_some() {
                    let d = p.diag("E0005", "`..` can appear only once", s);
                    p.report(d);
                }
                rest = Some(s);
                return None;
            }
            if rest.is_some() {
                let d = p.diag("E0005", "`..` must come last in a variant pattern", p.tok().span);
                p.report(d);
            }
            let name = if p.at(T::Ident) && p.peek_at(1) == T::Colon {
                let t = p.bump();
                p.bump();
                Some(Ident { name: p.text(t.span).to_string(), span: t.span })
            } else {
                None
            };
            let pat = p.parse_pattern();
            Some(FieldPat { name, pat, span: p.span_from(start) })
        });
        VariantPatArgs { fields, rest, span }
    }
}
