//! `glass find NAME`: where a name is defined and used, from the checker's
//! resolutions (so `area` finds calls of the function `area`, not every
//! word "area").
//!
//! NAME is an item name (`area`), a qualified name (`shapes.area`,
//! `Point.distance`), a variant (`Shape.Circle`) or a field (`Point.x`).

use crate::output::RefTarget;
use crate::program::*;
use crate::Checked;
use glass_diag::{SourceFile, Span};
use serde_json::{json, Value};
use std::sync::Arc;

/// One place a name occurs.
#[derive(Clone, Debug)]
pub struct Occurrence {
    /// `definition`, `use` or `import`.
    pub role: &'static str,
    /// What was found: `fn shapes.area`, `variant Shape.Circle`, ...
    pub what: String,
    pub file: Arc<SourceFile>,
    pub span: Span,
}

impl Occurrence {
    pub fn to_json(&self) -> Value {
        let p = self.file.position(self.span.start);
        json!({
            "role": self.role,
            "what": self.what,
            "file": self.file.name,
            "line": p.line,
            "col": p.col,
            "text": self.file.line_text(p.line).trim(),
        })
    }

    pub fn to_text(&self) -> String {
        let p = self.file.position(self.span.start);
        format!("{}:{}:{}: {} {}: {}", self.file.name, p.line, p.col, self.role, self.what, self.file.line_text(p.line).trim())
    }
}

/// The targets NAME denotes.
fn targets(c: &Checked, name: &str) -> Vec<(RefTarget, String)> {
    let prog = &c.program;
    let mut out = Vec::new();
    let segs: Vec<&str> = name.split('.').collect();
    for item in &prog.items[prog.std_items..] {
        if matches!(item.kind, ItemKind::Test(_)) {
            continue;
        }
        let owner_name = item.as_fn().and_then(|f| f.owner).or(match &item.kind {
            ItemKind::Const(cd) => cd.owner,
            _ => None,
        });
        let short = match owner_name {
            Some(Owner::Adt(t)) => format!("{}.{}", prog.item(t).name, item.name),
            _ => item.name.clone(),
        };
        if item.name == name || item.qualified == name || short == name {
            out.push((RefTarget::Item(item.id), format!("{} {}", item.kind_name(), item.qualified)));
        }
        if segs.len() == 2 && item.name == segs[0] {
            if let Some(e) = prog.enum_def(item.id) {
                if let Some(vi) = e.variants.iter().position(|v| v.name == segs[1]) {
                    out.push((RefTarget::Variant(item.id, vi as u32), format!("variant {}.{}", item.qualified, segs[1])));
                }
            }
            if let Some(s) = prog.struct_def(item.id) {
                if let Some(fi) = s.fields.iter().position(|f| f.name == segs[1]) {
                    out.push((RefTarget::Field(item.id, fi as u32), format!("field {}.{}", item.qualified, segs[1])));
                }
            }
        }
    }
    out
}

fn def_span(prog: &Program, t: RefTarget) -> (ModId, Span) {
    match t {
        RefTarget::Item(id) => (prog.item(id).module, prog.item(id).name_span),
        RefTarget::Variant(id, vi) => {
            let span = prog.enum_def(id).and_then(|e| e.variants.get(vi as usize)).map(|v| v.span).unwrap_or_default();
            (prog.item(id).module, span)
        }
        RefTarget::Field(id, fi) => {
            let span = prog.struct_def(id).and_then(|s| s.fields.get(fi as usize)).map(|f| f.span).unwrap_or_default();
            (prog.item(id).module, span)
        }
        RefTarget::Param(id, pi) => {
            let span = prog.fn_sig(id).and_then(|f| f.params.get(pi as usize)).map(|p| p.span).unwrap_or_default();
            (prog.item(id).module, span)
        }
    }
}

/// Every definition, import and use of NAME in the checked package.
pub fn find(c: &Checked, name: &str) -> Vec<Occurrence> {
    let prog = &c.program;
    let mut out = Vec::new();
    for (t, what) in targets(c, name) {
        let (m, span) = def_span(prog, t);
        let module = prog.module(m);
        if !module.report {
            continue;
        }
        out.push(Occurrence { role: "definition", what: what.clone(), file: module.file.clone(), span });
        if let RefTarget::Item(id) = t {
            for m in &prog.modules {
                if !m.report {
                    continue;
                }
                for imp in &m.imports {
                    if imp.target == ScopeEntry::Item(id) {
                        out.push(Occurrence { role: "import", what: what.clone(), file: m.file.clone(), span: imp.span });
                    }
                }
            }
        }
        let mut uses: Vec<(ModId, Span)> = Vec::new();
        for b in c.bodies.values() {
            let Some(bm) = b.module else { continue };
            for (rt, span) in &b.refs {
                if *rt == t {
                    uses.push((bm, *span));
                }
            }
        }
        uses.sort_by_key(|(m, s)| (*m, s.start));
        uses.dedup();
        for (m, span) in uses {
            let module = prog.module(m);
            if module.report {
                out.push(Occurrence { role: "use", what: what.clone(), file: module.file.clone(), span });
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use crate::{check_source, CheckOptions};

    #[test]
    fn payload_names_are_not_variant_uses() {
        let src = "enum Shape {\n    Circle(radius: Float),\n    Empty,\n}\n\nfn area(s: Shape) -> Float {\n    match s {\n        Shape.Circle(radius) => radius * radius,\n        Shape.Empty => 0.0,\n    }\n}\n";
        let c = check_source("main.gls", src, CheckOptions::default());
        let found: Vec<String> = super::find(&c, "Shape.Circle").iter().map(|o| o.to_text()).collect();
        // The definition plus one use at line 8, column 15: not a second use at `radius` (column 22).
        assert_eq!(found.len(), 2, "{found:#?}");
        assert!(found[1].contains(":8:15: use variant"), "{found:#?}");
    }
}
