//! Phase 1 acceptance (a): every ```glass and ```glass-outline block in
//! `docs/**/*.md` and `PROMPT.md` parses (PROMPT.md §9.2 engineering rules).
//!
//! - A snippet's items stay top-level; its other statements are wrapped in a
//!   synthetic function (`parse_snippet`).
//! - Lines marked `// error` are meant to fail type-checking only, so they
//!   must still parse.
//! - `glass-outline` blocks parse in declaration-only mode.

use glass_diag::{render_human, SourceFile};
use glass_syntax::doc_blocks::{extract, DocBlock};
use std::path::{Path, PathBuf};

/// Blocks that are known not to parse because the doc itself is wrong.
/// Each entry: (file suffix, a line that identifies the block, reason).
const SKIP: &[(&str, &str, &str)] = &[];

pub fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").canonicalize().unwrap()
}

fn markdown_files(root: &Path) -> Vec<PathBuf> {
    let mut out = vec![root.join("PROMPT.md")];
    fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
        let Ok(rd) = std::fs::read_dir(dir) else { return };
        let mut entries: Vec<_> = rd.flatten().map(|e| e.path()).collect();
        entries.sort();
        for p in entries {
            if p.is_dir() {
                walk(&p, out);
            } else if p.extension().is_some_and(|e| e == "md") {
                out.push(p);
            }
        }
    }
    walk(&root.join("docs"), &mut out);
    out.retain(|p| p.exists());
    out
}

fn skip_reason(file: &Path, block: &DocBlock) -> Option<&'static str> {
    SKIP.iter().find(|(f, needle, _)| file.ends_with(f) && block.code.contains(needle)).map(|(_, _, r)| *r)
}

#[test]
fn every_doc_block_parses() {
    let root = workspace_root();
    let mut failures = Vec::new();
    let mut parsed = 0;
    let mut skipped = Vec::new();
    for md in markdown_files(&root) {
        let text = std::fs::read_to_string(&md).unwrap();
        let rel = md.strip_prefix(&root).unwrap().display().to_string();
        for block in extract(&text) {
            let file = SourceFile::new(format!("{rel}:{}", block.line), block.code.clone());
            let (_, diags) = if block.is_outline() { glass_syntax::parse_outline(&file) } else { glass_syntax::parse_snippet(&file) };
            if let Some(reason) = skip_reason(&md, &block) {
                if diags.is_empty() {
                    failures.push(format!("{rel}:{} parses now: remove its SKIP entry ({reason})", block.line));
                }
                skipped.push(format!("{rel}:{}: {reason}", block.line));
                continue;
            }
            parsed += 1;
            if !diags.is_empty() {
                let rendered: Vec<String> = diags.iter().map(|d| render_human(d, false)).collect();
                failures.push(format!("{rel}:{} ({}):\n{}", block.line, block.tag, rendered.join("\n")));
            }
        }
    }
    for s in &skipped {
        eprintln!("skipped {s}");
    }
    assert!(parsed > 50, "expected many doc blocks, found {parsed}");
    assert!(failures.is_empty(), "{} doc block(s) failed to parse:\n\n{}", failures.len(), failures.join("\n\n"));
}
