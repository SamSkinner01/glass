//! E0007: mistaken interpolation.
//!
//! `"{name}"`, `"{name.field}"` and `"$name"` are errors when `name` is a
//! binding in scope (PROMPT.md §4.1). Glass has no global variables, so
//! "binding in scope" is purely lexical: parameters, `self`, `let`/`var`
//! bindings earlier in an enclosing block, `for` and `match` bindings,
//! lambda parameters and property-test inputs. That makes this check exact
//! at the syntax level, so the parser runs it as part of `parse_file`.

use crate::ast::*;
use crate::visit::{self, pattern_bindings, Visitor};
use glass_diag::{Diagnostic, Fix, SourceFile};
use std::sync::Arc;

/// Reports every mistaken interpolation in `file`.
pub(crate) fn check(file: &File, src: &Arc<SourceFile>) -> Vec<Diagnostic> {
    let mut c = Scopes { scopes: Vec::new(), diags: Vec::new(), src };
    visit::walk_file(&mut c, file);
    c.diags
}

/// Builds the E0007 diagnostic for one suspect, with its fix.
pub fn mistaken_interpolation(src: &Arc<SourceFile>, s: &Suspect) -> Diagnostic {
    let found = src.slice(s.span).to_string();
    let root = s.path.split('.').next().unwrap_or("");
    let escape = if s.kind == SuspectKind::Brace {
        format!("to print the braces, escape the first one: `\\{found}`")
    } else {
        format!("to print the dollar sign, escape it: `\\{found}`")
    };
    if let Some(spec) = &s.spec {
        let d = Diagnostic::new("E0007", String::new())
            .at(src, s.span)
            .note(format!("`{root}` is a variable in scope, so this is almost certainly meant to interpolate"));
        return match format_spec(&s.path, spec) {
            Some((expr, certain)) => {
                let fixed = format!("${{{expr}}}");
                let mut d = d;
                d.message = format!("`{found}` prints literally; Glass has no format specs: write `{fixed}`");
                let d = d.note(escape);
                if certain {
                    d.fix(Fix::replace(format!("write `{fixed}`"), s.span, fixed))
                } else {
                    d.note("`to_fixed` is a Float method; for an Int, convert first with `.to_float()`")
                        .fix(Fix::maybe(format!("write `{fixed}`"), vec![glass_diag::Edit { span: s.span, replacement: fixed.clone() }]))
                }
            }
            None => {
                let fixed = format!("${{{}}}", s.path);
                let mut d = d;
                d.message = format!("`{found}` prints literally; Glass has no format specs");
                d.note("interpolate with `${...}` and format with methods: `x.to_fixed(2)`, `\"${n}\".pad_left(4)`")
                    .note(escape)
                    .fix(Fix::maybe(format!("write `{fixed}` and format it"), vec![glass_diag::Edit { span: s.span, replacement: fixed.clone() }]))
            }
        };
    }
    let fixed = format!("${{{}}}", s.path);
    Diagnostic::new("E0007", format!("`{found}` prints literally; interpolation in Glass is `{fixed}`"))
        .at(src, s.span)
        .note(format!("`{root}` is a variable in scope, so this is almost certainly meant to interpolate"))
        .note(escape)
        .fix(Fix::replace(format!("write `{fixed}`"), s.span, fixed))
}

/// Translates a Python/Rust/C# format spec applied to `path` into a Glass expression, and
/// whether that translation always type-checks (padding does; `to_fixed` needs a Float).
/// `None` for specs with no simple equivalent (signs, exponents, centering, grouping).
pub(crate) fn format_spec(path: &str, spec: &str) -> Option<(String, bool)> {
    let c: Vec<char> = spec.chars().collect();
    let mut i = 0;
    let (mut fill, mut align) = (' ', None);
    if c.len() >= 2 && matches!(c[1], '<' | '>' | '^') {
        (fill, align) = (c[0], Some(c[1]));
        i = 2;
    } else if !c.is_empty() && matches!(c[0], '<' | '>' | '^') {
        align = Some(c[0]);
        i = 1;
    }
    if i < c.len() && c[i] == '0' && align.is_none() {
        (fill, align) = ('0', Some('>'));
        i += 1;
    }
    let digits = |i: &mut usize| -> Option<usize> {
        let start = *i;
        while *i < c.len() && c[*i].is_ascii_digit() {
            *i += 1;
        }
        c[start..*i].iter().collect::<String>().parse().ok()
    };
    let width = digits(&mut i);
    let mut precision = None;
    if i < c.len() && c[i] == '.' {
        i += 1;
        precision = Some(digits(&mut i)?);
    }
    match &c[i..] {
        [] | ['d'] | ['s'] | ['?'] => {}
        ['f'] | ['F'] if precision.is_some() => {}
        // C#: `{x:F2}`, `{x:N2}`.
        ['F' | 'N', rest @ ..] if !rest.is_empty() && rest.iter().all(|d| d.is_ascii_digit()) && precision.is_none() && width.is_none() => {
            precision = rest.iter().collect::<String>().parse().ok();
        }
        _ => return None,
    }
    if align == Some('^') {
        return None;
    }
    let mut expr = match precision {
        Some(p) => format!("{path}.to_fixed({p})"),
        None if width.is_some() => format!("\"${{{path}}}\""),
        None => path.to_string(),
    };
    if let Some(w) = width {
        let method = if align == Some('<') { "pad_right" } else { "pad_left" };
        let fill = if fill == ' ' { String::new() } else { format!(", fill: '{fill}'") };
        expr = format!("{expr}.{method}({w}{fill})");
    }
    Some((expr, precision.is_none()))
}

struct Scopes<'a> {
    scopes: Vec<Vec<String>>,
    diags: Vec<Diagnostic>,
    src: &'a Arc<SourceFile>,
}

impl Scopes<'_> {
    fn bound(&self, name: &str) -> bool {
        self.scopes.iter().rev().any(|s| s.iter().any(|n| n == name))
    }

    fn bind(&mut self, name: &str) {
        if let Some(s) = self.scopes.last_mut() {
            s.push(name.to_string());
        }
    }

    fn bind_pat(&mut self, pat: &Pat) {
        for id in pattern_bindings(pat) {
            let n = id.name.clone();
            self.bind(&n);
        }
    }
}

impl Visitor for Scopes<'_> {
    fn visit_item(&mut self, item: &Item) {
        match &item.kind {
            ItemKind::Fn(f) => {
                self.scopes.push(Vec::new());
                if f.self_param.is_some() {
                    self.bind("self");
                }
                for p in &f.params {
                    self.bind(&p.name.name);
                }
                visit::walk_item(self, item);
                self.scopes.pop();
            }
            ItemKind::Test(t) => {
                self.scopes.push(Vec::new());
                for i in &t.inputs {
                    self.bind(&i.name.name);
                }
                visit::walk_item(self, item);
                self.scopes.pop();
            }
            ItemKind::Struct(s) => {
                self.scopes.push(s.fields.iter().map(|f| f.name.name.clone()).collect());
                visit::walk_item(self, item);
                self.scopes.pop();
            }
            _ => visit::walk_item(self, item),
        }
    }

    fn visit_block(&mut self, block: &Block) {
        self.scopes.push(Vec::new());
        for s in &block.stmts {
            match &s.kind {
                StmtKind::Let { pat, value, .. } => {
                    self.visit_expr(value);
                    self.bind_pat(pat);
                }
                _ => self.visit_stmt(s),
            }
        }
        self.scopes.pop();
    }

    fn visit_expr(&mut self, expr: &Expr) {
        match &expr.kind {
            ExprKind::Str(s) => {
                for sus in &s.suspects {
                    let root = sus.path.split('.').next().unwrap_or("");
                    if self.bound(root) {
                        let d = mistaken_interpolation(self.src, sus);
                        self.diags.push(d);
                    }
                }
                visit::walk_str(self, s);
            }
            ExprKind::Lambda { params, body } => {
                self.scopes.push(params.iter().map(|p| p.name.name.clone()).collect());
                self.visit_expr(body);
                self.scopes.pop();
            }
            ExprKind::For { pat, iter, body } => {
                self.visit_expr(iter);
                self.scopes.push(Vec::new());
                self.bind_pat(pat);
                self.visit_block(body);
                self.scopes.pop();
            }
            ExprKind::Match { scrutinee, arms, .. } => {
                self.visit_expr(scrutinee);
                for a in arms {
                    self.scopes.push(Vec::new());
                    self.bind_pat(&a.pat);
                    if let Some(g) = &a.guard {
                        self.visit_expr(g);
                    }
                    self.visit_expr(&a.body);
                    self.scopes.pop();
                }
            }
            _ => visit::walk_expr(self, expr),
        }
    }
}
