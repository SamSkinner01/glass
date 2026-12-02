//! Items: functions, structs, enums, impls, constants, tests and `use`.

use super::Parser;
use crate::ast::*;
use crate::token::{TokenKind as T, TokenValue};
use glass_diag::{Edit, Fix, Span};

impl<'a> Parser<'a> {
    /// Parses one item. `in_impl` restricts it to `fn` and `const`.
    pub(crate) fn parse_item(&mut self, in_impl: bool) -> Item {
        let start = self.start();
        let docs = self.docs_before(start);
        let saved = self.ctx();
        self.nl_sig = false;
        self.no_struct = false;
        let is_pub = self.eat(T::KwPub);
        let kind = match self.peek() {
            T::KwFn => ItemKind::Fn(self.parse_fn()),
            T::KwConst => ItemKind::Const(self.parse_const()),
            T::KwStruct if !in_impl => ItemKind::Struct(self.parse_struct()),
            T::KwEnum if !in_impl => ItemKind::Enum(self.parse_enum()),
            T::KwImpl if !in_impl => ItemKind::Impl(self.parse_impl()),
            T::KwTest if !in_impl => ItemKind::Test(self.parse_test()),
            T::KwUse if !in_impl => ItemKind::Use(self.parse_use()),
            _ => {
                let what = if in_impl { "`fn` or `const` in an `impl` block" } else { "an item after `pub`" };
                self.expected(what);
                if in_impl {
                    self.sync_member();
                } else {
                    self.sync_item();
                }
                ItemKind::Error
            }
        };
        self.set_ctx(saved);
        if is_pub && matches!(kind, ItemKind::Test(_) | ItemKind::Use(_) | ItemKind::Impl(_)) {
            let span = Span::new(start, start + 3);
            let d = self
                .diag("E0005", "`pub` only applies to functions, types and constants", span)
                .fix(Fix::certain("remove `pub`", vec![Edit { span: Span::new(start, start + 4), replacement: String::new() }]));
            self.report(d);
        }
        Item { kind, is_pub, docs, span: self.span_from(start) }
    }

    /// Skips to the next member of an `impl` block (or its closing brace).
    fn sync_member(&mut self) {
        let mut depth = 0usize;
        loop {
            match self.peek() {
                T::Eof => return,
                T::RBrace if depth == 0 => return,
                T::LBrace => depth += 1,
                T::RBrace => depth -= 1,
                T::KwFn | T::KwPub | T::KwConst if depth == 0 && self.tok().nl_before => return,
                _ => {}
            }
            self.bump();
        }
    }

    fn parse_fn(&mut self) -> FnDecl {
        self.bump(); // fn
        let name = self.ident("a function name");
        let generics = self.parse_generics();
        let (self_param, params, params_span) = if self.at(T::LParen) {
            self.parse_params()
        } else {
            self.expected("`(` and the parameter list");
            (None, Vec::new(), Span::empty(self.prev_end()))
        };
        let ret = if self.eat(T::Arrow) { Some(self.parse_ret_type()) } else { None };
        let mut uses = Vec::new();
        let mut requires = Vec::new();
        let mut ensures = Vec::new();
        self.header_clauses(&mut uses, &mut requires, &mut ensures, true);
        let body = if self.at(T::LBrace) {
            Some(self.parse_block())
        } else if self.mode == ParseMode::Outline {
            None
        } else {
            if self.at(T::Colon) {
                // `fn f(): Int` (TypeScript/Kotlin habit).
                let span = self.tok().span;
                let d = self.diag("E0005", "return types follow `->`, not `:`", span).fix(Fix::replace("use `->`", span, " ->"));
                self.error(d);
            } else {
                self.expected("`{` to start the function body");
            }
            None
        };
        FnDecl { name, generics, self_param, params, params_span, ret, uses, requires, ensures, body, synthetic: false }
    }

    /// `uses`, `requires` and `ensures` clauses, in any order.
    fn header_clauses(&mut self, uses: &mut Vec<Ident>, requires: &mut Vec<Expr>, ensures: &mut Vec<Expr>, allow_uses: bool) {
        loop {
            match self.peek() {
                T::KwUses if allow_uses => {
                    self.bump();
                    loop {
                        if !self.at(T::Ident) {
                            self.expected("an effect name (io, fs, net, env, clock, random, proc, state)");
                            break;
                        }
                        uses.push(self.ident("an effect"));
                        if !(self.at(T::Comma) && self.peek_at(1) == T::Ident) {
                            self.eat(T::Comma);
                            break;
                        }
                        self.bump();
                    }
                }
                T::KwRequires => {
                    self.bump();
                    self.contract_list(requires);
                }
                T::KwEnsures => {
                    self.bump();
                    let saved = self.in_ensures;
                    self.in_ensures = true;
                    self.contract_list(ensures);
                    self.in_ensures = saved;
                }
                _ => return,
            }
        }
    }

    /// A comma-separated list of contract expressions (no struct literals,
    /// so that `{` starts the body).
    pub(crate) fn contract_list(&mut self, out: &mut Vec<Expr>) {
        let saved = self.ctx();
        self.nl_sig = false;
        self.no_struct = true;
        loop {
            out.push(self.parse_expr());
            if !self.eat(T::Comma) {
                break;
            }
            if matches!(self.peek(), T::LBrace | T::KwEnsures | T::KwRequires | T::KwUses | T::Eof) || (self.tok().nl_before && self.at_item_start()) {
                break;
            }
        }
        self.set_ctx(saved);
    }

    /// `[T, K: Hash, V: Hash + Ord]`, or the foreign `<T>`.
    fn parse_generics(&mut self) -> Vec<GenericParam> {
        if self.at(T::Lt) {
            let open = self.tok().span;
            let start = open.start as usize;
            self.bump();
            let mut params = Vec::new();
            loop {
                if !self.at(T::Ident) {
                    break;
                }
                params.push(self.generic_param());
                if !self.eat(T::Comma) {
                    break;
                }
            }
            if !self.eat_gt() {
                self.expected("`>`");
                return params;
            }
            let span = self.span_from(start);
            let inner = params
                .iter()
                .map(|g| {
                    if g.bounds.is_empty() {
                        g.name.name.clone()
                    } else {
                        format!("{}: {}", g.name.name, g.bounds.iter().map(|b| b.name.as_str()).collect::<Vec<_>>().join(" + "))
                    }
                })
                .collect::<Vec<_>>()
                .join(", ");
            self.foreign("generic parameters use square brackets in Glass", span, "use `[...]`", format!("[{inner}]"));
            return params;
        }
        if !self.at(T::LBracket) {
            return Vec::new();
        }
        let open = self.bump().span;
        let (params, _) = self.comma_list(open, T::RBracket, "generic parameters", |p| {
            if p.at(T::Ident) {
                Some(p.generic_param())
            } else {
                p.expected("a type parameter name");
                None
            }
        });
        params
    }

    fn generic_param(&mut self) -> GenericParam {
        let name = self.ident("a type parameter name");
        let mut bounds = Vec::new();
        if self.eat(T::Colon) {
            bounds.push(self.ident("a bound (Eq, Hash, Ord, Show or Json)"));
            while self.eat(T::Plus) {
                bounds.push(self.ident("a bound (Eq, Hash, Ord, Show or Json)"));
            }
        }
        let span = name.span.to(Span::empty(self.prev_end()));
        GenericParam { name, bounds, span }
    }

    /// `(self, a: T, b: U = default)`.
    fn parse_params(&mut self) -> (Option<SelfParam>, Vec<Param>, Span) {
        let open = self.bump().span;
        let mut self_param: Option<SelfParam> = None;
        let mut index = 0usize;
        let (params, span) = self.comma_list(open, T::RParen, "parameters", |p| {
            index += 1;
            let start = p.start();
            // Rust receivers: `&self`, `&mut self`.
            if p.at(T::Amp) && (p.peek_at(1) == T::KwSelf || (p.peek_at(1) == T::Ident && p.peek_at(2) == T::KwSelf)) {
                let is_mut = p.peek_at(1) == T::Ident;
                p.bump();
                if is_mut {
                    p.bump();
                }
                let end = p.bump().span.end as usize;
                let span = Span::new(start, end);
                let (repl, msg) = if is_mut { ("var self", "a method that changes its receiver takes `var self`") } else { ("self", "methods take `self`; there are no references") };
                p.foreign(msg, span, format!("write `{repl}`"), repl);
                self_param = Some(SelfParam { is_var: is_mut, span });
                return None;
            }
            let is_self = p.at(T::KwSelf) || (p.at(T::KwVar) && p.peek_at(1) == T::KwSelf);
            if is_self {
                let is_var = p.eat(T::KwVar);
                p.bump();
                let span = p.span_from(start);
                if index != 1 {
                    let d = p.diag("E0005", "`self` must be the first parameter", span);
                    p.report(d);
                }
                if p.at(T::Colon) {
                    let d = p.diag("E0005", "`self` has no type annotation", p.tok().span);
                    p.error(d);
                    p.bump();
                    p.parse_type();
                }
                self_param = Some(SelfParam { is_var, span });
                return None;
            }
            if p.at(T::KwVar) {
                let span = p.tok().span;
                let d = p
                    .diag("E0005", "parameters can't be `var`; only `var self` exists", span)
                    .note("copy the parameter into a variable instead: `var x = x`")
                    .fix(Fix::maybe("remove `var`", vec![Edit { span: Span::new(start, start + 4), replacement: String::new() }]));
                p.error(d);
                p.bump();
            }
            let name = p.ident("a parameter name");
            let ty = if p.eat(T::Colon) {
                p.parse_type()
            } else {
                let msg = format!("parameter `{}` needs a type: write `{}: Type`", name.name, name.name);
                let d = p.diag("E0110", msg, name.span).note("parameter types are never inferred; only `let` bindings are");
                p.error(d);
                Type { kind: TypeKind::Error, span: Span::empty(p.prev_end()) }
            };
            let default = if p.eat(T::Eq) { Some(p.parse_expr()) } else { None };
            Some(Param { name, ty, default, span: p.span_from(start) })
        });
        (self_param, params, span)
    }

    fn parse_struct(&mut self) -> StructDecl {
        self.bump(); // struct
        let name = self.ident("a struct name");
        let generics = self.parse_generics();
        let mut invariants = Vec::new();
        if self.eat(T::KwRequires) {
            self.contract_list(&mut invariants);
        }
        if !self.at(T::LBrace) {
            self.expected("`{` and the struct's fields");
            return StructDecl { name, generics, invariants, fields: Vec::new(), body_span: Span::empty(self.prev_end()) };
        }
        let header_end = self.prev_end();
        let open = self.bump().span;
        let had_header = !invariants.is_empty();
        let mut misplaced: Vec<(Span, Expr)> = Vec::new();
        let (fields, body_span) = self.comma_list(open, T::RBrace, "fields", |p| {
            // `requires` among the fields: the invariant belongs in the header. (`requires:`
            // is a field named with a keyword, reported as such.)
            while p.at(T::KwRequires) && p.peek_at(1) != T::Colon {
                let kw = p.bump().span;
                let saved = p.ctx();
                p.no_struct = true;
                let e = p.parse_expr();
                p.set_ctx(saved);
                let mut end = p.prev_end();
                if p.at(T::Comma) {
                    end = p.bump().span.end as usize;
                }
                misplaced.push((Span::new(kw.start as usize, end), e));
                if p.at(T::RBrace) || p.at(T::Eof) || !p.tok().nl_before {
                    return None;
                }
            }
            p.parse_field_decl(false)
        });
        for (i, (span, e)) in misplaced.into_iter().enumerate() {
            let clause = self.text(e.span).to_string();
            // Delete the whole line the clause is on.
            let line_start = self.src[..span.start as usize].rfind('\n').unwrap_or(span.start as usize);
            let insert = if had_header || i > 0 {
                Edit { span: Span::empty(header_end), replacement: format!(", {clause}") }
            } else {
                Edit { span: Span::new(header_end, open.start as usize), replacement: format!("\n    requires {clause}\n") }
            };
            let d = self
                .diag("E0005", "a struct's invariant goes in its header, before `{`", span)
                .note("write `struct Name requires cond { fields }`, as with a function's `requires`")
                .fix(Fix::certain("move it into the header", vec![insert, Edit { span: Span::new(line_start, span.end as usize), replacement: String::new() }]));
            self.report(d);
            invariants.push(e);
        }
        StructDecl { name, generics, invariants, fields, body_span }
    }

    /// `name: Type as "wire" = default`. For enum payloads (`variant`), a
    /// bare type (`Circle(Float)`) is reported: payload fields are named.
    fn parse_field_decl(&mut self, variant: bool) -> Option<FieldDecl> {
        let start = self.start();
        let docs = self.docs_before(start);
        if self.at(T::KwPub) {
            let span = self.tok().span;
            let end = self.tok_at(1).map(|t| t.span.start as usize).unwrap_or(span.end as usize);
            let d = self
                .diag("E0005", "fields can't be marked `pub`: the fields of a `pub struct` are public", span)
                .fix(Fix::certain("remove `pub`", vec![Edit { span: Span::new(start, end), replacement: String::new() }]));
            self.report(d);
            self.bump();
        }
        let start = self.start();
        if variant && !(self.at(T::Ident) && self.peek_at(1) == T::Colon) {
            let ty = self.parse_type();
            let span = ty.span;
            let ty_text = self.text(span).to_string();
            let d = self
                .diag("E0008", "enum payload fields are named in Glass", span)
                .note("patterns and constructors use the field names: `Shape.Circle(radius: 1.0)`")
                .fix(Fix::maybe("name the field", vec![Edit { span, replacement: format!("value: {ty_text}") }]));
            self.error(d);
            return Some(FieldDecl { docs, name: Ident { name: String::new(), span: Span::empty(start) }, ty, wire_name: None, default: None, span });
        }
        let name = self.ident("a field name");
        if name.is_missing() {
            return None;
        }
        let ty = if self.eat(T::Colon) {
            self.parse_type()
        } else {
            let what = format!("`:` and the type of field `{}`", name.name);
            self.expected(&what);
            Type { kind: TypeKind::Error, span: Span::empty(self.prev_end()) }
        };
        let wire_name = self.wire_name();
        let default = if self.eat(T::Eq) { Some(self.parse_expr()) } else { None };
        Some(FieldDecl { docs, name, ty, wire_name, default, span: self.span_from(start) })
    }

    /// `as "name"` after a field type or a variant.
    fn wire_name(&mut self) -> Option<WireName> {
        if !self.at(T::KwAs) {
            return None;
        }
        self.bump();
        if !self.at(T::Str) {
            self.expected("a string with the wire name, as in `as \"createdAt\"`");
            return None;
        }
        let t = self.bump();
        let value = match &t.value {
            TokenValue::Str(s) => {
                let mut v = String::new();
                for p in &s.parts {
                    match p {
                        crate::token::StrTokPart::Text { value, .. } => v.push_str(value),
                        crate::token::StrTokPart::Interp { span, .. } => {
                            let d = self.diag("E0005", "a wire name can't use interpolation", *span);
                            self.report(d);
                        }
                    }
                }
                v
            }
            _ => String::new(),
        };
        Some(WireName { value, span: t.span })
    }

    fn parse_enum(&mut self) -> EnumDecl {
        self.bump(); // enum
        let name = self.ident("an enum name");
        let generics = self.parse_generics();
        if !self.at(T::LBrace) {
            self.expected("`{` and the enum's variants");
            return EnumDecl { name, generics, variants: Vec::new(), body_span: Span::empty(self.prev_end()) };
        }
        let open = self.bump().span;
        let (variants, body_span) = self.comma_list(open, T::RBrace, "variants", |p| {
            let start = p.start();
            let docs = p.docs_before(start);
            let name = p.ident("a variant name");
            if name.is_missing() {
                return None;
            }
            let fields = if p.at(T::LParen) {
                let open = p.bump().span;
                let (fields, _) = p.comma_list(open, T::RParen, "fields", |p| p.parse_field_decl(true));
                Some(fields)
            } else if p.at(T::LBrace) {
                // Rust struct-like variant: `Rect { w: Float }`.
                let open = p.bump().span;
                let (fields, close) = p.comma_list(open, T::RBrace, "fields", |p| p.parse_field_decl(true));
                let inner = p.text(Span::new(open.end as usize, (close.end as usize).saturating_sub(1))).trim().trim_end_matches(',').to_string();
                let d = p
                    .diag("E0008", "variant payloads use parentheses in Glass", close)
                    .fix(Fix::replace("use `(...)`", Span::new(name.span.end as usize, close.end as usize), format!("({inner})")));
                p.report(d);
                Some(fields)
            } else {
                None
            };
            let wire_name = p.wire_name();
            Some(VariantDecl { docs, name, fields, wire_name, span: p.span_from(start) })
        });
        EnumDecl { name, generics, variants, body_span }
    }

    fn parse_impl(&mut self) -> ImplDecl {
        self.bump(); // impl
        let target = self.parse_type();
        if self.at(T::KwFor) {
            let span = self.tok().span;
            let d = self.diag("E0005", "Glass has no traits: `impl` blocks only add methods to a type", span);
            self.error(d);
            self.bump();
            self.parse_type();
        }
        if !self.at(T::LBrace) {
            self.expected("`{`");
            return ImplDecl { target, members: Vec::new(), body_span: Span::empty(self.prev_end()) };
        }
        let open = self.bump().span;
        let saved = self.enter_brackets();
        let mut members = Vec::new();
        loop {
            self.panicking = false;
            while self.eat(T::Semi) {}
            if self.eat(T::RBrace) {
                break;
            }
            if self.at(T::Eof) {
                self.unclosed(open, "{");
                break;
            }
            if matches!(self.peek(), T::KwStruct | T::KwEnum | T::KwImpl | T::KwTest | T::KwUse) && self.tok().nl_before {
                self.unclosed(open, "{");
                break;
            }
            let before = self.pos;
            members.push(self.parse_item(true));
            if self.pos == before {
                self.bump();
            }
        }
        self.set_ctx(saved);
        ImplDecl { target, members, body_span: open.to(Span::empty(self.prev_end())) }
    }

    fn parse_const(&mut self) -> ConstDecl {
        self.bump(); // const
        let name = self.ident("a constant name");
        let ty = if self.eat(T::Colon) { Some(self.parse_type()) } else { None };
        let value = if self.eat(T::Eq) {
            let saved = self.ctx();
            self.nl_sig = true;
            let e = self.parse_expr();
            self.set_ctx(saved);
            Some(e)
        } else {
            if self.mode != ParseMode::Outline {
                self.expected("`=` and the constant's value");
            }
            None
        };
        ConstDecl { name, ty, value }
    }

    fn parse_test(&mut self) -> TestDecl {
        self.bump(); // test
        let (name, name_span) = if self.at(T::Str) {
            let t = self.bump();
            let mut name = String::new();
            if let TokenValue::Str(s) = &t.value {
                for p in &s.parts {
                    match p {
                        crate::token::StrTokPart::Text { value, .. } => name.push_str(value),
                        crate::token::StrTokPart::Interp { span, .. } => {
                            let d = self.diag("E0005", "a test name can't use interpolation", *span);
                            self.report(d);
                        }
                    }
                }
            }
            (name, t.span)
        } else {
            self.expected("a string naming the test, as in `test \"adds numbers\" { ... }`");
            (String::new(), Span::empty(self.prev_end()))
        };
        let mut inputs = Vec::new();
        if self.eat(T::KwFor) {
            loop {
                let start = self.start();
                let name = self.ident("an input name");
                if name.is_missing() {
                    break;
                }
                let ty = if self.eat(T::Colon) {
                    self.parse_type()
                } else {
                    let what = format!("`:` and the type of input `{}`", name.name);
                    self.expected(&what);
                    Type { kind: TypeKind::Error, span: Span::empty(self.prev_end()) }
                };
                let range = if self.eat(T::KwIn) { self.range_bound() } else { None };
                inputs.push(TestInput { name, ty, range, span: self.span_from(start) });
                if !(self.at(T::Comma) && self.peek_at(1) == T::Ident) {
                    self.eat(T::Comma);
                    break;
                }
                self.bump();
            }
        }
        let mut requires = Vec::new();
        while self.eat(T::KwRequires) {
            self.contract_list(&mut requires);
        }
        let body = if self.at(T::LBrace) {
            self.parse_block()
        } else {
            self.expected("`{` to start the test body");
            Block { stmts: Vec::new(), span: Span::empty(self.prev_end()) }
        };
        TestDecl { name, name_span, inputs, requires, body }
    }

    /// `a..b` or `a..=b` bounding a test input.
    fn range_bound(&mut self) -> Option<RangeBound> {
        let saved = self.ctx();
        self.no_struct = true;
        self.nl_sig = false;
        let start = self.start();
        let lo = self.parse_bp(super::expr::RANGE_BP + 1);
        let inclusive = match self.peek() {
            T::DotDot => false,
            T::DotDotEq => true,
            _ => {
                self.expected("`..` or `..=`, as in `in 0..100`");
                self.set_ctx(saved);
                return None;
            }
        };
        self.bump();
        let hi = self.parse_bp(super::expr::RANGE_BP + 1);
        self.set_ctx(saved);
        Some(RangeBound { start: lo, end: hi, inclusive, span: self.span_from(start) })
    }

    fn parse_use(&mut self) -> UseDecl {
        let use_start = self.start();
        self.bump(); // use
        let first = self.ident("a module path");
        let mut segs = vec![first];
        let mut items = None;
        loop {
            if !(self.at(T::Dot) || self.at(T::ColonColon)) {
                break;
            }
            if self.at(T::ColonColon) {
                let span = self.tok().span;
                self.foreign("Glass uses `.` as its only path separator, not `::`", span, "replace `::` with `.`", ".");
            }
            self.bump();
            match self.peek() {
                T::Ident => {
                    let t = self.bump();
                    segs.push(Ident { name: self.text(t.span).to_string(), span: t.span });
                }
                T::LBrace => {
                    let open = self.bump().span;
                    let (list, _) = self.comma_list(open, T::RBrace, "imported names", |p| {
                        let start = p.start();
                        let name = p.ident("a name to import");
                        if name.is_missing() {
                            return None;
                        }
                        let alias = if p.eat(T::KwAs) { Some(p.ident("the new name")) } else { None };
                        Some(UseItem { name, alias, span: p.span_from(start) })
                    });
                    items = Some(list);
                    break;
                }
                T::Star => {
                    let span = self.tok().span;
                    let d = self.diag("E0005", "Glass has no wildcard imports: import the module, or list the names in `{...}`", span);
                    self.error(d);
                    self.bump();
                    break;
                }
                _ => {
                    self.expected("a name or `{` after `.`");
                    break;
                }
            }
        }
        if self.at(T::KwAs) && items.is_none() && segs.len() >= 2 {
            // `use a.b as c` -> `use a.{b as c}`.
            let as_start = self.start();
            self.bump();
            let alias = self.ident("the new name");
            let last = segs.pop().unwrap();
            let prefix = segs.iter().map(|s| s.name.as_str()).collect::<Vec<_>>().join(".");
            let span = Span::new(use_start, self.prev_end());
            let fixed = format!("use {prefix}.{{{} as {}}}", last.name, alias.name);
            let d = self
                .diag("E0005", "`as` renames items inside braces: `use a.{b as c}`", Span::new(as_start, self.prev_end()))
                .fix(Fix::replace("move the name into braces", span, fixed));
            self.report(d);
            let item_span = last.span.to(alias.span);
            items = Some(vec![UseItem { name: last, alias: Some(alias), span: item_span }]);
        }
        let span = segs[0].span.to(segs.last().unwrap().span);
        UseDecl { path: Path { segments: segs, span }, items }
    }
}
