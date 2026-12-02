//! Phase 2 measurement: how many ```glass blocks in `PROMPT.md` and
//! `docs/**/*.md` type-check (PROMPT.md §9.2).
//!
//! A block passes when it has no errors, or, if it marks lines with
//! `// error`, when every error is on a marked line and every marked line
//! has one. Loose statements form a synthetic function that may use any
//! effect (`glass_check::check_snippet`). Snippets often use names defined
//! in other snippets, so not every block can pass; the test prints each
//! failure and fails only if the pass count drops below `MIN_PASSING`.
//!
//! **Shown output.** A block followed, after nothing but blank lines, by an
//! untagged fenced block that starts with `error[` or `warning[` is a
//! complete file whose `glass check` output the docs show. It is checked as
//! `src/main.gls` and passes only if the human-readable diagnostics match
//! that block character for character; a mismatch fails the test outright,
//! so the docs never drift from what the checker prints.
//!
//! `GLASS_SNIPPET_REPORT=1` prints every failing block's diagnostics.

use glass_check::{check_snippet, check_source, CheckOptions};
use glass_diag::{render_human, Severity};
use glass_syntax::doc_blocks::extract;
use std::path::{Path, PathBuf};

/// Update when the checker or the docs improve.
const MIN_PASSING: usize = 74;

fn workspace_root() -> PathBuf {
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

/// The output block shown right after the glass block that starts at
/// (1-based) `first_line`, if there is one.
fn shown_output(markdown: &str, first_line: usize, code: &str) -> Option<String> {
    let lines: Vec<&str> = markdown.lines().collect();
    // The closing fence is the line after the code (0-based index).
    let mut i = first_line - 1 + code.lines().count() + 1;
    while i < lines.len() && lines[i].trim().is_empty() {
        i += 1;
    }
    if lines.get(i)?.trim() != "```" {
        return None;
    }
    let body: Vec<&str> = lines[i + 1..].iter().take_while(|l| l.trim() != "```").copied().collect();
    let first = body.first()?;
    (first.starts_with("error[") || first.starts_with("warning[")).then(|| body.join("\n"))
}

/// What `glass check src/main.gls` prints for `code`, without the summary line.
fn rendered(code: &str) -> String {
    let c = check_source("src/main.gls", code, CheckOptions::default());
    c.diagnostics.iter().map(|d| render_human(d, false).trim_end().to_string()).collect::<Vec<_>>().join("\n\n")
}

#[test]
fn doc_snippets_type_check() {
    let root = workspace_root();
    let verbose = std::env::var_os("GLASS_SNIPPET_REPORT").is_some();
    let (mut total, mut passed) = (0, 0);
    let mut failures = Vec::new();
    let mut mismatches = Vec::new();
    for md in markdown_files(&root) {
        let text = std::fs::read_to_string(&md).unwrap();
        let rel = md.strip_prefix(&root).unwrap().display().to_string();
        for block in extract(&text) {
            if block.is_outline() {
                continue;
            }
            total += 1;
            let name = format!("{rel}:{}", block.line);
            if let Some(shown) = shown_output(&text, block.line, &block.code) {
                let actual = rendered(&block.code);
                if actual.trim_end() == shown.trim_end() {
                    passed += 1;
                } else {
                    mismatches.push(format!("{name}: the docs show\n{shown}\n\nbut `glass check` prints\n{actual}\n"));
                }
                continue;
            }
            let c = check_snippet(&name, &block.code, CheckOptions::default());
            let marked: Vec<u32> =
                block.code.lines().enumerate().filter(|(_, l)| l.contains("// error")).map(|(i, _)| i as u32 + 1).collect();
            let errors: Vec<_> = c.diagnostics.iter().filter(|d| d.severity == Severity::Error).collect();
            let lines: Vec<u32> = errors.iter().map(|d| d.file.as_ref().map(|f| f.position(d.span.start).line).unwrap_or(0)).collect();
            let ok = if marked.is_empty() {
                errors.is_empty()
            } else {
                lines.iter().all(|l| marked.contains(l)) && marked.iter().all(|m| lines.contains(m))
            };
            if ok {
                passed += 1;
            } else {
                let codes: Vec<&str> = errors.iter().map(|d| d.code).collect();
                failures.push(format!("{name}: {}", codes.join(" ")));
                if verbose {
                    for d in &errors {
                        eprintln!("{}", render_human(d, false));
                    }
                }
            }
        }
    }
    for f in &failures {
        eprintln!("FAIL {f}");
    }
    eprintln!("doc snippets: {passed} of {total} type-check");
    assert!(mismatches.is_empty(), "shown output is out of date:\n{}", mismatches.join("\n"));
    assert!(passed >= MIN_PASSING, "only {passed} of {total} doc snippets type-check (minimum {MIN_PASSING})");
}
