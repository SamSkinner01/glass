//! Blocks and statements.

use super::Parser;
use crate::ast::*;
use crate::token::TokenKind as T;
use glass_diag::{Edit, Fix, Span};

impl<'a> Parser<'a> {
    /// `{ stmt* }`. The current token must be `{`.
    pub(crate) fn parse_block(&mut self) -> Block {
        let open = self.tok().span;
        if !self.at_body_brace() {
            self.expected("`{`");
            return Block { stmts: Vec::new(), span: Span::empty(self.prev_end()) };
        }
        self.bump();
        let saved = self.ctx();
        self.nl_sig = true;
        self.no_struct = false;
        self.no_arrow = false;
        let mut stmts: Vec<Stmt> = Vec::new();
        loop {
            // Each statement (and `;` and `}`) may start a new line.
            self.stmt_start = self.pos;
            if self.eat(T::Semi) {
                continue;
            }
            if self.eat(T::RBrace) {
                break;
            }
            if self.at(T::Eof) {
                self.unclosed(open, "{");
                break;
            }
            if self.tok().nl_before && self.at_item_start() {
                // A declaration can't be inside a block: the block is unclosed.
                self.panicking = false;
                self.unclosed(open, "{");
                break;
            }
            if matches!(self.peek(), T::RParen | T::RBracket) {
                let d = self.diag("E0005", format!("unexpected {}", self.found()), self.tok().span);
                self.error(d);
                self.bump();
                continue;
            }
            self.panicking = false;
            let before = self.pos;
            self.stmt_start = self.pos;
            let s = self.parse_stmt(&stmts);
            stmts.push(s);
            self.end_of_stmt();
            if self.pos == before {
                self.bump();
            }
        }
        self.set_ctx(saved);
        Block { stmts, span: open.to(Span::empty(self.prev_end())) }
    }

    /// True at a `{` opening a body. A `{` alone on a line after `if`,
    /// `else`, `for`, `while`, `match` or `scope` comes after a line break
    /// that ended the statement (§4.1): that's reported, with a certain fix
    /// that moves it up, and the body is parsed anyway.
    pub(crate) fn at_body_brace(&mut self) -> bool {
        if self.tok().kind != T::LBrace {
            return false;
        }
        if self.at_nl() {
            let brace = self.tok().span;
            let gap = Span::new(self.prev_end(), brace.start as usize);
            let mut d = self
                .diag("E0005", "put the `{` on the same line: a line break here ends the statement", brace)
                .note("only item headers (`fn`, `struct`, `enum`, `impl`, `test`) may put `{` on its own line");
            if self.text(gap).trim().is_empty() {
                d = d.fix(Fix::replace("move `{` to the end of the previous line", gap, " "));
            }
            self.report(d);
        }
        true
    }

    /// `kind` (spelled `spelling`) starting a line inside a statement that
    /// needs it, as in `let x` / `= 1`: one diagnostic with a certain fix
    /// that moves it up, then parsing goes on as if it were there.
    pub(crate) fn eat_after_line_break(&mut self, kind: T, spelling: &str) -> bool {
        if self.tok().kind != kind || !self.at_nl() {
            return false;
        }
        let tok = self.tok().span;
        let gap = Span::new(self.prev_end(), tok.end as usize);
        let msg = format!("put the `{spelling}` at the end of the previous line: a line break here ends the statement");
        let mut d = self.diag("E0005", msg, tok);
        if self.text(Span::new(self.prev_end(), tok.start as usize)).trim().is_empty() {
            d = d.fix(Fix::replace(format!("move `{spelling}` to the end of the previous line"), gap, format!(" {spelling}")));
        }
        self.report(d);
        self.bump();
        self.stmt_start = self.pos;
        true
    }

    /// After a statement: the next token must start a new line, or be `;`,
    /// `}` or the end of input. Otherwise report and resynchronize.
    pub(crate) fn end_of_stmt(&mut self) {
        if matches!(self.peek(), T::RBrace | T::Semi | T::Eof) || self.tok().nl_before {
            return;
        }
        if self.at(T::Colon) && self.prev_kind() == Some(T::Question) {
            // handled by the ternary diagnostic already
        }
        if self.call_without_parens() {
            return;
        }
        self.expected("the end of the statement (a new line or `;`)");
        self.sync_stmt();
    }

    /// `assert x == y` or `print x`, the statement forms from Python: Glass's
    /// `assert`, `print` and `panic` are ordinary calls. One diagnostic with a
    /// certain fix that adds the parentheses, then the statement is skipped.
    fn call_without_parens(&mut self) -> bool {
        if self.pos == 0 || self.stmt_start != self.pos - 1 || self.prev_kind() != Some(T::Ident) {
            return false;
        }
        let callee = self.toks[self.pos - 1].span;
        let name = self.text(callee);
        if !matches!(name, "assert" | "print" | "panic") || matches!(self.peek(), T::LParen | T::Eq) {
            return false;
        }
        let gap = Span::new(callee.end as usize, self.tok().span.start as usize);
        self.sync_stmt();
        let end = self.prev_end();
        let d = self
            .diag("E0005", format!("`{name}` is a function: write `{name}(...)`"), Span::new(callee.start as usize, end))
            .fix(Fix::certain(
                format!("add the parentheses: `{name}(...)`"),
                vec![Edit { span: gap, replacement: "(".into() }, Edit { span: Span::new(end, end), replacement: ")".into() }],
            ));
        self.error(d);
        true
    }

    /// Skips to the end of the current statement: a token starting a new
    /// line, `;`, or `}` at nesting depth 0 (not consumed).
    pub(crate) fn sync_stmt(&mut self) {
        let mut depth = 0usize;
        loop {
            // The real kind, not `peek()`: that reports a `}` or the end of input on a new
            // line as `Newline`, which lost track of nesting and never stopped at the end.
            match self.tok().kind {
                T::Eof => return,
                T::Semi | T::RBrace if depth == 0 => return,
                T::LParen | T::LBracket | T::LBrace => depth += 1,
                T::RParen | T::RBracket | T::RBrace => depth = depth.saturating_sub(1),
                _ => {}
            }
            self.bump();
            if depth == 0 && self.tok().nl_before {
                return;
            }
        }
    }

    /// One statement. `prev` holds the statements before it in the block.
    pub(crate) fn parse_stmt(&mut self, prev: &[Stmt]) -> Stmt {
        let start = self.start();
        match self.peek() {
            T::KwLet | T::KwVar => return self.parse_let(),
            T::Minus if self.tok().nl_before && !prev.is_empty() => self.line_starts_with_minus(prev),
            T::Plus if self.adjacent(T::Plus, T::Plus) => return self.prefix_incdec(),
            _ => {}
        }
        let e = self.parse_expr();
        self.finish_stmt(e, start)
    }

    /// Finishes the statement that starts with the expression `e` at
    /// `start`: an assignment when an assignment operator follows on the
    /// same line (or `++`/`--`, reported with a fix), otherwise an
    /// expression statement.
    pub(crate) fn finish_stmt(&mut self, e: Expr, start: usize) -> Stmt {
        if let Some(s) = self.postfix_incdec(&e, start) {
            return s;
        }
        if self.peek().is_assign_op() && !self.at_nl() {
            let op = match self.bump().kind {
                T::Eq => AssignOp::Assign,
                T::PlusEq => AssignOp::Add,
                T::MinusEq => AssignOp::Sub,
                T::StarEq => AssignOp::Mul,
                T::SlashEq => AssignOp::Div,
                T::PercentEq => AssignOp::Rem,
                T::AmpEq => AssignOp::BitAnd,
                T::PipeEq => AssignOp::BitOr,
                T::CaretEq => AssignOp::BitXor,
                T::ShlEq => AssignOp::Shl,
                _ => AssignOp::Shr,
            };
            if !is_place(&e) && !matches!(e.kind, ExprKind::Error) {
                let d = self
                    .diag("E0014", "only a place can be assigned: a `var` binding followed by `.field`, `.0` or `[index]`", e.span)
                    .note("to change a value through a method, use a `var self` method such as `push`");
                self.report(d);
            }
            let value = self.parse_expr();
            return Stmt { kind: StmtKind::Assign { target: e, op, value }, span: self.span_from(start) };
        }
        if self.at(T::Eq) && self.at_nl() {
            // `x\n= 1`: reported by end_of_stmt on the next statement.
        }
        Stmt { kind: StmtKind::Expr(e), span: self.span_from(start) }
    }

    fn parse_let(&mut self) -> Stmt {
        let start = self.start();
        let kw = self.bump();
        let mut is_var = kw.kind == T::KwVar;
        if self.at_ident("mut") && matches!(self.peek_at(1), T::Ident | T::LParen) {
            let mut_tok = self.bump();
            let span = Span::new(start, mut_tok.span.end as usize);
            let (msg, repl) = if is_var { ("`var` is already mutable; drop `mut`", "var") } else { ("Glass spells a mutable binding `var`, not `let mut`", "var") };
            self.foreign(msg, span, "write `var`", repl);
            is_var = true;
        }
        let pat = self.parse_pattern();
        let ty = if self.eat(T::Colon) { Some(self.parse_type()) } else { None };
        let value = if self.eat(T::Eq) || self.eat_after_line_break(T::Eq, "=") {
            self.parse_expr()
        } else {
            let what = if ty.is_some() { "`=` and a value (variables are always initialized)" } else { "`=`" };
            self.expected(what);
            self.error_expr()
        };
        Stmt { kind: StmtKind::Let { is_var, pat, ty, value }, span: self.span_from(start) }
    }

    /// E0009: a statement line starting with `-`.
    fn line_starts_with_minus(&mut self, prev: &[Stmt]) {
        let minus = self.tok().span;
        let prev_stmt = prev.last().unwrap();
        // Can the previous statement continue with `- ...`?
        let tail = match &prev_stmt.kind {
            StmtKind::Expr(e) => Some(e),
            StmtKind::Let { value, .. } => Some(value),
            StmtKind::Assign { value, .. } => Some(value),
        };
        let joinable = tail.is_some_and(|e| {
            !matches!(e.kind, ExprKind::For { .. } | ExprKind::While { .. } | ExprKind::Break | ExprKind::Continue | ExprKind::Return(None) | ExprKind::Error)
        });
        // The extent of this line's expression, for the parenthesize fix.
        let line_end = self.src[minus.start as usize..].find('\n').map(|i| minus.start as usize + i).unwrap_or(self.src.len());
        let line_text = &self.src[minus.start as usize..line_end];
        let code_len = line_text.find("//").unwrap_or(line_text.len());
        let code_end = minus.start as usize + line_text[..code_len].trim_end().len();
        let mut after_minus = minus.end as usize;
        while self.src.as_bytes().get(after_minus) == Some(&b' ') {
            after_minus += 1;
        }
        let join = Fix::certain(
            "move the `-` to the end of the previous line",
            vec![
                Edit { span: Span::empty(prev_stmt.span.end as usize), replacement: " -".to_string() },
                Edit { span: Span::new(minus.start as usize, after_minus), replacement: String::new() },
            ],
        );
        let paren_edits = vec![
            Edit { span: Span::empty(minus.start as usize), replacement: "(".to_string() },
            Edit { span: Span::empty(code_end), replacement: ")".to_string() },
        ];
        let mut d = self
            .diag("E0009", "a line can't start with `-`: it would be read as a new statement negating a value", minus)
            .note("to continue the previous line, end that line with the operator; to negate, wrap the expression in parentheses");
        if joinable {
            d = d.fix(join).fix(Fix::maybe("wrap the negation in parentheses", paren_edits));
        } else {
            d = d.fix(Fix::certain("wrap the negation in parentheses", paren_edits));
        }
        self.report(d);
    }

    /// `++x` as a statement.
    fn prefix_incdec(&mut self) -> Stmt {
        let start = self.start();
        self.bump();
        self.bump();
        let target = self.parse_bp(super::expr::PREFIX_BP);
        let span = self.span_from(start);
        let t = self.text(target.span).to_string();
        self.foreign("Glass has no `++`; use `+= 1`", span, "write `+= 1`", format!("{t} += 1"));
        let one = self.mk_expr(ExprKind::Int { value: Some(1) }, Span::empty(span.end as usize));
        Stmt { kind: StmtKind::Assign { target, op: AssignOp::Add, value: one }, span }
    }

    /// `x++` / `x--` as a statement.
    fn postfix_incdec(&mut self, e: &Expr, start: usize) -> Option<Stmt> {
        let inc = self.adjacent(T::Plus, T::Plus);
        let dec = self.adjacent(T::Minus, T::Minus);
        if !(inc || dec) || self.at_nl() {
            return None;
        }
        let op_start = self.start();
        self.bump();
        self.bump();
        let op_span = Span::new(op_start, self.prev_end());
        let (op, text, msg) = if inc { (AssignOp::Add, " += 1", "Glass has no `++`; use `+= 1`") } else { (AssignOp::Sub, " -= 1", "Glass has no `--`; use `-= 1`") };
        self.foreign(msg, op_span, format!("write `{}`", text.trim()), text);
        let one = self.mk_expr(ExprKind::Int { value: Some(1) }, Span::empty(op_span.end as usize));
        Some(Stmt { kind: StmtKind::Assign { target: e.clone(), op, value: one }, span: self.span_from(start) })
    }
}

/// True for expressions that are syntactically places.
pub(crate) fn is_place(e: &Expr) -> bool {
    match &e.kind {
        ExprKind::Name(_) | ExprKind::SelfValue => true,
        ExprKind::Field { base, .. } | ExprKind::TupleField { base, .. } | ExprKind::Index { base, .. } => is_place(base),
        _ => false,
    }
}
