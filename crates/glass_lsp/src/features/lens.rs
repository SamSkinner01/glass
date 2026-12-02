//! Code lens: "Run test" above each `test` block. The command is
//! `glass.runTest` with `(uri, name)`; the VS Code extension runs it as
//! `glass test FILE --filter NAME` on the VM.

use super::Doc;
use glass_diag::Span;
use glass_syntax::ast;
use serde_json::{json, Value};

/// The client command the lens runs (registered by `editors/vscode`).
pub const RUN_TEST: &str = "glass.runTest";

pub fn code_lenses(d: &Doc) -> Value {
    let ast = d.p.ast(d.idx);
    let mut out = Vec::new();
    for item in &ast.items {
        if let ast::ItemKind::Test(t) = &item.kind {
            let at = Span::empty(item.span.start as usize);
            out.push(json!({
                "range": d.range(at),
                "command": {
                    "title": "▶ Run test",
                    "command": RUN_TEST,
                    "arguments": [d.uri(), t.name],
                },
            }));
        }
    }
    Value::Array(out)
}
