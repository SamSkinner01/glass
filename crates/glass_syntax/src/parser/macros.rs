//! Rust macro habits (`println!("{}", x)`, `vec![...]`, `format!`, `assert_eq!`): one E0008
//! each, with the Glass form as the fix, instead of "unknown name" plus a syntax error.

use super::Parser;
use crate::ast::*;
use crate::token::TokenKind as T;
use glass_diag::{Edit, Fix, Span};

impl Parser<'_> {
    /// At `name` in `name!(` or `name![`, written without spaces.
    pub(crate) fn at_rust_macro(&self) -> bool {
        let (Some(bang), Some(open)) = (self.tok_at(1), self.tok_at(2)) else { return false };
        bang.kind == T::Bang
            && bang.span.start == self.tok().span.end
            && matches!(open.kind, T::LParen | T::LBracket)
            && open.span.start == bang.span.end
    }

    /// Parses `name!(...)` / `name![...]` and reports it. Returns the expression it means
    /// when that's a plain call or list (so checking continues normally), or an error
    /// expression when the rewrite needs a new string.
    pub(crate) fn parse_rust_macro(&mut self) -> Expr {
        let start = self.start();
        let name_tok = self.bump();
        let name = self.text(name_tok.span).to_string();
        let bang = self.bump().span;
        let head = Span::new(start, bang.end as usize);
        if self.at(T::LBracket) {
            // `vec![a, b]` is a list literal.
            let list = self.parse_primary();
            let span = self.span_from(start);
            if name == "vec" {
                let d = self
                    .diag("E0008", "Glass has no macros: a list is just `[a, b]`", head)
                    .fix(Fix::certain("remove `vec!`", vec![Edit { span: head, replacement: String::new() }]));
                self.report(d);
                return list;
            }
            let d = self.diag("E0008", format!("Glass has no macros, and `{name}!` has no equivalent"), head);
            self.report(d);
            return self.mk_expr(ExprKind::Error, span);
        }
        let open = self.bump().span;
        let (args, args_span) = self.call_args(open);
        let span = self.span_from(start);
        let callee = |p: &mut Self, n: &str| {
            let id = Ident { name: n.to_string(), span: name_tok.span };
            p.mk_expr(ExprKind::Name(id), name_tok.span)
        };
        let texts: Vec<String> = args.iter().map(|a| self.text(a.value.span).to_string()).collect();
        let report = |p: &mut Self, msg: String, fix: Option<(String, bool)>| {
            let mut d = p.diag("E0008", msg, head);
            if let Some((text, certain)) = fix {
                let edit = vec![Edit { span, replacement: text.clone() }];
                d = d.fix(if certain { Fix::certain(format!("write `{text}`"), edit) } else { Fix::maybe(format!("write `{text}`"), edit) });
            }
            p.report(d);
        };
        match name.as_str() {
            // Same function, same arguments: drop the `!`.
            "dbg" | "panic" | "assert" | "todo" | "unimplemented" if !(name == "panic" && args.len() > 1) && !(name == "assert" && args.len() > 1) => {
                let target = if name == "unimplemented" { "todo" } else { name.as_str() };
                let d = self
                    .diag("E0008", format!("Glass has no macros: `{target}` is a function"), head)
                    .fix(Fix::certain(format!("write `{target}(...)`"), vec![Edit { span: head, replacement: target.to_string() }]));
                self.report(d);
                let c = callee(self, target);
                self.mk_expr(ExprKind::Call { callee: Box::new(c), args, args_span }, span)
            }
            "assert_eq" | "assert_ne" if args.len() >= 2 => {
                let op = if name == "assert_eq" { "==" } else { "!=" };
                let text = format!("assert({} {op} {})", texts[0], texts[1]);
                report(self, format!("Glass has no macros: write `assert(a {op} b)`, which shows both sides on failure"), Some((text, args.len() == 2)));
                self.mk_expr(ExprKind::Error, span)
            }
            "println" | "eprintln" | "print" | "eprint" | "format" | "panic" | "assert" => {
                let func = match name.as_str() {
                    "println" | "print" => Some("print"),
                    "eprintln" | "eprint" => Some("eprint"),
                    "panic" => Some("panic"),
                    "assert" => Some("assert"),
                    _ => None,
                };
                // `assert!(cond, "msg {}", x)`: Glass's assert shows the values itself.
                let (prefix, fmt_args, fmt_texts) = if name == "assert" { (Some(texts[0].clone()), &args[1..], &texts[1..]) } else { (None, &args[..], &texts[..]) };
                let string = match fmt_args.first() {
                    None => Some(("\"\"".to_string(), true)),
                    Some(a) => match &a.value.kind {
                        ExprKind::Str(_) => interpolate(&fmt_texts[0], &fmt_texts[1..]),
                        _ => None,
                    },
                };
                let fix = match (func, string, prefix) {
                    (_, _, Some(cond)) => Some((format!("assert({cond})"), false)),
                    (Some(f), Some((s, certain)), None) => Some((format!("{f}({s})"), certain && name != "print" && name != "eprint")),
                    (None, Some((s, certain)), None) => Some((s, certain)),
                    _ => None,
                };
                let what = match name.as_str() {
                    "format" => "Glass has no macros: strings interpolate, `\"n = ${n}\"`".to_string(),
                    "print" | "eprint" => format!("Glass has no macros: `{}` is a function, and it always ends the line", func.unwrap_or("print")),
                    _ => format!("Glass has no macros: `{}` is a function, and strings interpolate with `${{...}}`", func.unwrap_or("print")),
                };
                report(self, what, fix);
                self.mk_expr(ExprKind::Error, span)
            }
            _ => {
                let d = self.diag("E0008", format!("Glass has no macros, and `{name}!` has no equivalent"), head);
                self.report(d);
                self.mk_expr(ExprKind::Error, span)
            }
        }
    }
}

/// Rewrites a Rust format string (`"x = {} and {:?}"`, `{name}`, `{0}`, `{:.2}`) with
/// `args` interpolated as `${...}`. Returns the Glass string and whether the rewrite is
/// certain (every placeholder matched an argument and needed no type-dependent method).
fn interpolate(lit: &str, args: &[String]) -> Option<(String, bool)> {
    let body = lit.strip_prefix('"')?.strip_suffix('"')?;
    let mut out = String::from("\"");
    let mut certain = true;
    let mut next = 0usize;
    let mut used = vec![false; args.len()];
    let mut it = body.chars().peekable();
    while let Some(c) = it.next() {
        match c {
            '{' if it.peek() == Some(&'{') => {
                it.next();
                out.push('{');
            }
            '}' if it.peek() == Some(&'}') => {
                it.next();
                out.push('}');
            }
            '{' => {
                let mut inner = String::new();
                for d in it.by_ref() {
                    if d == '}' {
                        break;
                    }
                    inner.push(d);
                }
                let (head, spec) = match inner.split_once(':') {
                    Some((h, s)) => (h.to_string(), s.to_string()),
                    None => (inner.clone(), String::new()),
                };
                let target = if head.is_empty() {
                    let i = next;
                    next += 1;
                    used.get_mut(i).map(|u| *u = true);
                    args.get(i)?.clone()
                } else if let Ok(i) = head.parse::<usize>() {
                    used.get_mut(i).map(|u| *u = true);
                    args.get(i)?.clone()
                } else {
                    head
                };
                let spec = if spec == "?" || spec == "#?" { String::new() } else { spec };
                if spec.is_empty() {
                    out.push_str(&format!("${{{target}}}"));
                } else {
                    let path = if target.chars().all(|c| c.is_alphanumeric() || c == '_' || c == '.') { target.clone() } else { format!("({target})") };
                    let (expr, sure) = crate::interp::format_spec(&path, &spec)?;
                    certain &= sure;
                    out.push_str(&format!("${{{expr}}}"));
                }
            }
            c => out.push(c),
        }
    }
    out.push('"');
    if used.iter().any(|u| !u) {
        certain = false;
    }
    Some((out, certain))
}
