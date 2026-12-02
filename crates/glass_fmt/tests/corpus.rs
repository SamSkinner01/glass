//! Phase 1 acceptance (b) and (c) on the corpus: every doc snippet and
//! every program in `examples/`.
//! (b) formatting is idempotent: fmt(fmt(x)) == fmt(x).
//! (c) parse(fmt(x)) == parse(x), ignoring spans and ids, with the same comments.

use glass_diag::SourceFile;
use glass_fmt::{format_mode, FormatError};
use glass_syntax::ast::ParseMode;
use std::path::{Path, PathBuf};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").canonicalize().unwrap()
}

/// (name, text, mode) for every corpus entry.
fn corpus() -> Vec<(String, String, ParseMode)> {
    let root = root();
    let mut out = Vec::new();
    let mut md = vec![root.join("PROMPT.md")];
    fn walk(dir: &Path, ext: &str, out: &mut Vec<PathBuf>) {
        let Ok(rd) = std::fs::read_dir(dir) else { return };
        let mut v: Vec<_> = rd.flatten().map(|e| e.path()).collect();
        v.sort();
        for p in v {
            if p.is_dir() {
                walk(&p, ext, out);
            } else if p.extension().is_some_and(|e| e == ext) {
                out.push(p);
            }
        }
    }
    walk(&root.join("docs"), "md", &mut md);
    for f in md.iter().filter(|p| p.exists()) {
        let text = std::fs::read_to_string(f).unwrap();
        let rel = f.strip_prefix(&root).unwrap().display().to_string();
        for b in glass_syntax::doc_blocks::extract(&text) {
            let mode = if b.is_outline() { ParseMode::Outline } else { ParseMode::Snippet };
            out.push((format!("{rel}:{}", b.line), b.code, mode));
        }
    }
    let mut gls = Vec::new();
    walk(&root.join("examples"), "gls", &mut gls);
    for f in gls {
        let rel = f.strip_prefix(&root).unwrap().display().to_string();
        out.push((rel, std::fs::read_to_string(&f).unwrap(), ParseMode::Normal));
    }
    out
}

#[test]
fn fmt_is_idempotent_and_preserves_syntax() {
    let mut failures = Vec::new();
    let mut formatted = 0;
    for (name, text, mode) in corpus() {
        let file = SourceFile::new(name.clone(), text.clone());
        let once = match format_mode(&file, mode) {
            Ok(s) => s,
            // Blocks that don't parse are covered (and skip-listed) by the
            // glass_syntax doc-snippet test.
            Err(FormatError::Syntax(_)) => continue,
            Err(e) => {
                failures.push(format!("{name}: {e}"));
                continue;
            }
        };
        formatted += 1;
        // (c): the formatter verifies this itself; check it independently too.
        let (a, _) = glass_syntax::parse(&file, mode);
        let (b, _) = glass_syntax::parse(&SourceFile::new(name.clone(), once.clone()), mode);
        if glass_syntax::dump_without_spans(&a) != glass_syntax::dump_without_spans(&b) {
            failures.push(format!("{name}: parse(fmt(x)) != parse(x)"));
        }
        let ca: Vec<_> = a.comments.iter().map(|c| c.text.clone()).collect();
        let cb: Vec<_> = b.comments.iter().map(|c| c.text.clone()).collect();
        if ca != cb {
            failures.push(format!("{name}: comments changed"));
        }
        // (b): idempotence.
        let twice = format_mode(&SourceFile::new(name.clone(), once.clone()), mode).expect("formatted output formats");
        if twice != once {
            failures.push(format!("{name}: not idempotent\n--- once ---\n{once}\n--- twice ---\n{twice}"));
        }
    }
    assert!(formatted > 50, "corpus too small: {formatted}");
    assert!(failures.is_empty(), "{} failure(s):\n{}", failures.len(), failures.join("\n\n"));
}

#[test]
fn examples_are_already_formatted() {
    // The checked-in examples are canonical, so `glass fmt --check` passes on them.
    for (name, text, mode) in corpus().into_iter().filter(|(_, _, m)| *m == ParseMode::Normal) {
        let out = format_mode(&SourceFile::new(name.clone(), text.clone()), mode).unwrap();
        assert_eq!(out, text, "{name} is not formatted");
    }
}
