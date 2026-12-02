//! Types.

use super::Parser;
use crate::ast::*;
use crate::token::TokenKind as T;
use glass_diag::Span;

impl<'a> Parser<'a> {
    /// A type in a position where a function type may end with `uses ...`.
    pub(crate) fn parse_type(&mut self) -> Type {
        self.parse_type_inner(true)
    }

    /// A function's return type: a function type here can't take `uses`,
    /// which belongs to the declaration (parenthesize to attach it).
    pub(crate) fn parse_ret_type(&mut self) -> Type {
        self.parse_type_inner(false)
    }

    fn parse_type_inner(&mut self, allow_uses: bool) -> Type {
        let start = self.start();
        let diags_before = self.diags.len();
        let mut ty = match self.peek() {
            T::LParen => {
                let open = self.bump().span;
                if self.eat(T::RParen) {
                    Type { kind: TypeKind::Tuple(Vec::new()), span: self.span_from(start) }
                } else {
                    let saved = self.enter_brackets();
                    let first = self.parse_type();
                    let kind = if self.eat(T::RParen) {
                        TypeKind::Paren(Box::new(first))
                    } else if self.eat(T::Comma) {
                        let (mut rest, _) = self.comma_list(open, T::RParen, "tuple element types", |p| Some(p.parse_type()));
                        let mut elems = vec![first];
                        elems.append(&mut rest);
                        TypeKind::Tuple(elems)
                    } else {
                        self.expected("`,` or `)`");
                        self.skip_until_in_list(T::RParen);
                        self.eat(T::RParen);
                        TypeKind::Paren(Box::new(first))
                    };
                    self.set_ctx(saved);
                    Type { kind, span: self.span_from(start) }
                }
            }
            T::KwFn => {
                self.bump();
                let params = if self.at(T::LParen) {
                    let open = self.bump().span;
                    self.comma_list(open, T::RParen, "parameter types", |p| {
                        // Allow (and ignore) names: `fn(x: Int)` is a common slip.
                        if p.at(T::Ident) && p.peek_at(1) == T::Colon {
                            let s = p.tok().span;
                            let d = p.diag("E0005", "function types list parameter types only, without names", s);
                            p.report(d);
                            p.bump();
                            p.bump();
                        }
                        Some(p.parse_type())
                    })
                    .0
                } else {
                    self.expected("`(` after `fn` in a function type");
                    Vec::new()
                };
                let ret = if self.eat(T::Arrow) { Some(Box::new(self.parse_type_inner(allow_uses))) } else { None };
                let mut uses = Vec::new();
                if allow_uses && self.at(T::KwUses) {
                    self.bump();
                    uses.push(self.ident("an effect name"));
                    // `uses a, b`: continue while `, name` isn't the next
                    // field, parameter or type (`name:` or `Name`).
                    while self.at(T::Comma)
                        && self.peek_at(1) == T::Ident
                        && !matches!(self.peek_at(2), T::Colon | T::Eq)
                        && self.tok_at(1).is_some_and(|t| self.text(t.span).starts_with(|c: char| c.is_ascii_lowercase()))
                    {
                        self.bump();
                        uses.push(self.ident("an effect name"));
                    }
                }
                Type { kind: TypeKind::Fn { params, ret, uses }, span: self.span_from(start) }
            }
            T::Ident => {
                let t = self.bump();
                let first = Ident { name: self.text(t.span).to_string(), span: t.span };
                let path = self.path_rest(first);
                let mut args = Vec::new();
                let mut foreign_generic = false;
                if self.at(T::LBracket) && self.peek_at(1) != T::RBracket {
                    let open = self.bump().span;
                    args = self.comma_list(open, T::RBracket, "type arguments", |p| Some(p.parse_type())).0;
                } else if self.at(T::Lt) {
                    self.bump();
                    loop {
                        args.push(self.parse_type());
                        if !self.eat(T::Comma) {
                            break;
                        }
                    }
                    if !self.eat_gt() {
                        self.expected("`>`");
                    }
                    foreign_generic = true;
                }
                let ty = Type { kind: TypeKind::Named { path, args }, span: self.span_from(start) };
                if foreign_generic {
                    self.foreign_type(ty, diags_before, "generic types use square brackets in Glass: `List[T]`")
                } else {
                    ty
                }
            }
            T::Amp => {
                let s = self.tok().span;
                let d = self.diag("E0005", "Glass has no references: values are copied, so write the type itself", s).fix(glass_diag::Fix::replace("remove `&`", s, ""));
                self.report(d);
                self.bump();
                if self.at_ident("mut") {
                    self.bump();
                }
                return self.parse_type_inner(allow_uses);
            }
            _ => {
                self.expected("a type");
                return Type { kind: TypeKind::Error, span: Span::empty(self.prev_end()) };
            }
        };
        // `T[]` (TypeScript/Java arrays).
        while self.at(T::LBracket) && self.peek_at(1) == T::RBracket && !self.tok().nl_before {
            self.bump();
            self.bump();
            let span = self.span_from(start);
            let list = Ident { name: "List".to_string(), span };
            ty = Type { kind: TypeKind::Named { path: Path { segments: vec![list], span }, args: vec![ty] }, span };
            ty = self.foreign_type(ty, diags_before, "Glass writes a list type as `List[T]`");
        }
        ty
    }

    /// Reports a foreign type spelling with a certain fix that rewrites the
    /// whole type, dropping diagnostics for foreign parts nested inside it.
    fn foreign_type(&mut self, mut ty: Type, diags_before: usize, msg: &str) -> Type {
        let span = ty.span;
        let mut i = 0;
        self.diags.retain(|d| {
            i += 1;
            i <= diags_before || !(d.code == "E0008" && d.span.start >= span.start && d.span.end <= span.end)
        });
        canonicalize_names(&mut ty);
        let fixed = type_to_string(&ty);
        self.foreign(msg, span, format!("write `{fixed}`"), fixed);
        ty
    }

    /// Consumes a `>`, splitting `>>`, `>=` and `>>=` tokens.
    pub(crate) fn eat_gt(&mut self) -> bool {
        let t = self.tok().clone();
        let rest = match t.kind {
            T::Gt => {
                self.bump();
                return true;
            }
            T::Shr => T::Gt,
            T::Ge => T::Eq,
            T::ShrEq => T::Ge,
            _ => return false,
        };
        let tok = &mut self.toks[self.pos];
        tok.kind = rest;
        tok.span = Span::new(t.span.start as usize + 1, t.span.end as usize);
        tok.nl_before = false;
        true
    }
}

/// Maps the collection names of other languages to Glass's.
fn canonicalize_names(ty: &mut Type) {
    match &mut ty.kind {
        TypeKind::Named { path, args } => {
            if path.segments.len() == 1 {
                let n = &mut path.segments[0].name;
                let new = match n.as_str() {
                    "Vec" | "Array" | "ArrayList" | "list" | "Seq" | "Sequence" => Some("List"),
                    "HashMap" | "BTreeMap" | "Dict" | "Dictionary" | "dict" | "Record" => Some("Map"),
                    "HashSet" | "BTreeSet" | "set" => Some("Set"),
                    "string" | "str" | "&str" => Some("String"),
                    _ => None,
                };
                if let Some(new) = new {
                    *n = new.to_string();
                }
            }
            for a in args {
                canonicalize_names(a);
            }
        }
        TypeKind::Tuple(ts) => ts.iter_mut().for_each(canonicalize_names),
        TypeKind::Fn { params, ret, .. } => {
            params.iter_mut().for_each(canonicalize_names);
            if let Some(r) = ret {
                canonicalize_names(r);
            }
        }
        TypeKind::Paren(t) => canonicalize_names(t),
        TypeKind::Error => {}
    }
}

/// Prints a type in canonical Glass syntax.
pub fn type_to_string(ty: &Type) -> String {
    match &ty.kind {
        TypeKind::Named { path, args } => {
            let mut s = path.to_dotted();
            if !args.is_empty() {
                s.push('[');
                s.push_str(&args.iter().map(type_to_string).collect::<Vec<_>>().join(", "));
                s.push(']');
            }
            s
        }
        TypeKind::Tuple(ts) => {
            if ts.len() == 1 {
                format!("({},)", type_to_string(&ts[0]))
            } else {
                format!("({})", ts.iter().map(type_to_string).collect::<Vec<_>>().join(", "))
            }
        }
        TypeKind::Fn { params, ret, uses } => {
            let mut s = format!("fn({})", params.iter().map(type_to_string).collect::<Vec<_>>().join(", "));
            if let Some(r) = ret {
                s.push_str(" -> ");
                s.push_str(&type_to_string(r));
            }
            if !uses.is_empty() {
                s.push_str(" uses ");
                s.push_str(&uses.iter().map(|u| u.name.as_str()).collect::<Vec<_>>().join(", "));
            }
            s
        }
        TypeKind::Paren(t) => format!("({})", type_to_string(t)),
        TypeKind::Error => "_".to_string(),
    }
}
