//! Syntax tree to [`Doc`].

use crate::doc::{concat, group, if_break, indent, render, text, Doc};
use glass_diag::Span;
use glass_syntax::ast::{
    Arg, BinaryOp, Block, Comment, ConstDecl, EnumDecl, Expr, ExprKind, FieldDecl, File, FnDecl, GenericParam, Ident, ImplDecl, Item, ItemKind, LitPat,
    MatchArm, Param, Pat, PatKind, SelfParam, Stmt, StmtKind, StrKind, StrLit, StructDecl, TestDecl, Type, UseDecl,
};

pub(crate) fn format_file(f: &File, src: &str) -> String {
    let mut p = Printer { src, comments: &f.comments, next: 0, misplaced: false };
    let d = p.file(f);
    let out = render(d, crate::WIDTH);
    let trimmed = out.trim_end_matches(['\n', ' ']);
    if trimmed.is_empty() {
        String::new()
    } else {
        format!("{trimmed}\n")
    }
}

struct Printer<'a> {
    src: &'a str,
    comments: &'a [Comment],
    /// The first comment not printed yet (comments print in source order).
    next: usize,
    /// Set when a comment turns up somewhere the layout can't keep it
    /// (e.g. between `}` and `else`); the enclosing statement or item is then
    /// printed verbatim.
    misplaced: bool,
}

enum Top<'a> {
    Item(&'a Item),
    Stmt(&'a Stmt),
}

impl Top<'_> {
    fn span(&self) -> Span {
        match self {
            Top::Item(i) => i.span,
            Top::Stmt(s) => s.span,
        }
    }
    /// Items that take several lines get a blank line around them.
    fn blocky(&self) -> bool {
        match self {
            Top::Item(i) => match &i.kind {
                ItemKind::Fn(f) => f.body.is_some() || !f.requires.is_empty() || !f.ensures.is_empty(),
                ItemKind::Struct(_) | ItemKind::Enum(_) | ItemKind::Impl(_) | ItemKind::Test(_) => true,
                _ => false,
            },
            Top::Stmt(_) => false,
        }
    }
}

fn hard() -> Doc {
    Doc::HardLine
}

impl<'a> Printer<'a> {
    fn slice(&self, span: Span) -> &'a str {
        &self.src[span.start as usize..span.end as usize]
    }

    /// Is there an empty line strictly between positions `a` and `b`?
    fn blank_between(&self, a: usize, b: usize) -> bool {
        if a >= b {
            return false;
        }
        let between: Vec<&str> = self.src[a..b].split('\n').collect();
        between.len() > 2 && between[1..between.len() - 1].iter().any(|l| l.trim().is_empty())
    }

    /// Is an unprinted comment in `a..b`?
    fn comment_between(&self, a: usize, b: usize) -> bool {
        self.comments[self.next..].iter().take_while(|c| (c.span.start as usize) < b).any(|c| c.span.start as usize >= a)
    }

    /// Marks the node being printed as misplacing a comment if one is
    /// waiting before `pos` (an opening delimiter).
    fn check_before(&mut self, pos: usize) {
        if self.has_comment_before(pos) {
            self.misplaced = true;
        }
    }

    fn has_comment_before(&self, pos: usize) -> bool {
        self.comments.get(self.next).is_some_and(|c| (c.span.start as usize) < pos)
    }

    /// Own-line comments before `pos`, each followed by a newline, keeping
    /// blank lines. `prev` is the end of the previous element (`None` at the
    /// start of a sequence); `force_blank` puts a blank line before them.
    fn leading(&mut self, pos: usize, prev: Option<usize>, force_blank: bool) -> Doc {
        // A forced blank line goes before the comments only when the source
        // has no blank line among them; otherwise the source's blank lines
        // decide which element each comment stays with.
        let force_blank = force_blank && prev.is_some_and(|p| !self.blank_between(p, pos));
        let mut out = Vec::new();
        let mut last = prev;
        let mut first = true;
        while let Some(c) = self.comments.get(self.next) {
            if c.span.start as usize >= pos {
                break;
            }
            if prev.is_some_and(|p| (c.span.start as usize) < p) {
                self.misplaced = true;
            }
            let blank = last.is_some_and(|l| self.blank_between(l, c.span.start as usize));
            if blank || (first && force_blank && prev.is_some()) {
                out.push(hard());
            }
            out.push(text(c.text.trim_end()));
            out.push(hard());
            last = Some(c.span.end as usize);
            self.next += 1;
            first = false;
        }
        let blank = last.is_some_and(|l| self.blank_between(l, pos));
        if blank || (first && force_blank && prev.is_some()) {
            out.push(hard());
        }
        concat(out)
    }

    /// A comment on the same line after `end` (only whitespace, `,` or `;`
    /// between). Returns the doc and the end of what was consumed.
    fn trailing(&mut self, end: usize) -> (Doc, usize) {
        if let Some(c) = self.comments.get(self.next) {
            let cs = c.span.start as usize;
            if cs >= end && self.src[end..cs].chars().all(|ch| matches!(ch, ' ' | '\t' | ',' | ';' | '\r')) {
                self.next += 1;
                return (Doc::LineSuffix(format!(" {}", c.text.trim_end())), c.span.end as usize);
            }
        }
        (Doc::Nil, end)
    }

    /// Comments before `close` after the last element of a sequence.
    fn dangling(&mut self, close: usize, mut prev: Option<usize>) -> Doc {
        let mut out = Vec::new();
        while let Some(c) = self.comments.get(self.next) {
            if c.span.start as usize >= close {
                break;
            }
            if prev.is_some_and(|p| (c.span.start as usize) < p) {
                self.misplaced = true;
            }
            if let Some(p) = prev {
                out.push(hard());
                if self.blank_between(p, c.span.start as usize) {
                    out.push(hard());
                }
            }
            out.push(text(c.text.trim_end()));
            prev = Some(c.span.end as usize);
            self.next += 1;
        }
        concat(out)
    }

    /// Prints `span` as it is in the source, re-indented. Used when a node
    /// has a comment in a place the formatter can't keep it.
    fn verbatim(&mut self, span: Span) -> Doc {
        while self.comments.get(self.next).is_some_and(|c| c.span.start < span.end) {
            self.next += 1;
        }
        let (s, e) = (span.start as usize, span.end as usize);
        let line_start = self.src[..s].rfind('\n').map(|i| i + 1).unwrap_or(0);
        let first_indent = self.src[line_start..s].chars().take_while(|c| *c == ' ').count();
        let lines: Vec<&str> = self.src[s..e].split('\n').map(|l| l.trim_end_matches('\r')).collect();
        // Remove the same number of leading spaces from every later line, so
        // their indentation relative to each other (which can matter inside
        // `"""` strings) is kept.
        let strip = lines[1..]
            .iter()
            .filter(|l| !l.trim().is_empty())
            .map(|l| l.chars().take_while(|c| *c == ' ').count())
            .min()
            .unwrap_or(0)
            .min(first_indent);
        let mut out = vec![text(lines[0])];
        for l in &lines[1..] {
            out.push(Doc::LiteralLine);
            if !l.trim().is_empty() {
                out.push(text(&l[strip..]));
            }
        }
        concat(out)
    }

    /// Formats a node with `f`; falls back to verbatim if a comment inside
    /// `span` was left unprinted.
    fn guarded(&mut self, span: Span, f: impl FnOnce(&mut Self) -> Doc) -> Doc {
        let saved = self.next;
        let outer = std::mem::replace(&mut self.misplaced, false);
        let mut d = f(self);
        if self.misplaced || self.has_comment_before(span.end as usize) {
            self.next = saved;
            d = self.verbatim(span);
        }
        self.misplaced = outer;
        d
    }

    // ---------------------------------------------------------------
    // File and items
    // ---------------------------------------------------------------

    fn file(&mut self, f: &File) -> Doc {
        let mut elems: Vec<Top<'_>> = Vec::new();
        for it in &f.items {
            if let ItemKind::Fn(fd) = &it.kind {
                if fd.synthetic {
                    if let Some(b) = &fd.body {
                        elems.extend(b.stmts.iter().map(Top::Stmt));
                    }
                    continue;
                }
            }
            elems.push(Top::Item(it));
        }
        elems.sort_by_key(|e| e.span().start);
        let mut out = Vec::new();
        let mut prev_end: Option<usize> = None;
        let mut prev_blocky = false;
        for e in &elems {
            let sp = e.span();
            let blocky = e.blocky();
            if prev_end.is_some() {
                out.push(hard());
            }
            out.push(self.leading(sp.start as usize, prev_end, blocky || prev_blocky));
            let d = match e {
                Top::Item(i) => self.item(i),
                Top::Stmt(s) => self.stmt(s),
            };
            out.push(d);
            let (t, end) = self.trailing(sp.end as usize);
            out.push(t);
            prev_end = Some(end);
            prev_blocky = blocky;
        }
        out.push(self.dangling(self.src.len() + 1, prev_end));
        concat(out)
    }

    fn item(&mut self, item: &Item) -> Doc {
        self.guarded(item.span, |p| {
            let mut v = Vec::new();
            if item.is_pub {
                v.push(text("pub "));
            }
            v.push(match &item.kind {
                ItemKind::Fn(f) => p.fn_decl(f),
                ItemKind::Struct(s) => p.struct_decl(s),
                ItemKind::Enum(e) => p.enum_decl(e),
                ItemKind::Impl(i) => p.impl_decl(i),
                ItemKind::Const(c) => p.const_decl(c),
                ItemKind::Test(t) => p.test_decl(t),
                ItemKind::Use(u) => p.use_decl(u),
                ItemKind::Error => p.verbatim(item.span),
            });
            concat(v)
        })
    }

    fn generics(&mut self, g: &[GenericParam]) -> Doc {
        if g.is_empty() {
            return Doc::Nil;
        }
        let parts: Vec<String> = g
            .iter()
            .map(|g| {
                if g.bounds.is_empty() {
                    g.name.name.clone()
                } else {
                    format!("{}: {}", g.name.name, g.bounds.iter().map(|b| b.name.as_str()).collect::<Vec<_>>().join(" + "))
                }
            })
            .collect();
        text(format!("[{}]", parts.join(", ")))
    }

    fn fn_decl(&mut self, f: &FnDecl) -> Doc {
        let mut v = vec![text("fn "), text(f.name.name.clone()), self.generics(&f.generics)];
        enum P<'x> {
            SelfP(&'x SelfParam),
            Param(&'x Param),
        }
        let mut ps: Vec<P> = Vec::new();
        if let Some(s) = &f.self_param {
            ps.push(P::SelfP(s));
        }
        ps.extend(f.params.iter().map(P::Param));
        let delims = Span::new(f.params_span.start as usize, (f.params_span.end as usize).saturating_sub(1));
        v.push(self.list(
            "(",
            ")",
            false,
            &ps,
            |p| match p {
                P::SelfP(s) => s.span,
                P::Param(p) => p.span,
            },
            |me, p| match p {
                P::SelfP(s) => text(if s.is_var { "var self" } else { "self" }),
                P::Param(p) => {
                    let mut d = vec![text(format!("{}: ", p.name.name)), me.ty(&p.ty)];
                    if let Some(def) = &p.default {
                        d.push(text(" = "));
                        d.push(me.expr(def));
                    }
                    concat(d)
                }
            },
            delims,
            false,
        ));
        if let Some(r) = &f.ret {
            v.push(text(" -> "));
            v.push(self.ty(r));
        }
        if !f.uses.is_empty() {
            v.push(text(format!(" uses {}", f.uses.iter().map(|u| u.name.as_str()).collect::<Vec<_>>().join(", "))));
        }
        let has_contracts = !f.requires.is_empty() || !f.ensures.is_empty();
        if has_contracts {
            let mut c = Vec::new();
            if !f.requires.is_empty() {
                c.push(hard());
                c.push(self.contract("requires", &f.requires));
            }
            if !f.ensures.is_empty() {
                c.push(hard());
                c.push(self.contract("ensures", &f.ensures));
            }
            v.push(indent(concat(c)));
        }
        if let Some(b) = &f.body {
            v.push(if has_contracts { hard() } else { text(" ") });
            v.push(self.block(b));
        }
        concat(v)
    }

    /// `requires a, b` (one line, breaking after commas if too long).
    fn contract(&mut self, kw: &str, clauses: &[Expr]) -> Doc {
        let mut parts = Vec::new();
        for (i, c) in clauses.iter().enumerate() {
            if i > 0 {
                parts.push(text(","));
                let (t, _) = self.trailing(clauses[i - 1].span.end as usize);
                parts.push(t);
                parts.push(Doc::Line);
            }
            parts.push(self.expr(c));
        }
        let last_end = clauses.last().map(|c| c.span.end as usize).unwrap_or(0);
        let (t, _) = self.trailing(last_end);
        parts.push(t);
        group(concat(vec![text(format!("{kw} ")), indent(concat(parts))]))
    }

    fn struct_decl(&mut self, s: &StructDecl) -> Doc {
        let mut v = vec![text("struct "), text(s.name.name.clone()), self.generics(&s.generics)];
        if !s.invariants.is_empty() {
            v.push(indent(concat(vec![hard(), self.contract("requires", &s.invariants)])));
            v.push(hard());
        } else {
            v.push(text(" "));
        }
        v.push(self.braced_seq(&s.fields, s.body_span, |f| f.span, |me, f| me.field_decl(f), ","));
        concat(v)
    }

    fn field_decl(&mut self, f: &FieldDecl) -> Doc {
        let mut v = vec![text(format!("{}: ", f.name.name)), self.ty(&f.ty)];
        if let Some(w) = &f.wire_name {
            v.push(text(format!(" as {}", self.slice(w.span))));
        }
        if let Some(d) = &f.default {
            v.push(text(" = "));
            v.push(self.expr(d));
        }
        concat(v)
    }

    fn enum_decl(&mut self, e: &EnumDecl) -> Doc {
        let v = vec![text("enum "), text(e.name.name.clone()), self.generics(&e.generics), text(" ")];
        let body = self.braced_seq(
            &e.variants,
            e.body_span,
            |v| v.span,
            |me, var| {
                let mut d = vec![text(var.name.name.clone())];
                if let Some(fields) = &var.fields {
                    let end = var.span.end as usize;
                    let close = me.src[..end].rfind(')').unwrap_or(end);
                    let name_end = var.name.span.end as usize;
                    let open = me.src[name_end..].find('(').map(|i| name_end + i).unwrap_or(name_end);
                    d.push(me.list("(", ")", false, fields, |f| f.span, |me, f| me.field_decl(f), Span::new(open, close), false));
                }
                if let Some(w) = &var.wire_name {
                    d.push(text(format!(" as {}", me.slice(w.span))));
                }
                concat(d)
            },
            ",",
        );
        concat(vec![concat(v), body])
    }

    fn impl_decl(&mut self, i: &ImplDecl) -> Doc {
        let head = concat(vec![text("impl "), self.ty(&i.target), text(" ")]);
        let body = self.braced_seq(&i.members, i.body_span, |m| m.span, |me, m| me.item(m), "");
        concat(vec![head, body])
    }

    fn const_decl(&mut self, c: &ConstDecl) -> Doc {
        let mut v = vec![text(format!("const {}", c.name.name))];
        if let Some(t) = &c.ty {
            v.push(text(": "));
            v.push(self.ty(t));
        }
        if let Some(e) = &c.value {
            v.push(text(" = "));
            v.push(self.expr(e));
        }
        concat(v)
    }

    fn test_decl(&mut self, t: &TestDecl) -> Doc {
        let mut v = vec![text("test "), text(self.slice(t.name_span))];
        if !t.inputs.is_empty() {
            v.push(text(" for "));
            for (i, inp) in t.inputs.iter().enumerate() {
                if i > 0 {
                    v.push(text(", "));
                }
                v.push(text(format!("{}: ", inp.name.name)));
                v.push(self.ty(&inp.ty));
                if let Some(r) = &inp.range {
                    v.push(text(" in "));
                    v.push(self.expr(&r.start));
                    v.push(text(if r.inclusive { "..=" } else { ".." }));
                    v.push(self.expr(&r.end));
                }
            }
        }
        if !t.requires.is_empty() {
            v.push(text(" requires "));
            for (i, c) in t.requires.iter().enumerate() {
                if i > 0 {
                    v.push(text(", "));
                }
                v.push(self.expr(c));
            }
        }
        v.push(text(" "));
        v.push(self.block(&t.body));
        concat(v)
    }

    fn use_decl(&mut self, u: &UseDecl) -> Doc {
        let mut v = vec![text(format!("use {}", u.path.to_dotted()))];
        if let Some(items) = &u.items {
            v.push(text("."));
            let path_end = u.path.span.end as usize;
            let open = self.src[path_end..].find('{').map(|i| path_end + i).unwrap_or(path_end);
            let close = items.last().map(|i| i.span.end as usize).unwrap_or(open);
            let close = self.src[close..].find('}').map(|i| close + i).unwrap_or(close);
            let delims = Span::new(open, close);
            v.push(self.list(
                "{",
                "}",
                false,
                items,
                |i| i.span,
                |_, i| match &i.alias {
                    Some(a) => text(format!("{} as {}", i.name.name, a.name)),
                    None => text(i.name.name.clone()),
                },
                delims,
                false,
            ));
        }
        concat(v)
    }

    /// `{` newline, one element per line (with `sep` after each), `}`.
    fn braced_seq<T>(&mut self, elems: &[T], body: Span, span_of: impl Fn(&T) -> Span, mut f: impl FnMut(&mut Self, &T) -> Doc, sep: &str) -> Doc {
        let open_end = body.start as usize + 1;
        let close = (body.end as usize).saturating_sub(1);
        self.check_before(body.start as usize);
        if elems.is_empty() && !self.has_comment_before(close) {
            return text("{}");
        }
        let (t, _) = self.trailing(open_end);
        let mut inner = Vec::new();
        let mut prev_end: Option<usize> = None;
        for e in elems {
            let sp = span_of(e);
            if prev_end.is_some() {
                inner.push(hard());
            }
            inner.push(self.leading(sp.start as usize, prev_end, false));
            inner.push(f(self, e));
            inner.push(text(sep));
            let (tr, end) = self.trailing(sp.end as usize);
            inner.push(tr);
            prev_end = Some(end);
        }
        inner.push(self.dangling(close, prev_end));
        concat(vec![text("{"), t, indent(concat(vec![hard(), concat(inner)])), hard(), text("}")])
    }

    /// A list of short literals or names (each at most 10 columns, no comments): on one
    /// line when it fits, otherwise packed into rows instead of one element per line.
    fn fill_list(&mut self, es: &[Expr], delims: Span) -> Option<Doc> {
        const SHORT: usize = 10;
        if es.len() < 2 || self.has_comment_before(delims.end as usize) {
            return None;
        }
        let atom = |e: &Expr| matches!(e.kind, ExprKind::Int { .. } | ExprKind::Float { .. } | ExprKind::Char(_) | ExprKind::Bool(_) | ExprKind::Name(_) | ExprKind::Str(_));
        if !es.iter().all(atom) {
            return None;
        }
        let mut docs = Vec::with_capacity(es.len());
        let mut widths = Vec::with_capacity(es.len());
        for e in es {
            let d = self.expr(e);
            let flat = render(d.clone(), usize::MAX);
            if flat.contains('\n') || flat.chars().count() > SHORT {
                return None;
            }
            widths.push(flat.chars().count());
            docs.push(d);
        }
        let n = docs.len();
        let mut inner = vec![Doc::SoftLine];
        for (i, d) in docs.into_iter().enumerate() {
            inner.push(d);
            if i + 1 < n {
                inner.push(text(","));
                // The next element and its comma.
                inner.push(Doc::FillLine(widths[i + 1] + 1));
            } else {
                inner.push(if_break(text(","), text("")));
            }
        }
        Some(group(concat(vec![text("["), indent(concat(inner)), Doc::SoftLine, text("]")])))
    }

    /// A comma-separated list in `open`/`close` that stays on one line when
    /// it fits, and otherwise puts one element per line with a trailing
    /// comma. `pad` adds spaces inside the delimiters when flat.
    #[allow(clippy::too_many_arguments)]
    fn list<T>(
        &mut self,
        open: &str,
        close: &str,
        pad: bool,
        items: &[T],
        span_of: impl Fn(&T) -> Span,
        mut f: impl FnMut(&mut Self, &T) -> Doc,
        delims: Span,
        flat_trailing_comma: bool,
    ) -> Doc {
        self.check_before(delims.start as usize);
        let close_pos = delims.end as usize;
        if items.is_empty() && !self.has_comment_before(close_pos) {
            return text(format!("{open}{close}"));
        }
        let edge = if pad { Doc::Line } else { Doc::SoftLine };
        let mut inner = vec![edge.clone()];
        let mut prev_end: Option<usize> = None;
        let n = items.len();
        for (i, it) in items.iter().enumerate() {
            let sp = span_of(it);
            inner.push(self.leading(sp.start as usize, prev_end, false));
            inner.push(f(self, it));
            if i + 1 < n {
                inner.push(text(","));
                let (t, end) = self.trailing(sp.end as usize);
                inner.push(t);
                inner.push(Doc::Line);
                prev_end = Some(end);
            } else {
                inner.push(if_break(text(","), text(if flat_trailing_comma { "," } else { "" })));
                let (t, end) = self.trailing(sp.end as usize);
                inner.push(t);
                prev_end = Some(end);
            }
        }
        while let Some(c) = self.comments.get(self.next) {
            if c.span.start as usize >= close_pos {
                break;
            }
            inner.push(hard());
            inner.push(text(c.text.trim_end()));
            self.next += 1;
        }
        let _ = prev_end;
        group(concat(vec![text(open), indent(concat(inner)), edge, text(close)]))
    }

    // ---------------------------------------------------------------
    // Blocks and statements
    // ---------------------------------------------------------------

    fn block(&mut self, b: &Block) -> Doc {
        self.braced_seq(&b.stmts, b.span, |s| s.span, |me, s| me.stmt(s), "")
    }

    fn stmt(&mut self, s: &Stmt) -> Doc {
        self.guarded(s.span, |p| match &s.kind {
            StmtKind::Let { is_var, pat, ty, value } => {
                let mut v = vec![text(if *is_var { "var " } else { "let " }), text(p.pat(pat))];
                if let Some(t) = ty {
                    v.push(text(": "));
                    v.push(p.ty(t));
                }
                v.push(text(" = "));
                v.push(p.expr(value));
                concat(v)
            }
            StmtKind::Assign { target, op, value } => concat(vec![p.expr(target), text(format!(" {} ", op.as_str())), p.expr(value)]),
            StmtKind::Expr(e) => p.expr(e),
        })
    }

    // ---------------------------------------------------------------
    // Expressions
    // ---------------------------------------------------------------

    fn expr(&mut self, e: &Expr) -> Doc {
        match &e.kind {
            ExprKind::Int { .. } | ExprKind::Float { .. } | ExprKind::Char(_) => text(self.slice(e.span)),
            ExprKind::Bool(b) => text(if *b { "true" } else { "false" }),
            ExprKind::Str(s) => self.string(s, e.span),
            ExprKind::Name(id) => text(id.name.clone()),
            ExprKind::SelfValue => text("self"),
            ExprKind::Result => text("result"),
            ExprKind::Old(inner) => concat(vec![text("old("), self.expr(inner), text(")")]),
            ExprKind::Paren(inner) => concat(vec![text("("), self.expr(inner), text(")")]),
            ExprKind::Tuple(es) => {
                let one = es.len() == 1;
                self.list("(", ")", false, es, |x| x.span, |me, x| me.expr(x), delims_of(e.span), one)
            }
            ExprKind::List(es) => match self.fill_list(es, delims_of(e.span)) {
                Some(d) => d,
                None => self.list("[", "]", false, es, |x| x.span, |me, x| me.expr(x), delims_of(e.span), false),
            },
            ExprKind::Map(entries) => {
                if entries.is_empty() {
                    return text("[:]");
                }
                self.list("[", "]", false, entries, |m| m.span, |me, m| concat(vec![me.expr(&m.key), text(": "), me.expr(&m.value)]), delims_of(e.span), false)
            }
            ExprKind::StructLit { path, fields, fields_span } => {
                let body = self.list(
                    "{",
                    "}",
                    true,
                    fields,
                    |f| f.span,
                    |me, f| match &f.value {
                        Some(v) => concat(vec![text(format!("{}: ", f.name.name)), me.expr(v)]),
                        None => text(f.name.name.clone()),
                    },
                    delims_of(*fields_span),
                    false,
                );
                concat(vec![text(path.to_dotted()), text(" "), body])
            }
            ExprKind::Field { .. }
            | ExprKind::TupleField { .. }
            | ExprKind::Index { .. }
            | ExprKind::Call { .. }
            | ExprKind::MethodCall { .. }
            | ExprKind::Try(_) => self.chain(e),
            ExprKind::Unary { op, operand } => concat(vec![text(op.as_str()), self.expr(operand)]),
            ExprKind::Binary { .. } => self.binary(e),
            ExprKind::Range { start, end, inclusive } => concat(vec![self.expr(start), text(if *inclusive { "..=" } else { ".." }), self.expr(end)]),
            ExprKind::If { .. } => self.if_expr(e),
            ExprKind::Match { scrutinee, arms, body_span } => {
                let head = concat(vec![text("match "), self.expr(scrutinee), text(" ")]);
                let body = self.braced_seq(arms, *body_span, |a| a.span, |me, a| me.arm(a), ",");
                concat(vec![head, body])
            }
            ExprKind::Block(b) => self.block(b),
            ExprKind::Lambda { params, body } => {
                let ps: Vec<String> = params
                    .iter()
                    .map(|p| match &p.ty {
                        Some(t) => format!("{}: {}", p.name.name, glass_syntax::type_to_string(t)),
                        None => p.name.name.clone(),
                    })
                    .collect();
                concat(vec![text(format!("fn({}) => ", ps.join(", "))), self.expr(body)])
            }
            ExprKind::For { pat, iter, body } => {
                concat(vec![text(format!("for {} in ", self.pat(pat))), self.expr(iter), text(" "), self.block(body)])
            }
            ExprKind::While { cond, body } => concat(vec![text("while "), self.expr(cond), text(" "), self.block(body)]),
            ExprKind::Break => text("break"),
            ExprKind::Continue => text("continue"),
            ExprKind::Return(v) => match v {
                Some(v) => concat(vec![text("return "), self.expr(v)]),
                None => text("return"),
            },
            ExprKind::Scope(b) => concat(vec![text("scope "), self.block(b)]),
            ExprKind::Spawn(inner) => concat(vec![text("spawn "), self.expr(inner)]),
            ExprKind::Error => text(self.slice(e.span)),
        }
    }

    fn arm(&mut self, a: &MatchArm) -> Doc {
        let mut v = vec![text(self.pat(&a.pat))];
        if let Some(g) = &a.guard {
            v.push(text(" if "));
            v.push(self.expr(g));
        }
        v.push(text(" => "));
        match &a.body.kind {
            // `pattern => place = value` keeps its form: no braces.
            ExprKind::Block(b) if b.bare_assignment().is_some() => v.push(self.stmt(&b.stmts[0])),
            _ => v.push(self.expr(&a.body)),
        }
        concat(v)
    }

    fn string(&mut self, s: &StrLit, span: Span) -> Doc {
        let raw = self.slice(span);
        if s.kind != StrKind::Multiline {
            return text(raw);
        }
        // Re-indent: content lines and the closing quotes go one level
        // deeper than the line holding the opening quotes. Only the closing
        // line's indentation is stripped, so this keeps the value.
        let lines: Vec<&str> = raw.split('\n').collect();
        let last = lines.last().copied().unwrap_or("");
        let close_indent: String = last.chars().take_while(|c| *c == ' ' || *c == '\t').collect();
        let mut inner = Vec::new();
        for l in &lines[1..lines.len().saturating_sub(1)] {
            inner.push(Doc::LiteralLine);
            let l = l.trim_end_matches('\r');
            if l.trim().is_empty() {
                continue;
            }
            inner.push(text(l.strip_prefix(close_indent.as_str()).unwrap_or(l)));
        }
        inner.push(Doc::LiteralLine);
        inner.push(text(last.trim_start()));
        concat(vec![text(lines[0].trim_end()), indent(concat(inner))])
    }

    /// A chain of postfix operations: `.field`, `.method(args)`, `(args)`,
    /// `[index]`, `?`. Long chains put each `.method(...)` after the first
    /// on its own line.
    fn chain<'e>(&mut self, e: &'e Expr) -> Doc {
        enum Link<'x> {
            Field(&'x Ident),
            TupleField(u32),
            Method(&'x Ident, &'x [Arg], Span),
            Call(&'x [Arg], Span),
            Index(&'x Expr),
            Try,
        }
        let mut links: Vec<(Link<'e>, Span)> = Vec::new();
        let mut cur = e;
        let root = loop {
            match &cur.kind {
                ExprKind::Field { base, name } => {
                    links.push((Link::Field(name), cur.span));
                    cur = base;
                }
                ExprKind::TupleField { base, index, .. } => {
                    links.push((Link::TupleField(*index), cur.span));
                    cur = base;
                }
                ExprKind::MethodCall { receiver, method, args, args_span } => {
                    links.push((Link::Method(method, args, *args_span), cur.span));
                    cur = receiver;
                }
                ExprKind::Call { callee, args, args_span } => {
                    links.push((Link::Call(args, *args_span), cur.span));
                    cur = callee;
                }
                ExprKind::Index { base, index } => {
                    links.push((Link::Index(index), cur.span));
                    cur = base;
                }
                ExprKind::Try(inner) => {
                    links.push((Link::Try, cur.span));
                    cur = inner;
                }
                _ => break cur,
            }
        };
        links.reverse();
        // Split into segments: a new segment starts at a `.` link after a call.
        let mut segments: Vec<Vec<usize>> = vec![Vec::new()];
        let mut seen_call = false;
        for (i, (l, _)) in links.iter().enumerate() {
            let is_dot = matches!(l, Link::Field(_) | Link::TupleField(_) | Link::Method(..));
            if is_dot && seen_call {
                segments.push(Vec::new());
                seen_call = false;
            }
            segments.last_mut().unwrap().push(i);
            if matches!(l, Link::Method(..) | Link::Call(..)) {
                seen_call = true;
            }
        }
        let root_doc = self.expr(root);
        let print_link = |me: &mut Self, l: &Link<'e>| -> Doc {
            match l {
                Link::Field(n) => text(format!(".{}", n.name)),
                Link::TupleField(i) => text(format!(".{i}")),
                Link::Method(n, args, sp) => concat(vec![text(format!(".{}", n.name)), me.args(args, *sp)]),
                Link::Call(args, sp) => me.args(args, *sp),
                Link::Index(ix) => concat(vec![text("["), me.expr(ix), text("]")]),
                Link::Try => text("?"),
            }
        };
        let mut head = vec![root_doc];
        for &i in &segments[0] {
            head.push(print_link(self, &links[i].0));
        }
        if segments.len() == 1 {
            return concat(head);
        }
        let mut rest = Vec::new();
        for seg in &segments[1..] {
            let first = seg[0];
            let prev_end = if first == 0 { root.span.end } else { links[first - 1].1.end } as usize;
            let start = match &links[first].0 {
                Link::Field(n) | Link::Method(n, ..) => n.span.start as usize,
                _ => links[first].1.start as usize,
            };
            rest.push(Doc::SoftLine);
            rest.push(self.leading(start, Some(prev_end), false));
            for &i in seg {
                rest.push(print_link(self, &links[i].0));
            }
            let (t, _) = self.trailing(links[*seg.last().unwrap()].1.end as usize);
            rest.push(t);
        }
        group(concat(vec![concat(head), indent(concat(rest))]))
    }

    /// Call arguments. A final lambda (or `match`) with a block body is
    /// "hugged": `f(a, fn(x) => {` ... `})`.
    fn args(&mut self, args: &[Arg], span: Span) -> Doc {
        let delims = delims_of(span);
        let hug = args.last().is_some_and(|a| {
            is_block_like(&a.value)
                && !self.comment_between(span.start as usize, a.span.start as usize)
                && !self.comment_between(a.span.end as usize, delims.end as usize)
        }) && args[..args.len() - 1].iter().all(|a| !is_block_like(&a.value) && !matches!(a.value.kind, ExprKind::Lambda { .. }));
        if hug {
            self.check_before(span.start as usize);
        }
        if hug {
            let mut v = vec![text("(")];
            for (i, a) in args.iter().enumerate() {
                if i > 0 {
                    v.push(text(", "));
                }
                v.push(self.arg(a));
            }
            v.push(text(")"));
            return concat(v);
        }
        self.list("(", ")", false, args, |a| a.span, |me, a| me.arg(a), delims, false)
    }

    fn arg(&mut self, a: &Arg) -> Doc {
        match &a.name {
            Some(n) => concat(vec![text(format!("{}: ", n.name)), self.expr(&a.value)]),
            None => self.expr(&a.value),
        }
    }

    /// A chain of binary operators of one precedence, breaking after the
    /// operators when it doesn't fit.
    fn binary(&mut self, e: &Expr) -> Doc {
        let ExprKind::Binary { op, .. } = &e.kind else { unreachable!() };
        let prec = op.precedence();
        let mut operands: Vec<&Expr> = Vec::new();
        let mut ops: Vec<BinaryOp> = Vec::new();
        fn collect<'x>(e: &'x Expr, prec: u8, operands: &mut Vec<&'x Expr>, ops: &mut Vec<BinaryOp>) {
            match &e.kind {
                ExprKind::Binary { op, lhs, rhs } if op.precedence() == prec => {
                    collect(lhs, prec, operands, ops);
                    ops.push(*op);
                    operands.push(rhs);
                }
                _ => operands.push(e),
            }
        }
        collect(e, prec, &mut operands, &mut ops);
        let first = self.expr(operands[0]);
        let mut rest = Vec::new();
        for (op, rhs) in ops.iter().zip(&operands[1..]) {
            rest.push(text(format!(" {}", op.as_str())));
            rest.push(Doc::Line);
            rest.push(self.expr(rhs));
        }
        group(concat(vec![first, indent(concat(rest))]))
    }

    fn if_expr(&mut self, e: &Expr) -> Doc {
        let flat = self.if_can_be_flat(e);
        let mut v = Vec::new();
        let mut cur = e;
        loop {
            let ExprKind::If { cond, then_block, else_branch } = &cur.kind else { unreachable!() };
            v.push(text("if "));
            v.push(self.expr(cond));
            v.push(text(" "));
            v.push(if flat { self.soft_block(then_block) } else { self.block(then_block) });
            match else_branch {
                None => break,
                Some(eb) => {
                    v.push(text(" else "));
                    match &eb.kind {
                        ExprKind::If { .. } => {
                            cur = eb;
                            continue;
                        }
                        ExprKind::Block(b) => {
                            v.push(if flat { self.soft_block(b) } else { self.block(b) });
                            break;
                        }
                        _ => {
                            v.push(self.expr(eb));
                            break;
                        }
                    }
                }
            }
        }
        if flat {
            group(concat(v))
        } else {
            concat(v)
        }
    }

    /// `if c { a } else { b }` may stay on one line when every branch is a
    /// single plain expression and there is a final `else`.
    fn if_can_be_flat(&self, e: &Expr) -> bool {
        if self.comments.get(self.next).is_some_and(|c| c.span.start < e.span.end) {
            return false;
        }
        let simple_block = |b: &Block| {
            b.stmts.len() == 1
                && matches!(&b.stmts[0].kind, StmtKind::Expr(x) if !matches!(x.kind,
                    ExprKind::If { .. } | ExprKind::Match { .. } | ExprKind::Block(_) | ExprKind::For { .. } | ExprKind::While { .. }
                    | ExprKind::Scope(_) | ExprKind::Return(_) | ExprKind::Break | ExprKind::Continue | ExprKind::Lambda { .. })
                    && !matches!(&x.kind, ExprKind::Str(s) if s.kind == StrKind::Multiline))
        };
        let mut cur = e;
        loop {
            let ExprKind::If { then_block, else_branch, .. } = &cur.kind else { return false };
            if !simple_block(then_block) {
                return false;
            }
            match else_branch.as_deref() {
                None => return false,
                Some(Expr { kind: ExprKind::If { .. }, .. }) => cur = else_branch.as_deref().unwrap(),
                Some(Expr { kind: ExprKind::Block(b), .. }) => return simple_block(b),
                _ => return false,
            }
        }
    }

    fn soft_block(&mut self, b: &Block) -> Doc {
        let StmtKind::Expr(x) = &b.stmts[0].kind else { unreachable!() };
        concat(vec![text("{"), indent(concat(vec![Doc::Line, self.expr(x)])), Doc::Line, text("}")])
    }

    // ---------------------------------------------------------------
    // Patterns and types
    // ---------------------------------------------------------------

    fn pat(&self, p: &Pat) -> String {
        match &p.kind {
            PatKind::Wildcard => "_".to_string(),
            PatKind::Binding(id) => id.name.clone(),
            PatKind::Lit(l) => match l {
                LitPat::Str(_) | LitPat::Char(_) => self.slice(p.span).to_string(),
                LitPat::Bool(b) => b.to_string(),
                LitPat::Int { negative, .. } | LitPat::Float { negative, .. } => {
                    let t: String = self.slice(p.span).chars().filter(|c| !c.is_whitespace()).collect();
                    let _ = negative;
                    t
                }
            },
            PatKind::Tuple(ps) => {
                if ps.len() == 1 {
                    format!("({},)", self.pat(&ps[0]))
                } else {
                    format!("({})", ps.iter().map(|p| self.pat(p)).collect::<Vec<_>>().join(", "))
                }
            }
            PatKind::Variant { path, args } => {
                let mut s = path.to_dotted();
                if let Some(a) = args {
                    let mut parts: Vec<String> = a
                        .fields
                        .iter()
                        .map(|f| match &f.name {
                            Some(n) => format!("{}: {}", n.name, self.pat(&f.pat)),
                            None => self.pat(&f.pat),
                        })
                        .collect();
                    if a.rest.is_some() {
                        parts.push("..".to_string());
                    }
                    s.push('(');
                    s.push_str(&parts.join(", "));
                    s.push(')');
                }
                s
            }
            PatKind::Or(ps) => ps.iter().map(|p| self.pat(p)).collect::<Vec<_>>().join(" | "),
            PatKind::Error => self.slice(p.span).to_string(),
        }
    }

    fn ty(&self, t: &Type) -> Doc {
        text(glass_syntax::type_to_string(t))
    }
}

/// The positions of the opening and closing delimiters of a bracketed span.
fn delims_of(span: Span) -> Span {
    Span::new(span.start as usize, (span.end as usize).saturating_sub(1))
}

/// Expressions whose last line is a closing brace of a multi-line body.
fn is_block_like(e: &Expr) -> bool {
    match &e.kind {
        ExprKind::Lambda { body, .. } => matches!(body.kind, ExprKind::Block(_) | ExprKind::Match { .. }),
        ExprKind::Match { .. } | ExprKind::Block(_) | ExprKind::Scope(_) => true,
        _ => false,
    }
}
