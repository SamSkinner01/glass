//! The hand-written parser: recursive descent for items and statements,
//! Pratt parsing for expressions (see `expr.rs`).
//!
//! # Newlines
//!
//! Tokens carry `nl_before`. The parser keeps a flag, `nl_sig`, saying
//! whether newlines are significant in the current context: true directly
//! inside a block and in `match` arm bodies, false inside `(...)`, `[...]`,
//! struct-literal braces, declaration braces and item headers. When it is
//! true, a token that starts a new line ends the current statement unless
//! the previous line ended with a binary operator, `,`, `=`, `=>`, `->` or an
//! opening bracket, or the new line starts with `.`, `else`, or a binary
//! operator other than `-` (PROMPT.md §4.1 and decision D1).
//!
//! # Recovery
//!
//! After an error the parser enters "panic mode" and suppresses further
//! errors until it resynchronizes at the start of the next statement, item,
//! match arm or list element. It synchronizes at statement-ending newlines,
//! at `}`, and at top-level keywords that start a line. Foreign syntax with a
//! known Glass equivalent is parsed as that equivalent, so it costs one
//! diagnostic and no recovery.

mod expr;
mod macros;
mod items;
mod pat;
mod stmt;
mod ty;

pub use ty::type_to_string;

use crate::ast::*;
use crate::token::{Token, TokenKind};
use glass_diag::{Diagnostic, Edit, Fix, SourceFile, Span};
use std::sync::Arc;
use TokenKind as T;

/// Parses a whole token stream in the given mode.
pub(crate) fn parse_tokens(file: &Arc<SourceFile>, tokens: Vec<Token>, comments: &[Comment], mode: ParseMode) -> (Vec<Item>, u32, u32, Vec<Diagnostic>) {
    let mut p = Parser {
        file,
        src: &file.text,
        toks: tokens,
        pos: 0,
        comments,
        diags: Vec::new(),
        next_expr: 0,
        next_pat: 0,
        mode,
        nl_sig: false,
        no_struct: false,
        no_arrow: false,
        in_ensures: false,
        panicking: false,
        stmt_start: usize::MAX,
    };
    let items = p.parse_top();
    (items, p.next_expr, p.next_pat, p.diags)
}

pub(crate) struct Parser<'a> {
    pub(crate) file: &'a Arc<SourceFile>,
    pub(crate) src: &'a str,
    pub(crate) toks: Vec<Token>,
    pub(crate) pos: usize,
    pub(crate) comments: &'a [Comment],
    pub(crate) diags: Vec<Diagnostic>,
    pub(crate) next_expr: u32,
    pub(crate) next_pat: u32,
    pub(crate) mode: ParseMode,
    /// Newlines end statements in the current context.
    pub(crate) nl_sig: bool,
    /// Struct literals are not allowed (in `if`/`while`/`for`/`match` heads
    /// and contract clauses in item headers).
    pub(crate) no_struct: bool,
    /// Don't treat `(x) =>` as a JS arrow function (inside match guards).
    pub(crate) no_arrow: bool,
    /// Inside an `ensures` clause: `result` and `old(...)` are special.
    pub(crate) in_ensures: bool,
    /// An error was reported and the parser hasn't resynchronized yet.
    pub(crate) panicking: bool,
    /// Index of the token that starts the current statement: the newline
    /// before it has already been accounted for.
    pub(crate) stmt_start: usize,
}

/// Saved context flags, restored when leaving a nested context.
#[derive(Clone, Copy)]
pub(crate) struct Ctx {
    nl_sig: bool,
    no_struct: bool,
    no_arrow: bool,
}

/// Parser state for speculative parsing.
pub(crate) struct Snapshot {
    pos: usize,
    diags: usize,
    next_expr: u32,
    next_pat: u32,
    panicking: bool,
}

impl<'a> Parser<'a> {
    // ----- token access -----

    pub(crate) fn tok(&self) -> &Token {
        &self.toks[self.pos.min(self.toks.len() - 1)]
    }

    /// The current token's kind, or [`TokenKind::Newline`] when a line
    /// break before it ends the statement (see [`Parser::at_nl`]).
    pub(crate) fn peek(&self) -> TokenKind {
        if self.at_nl() {
            T::Newline
        } else {
            self.tok().kind
        }
    }

    pub(crate) fn peek_at(&self, n: usize) -> TokenKind {
        self.toks.get(self.pos + n).map(|t| t.kind).unwrap_or(T::Eof)
    }

    pub(crate) fn tok_at(&self, n: usize) -> Option<&Token> {
        self.toks.get(self.pos + n)
    }

    pub(crate) fn at(&self, k: TokenKind) -> bool {
        self.peek() == k
    }

    pub(crate) fn bump(&mut self) -> Token {
        let t = self.tok().clone();
        if t.kind != T::Eof {
            self.pos += 1;
        }
        t
    }

    pub(crate) fn eat(&mut self, k: TokenKind) -> bool {
        if self.at(k) {
            self.bump();
            true
        } else {
            false
        }
    }

    /// The end offset of the previous token (or of the current one's start).
    pub(crate) fn prev_end(&self) -> usize {
        if self.pos == 0 {
            self.tok().span.start as usize
        } else {
            self.toks[self.pos - 1].span.end as usize
        }
    }

    pub(crate) fn prev_kind(&self) -> Option<TokenKind> {
        if self.pos == 0 {
            None
        } else {
            Some(self.toks[self.pos - 1].kind)
        }
    }

    pub(crate) fn start(&self) -> usize {
        self.tok().span.start as usize
    }

    pub(crate) fn span_from(&self, start: usize) -> Span {
        Span::new(start, self.prev_end().max(start))
    }

    pub(crate) fn text(&self, span: Span) -> &'a str {
        self.file.slice(span)
    }

    pub(crate) fn tok_text(&self) -> &'a str {
        self.text(self.tok().span)
    }

    /// True when the current token is an identifier spelled `s`.
    pub(crate) fn at_ident(&self, s: &str) -> bool {
        self.at(T::Ident) && self.tok_text() == s
    }

    /// The current token starts a new line, and that line break ends the
    /// current statement: newlines are significant here, the token isn't the
    /// first of the statement, the previous line doesn't end with a token
    /// that continues it (rule (b) of §4.1), and this line doesn't start
    /// with one that continues the previous line (rule (c)).
    pub(crate) fn at_nl(&self) -> bool {
        self.nl_sig
            && self.pos != self.stmt_start
            && self.tok().nl_before
            && !self.prev_kind().is_some_and(|k| k.continues_line())
            && !self.tok().kind.continues_previous_line()
    }

    /// Two adjacent tokens `a` and `b` (no space between), such as `++`.
    pub(crate) fn adjacent(&self, a: TokenKind, b: TokenKind) -> bool {
        match (self.tok_at(0), self.tok_at(1)) {
            (Some(x), Some(y)) => x.kind == a && y.kind == b && x.span.end == y.span.start,
            _ => false,
        }
    }

    // ----- context -----

    pub(crate) fn ctx(&self) -> Ctx {
        Ctx { nl_sig: self.nl_sig, no_struct: self.no_struct, no_arrow: self.no_arrow }
    }

    pub(crate) fn set_ctx(&mut self, c: Ctx) {
        self.nl_sig = c.nl_sig;
        self.no_struct = c.no_struct;
        self.no_arrow = c.no_arrow;
    }

    /// Enters a bracketed context where newlines don't matter.
    pub(crate) fn enter_brackets(&mut self) -> Ctx {
        let c = self.ctx();
        self.nl_sig = false;
        self.no_struct = false;
        self.no_arrow = false;
        c
    }

    pub(crate) fn snapshot(&self) -> Snapshot {
        Snapshot { pos: self.pos, diags: self.diags.len(), next_expr: self.next_expr, next_pat: self.next_pat, panicking: self.panicking }
    }

    pub(crate) fn restore(&mut self, s: Snapshot) {
        self.pos = s.pos;
        self.diags.truncate(s.diags);
        self.next_expr = s.next_expr;
        self.next_pat = s.next_pat;
        self.panicking = s.panicking;
    }

    // ----- node construction -----

    pub(crate) fn mk_expr(&mut self, kind: ExprKind, span: Span) -> Expr {
        let id = ExprId(self.next_expr);
        self.next_expr += 1;
        Expr { id, kind, span }
    }

    pub(crate) fn mk_pat(&mut self, kind: PatKind, span: Span) -> Pat {
        let id = PatId(self.next_pat);
        self.next_pat += 1;
        Pat { id, kind, span }
    }

    pub(crate) fn error_expr(&mut self) -> Expr {
        let at = self.prev_end();
        self.mk_expr(ExprKind::Error, Span::empty(at))
    }

    // ----- diagnostics -----

    /// Reports an error unless the parser is already recovering from one.
    pub(crate) fn error(&mut self, d: Diagnostic) {
        if self.panicking {
            return;
        }
        // An `Error` token was already reported by the lexer.
        if self.at(T::Error) {
            self.panicking = true;
            return;
        }
        self.panicking = true;
        self.diags.push(d);
    }

    /// Reports a diagnostic for something the parser recovered from fully
    /// (foreign syntax parsed as its Glass equivalent): no panic mode.
    pub(crate) fn report(&mut self, d: Diagnostic) {
        if !self.panicking {
            self.diags.push(d);
        }
    }

    pub(crate) fn diag(&self, code: &'static str, msg: impl Into<String>, span: Span) -> Diagnostic {
        Diagnostic::new(code, msg).at(self.file, span)
    }

    /// A description of the current token for "found ..." messages.
    pub(crate) fn found(&self) -> String {
        if self.at_nl() {
            return "the end of the line".to_string();
        }
        let t = self.tok();
        match t.kind {
            T::Eof => "the end of the file".to_string(),
            T::Ident => format!("`{}`", self.tok_text()),
            T::Int | T::Float => format!("the number `{}`", self.tok_text()),
            T::Str => "a string".to_string(),
            T::Char => "a character".to_string(),
            k => match k.spelling() {
                Some(s) => format!("`{s}`"),
                None => format!("`{}`", self.tok_text()),
            },
        }
    }

    /// The span to blame for something missing at the current position: the
    /// end of the previous line when the current token starts a new line.
    pub(crate) fn here(&self) -> Span {
        if self.tok().nl_before || self.at(T::Eof) {
            Span::empty(self.prev_end())
        } else {
            self.tok().span
        }
    }

    /// E0005: expected `what`, found the current token.
    pub(crate) fn expected(&mut self, what: &str) {
        let msg = format!("expected {what}, found {}", self.found());
        let span = self.here();
        let d = self.diag("E0005", msg, span);
        self.error(d);
    }

    /// Consumes `k` or reports that it was expected.
    pub(crate) fn expect(&mut self, k: TokenKind, what: &str) -> bool {
        if self.eat(k) {
            true
        } else {
            self.expected(what);
            false
        }
    }

    /// E0006 for an opening delimiter that was never closed.
    pub(crate) fn unclosed(&mut self, open: Span, what: &str) {
        let at = self.here();
        let d = self.diag("E0006", format!("unclosed `{what}`"), open).label(at, "expected it to be closed here");
        self.error(d);
    }

    /// E0012 with a certain fix inserting a comma at the end of the previous token.
    pub(crate) fn missing_comma(&mut self, what: &str) {
        let at = self.prev_end();
        let span = Span::empty(at);
        let d = self
            .diag("E0012", format!("missing `,` between {what}"), span)
            .fix(Fix::certain("insert `,`", vec![Edit { span, replacement: ",".to_string() }]));
        self.report(d);
    }

    /// E0008 with a certain fix replacing `span` with `replacement`.
    pub(crate) fn foreign(&mut self, msg: impl Into<String>, span: Span, title: impl Into<String>, replacement: impl Into<String>) {
        let d = self.diag("E0008", msg, span).fix(Fix::replace(title, span, replacement));
        self.report(d);
    }

    // ----- identifiers -----

    /// Parses an identifier, or reports `what` as missing and returns an
    /// empty (missing) identifier.
    pub(crate) fn ident(&mut self, what: &str) -> Ident {
        if self.at(T::Ident) && !self.at_nl() {
            let t = self.bump();
            Ident { name: self.text(t.span).to_string(), span: t.span }
        } else {
            if self.peek().is_keyword() && !self.at_nl() {
                let kw = self.tok_text();
                let span = self.tok().span;
                let d = self.diag("E0005", format!("expected {what}, found the keyword `{kw}`"), span).note("keywords can't be used as names");
                self.error(d);
                // Consume the keyword so recovery can continue past it.
                let t = self.bump();
                return Ident { name: String::new(), span: Span::empty(t.span.start as usize) };
            }
            self.expected(what);
            Ident { name: String::new(), span: Span::empty(self.prev_end()) }
        }
    }

    /// Reads a dotted path after its first segment (`.b.c`), accepting
    /// `::` as foreign syntax for `.`.
    pub(crate) fn path_rest(&mut self, first: Ident) -> Path {
        let mut segs = vec![first];
        loop {
            let is_dot = self.at(T::Dot) || self.at(T::ColonColon);
            if !is_dot || self.peek_at(1) != T::Ident {
                break;
            }
            if self.at(T::ColonColon) {
                let span = self.tok().span;
                self.foreign("Glass uses `.` as its only path separator, not `::`", span, "replace `::` with `.`", ".");
            }
            self.bump();
            let t = self.bump();
            segs.push(Ident { name: self.text(t.span).to_string(), span: t.span });
        }
        let span = segs[0].span.to(segs.last().unwrap().span);
        Path { segments: segs, span }
    }

    // ----- comma-separated lists -----

    /// Parses `elem, elem, ...` up to (and consuming) `close`. The opening
    /// token must already be consumed; `open` is its span. Newlines are
    /// insignificant inside. `what` names the elements for diagnostics.
    pub(crate) fn comma_list<E>(&mut self, open: Span, close: TokenKind, what: &str, mut elem: impl FnMut(&mut Self) -> Option<E>) -> (Vec<E>, Span) {
        let saved = self.enter_brackets();
        let mut out = Vec::new();
        let close_s = close.spelling().unwrap_or("?");
        loop {
            if self.eat(close) {
                break;
            }
            if self.at(T::Eof) || self.list_cut_off(close) {
                let open_s = self.text(open).to_string();
                self.unclosed(open, &open_s);
                break;
            }
            let before = self.pos;
            if let Some(e) = elem(self) {
                out.push(e);
            }
            if self.eat(T::Comma) {
                self.panicking = false;
                continue;
            }
            if self.at(close) || self.list_cut_off(close) {
                continue;
            }
            if self.tok().nl_before && self.can_start_list_elem() && !self.panicking {
                if !self.closed_later(close) {
                    // `let a = [1, 2` then `a` on the next line: the list was never closed, and
                    // the next line is the next statement, not a missing comma.
                    let open_s = self.text(open).to_string();
                    self.unclosed(open, &open_s);
                    break;
                }
                self.missing_comma(what);
                continue;
            }
            // Something unexpected: report, then skip to `,` or `close`.
            if !matches!(self.peek(), T::Eof) {
                self.expected(&format!("`,` or `{close_s}`"));
            }
            self.skip_until_in_list(close);
            if self.eat(T::Comma) {
                self.panicking = false;
            }
            if self.pos == before && !self.at(close) && !self.at(T::Eof) {
                self.bump();
            }
        }
        self.set_ctx(saved);
        (out, open.to(Span::empty(self.prev_end())))
    }

    /// True at a token that can't be part of a list closed by `close`: a
    /// different closing bracket (which belongs to an enclosing construct),
    /// or a line starting with `let`, `var` (other than `var self`) or an
    /// item keyword. The list is then reported as unclosed.
    fn list_cut_off(&self, close: TokenKind) -> bool {
        match self.peek() {
            T::RParen | T::RBracket | T::RBrace => self.peek() != close,
            T::KwLet => self.tok().nl_before,
            T::KwVar => self.tok().nl_before && self.peek_at(1) != T::KwSelf,
            // `pub x: T` is a (wrongly `pub`) field, reported where fields are parsed.
            T::KwPub => self.tok().nl_before && self.peek_at(1) != T::Ident,
            _ => self.tok().nl_before && self.at_item_start(),
        }
    }

    /// Whether `close` appears ahead at this nesting depth before anything that ends the
    /// enclosing construct (another closer, a `let`/`var` or item keyword starting a line,
    /// or the end of input).
    fn closed_later(&self, close: TokenKind) -> bool {
        let mut depth = 0usize;
        let mut i = 0;
        while let Some(t) = self.tok_at(i) {
            match t.kind {
                T::Eof => return false,
                k if k == close && depth == 0 => return true,
                T::LParen | T::LBracket | T::LBrace => depth += 1,
                T::RParen | T::RBracket | T::RBrace => {
                    if depth == 0 {
                        return false;
                    }
                    depth -= 1;
                }
                T::KwLet | T::KwVar | T::KwFn | T::KwStruct | T::KwEnum | T::KwImpl | T::KwTest if depth == 0 && t.nl_before => return false,
                _ => {}
            }
            i += 1;
        }
        false
    }

    fn can_start_list_elem(&self) -> bool {
        use TokenKind::*;
        matches!(
            self.peek(),
            Ident | Int | Float | Str | Char | KwSelf | KwTrue | KwFalse | KwFn | KwVar | LParen | LBracket | Minus | Bang | DotDot | KwIf | KwMatch
        )
    }

    /// Skips tokens until `,` or `close` at nesting depth 0 (not consumed),
    /// or until a token that can't belong to this list (a top-level keyword
    /// starting a line).
    pub(crate) fn skip_until_in_list(&mut self, close: TokenKind) {
        let mut depth = 0usize;
        loop {
            let k = self.peek();
            match k {
                T::Eof => return,
                T::Comma if depth == 0 => return,
                k if k == close && depth == 0 => return,
                T::LParen | T::LBracket | T::LBrace => depth += 1,
                T::RParen | T::RBracket | T::RBrace => {
                    if depth == 0 {
                        // A closer for an enclosing context: stop here.
                        return;
                    }
                    depth -= 1;
                }
                _ => {
                    if depth == 0 && self.tok().nl_before && self.at_item_start() {
                        return;
                    }
                }
            }
            self.bump();
        }
    }

    // ----- items at the top level -----

    /// True at a token that starts an item.
    pub(crate) fn at_item_start(&self) -> bool {
        match self.peek() {
            T::KwFn => self.peek_at(1) == T::Ident,
            // `test: Int` is a field named with a keyword, not an item.
            T::KwStruct | T::KwEnum | T::KwImpl | T::KwConst | T::KwTest | T::KwUse | T::KwPub => self.peek_at(1) != T::Colon,
            _ => false,
        }
    }

    /// Skips to the next token that starts a line and an item.
    pub(crate) fn sync_item(&mut self) {
        loop {
            if self.at(T::Eof) {
                return;
            }
            self.bump();
            if self.tok().nl_before && self.at_item_start() {
                return;
            }
        }
    }

    fn parse_top(&mut self) -> Vec<Item> {
        let mut items = Vec::new();
        let mut stmts: Vec<Stmt> = Vec::new();
        loop {
            self.panicking = false;
            while self.eat(T::Semi) {}
            if self.at(T::Eof) {
                break;
            }
            let before = self.pos;
            if self.at_item_start() {
                items.push(self.parse_item(false));
            } else if self.mode == ParseMode::Snippet {
                self.nl_sig = true;
                self.stmt_start = self.pos;
                let s = self.parse_stmt(&stmts);
                stmts.push(s);
                self.end_of_stmt();
                self.nl_sig = false;
            } else {
                let msg = match self.peek() {
                    T::KwLet | T::KwVar => "statements belong inside a function body".to_string(),
                    T::RBrace => "unexpected `}` with no matching `{`".to_string(),
                    _ => format!("expected an item (`fn`, `struct`, `enum`, `impl`, `const`, `test` or `use`), found {}", self.found()),
                };
                let span = self.tok().span;
                let d = self.diag("E0005", msg, span);
                self.error(d);
                self.sync_item();
            }
            if self.pos == before {
                self.bump();
            }
        }
        if self.mode == ParseMode::Snippet && !stmts.is_empty() {
            let span = stmts.first().unwrap().span.to(stmts.last().unwrap().span);
            let body = Block { stmts, span };
            let decl = FnDecl {
                name: Ident { name: "__snippet__".to_string(), span: Span::empty(span.start as usize) },
                generics: Vec::new(),
                self_param: None,
                params: Vec::new(),
                params_span: Span::empty(span.start as usize),
                ret: None,
                uses: Vec::new(),
                requires: Vec::new(),
                ensures: Vec::new(),
                body: Some(body),
                synthetic: true,
            };
            items.push(Item { kind: ItemKind::Fn(decl), is_pub: false, docs: None, span });
        }
        items
    }

    /// The doc comment for a declaration starting at `start`: every `///`
    /// comment between the previous token and `start`.
    pub(crate) fn docs_before(&self, start: usize) -> Option<Doc> {
        let lo = if self.pos == 0 { 0 } else { self.toks[self.pos - 1].span.end as usize };
        let first = self.comments.partition_point(|c| (c.span.start as usize) < lo);
        let mut lines = Vec::new();
        let mut span: Option<Span> = None;
        for c in &self.comments[first..] {
            if c.span.start as usize >= start {
                break;
            }
            match c.kind {
                CommentKind::Doc => {
                    let body = &c.text[3..];
                    let body = body.strip_prefix(' ').unwrap_or(body);
                    lines.push(body.to_string());
                    span = Some(span.map_or(c.span, |s| s.to(c.span)));
                }
                CommentKind::Line => {}
            }
        }
        span.map(|span| Doc { text: lines.join("\n"), span })
    }
}
