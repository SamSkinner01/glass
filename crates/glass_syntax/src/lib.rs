//! Glass syntax: lexer, parser with error recovery, and the syntax tree.
//!
//! Entry points:
//! - [`parse_file`] for `.gls` source files,
//! - [`parse_outline`] for declaration-only text (`glass outline` output and
//!   ```` ```glass-outline ```` blocks),
//! - [`parse_snippet`] for documentation snippets mixing items and statements.
//!
//! Each returns the syntax tree (always, even for broken input) and every
//! syntax diagnostic, in source order. See [`ast`] for how the tree fits
//! together and `grammar/glass.ebnf` for the grammar this parser implements.

pub mod ast;
pub mod doc_blocks;
mod interp;
pub mod lexer;
mod parser;
pub mod token;
pub mod visit;

pub use interp::mistaken_interpolation;
pub use parser::type_to_string;

use ast::{File, ParseMode};
use glass_diag::{Diagnostic, SourceFile, Span};
use std::sync::Arc;

/// Parses a source file.
pub fn parse_file(file: &Arc<SourceFile>) -> (File, Vec<Diagnostic>) {
    parse(file, ParseMode::Normal)
}

/// Parses declaration-only text: functions without bodies, constants without
/// values, and `impl` blocks of such functions.
pub fn parse_outline(file: &Arc<SourceFile>) -> (File, Vec<Diagnostic>) {
    parse(file, ParseMode::Outline)
}

/// Parses a documentation snippet. Items stay top-level; the remaining
/// statements go into one synthetic function named `__snippet__`
/// (see [`ast::FnDecl::synthetic`]), placed after the other items.
pub fn parse_snippet(file: &Arc<SourceFile>) -> (File, Vec<Diagnostic>) {
    parse(file, ParseMode::Snippet)
}

/// Parses `file` in the given mode.
pub fn parse(file: &Arc<SourceFile>, mode: ParseMode) -> (File, Vec<Diagnostic>) {
    let lexed = lexer::lex(file);
    let (items, expr_count, pat_count, pdiags) = parser::parse_tokens(file, lexed.tokens, &lexed.comments, mode);
    let mut diags = lexed.diags;
    diags.extend(pdiags);
    let mut syntax_errors: Vec<Span> = diags.iter().filter(|d| d.is_error()).map(|d| d.span).collect();
    syntax_errors.sort_by_key(|s| s.start);
    let ast = File { items, comments: lexed.comments, expr_count, pat_count, span: Span::new(0, file.text.len()), mode, syntax_errors };
    diags.extend(interp::check(&ast, file));
    diags.sort_by_key(|d| d.span.start);
    (ast, diags)
}

/// A structural dump of the tree with spans and ids removed: two files
/// with the same dump have the same syntax. Used to check that formatting
/// doesn't change meaning.
pub fn dump_without_spans(file: &File) -> String {
    strip_positions(&format!("{:?}", file.items))
}

fn strip_positions(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    const PATTERNS: [&str; 3] = ["Span { start: ", "ExprId(", "PatId("];
    loop {
        let next = PATTERNS.iter().filter_map(|p| rest.find(p).map(|i| (i, *p))).min_by_key(|(i, _)| *i);
        let Some((i, pat)) = next else {
            out.push_str(rest);
            return out;
        };
        out.push_str(&rest[..i]);
        let after = &rest[i..];
        let end = if pat.starts_with("Span") { after.find('}').map(|j| j + 1) } else { after.find(')').map(|j| j + 1) };
        match end {
            Some(j) => {
                out.push_str(&pat[..pat.find([' ', '(']).unwrap_or(pat.len())]);
                rest = &after[j..];
            }
            None => {
                out.push_str(after);
                return out;
            }
        }
    }
}
