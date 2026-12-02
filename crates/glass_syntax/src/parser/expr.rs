//! Expressions: a Pratt parser over the precedence table of PROMPT.md §4.5
//! (decision D9: postfix binds tighter than prefix).

use super::Parser;
use crate::ast::*;
use crate::token::{StrTokPart, TokenKind as T, TokenValue};
use glass_diag::{Edit, Fix, Span};

/// Binding power of the range operators `..` and `..=`.
pub(crate) const RANGE_BP: u8 = 4;
/// Operand binding power of prefix `-` and `!` (only postfix binds tighter).
pub(crate) const PREFIX_BP: u8 = 11;

fn binop(k: T) -> Option<(Option<BinaryOp>, u8)> {
    use BinaryOp::*;
    let op = match k {
        T::PipePipe => Or,
        T::AmpAmp => And,
        T::EqEq => Eq,
        T::Ne => Ne,
        T::Lt => Lt,
        T::Le => Le,
        T::Gt => Gt,
        T::Ge => Ge,
        T::DotDot | T::DotDotEq => return Some((None, RANGE_BP)),
        T::Pipe => BitOr,
        T::Caret => BitXor,
        T::Amp => BitAnd,
        T::Shl => Shl,
        T::Shr => Shr,
        T::Plus => Add,
        T::Minus => Sub,
        T::Star => Mul,
        T::Slash => Div,
        T::Percent => Rem,
        _ => return None,
    };
    Some((Some(op), op.precedence()))
}

impl<'a> Parser<'a> {
    /// A full expression.
    pub(crate) fn parse_expr(&mut self) -> Expr {
        self.parse_bp(0)
    }

    /// An expression whose binary operators all bind at least as tightly as `min_bp`.
    pub(crate) fn parse_bp(&mut self, min_bp: u8) -> Expr {
        let mut lhs = self.parse_prefix();
        loop {
            // A line break that ends the statement shows up as `Newline`,
            // which nothing below accepts.
            let k = self.peek();
            match k {
                T::Dot | T::ColonColon => {
                    lhs = self.parse_dot(lhs);
                    continue;
                }
                T::LParen => {
                    lhs = self.parse_call(lhs);
                    continue;
                }
                T::LBracket => {
                    let open = self.bump().span;
                    let saved = self.enter_brackets();
                    let index = self.parse_expr();
                    if !self.eat(T::RBracket) {
                        if self.at(T::Eof) {
                            self.unclosed(open, "[");
                        } else {
                            self.expected("`]`");
                            self.skip_until_in_list(T::RBracket);
                            self.eat(T::RBracket);
                        }
                    }
                    self.set_ctx(saved);
                    let span = lhs.span.to(Span::empty(self.prev_end()));
                    lhs = self.mk_expr(ExprKind::Index { base: Box::new(lhs), index: Box::new(index) }, span);
                    continue;
                }
                T::Question => {
                    if self.looks_like_ternary() {
                        if min_bp > 0 {
                            break;
                        }
                        lhs = self.parse_ternary(lhs);
                        continue;
                    }
                    self.bump();
                    let span = lhs.span.to(Span::empty(self.prev_end()));
                    lhs = self.mk_expr(ExprKind::Try(Box::new(lhs)), span);
                    continue;
                }
                T::LBrace if !self.no_struct && is_struct_path(&lhs) => {
                    lhs = self.parse_struct_lit(lhs);
                    continue;
                }
                T::LBrace if self.no_struct && is_struct_path(&lhs) && self.struct_lit_in_head() => {
                    // ADR-200: parsed anyway, reported once, with the parentheses as the fix.
                    let start = lhs.span.start as usize;
                    lhs = self.parse_struct_lit(lhs);
                    let end = lhs.span.end as usize;
                    let d = self
                        .diag("E0005", "a struct literal in an `if`, `while`, `for` or `match` head needs parentheses", lhs.span)
                        .note("without them, its `{` would start the body")
                        .fix(Fix::certain(
                            "add the parentheses",
                            vec![Edit { span: Span::empty(start), replacement: "(".into() }, Edit { span: Span::empty(end), replacement: ")".into() }],
                        ));
                    self.report(d);
                    continue;
                }
                T::Plus | T::Minus if self.at_incdec() => break,
                _ => {}
            }
            let Some((op, prec)) = binop(k) else { break };
            if prec < min_bp {
                break;
            }
            let op_tok = self.bump();
            let rhs = self.parse_bp(prec + 1);
            let span = lhs.span.to(rhs.span);
            lhs = match op {
                Some(op) => {
                    if op.is_comparison() {
                        if let ExprKind::Binary { op: inner, .. } = &lhs.kind {
                            if inner.is_comparison() {
                                self.chained_comparison(&lhs, op_tok.span);
                            }
                        }
                    }
                    self.mk_expr(ExprKind::Binary { op, lhs: Box::new(lhs), rhs: Box::new(rhs) }, span)
                }
                None => {
                    if matches!(lhs.kind, ExprKind::Range { .. }) {
                        let d = self.diag("E0005", "ranges can't be chained", op_tok.span);
                        self.report(d);
                    }
                    let inclusive = op_tok.kind == T::DotDotEq;
                    self.mk_expr(ExprKind::Range { start: Box::new(lhs), end: Box::new(rhs), inclusive }, span)
                }
            };
            // Comparisons don't associate: `a < b < c` is reported above.
        }
        lhs
    }

    /// E0016 for `a < b < c`, with a fix that splits it with `&&`.
    fn chained_comparison(&mut self, lhs: &Expr, op_span: Span) {
        if let ExprKind::Binary { rhs: middle, .. } = &lhs.kind {
            let mid = self.text(middle.span).to_string();
            let d = self
                .diag("E0016", "comparisons can't be chained", op_span)
                .note("Python and C give `a < b < c` different meanings, so Glass rejects it")
                .fix(Fix::maybe("compare twice with `&&`", vec![Edit { span: Span::empty(op_span.start as usize), replacement: format!("&& {mid} ") }]));
            self.report(d);
        }
    }

    /// `++` or `--` written directly after an operand and ending the statement.
    pub(crate) fn at_incdec(&self) -> bool {
        if !(self.adjacent(T::Plus, T::Plus) || self.adjacent(T::Minus, T::Minus)) {
            return false;
        }
        match self.tok_at(2) {
            None => true,
            Some(t) => t.nl_before || matches!(t.kind, T::Eof | T::RBrace | T::Semi | T::RParen | T::Comma),
        }
    }

    fn parse_prefix(&mut self) -> Expr {
        let start = self.start();
        if self.at_nl() {
            let d = self.diag("E0013", "expected an expression, found the end of the line", Span::empty(self.prev_end()));
            self.error(d);
            return self.error_expr();
        }
        match self.peek() {
            T::Minus | T::Bang | T::Tilde => {
                let t = self.bump();
                if t.kind == T::Tilde {
                    self.foreign("Glass flips bits with `!`, not `~`", t.span, "write `!`", "!");
                }
                // A prefix operator never continues a line (§4.1 (b)), even
                // `-`, which is also a binary operator.
                if self.nl_sig && self.tok().nl_before {
                    let d = self.diag("E0013", "expected an expression after the operator, on the same line", Span::empty(self.prev_end()));
                    self.error(d);
                    return self.error_expr();
                }
                let operand = self.parse_bp(PREFIX_BP);
                let op = if t.kind == T::Minus { UnaryOp::Neg } else { UnaryOp::Not };
                let span = self.span_from(start);
                self.mk_expr(ExprKind::Unary { op, operand: Box::new(operand) }, span)
            }
            T::Pipe | T::PipePipe => self.parse_closure(),
            _ => self.parse_primary(),
        }
    }

    pub(crate) fn parse_primary(&mut self) -> Expr {
        let start = self.start();
        let t = self.tok().clone();
        match t.kind {
            T::Int => {
                self.bump();
                let value = if let TokenValue::Int(v) = t.value { v } else { None };
                self.mk_expr(ExprKind::Int { value }, t.span)
            }
            T::Float => {
                self.bump();
                let value = if let TokenValue::Float(v) = t.value { v } else { 0.0 };
                self.mk_expr(ExprKind::Float { value }, t.span)
            }
            T::Char => {
                self.bump();
                let c = if let TokenValue::Char(c) = t.value { c } else { '\0' };
                self.mk_expr(ExprKind::Char(c), t.span)
            }
            T::Str => {
                self.bump();
                let lit = self.str_lit(&t);
                self.mk_expr(ExprKind::Str(lit), t.span)
            }
            T::KwTrue | T::KwFalse => {
                self.bump();
                self.mk_expr(ExprKind::Bool(t.kind == T::KwTrue), t.span)
            }
            T::KwSelf => {
                self.bump();
                self.mk_expr(ExprKind::SelfValue, t.span)
            }
            T::Ident => {
                if self.at_rust_macro() {
                    return self.parse_rust_macro();
                }
                let name = self.text(t.span);
                // Python's `f"..."`: the string itself is fine (a `{name}` inside gets E0007).
                if (name == "f" || name == "F")
                    && self.tok_at(1).is_some_and(|n| n.kind == T::Str && n.span.start == t.span.end)
                {
                    self.bump();
                    self.foreign("Glass strings need no `f` prefix: every string interpolates `${...}`", t.span, "remove the `f`", "");
                    let s = self.tok().clone();
                    self.bump();
                    let lit = self.str_lit(&s);
                    return self.mk_expr(ExprKind::Str(lit), s.span);
                }
                // Rust's `loop { ... }`: parsed as `while true { ... }`.
                if name == "loop" && self.tok_at(1).is_some_and(|n| n.kind == T::LBrace && !n.nl_before) {
                    self.bump();
                    self.foreign("Glass has no `loop`: write `while true`", t.span, "write `while true`", "while true");
                    let cond = self.mk_expr(ExprKind::Bool(true), t.span);
                    let body = self.parse_block();
                    let span = self.span_from(start);
                    return self.mk_expr(ExprKind::While { cond: Box::new(cond), body }, span);
                }
                // Python's `lambda x, y: body`.
                if name == "lambda" && matches!(self.peek_at(1), T::Ident | T::Colon) {
                    return self.parse_python_lambda();
                }
                if name == "null" || name == "nil" {
                    self.bump();
                    self.foreign(format!("Glass has no `{name}`: absence is `None`, an `Option`"), t.span, "write `None`", "None");
                    let id = Ident { name: "None".to_string(), span: t.span };
                    return self.mk_expr(ExprKind::Name(id), t.span);
                }
                if self.in_ensures && name == "result" {
                    self.bump();
                    return self.mk_expr(ExprKind::Result, t.span);
                }
                if self.in_ensures && name == "old" && self.peek_at(1) == T::LParen {
                    self.bump();
                    let open = self.bump().span;
                    let saved = self.enter_brackets();
                    let inner = self.parse_expr();
                    if !self.eat(T::RParen) {
                        self.expected("`)`");
                        let _ = open;
                    }
                    self.set_ctx(saved);
                    let span = self.span_from(start);
                    return self.mk_expr(ExprKind::Old(Box::new(inner)), span);
                }
                self.bump();
                let id = Ident { name: name.to_string(), span: t.span };
                self.mk_expr(ExprKind::Name(id), t.span)
            }
            T::LParen => self.parse_paren(),
            T::LBracket => self.parse_list(),
            T::LBrace => {
                if self.looks_like_brace_map() {
                    return self.parse_brace_map();
                }
                let b = self.parse_block();
                let span = b.span;
                self.mk_expr(ExprKind::Block(b), span)
            }
            T::KwIf => self.parse_if(),
            T::KwMatch => self.parse_match(),
            T::KwFor => self.parse_for(),
            T::KwWhile => self.parse_while(),
            T::KwBreak | T::KwContinue => {
                self.bump();
                let kind = if t.kind == T::KwBreak { ExprKind::Break } else { ExprKind::Continue };
                self.mk_expr(kind, t.span)
            }
            T::KwReturn => {
                self.bump();
                let value = if self.at_nl() || matches!(self.peek(), T::RBrace | T::RParen | T::RBracket | T::Comma | T::Semi | T::Eof) {
                    None
                } else {
                    Some(Box::new(self.parse_expr()))
                };
                let span = self.span_from(start);
                self.mk_expr(ExprKind::Return(value), span)
            }
            T::KwScope => {
                self.bump();
                let b = if self.at_body_brace() {
                    self.parse_block()
                } else {
                    self.expected("`{` after `scope`");
                    Block { stmts: Vec::new(), span: Span::empty(self.prev_end()) }
                };
                let span = self.span_from(start);
                self.mk_expr(ExprKind::Scope(b), span)
            }
            T::KwSpawn => {
                self.bump();
                let e = self.parse_expr();
                let span = self.span_from(start);
                self.mk_expr(ExprKind::Spawn(Box::new(e)), span)
            }
            T::KwFn => self.parse_lambda(),
            T::Error => {
                self.bump();
                self.panicking = true;
                self.mk_expr(ExprKind::Error, t.span)
            }
            _ => {
                // When the line ended early (`a +` then a new line), point at
                // the end of that line rather than at the next one.
                let (msg, span) = match self.prev_kind() {
                    Some(k) if self.tok().nl_before && self.pos > 0 => (
                        format!("expected an expression after `{}`, found {} on the next line", k.spelling().unwrap_or("?"), self.found()),
                        Span::empty(self.prev_end()),
                    ),
                    _ => (format!("expected an expression, found {}", self.found()), self.here()),
                };
                let d = self.diag("E0013", msg, span);
                self.error(d);
                // Consume tokens that can't continue anything, so recovery progresses.
                if matches!(self.peek(), T::KwElse | T::FatArrow | T::Arrow | T::Colon | T::Question | T::Eq) {
                    self.bump();
                }
                self.error_expr()
            }
        }
    }

    /// Converts a string token into a literal, parsing interpolations.
    pub(crate) fn str_lit(&mut self, t: &crate::token::Token) -> StrLit {
        let TokenValue::Str(s) = &t.value else {
            return StrLit { kind: StrKind::Plain, parts: Vec::new(), suspects: Vec::new() };
        };
        let mut parts = Vec::new();
        for p in &s.parts {
            match p {
                StrTokPart::Text { value, span } => parts.push(StrPart::Text { value: value.clone(), span: *span }),
                StrTokPart::Interp { tokens, span } => {
                    let e = self.parse_interp(tokens.clone(), *span);
                    parts.push(StrPart::Interp(e));
                }
            }
        }
        StrLit { kind: s.kind, parts, suspects: s.suspects.clone() }
    }

    fn parse_interp(&mut self, tokens: Vec<crate::token::Token>, span: Span) -> Expr {
        let saved_toks = std::mem::replace(&mut self.toks, tokens);
        let saved_pos = std::mem::replace(&mut self.pos, 0);
        let saved = self.enter_brackets();
        let e = if self.at(T::Eof) {
            let d = self.diag("E0013", "empty interpolation: put an expression inside `${...}`", span);
            self.error(d);
            self.mk_expr(ExprKind::Error, span)
        } else {
            let e = self.parse_expr();
            if !self.at(T::Eof) {
                self.expected("`}` to close the interpolation");
            }
            e
        };
        self.set_ctx(saved);
        self.toks = saved_toks;
        self.pos = saved_pos;
        e
    }

    fn parse_dot(&mut self, lhs: Expr) -> Expr {
        let dot = self.bump();
        if dot.kind == T::ColonColon {
            self.foreign("Glass uses `.` as its only path separator, not `::`", dot.span, "replace `::` with `.`", ".");
        }
        match self.peek() {
            T::Ident if !self.at_nl() => {
                let t = self.bump();
                let name = Ident { name: self.text(t.span).to_string(), span: t.span };
                if self.at(T::LParen) && !self.at_nl() {
                    let open = self.bump().span;
                    let (args, args_span) = self.call_args(open);
                    let span = lhs.span.to(args_span);
                    return self.mk_expr(ExprKind::MethodCall { receiver: Box::new(lhs), method: name, args, args_span }, span);
                }
                let span = lhs.span.to(t.span);
                self.mk_expr(ExprKind::Field { base: Box::new(lhs), name }, span)
            }
            T::Int if !self.at_nl() => {
                let t = self.bump();
                let index = if let TokenValue::Int(Some(v)) = t.value { v as u32 } else { 0 };
                let span = lhs.span.to(t.span);
                self.mk_expr(ExprKind::TupleField { base: Box::new(lhs), index, index_span: t.span }, span)
            }
            _ => {
                // A dangling `foo.`: keep a field node with a missing name so
                // completion has a receiver.
                let msg = format!("expected a field or method name after `.`, found {}", self.found());
                let d = self.diag("E0005", msg, Span::empty(dot.span.end as usize));
                self.error(d);
                let name = Ident { name: String::new(), span: Span::empty(dot.span.end as usize) };
                let span = lhs.span.to(dot.span);
                self.mk_expr(ExprKind::Field { base: Box::new(lhs), name }, span)
            }
        }
    }

    fn parse_call(&mut self, callee: Expr) -> Expr {
        let open = self.bump().span;
        let (args, args_span) = self.call_args(open);
        let span = callee.span.to(args_span);
        self.mk_expr(ExprKind::Call { callee: Box::new(callee), args, args_span }, span)
    }

    /// Arguments after an already consumed `(`.
    pub(crate) fn call_args(&mut self, open: Span) -> (Vec<Arg>, Span) {
        self.comma_list(open, T::RParen, "arguments", |p| {
            let start = p.start();
            // `lambda: e` is a Python lambda with no parameters, not an argument named `lambda`.
            let name = if p.at(T::Ident) && p.peek_at(1) == T::Colon && p.text(p.tok().span) != "lambda" {
                let t = p.bump();
                p.bump();
                Some(Ident { name: p.text(t.span).to_string(), span: t.span })
            } else {
                None
            };
            // `f(width:)`: Swift- or struct-style shorthand, which calls don't have.
            if let Some(n) = name.as_ref().filter(|_| p.at(T::Comma) || p.at(T::RParen)) {
                let at = Span::empty(p.prev_end());
                let d = p
                    .diag("E0013", format!("`{}:` needs a value: arguments have no shorthand", n.name), at)
                    .fix(Fix::certain(
                        format!("pass `{}`", n.name),
                        vec![Edit { span: at, replacement: format!(" {}", n.name) }],
                    ));
                p.error(d);
                let value = p.mk_expr(ExprKind::Name(n.clone()), n.span);
                return Some(Arg { name, value, span: p.span_from(start) });
            }
            let value = p.parse_expr();
            Some(Arg { name, value, span: p.span_from(start) })
        })
    }

    fn parse_struct_lit(&mut self, lhs: Expr) -> Expr {
        let path = expr_to_path(&lhs).expect("checked by is_struct_path");
        let open = self.bump().span;
        let (fields, fields_span) = self.comma_list(open, T::RBrace, "fields", |p| {
            let start = p.start();
            if p.at(T::DotDot) {
                let d = p.diag("E0005", "Glass has no struct update syntax: set every field, or copy into a `var` and assign fields", p.tok().span);
                p.error(d);
                p.bump();
                p.parse_expr();
                return None;
            }
            let name = p.ident("a field name");
            if name.is_missing() {
                return None;
            }
            let value = if p.eat(T::Colon) { Some(p.parse_expr()) } else { None };
            Some(FieldInit { name, value, span: p.span_from(start) })
        });
        let span = lhs.span.to(fields_span);
        self.mk_expr(ExprKind::StructLit { path, fields, fields_span }, span)
    }

    /// `(` starts unit, a parenthesized expression, a tuple, or a JS arrow
    /// function `(x) => e`.
    fn parse_paren(&mut self) -> Expr {
        if !self.no_arrow && self.arrow_follows() {
            return self.parse_arrow_fn();
        }
        let start = self.start();
        let open = self.bump().span;
        let saved = self.enter_brackets();
        if self.eat(T::RParen) {
            self.set_ctx(saved);
            return self.mk_expr(ExprKind::Tuple(Vec::new()), self.span_from(start));
        }
        let first = self.parse_expr();
        if self.eat(T::RParen) {
            self.set_ctx(saved);
            let span = self.span_from(start);
            return self.mk_expr(ExprKind::Paren(Box::new(first)), span);
        }
        if !self.at(T::Comma) {
            if self.at(T::Eof) {
                self.unclosed(open, "(");
            } else {
                self.expected("`,` or `)`");
                self.skip_until_in_list(T::RParen);
                self.eat(T::RParen);
            }
            self.set_ctx(saved);
            let span = self.span_from(start);
            return self.mk_expr(ExprKind::Paren(Box::new(first)), span);
        }
        self.bump(); // ,
        let (mut rest, _) = self.comma_list(open, T::RParen, "tuple elements", |p| Some(p.parse_expr()));
        self.set_ctx(saved);
        let mut elems = vec![first];
        elems.append(&mut rest);
        let span = self.span_from(start);
        self.mk_expr(ExprKind::Tuple(elems), span)
    }

    /// True when the `(` at the current position is matched by a `)`
    /// directly followed by `=>`.
    fn arrow_follows(&self) -> bool {
        let mut depth = 0usize;
        let mut i = self.pos;
        while let Some(t) = self.toks.get(i) {
            match t.kind {
                T::LParen | T::LBracket | T::LBrace => depth += 1,
                T::RParen | T::RBracket | T::RBrace => {
                    depth = depth.saturating_sub(1);
                    if depth == 0 {
                        return t.kind == T::RParen && self.toks.get(i + 1).is_some_and(|n| n.kind == T::FatArrow);
                    }
                }
                T::Eof => return false,
                _ => {}
            }
            i += 1;
        }
        false
    }

    /// `(a, b) => e`: a JavaScript arrow function.
    fn parse_arrow_fn(&mut self) -> Expr {
        let start = self.start();
        let open = self.bump().span;
        let (params, _) = self.comma_list(open, T::RParen, "parameters", |p| p.lambda_param());
        let fix_span = Span::empty(start);
        let d = self
            .diag("E0008", "Glass lambdas start with `fn`: `fn(x) => e`", Span::new(start, self.prev_end()))
            .fix(Fix::certain("insert `fn`", vec![Edit { span: fix_span, replacement: "fn".to_string() }]));
        self.report(d);
        self.bump(); // =>
        let body = self.parse_expr();
        let span = self.span_from(start);
        self.mk_expr(ExprKind::Lambda { params, body: Box::new(body) }, span)
    }

    /// `|x, y| e` or `|| e`: a Rust closure.
    fn parse_closure(&mut self) -> Expr {
        let start = self.start();
        let mut params = Vec::new();
        if self.eat(T::PipePipe) {
        } else {
            self.bump(); // |
            let saved = self.enter_brackets();
            loop {
                if self.eat(T::Pipe) {
                    break;
                }
                if !self.at(T::Ident) {
                    self.expected("a parameter name or `|`");
                    break;
                }
                if let Some(p) = self.lambda_param() {
                    params.push(p);
                }
                if !self.eat(T::Comma) {
                    self.expect(T::Pipe, "`|`");
                    break;
                }
            }
            self.set_ctx(saved);
        }
        let head = Span::new(start, self.prev_end());
        let names = params
            .iter()
            .map(|p: &LambdaParam| match &p.ty {
                Some(t) => format!("{}: {}", p.name.name, self.text(t.span)),
                None => p.name.name.clone(),
            })
            .collect::<Vec<_>>()
            .join(", ");
        self.foreign("Glass lambdas are written `fn(x) => e`", head, "rewrite as `fn(...) =>`", format!("fn({names}) =>"));
        let body = self.parse_expr();
        let span = self.span_from(start);
        self.mk_expr(ExprKind::Lambda { params, body: Box::new(body) }, span)
    }

    /// `lambda x, y: e`: a Python lambda, parsed as `fn(x, y) => e` and reported once.
    fn parse_python_lambda(&mut self) -> Expr {
        let start = self.start();
        self.bump(); // lambda
        let mut params = Vec::new();
        while self.at(T::Ident) {
            let t = self.bump();
            let name = Ident { name: self.text(t.span).to_string(), span: t.span };
            params.push(LambdaParam { name, ty: None, span: t.span });
            if !self.eat(T::Comma) {
                break;
            }
        }
        self.expect(T::Colon, "`:` after the lambda's parameters");
        let head = Span::new(start, self.prev_end());
        let names = params.iter().map(|p| p.name.name.clone()).collect::<Vec<_>>().join(", ");
        self.foreign("Glass lambdas are written `fn(x) => e`", head, "rewrite as `fn(...) =>`", format!("fn({names}) =>"));
        let body = self.parse_expr();
        let span = self.span_from(start);
        self.mk_expr(ExprKind::Lambda { params, body: Box::new(body) }, span)
    }

    fn lambda_param(&mut self) -> Option<LambdaParam> {
        let start = self.start();
        let name = self.ident("a parameter name");
        if name.is_missing() {
            return None;
        }
        let ty = if self.eat(T::Colon) { Some(self.parse_type()) } else { None };
        Some(LambdaParam { name, ty, span: self.span_from(start) })
    }

    /// `fn(params) => body`.
    fn parse_lambda(&mut self) -> Expr {
        let start = self.start();
        self.bump(); // fn
        let params = if self.at(T::LParen) {
            let open = self.bump().span;
            self.comma_list(open, T::RParen, "parameters", |p| p.lambda_param()).0
        } else {
            self.expected("`(` and the lambda's parameters");
            Vec::new()
        };
        if self.at(T::Arrow) {
            let arrow_start = self.start();
            self.bump();
            self.parse_ret_type();
            let span = Span::new(arrow_start, self.prev_end());
            let d = self
                .diag("E0005", "a lambda doesn't declare its return type; it's inferred", span)
                .fix(Fix::maybe("remove the return type", vec![Edit { span, replacement: String::new() }]));
            self.report(d);
        }
        let body = if self.eat(T::FatArrow) {
            self.parse_expr()
        } else if self.at(T::LBrace) {
            let at = Span::empty(self.start());
            let d = self
                .diag("E0005", "a lambda's body follows `=>`: `fn(x) => { ... }`", self.tok().span)
                .fix(Fix::certain("insert `=>`", vec![Edit { span: at, replacement: "=> ".to_string() }]));
            self.report(d);
            let b = self.parse_block();
            let span = b.span;
            self.mk_expr(ExprKind::Block(b), span)
        } else {
            self.expected("`=>` and the lambda's body");
            self.error_expr()
        };
        let span = self.span_from(start);
        self.mk_expr(ExprKind::Lambda { params, body: Box::new(body) }, span)
    }

    /// `[a, b]`, `[k: v]`, `[]` or `[:]`.
    fn parse_list(&mut self) -> Expr {
        let start = self.start();
        let open = self.bump().span;
        if self.at(T::Colon) && self.peek_at(1) == T::RBracket {
            self.bump();
            self.bump();
            return self.mk_expr(ExprKind::Map(Vec::new()), self.span_from(start));
        }
        let mut is_map: Option<bool> = None;
        let mut reported_mix = false;
        let (elems, _) = self.comma_list(open, T::RBracket, "elements", |p| {
            let estart = p.start();
            let key = p.parse_expr();
            let value = if p.eat(T::Colon) { Some(p.parse_expr()) } else { None };
            let this_map = value.is_some();
            match is_map {
                None => is_map = Some(this_map),
                Some(m) if m != this_map && !reported_mix => {
                    reported_mix = true;
                    let span = p.span_from(estart);
                    let d = p.diag("E0005", "a literal is either a list `[a, b]` or a map `[k: v]`, not both", span);
                    p.report(d);
                }
                _ => {}
            }
            Some((key, value, p.span_from(estart)))
        });
        let span = self.span_from(start);
        if is_map == Some(true) {
            let entries = elems
                .into_iter()
                .filter_map(|(key, value, span)| value.map(|value| MapEntry { key, value, span }))
                .collect();
            self.mk_expr(ExprKind::Map(entries), span)
        } else {
            let items = elems.into_iter().map(|(k, _, _)| k).collect();
            self.mk_expr(ExprKind::List(items), span)
        }
    }

    /// `{"a": 1}` (a Python/JS dictionary) in expression position.
    fn looks_like_brace_map(&self) -> bool {
        matches!(self.peek_at(1), T::Str | T::Int) && self.peek_at(2) == T::Colon
    }

    fn parse_brace_map(&mut self) -> Expr {
        let start = self.start();
        let open = self.bump().span;
        let (entries, close) = self.comma_list(open, T::RBrace, "entries", |p| {
            let s = p.start();
            let key = p.parse_expr();
            if !p.expect(T::Colon, "`:`") {
                return None;
            }
            let value = p.parse_expr();
            Some(MapEntry { key, value, span: p.span_from(s) })
        });
        let span = self.span_from(start);
        let close_brace = Span::new((close.end as usize).saturating_sub(1), close.end as usize);
        let d = self
            .diag("E0008", "map literals use square brackets in Glass: `[\"a\": 1]`", span)
            .fix(Fix::certain(
                "use `[...]`",
                vec![Edit { span: open, replacement: "[".to_string() }, Edit { span: close_brace, replacement: "]".to_string() }],
            ));
        self.report(d);
        self.mk_expr(ExprKind::Map(entries), span)
    }

    /// At a `{` after a type-like path inside a condition head: is it a struct literal
    /// rather than the body (ADR-200)? `{ field: ...` is one, and so is any `{ ... }`
    /// followed on the same line by another `{` (the real body).
    fn struct_lit_in_head(&self) -> bool {
        if self.peek_at(1) == T::Ident && self.peek_at(2) == T::Colon {
            return true;
        }
        let mut depth = 0usize;
        let mut i = 0;
        while let Some(t) = self.tok_at(i) {
            match t.kind {
                T::LBrace => depth += 1,
                T::RBrace => {
                    depth -= 1;
                    if depth == 0 {
                        return self.tok_at(i + 1).is_some_and(|n| n.kind == T::LBrace && !n.nl_before);
                    }
                }
                T::Eof => return false,
                _ => {}
            }
            i += 1;
        }
        false
    }

    /// The condition of `if`/`while`, or the head of `for`/`match`: no
    /// struct literals, newlines don't end it.
    fn head_expr(&mut self) -> Expr {
        let saved = self.ctx();
        self.no_struct = true;
        let e = self.parse_expr();
        self.set_ctx(saved);
        e
    }

    fn parse_if(&mut self) -> Expr {
        let start = self.start();
        self.bump(); // if
        if self.at(T::KwLet) {
            return self.parse_if_let(start);
        }
        let cond = self.head_expr();
        let then_block = self.parse_block();
        let else_branch = self.parse_else();
        let span = self.span_from(start);
        self.mk_expr(ExprKind::If { cond: Box::new(cond), then_block, else_branch }, span)
    }

    fn parse_else(&mut self) -> Option<Box<Expr>> {
        if !self.at(T::KwElse) {
            return None;
        }
        self.bump();
        if self.at(T::KwIf) {
            return Some(Box::new(self.parse_if()));
        }
        if self.at_body_brace() {
            let b = self.parse_block();
            let span = b.span;
            return Some(Box::new(self.mk_expr(ExprKind::Block(b), span)));
        }
        self.expected("`{` or `if` after `else`");
        None
    }

    /// `if let PAT = EXPR { ... } else { ... }` becomes a `match`.
    fn parse_if_let(&mut self, start: usize) -> Expr {
        self.bump(); // let
        let pat = self.parse_pattern();
        self.expect(T::Eq, "`=`");
        let scrut = self.head_expr();
        let then_block = self.parse_block();
        let else_branch = self.parse_else();
        let span = self.span_from(start);
        let else_text = else_branch.as_ref().map(|e| self.text(e.span).to_string()).unwrap_or_else(|| "{}".to_string());
        let fixed = format!(
            "match {} {{ {} => {}, _ => {} }}",
            self.text(scrut.span),
            self.text(pat.span),
            self.text(then_block.span),
            else_text
        );
        let d = self
            .diag("E0008", "Glass has no `if let`; use `match`", Span::new(start, then_block.span.start as usize))
            .note("`match` must be exhaustive, so the fix adds a `_` arm for the `else` case")
            .fix(Fix::replace("rewrite as `match`", span, fixed));
        self.report(d);
        let then_span = then_block.span;
        let body = self.mk_expr(ExprKind::Block(then_block), then_span);
        let arm1_span = pat.span.to(then_span);
        let wild_span = Span::empty(span.end as usize);
        let wild = self.mk_pat(PatKind::Wildcard, wild_span);
        let else_body = match else_branch {
            Some(e) => *e,
            None => self.mk_expr(ExprKind::Block(Block { stmts: Vec::new(), span: wild_span }), wild_span),
        };
        let arms = vec![
            MatchArm { pat, guard: None, body, span: arm1_span },
            MatchArm { span: else_body.span, pat: wild, guard: None, body: else_body },
        ];
        self.mk_expr(ExprKind::Match { scrutinee: Box::new(scrut), arms, body_span: span }, span)
    }

    fn parse_match(&mut self) -> Expr {
        let start = self.start();
        self.bump(); // match
        let scrut = self.head_expr();
        if !self.at_body_brace() {
            self.expected("`{` and the match arms");
            let span = self.span_from(start);
            return self.mk_expr(ExprKind::Match { scrutinee: Box::new(scrut), arms: Vec::new(), body_span: Span::empty(self.prev_end()) }, span);
        }
        let open = self.bump().span;
        let saved = self.ctx();
        self.no_struct = false;
        self.no_arrow = false;
        let mut arms: Vec<MatchArm> = Vec::new();
        loop {
            // Each arm (and the closing `}`) may start a new line.
            self.stmt_start = self.pos;
            if self.eat(T::RBrace) {
                break;
            }
            if self.at(T::Eof) {
                self.unclosed(open, "{");
                break;
            }
            if self.tok().nl_before && self.at_item_start() {
                self.panicking = false;
                self.unclosed(open, "{");
                break;
            }
            self.panicking = false;
            let before = self.pos;
            let arm = self.parse_arm();
            let block_like = ends_with_block(&arm.body);
            arms.push(arm);
            if self.eat(T::Comma) {
                continue;
            }
            if self.tok().kind == T::RBrace {
                continue;
            }
            if self.tok().nl_before && block_like {
                continue;
            }
            if self.tok().nl_before && !self.panicking {
                self.missing_comma("match arms");
                continue;
            }
            if !self.at(T::Eof) {
                self.expected("`,` or `}` after the match arm");
            }
            self.sync_stmt();
            self.eat(T::Comma);
            if self.pos == before {
                self.bump();
            }
        }
        self.set_ctx(saved);
        let body_span = open.to(Span::empty(self.prev_end()));
        let span = self.span_from(start);
        self.mk_expr(ExprKind::Match { scrutinee: Box::new(scrut), arms, body_span }, span)
    }

    fn parse_arm(&mut self) -> MatchArm {
        let start = self.start();
        self.nl_sig = false;
        let pat = self.parse_pattern();
        let guard = if self.eat(T::KwIf) {
            let saved = self.ctx();
            self.no_arrow = true;
            let g = self.parse_expr();
            self.set_ctx(saved);
            Some(g)
        } else {
            None
        };
        let body = if self.eat(T::FatArrow) {
            self.nl_sig = true;
            self.parse_arm_body()
        } else {
            if self.at(T::Arrow) || self.at(T::Colon) {
                let span = self.tok().span;
                let d = self.diag("E0005", "match arms use `=>`", span).fix(Fix::replace("write `=>`", span, "=>"));
                self.error(d);
                self.bump();
                self.nl_sig = true;
                self.parse_arm_body()
            } else {
                self.expected("`=>`");
                self.error_expr()
            }
        };
        self.nl_sig = true;
        MatchArm { pat, guard, body, span: self.span_from(start) }
    }

    /// An arm body: an expression, or an assignment (ADR-219). The
    /// assignment becomes a block holding just that statement, as if it were
    /// written `{ place = value }`, but without braces (the block's span is
    /// the statement's; see [`Block::bare_assignment`]).
    fn parse_arm_body(&mut self) -> Expr {
        let start = self.start();
        let e = self.parse_expr();
        let stmt = self.finish_stmt(e, start);
        match stmt.kind {
            StmtKind::Expr(e) => e,
            kind => {
                let span = stmt.span;
                let stmts = vec![Stmt { kind, span }];
                self.mk_expr(ExprKind::Block(Block { stmts, span }), span)
            }
        }
    }

    fn parse_for(&mut self) -> Expr {
        let start = self.start();
        self.bump(); // for
        let pat = self.parse_pattern();
        if !self.eat_after_line_break(T::KwIn, "in") && !self.expect(T::KwIn, "`in`") {
            let iter = self.error_expr();
            let body = if self.at_body_brace() { self.parse_block() } else { Block { stmts: Vec::new(), span: Span::empty(self.prev_end()) } };
            let span = self.span_from(start);
            return self.mk_expr(ExprKind::For { pat, iter: Box::new(iter), body }, span);
        }
        let iter = self.head_expr();
        let body = self.parse_block();
        let span = self.span_from(start);
        self.mk_expr(ExprKind::For { pat, iter: Box::new(iter), body }, span)
    }

    fn parse_while(&mut self) -> Expr {
        let start = self.start();
        self.bump(); // while
        if self.at(T::KwLet) {
            return self.parse_while_let(start);
        }
        let cond = self.head_expr();
        let body = self.parse_block();
        let span = self.span_from(start);
        self.mk_expr(ExprKind::While { cond: Box::new(cond), body }, span)
    }

    /// `while let PAT = EXPR { ... }` becomes `while true { match ... }`.
    fn parse_while_let(&mut self, start: usize) -> Expr {
        self.bump(); // let
        let pat = self.parse_pattern();
        self.expect(T::Eq, "`=`");
        let scrut = self.head_expr();
        let body = self.parse_block();
        let span = self.span_from(start);
        let fixed = format!("while true {{ match {} {{ {} => {}, _ => break }} }}", self.text(scrut.span), self.text(pat.span), self.text(body.span));
        let d = self
            .diag("E0008", "Glass has no `while let`; loop with `while true` and `match`", Span::new(start, body.span.start as usize))
            .fix(Fix::replace("rewrite with `match`", span, fixed));
        self.report(d);
        let body_span = body.span;
        let arm_body = self.mk_expr(ExprKind::Block(body), body_span);
        let end = Span::empty(span.end as usize);
        let wild = self.mk_pat(PatKind::Wildcard, end);
        let brk = self.mk_expr(ExprKind::Break, end);
        let arms = vec![MatchArm { span: pat.span.to(body_span), pat, guard: None, body: arm_body }, MatchArm { pat: wild, guard: None, body: brk, span: end }];
        let m = self.mk_expr(ExprKind::Match { scrutinee: Box::new(scrut), arms, body_span: span }, span);
        let cond = self.mk_expr(ExprKind::Bool(true), Span::empty(start));
        let block = Block { stmts: vec![Stmt { span, kind: StmtKind::Expr(m) }], span };
        self.mk_expr(ExprKind::While { cond: Box::new(cond), body: block }, span)
    }

    /// Is the `?` at the current position the start of `c ? a : b`?
    fn looks_like_ternary(&mut self) -> bool {
        let next = match self.tok_at(1) {
            Some(t) => t,
            None => return false,
        };
        if next.nl_before {
            return false;
        }
        let starts = matches!(
            next.kind,
            T::Ident | T::Int | T::Float | T::Str | T::Char | T::KwTrue | T::KwFalse | T::KwSelf | T::LParen | T::LBracket | T::Minus | T::Bang
        );
        if !starts {
            return false;
        }
        let snap = self.snapshot();
        let saved = self.ctx();
        self.bump();
        self.nl_sig = true;
        self.panicking = true; // no diagnostics while looking ahead
        let _ = self.parse_bp(1);
        let is_ternary = self.at(T::Colon) && !self.at_nl();
        self.set_ctx(saved);
        self.restore(snap);
        is_ternary
    }

    /// `c ? a : b` becomes `if c { a } else { b }`.
    fn parse_ternary(&mut self, cond: Expr) -> Expr {
        self.bump(); // ?
        let then_e = self.parse_bp(1);
        self.bump(); // :
        let else_e = self.parse_bp(1);
        let span = cond.span.to(else_e.span);
        let fixed = format!("if {} {{ {} }} else {{ {} }}", self.text(cond.span), self.text(then_e.span), self.text(else_e.span));
        let d = self
            .diag("E0008", "Glass has no `? :` operator; `if` is an expression", span)
            .fix(Fix::replace("rewrite with `if`", span, fixed));
        self.report(d);
        let then_span = then_e.span;
        let else_span = else_e.span;
        let then_block = Block { stmts: vec![Stmt { span: then_span, kind: StmtKind::Expr(then_e) }], span: then_span };
        let else_block = Block { stmts: vec![Stmt { span: else_span, kind: StmtKind::Expr(else_e) }], span: else_span };
        let else_expr = self.mk_expr(ExprKind::Block(else_block), else_span);
        self.mk_expr(ExprKind::If { cond: Box::new(cond), then_block, else_branch: Some(Box::new(else_expr)) }, span)
    }
}

/// True for `Name` or `a.b.Name` where the last segment starts with an
/// uppercase letter: something a `{` may follow as a struct literal.
fn is_struct_path(e: &Expr) -> bool {
    match expr_to_path(e) {
        Some(p) => p.last().name.chars().next().is_some_and(|c| c.is_ascii_uppercase()),
        None => false,
    }
}

/// Converts `a.b.c` (names and fields) into a path.
pub(crate) fn expr_to_path(e: &Expr) -> Option<Path> {
    match &e.kind {
        ExprKind::Name(id) => Some(Path { segments: vec![id.clone()], span: e.span }),
        ExprKind::Field { base, name } if !name.is_missing() => {
            let mut p = expr_to_path(base)?;
            p.segments.push(name.clone());
            p.span = e.span;
            Some(p)
        }
        _ => None,
    }
}

/// Match arm bodies ending in a block don't need a comma. A bare
/// assignment (`x => n += 1`) does, like any other expression.
fn ends_with_block(e: &Expr) -> bool {
    match &e.kind {
        ExprKind::Block(b) => b.bare_assignment().is_none(),
        ExprKind::If { .. } | ExprKind::Match { .. } | ExprKind::For { .. } | ExprKind::While { .. } | ExprKind::Scope(_) => true,
        _ => false,
    }
}
