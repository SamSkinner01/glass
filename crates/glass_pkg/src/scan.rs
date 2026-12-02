//! The effects a package's own code declares: the union of the `uses`
//! clauses of every named function and method in its `src/` tree.
//!
//! The checker guarantees that a body performs only the effects its
//! signature declares, and that a caller declares the effects of what it
//! calls (including other packages). So for a package that type-checks,
//! this union over-approximates everything its own code can do, and it's
//! what `glass add` proposes as the `effects` limit (ADR-085).
//!
//! Not counted, following ADR-087 and §4.7: `uses` inside function *types*
//! (a parameter's or field's `fn(...) -> T uses io`, or a returned function
//! type), because those effects come from functions the caller passes in;
//! test blocks, which don't declare effects; and `dbg`, which needs none.

use crate::effects::{Effect, EffectSet};
use glass_diag::{SourceFile, Span};
use glass_syntax::ast::{Item, ItemKind};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// One effect declared by one function.
#[derive(Clone, Debug)]
pub struct DeclaredEffect {
    pub effect: Effect,
    /// The function, as `name` or `Type.name` for a method.
    pub function: String,
    /// The source file (its name is the path relative to the package directory).
    pub file: Arc<SourceFile>,
    /// The effect name in the `uses` clause.
    pub span: Span,
}

impl DeclaredEffect {
    /// `src/client.gls:3`
    pub fn location(&self) -> String {
        format!("{}:{}", self.file.name, self.file.position(self.span.start).line)
    }
}

/// The result of [`scan_package_effects`].
#[derive(Clone, Debug, Default)]
pub struct EffectScan {
    /// The union of every declared effect.
    pub effects: EffectSet,
    /// Every declaration, in file order.
    pub declared: Vec<DeclaredEffect>,
    /// Files (relative to the package) that had syntax errors; their
    /// declarations were still collected where the parser recovered them.
    pub files_with_errors: Vec<String>,
}

impl EffectScan {
    /// The declarations of `effect`.
    pub fn sources(&self, effect: Effect) -> impl Iterator<Item = &DeclaredEffect> {
        self.declared.iter().filter(move |d| d.effect == effect)
    }
}

/// Every `.gls` file under `dir/src`, sorted, as (path relative to `dir`, full path).
pub fn source_files(dir: &Path) -> std::io::Result<Vec<(String, PathBuf)>> {
    let mut out = Vec::new();
    let src = dir.join("src");
    if src.is_dir() {
        walk(&src, "src", &mut out)?;
    }
    out.sort();
    Ok(out)
}

fn walk(dir: &Path, rel: &str, out: &mut Vec<(String, PathBuf)>) -> std::io::Result<()> {
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().to_string();
        let ft = entry.file_type()?;
        let r = format!("{rel}/{name}");
        if ft.is_dir() {
            walk(&entry.path(), &r, out)?;
        } else if ft.is_file() && name.ends_with(".gls") {
            out.push((r, entry.path()));
        }
    }
    Ok(())
}

/// Scans the package in `dir` (a directory with `glass.toml` and `src/`).
pub fn scan_package_effects(dir: &Path) -> std::io::Result<EffectScan> {
    let mut scan = EffectScan::default();
    for (rel, full) in source_files(dir)? {
        let text = std::fs::read_to_string(&full)?;
        let file = SourceFile::new(rel.clone(), text);
        let (ast, diags) = glass_syntax::parse_file(&file);
        if diags.iter().any(|d| d.is_error()) {
            scan.files_with_errors.push(rel.clone());
        }
        for item in &ast.items {
            collect(item, None, &file, &mut scan);
        }
    }
    Ok(scan)
}

fn collect(item: &Item, owner: Option<&str>, file: &Arc<SourceFile>, scan: &mut EffectScan) {
    match &item.kind {
        ItemKind::Fn(f) => {
            let name = match owner {
                Some(o) => format!("{o}.{}", f.name.name),
                None => f.name.name.clone(),
            };
            for u in &f.uses {
                // Unknown names are the checker's E0602; they declare nothing.
                if let Some(e) = Effect::from_name(&u.name) {
                    scan.effects.insert(e);
                    scan.declared.push(DeclaredEffect { effect: e, function: name.clone(), file: file.clone(), span: u.span });
                }
            }
        }
        ItemKind::Impl(i) => {
            let owner = glass_syntax::type_to_string(&i.target);
            for m in &i.members {
                collect(m, Some(&owner), file, scan);
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn collects_fn_and_method_uses_only() {
        let d = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(d.path().join("src/net")).unwrap();
        std::fs::write(
            d.path().join("src/net/client.gls"),
            r#"use std.http

/// Fetches a page.
pub fn get(url: String) -> Result[String, String] uses net {
    Err("x")
}

struct Hooks {
    on_event: fn(String) -> () uses io,
}

impl Hooks {
    fn stamp(self) -> Int uses clock, random {
        1
    }
}

fn apply(f: fn(Int) -> Int, x: Int) -> Int {
    f(x)
}

fn logged(h: fn(Int) -> Int) -> (fn(Int) -> Int uses fs) {
    h
}

test "anything" {
    assert(true)
}
"#,
        )
        .unwrap();
        let scan = scan_package_effects(d.path()).unwrap();
        assert_eq!(scan.effects.names(), vec!["net", "clock", "random"], "{:?}", scan.declared);
        let net = scan.sources(Effect::Net).next().unwrap();
        assert_eq!(net.function, "get");
        assert_eq!(net.location(), "src/net/client.gls:4");
        assert_eq!(scan.sources(Effect::Clock).next().unwrap().function, "Hooks.stamp");
        assert!(scan.files_with_errors.is_empty());
    }
}
