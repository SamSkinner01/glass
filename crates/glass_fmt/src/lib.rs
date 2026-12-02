//! The canonical Glass formatter (`glass fmt`).
//!
//! Formatting is a pure function of the syntax tree plus comments: 4-space
//! indentation, a 100-column target, trailing commas in multi-line lists,
//! one statement per line (a stray `;` disappears), at most one blank line
//! in a row. Comments are kept: own-line comments before items, statements,
//! fields, arms and list elements stay in front of them, and end-of-line
//! comments stay at the end of their line. A statement or item with a
//! comment somewhere the formatter has no place for is copied verbatim
//! (re-indented), so comments are never moved or lost.
//!
//! Every result is checked by parsing it again: the syntax tree (ignoring
//! positions) and the comments must be unchanged, or formatting fails with
//! [`FormatError::Internal`] and the caller keeps the original text.

mod doc;
mod print;

use glass_diag::{Diagnostic, SourceFile};
use glass_syntax::ast::ParseMode;
use std::sync::Arc;

/// The line width the formatter aims for.
pub const WIDTH: usize = 100;

/// Why a file couldn't be formatted.
#[derive(Debug)]
pub enum FormatError {
    /// The file has syntax errors; they are returned as diagnostics.
    Syntax(Vec<Diagnostic>),
    /// The formatter would have changed the program's meaning or dropped a
    /// comment. This is a formatter bug; the message says what differed.
    Internal(String),
}

impl std::fmt::Display for FormatError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            FormatError::Syntax(d) => write!(f, "{} syntax error(s)", d.iter().filter(|d| d.is_error()).count()),
            FormatError::Internal(m) => write!(f, "internal formatter error: {m}"),
        }
    }
}

/// Formats a source file.
pub fn format_source(file: &Arc<SourceFile>) -> Result<String, FormatError> {
    format_mode(file, ParseMode::Normal)
}

/// Formats text parsed in the given mode (snippets and outlines too).
pub fn format_mode(file: &Arc<SourceFile>, mode: ParseMode) -> Result<String, FormatError> {
    let (ast, diags) = glass_syntax::parse(file, mode);
    if diags.iter().any(|d| d.is_error()) {
        return Err(FormatError::Syntax(diags));
    }
    let out = print::format_file(&ast, &file.text);
    // Verify: same tree, same comments.
    let again = SourceFile::new(file.name.clone(), out.clone());
    let (ast2, diags2) = glass_syntax::parse(&again, mode);
    if let Some(d) = diags2.iter().find(|d| d.is_error()) {
        return Err(FormatError::Internal(format!("output doesn't parse: {} at {:?}\n{}", d.message, again.position(d.span.start), out)));
    }
    if glass_syntax::dump_without_spans(&ast) != glass_syntax::dump_without_spans(&ast2) {
        return Err(FormatError::Internal(format!("output parses to a different tree:\n{out}")));
    }
    let c1: Vec<&str> = ast.comments.iter().map(|c| c.text.trim_end()).collect();
    let c2: Vec<&str> = ast2.comments.iter().map(|c| c.text.trim_end()).collect();
    if c1 != c2 {
        return Err(FormatError::Internal("comments changed".to_string()));
    }
    Ok(out)
}
