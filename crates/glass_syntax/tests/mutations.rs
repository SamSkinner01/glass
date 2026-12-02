//! The parser always terminates (PROMPT.md: recovery "synchronizes at `}`"; ADR-224: an
//! agent's loop must always end with a diagnostic). Every example program is damaged in
//! thousands of deterministic ways (a character deleted, or a stray delimiter, `$` or
//! keyword inserted) and each damaged copy must parse within a deadline.

use glass_diag::SourceFile;
use std::path::Path;
use std::sync::mpsc;
use std::sync::Arc;
use std::time::Duration;

const INSERTS: &[&str] = &["{", "}", "(", ")", "[", "]", "$", "\n", "loop {\n", "if P { x: 1 } {\n", " = ", ","];

fn parses_in_time(name: &str, text: String) -> Result<(), String> {
    let (tx, rx) = mpsc::channel();
    let label = name.to_string();
    std::thread::spawn(move || {
        let file = Arc::new(SourceFile::new(label, text));
        let _ = glass_syntax::parse_file(&file);
        let _ = glass_syntax::parse_snippet(&file);
        let _ = tx.send(());
    });
    rx.recv_timeout(Duration::from_secs(5)).map_err(|_| format!("{name}: the parser didn't finish"))
}

#[test]
fn damaged_examples_always_parse() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples");
    let mut files: Vec<_> = std::fs::read_dir(&dir).unwrap().map(|e| e.unwrap().path()).filter(|p| p.extension().is_some_and(|e| e == "gls")).collect();
    files.sort();
    assert!(files.len() >= 10);
    let mut hung = Vec::new();
    let mut cases = 0;
    for path in &files {
        let src = std::fs::read_to_string(path).unwrap();
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        let bounds: Vec<usize> = src.char_indices().map(|(i, _)| i).collect();
        for (k, &at) in bounds.iter().enumerate().step_by(41) {
            let next = bounds.get(k + 1).copied().unwrap_or(src.len());
            let mut deleted = src.clone();
            deleted.replace_range(at..next, "");
            let insert = INSERTS[k % INSERTS.len()];
            let mut inserted = src.clone();
            inserted.insert_str(at, insert);
            for (how, text) in [("delete", deleted), ("insert", inserted)] {
                cases += 1;
                if let Err(e) = parses_in_time(&format!("{name} ({how} at byte {at})"), text) {
                    hung.push(e);
                    if hung.len() >= 5 {
                        panic!("the parser hangs:\n{}", hung.join("\n"));
                    }
                }
            }
        }
    }
    assert!(hung.is_empty(), "the parser hangs on {} of {cases} damaged programs:\n{}", hung.len(), hung.join("\n"));
    assert!(cases > 1000, "only {cases} cases");
}
