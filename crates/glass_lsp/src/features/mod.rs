//! The LSP features. Each takes a project that is up to date with the
//! editor's text and answers in LSP JSON.

pub mod actions;
pub mod completion;
pub mod diagnostics;
pub mod format;
pub mod hover;
pub mod inlay;
pub mod lens;
pub mod navigation;
pub mod rename;
pub mod semantic;
pub mod signature;
pub mod symbols;

use crate::analysis::Project;
use crate::text::{read_pos, LineIndex};
use glass_check::{ItemId, ModId, Program};
use glass_diag::Span;
use serde_json::{json, Value};

/// One file of a project, as a request sees it.
pub struct Doc<'a> {
    pub p: &'a Project,
    pub idx: usize,
    pub text: &'a str,
    pub lines: &'a LineIndex,
}

impl<'a> Doc<'a> {
    pub fn new(p: &'a Project, idx: usize) -> Doc<'a> {
        Doc { p, idx, text: &p.source(idx).text, lines: &p.files[idx].lines }
    }
    pub fn prog(&self) -> &'a Program {
        self.p.program()
    }
    pub fn mid(&self) -> ModId {
        self.p.files[self.idx].mod_id
    }
    pub fn uri(&self) -> &'a str {
        &self.p.files[self.idx].meta.uri
    }
    pub fn range(&self, s: Span) -> Value {
        self.lines.range(self.text, s.start as usize, s.end as usize)
    }
    /// The byte offset of an LSP position.
    pub fn offset(&self, pos: &Value) -> Option<u32> {
        let (l, c) = read_pos(pos)?;
        Some(self.lines.offset(self.text, l, c) as u32)
    }
    pub fn slice(&self, s: Span) -> &'a str {
        let e = (s.end as usize).min(self.text.len());
        &self.text[(s.start as usize).min(e)..e]
    }
}

/// An LSP `Location` for a span in any file of the project.
pub fn location(p: &Project, file: usize, span: Span) -> Value {
    let f = &p.files[file];
    let text = &p.source(file).text;
    json!({ "uri": f.meta.uri, "range": f.lines.range(text, span.start as usize, span.end as usize) })
}

/// The file index of a module, if it is one of the project's files.
pub fn file_of(p: &Project, m: ModId) -> Option<usize> {
    p.files.iter().position(|f| f.mod_id == m)
}

/// An item's declaration as `glass outline` prints it: the text up to the
/// body, without `pub` and the doc comment, re-indented.
pub fn outline_text(prog: &Program, id: ItemId) -> String {
    let item = prog.item(id);
    let m = prog.module(item.module);
    match prog.item_ast(id) {
        Some(node) => outline_of(&m.file, node),
        None => prog.fn_signature(id),
    }
}

/// [`outline_text`] for an item of the document.
pub fn outline_text_of(d: &Doc, node: &glass_syntax::ast::Item) -> String {
    outline_of(d.p.source(d.idx), node)
}

fn outline_of(file: &glass_diag::SourceFile, node: &glass_syntax::ast::Item) -> String {
    let end = match &node.kind {
        glass_syntax::ast::ItemKind::Fn(f) => f.body.as_ref().map(|b| b.span.start).unwrap_or(node.span.end),
        glass_syntax::ast::ItemKind::Test(t) => t.body.span.start,
        _ => node.span.end,
    };
    let text = file.slice(Span { start: node.span.start, end: end.max(node.span.start) });
    let text = text.strip_prefix("pub").map(|t| t.trim_start()).unwrap_or(text).trim_end();
    // Continuation lines keep their indentation relative to the item.
    let line_start = file.text[..node.span.start as usize].rfind('\n').map(|i| i + 1).unwrap_or(0);
    let indent = node.span.start as usize - line_start;
    let mut out = String::new();
    for (i, l) in text.lines().enumerate() {
        if i > 0 {
            out.push('\n');
            let strip = l.len() - l.trim_start().len();
            out.push_str(&l[strip.min(indent)..]);
        } else {
            out.push_str(l);
        }
    }
    out
}

/// Markdown for a code block.
pub fn code_block(s: &str) -> String {
    format!("```glass\n{s}\n```")
}
