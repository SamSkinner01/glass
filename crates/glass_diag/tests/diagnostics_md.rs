//! `docs/DIAGNOSTICS.md` is generated from the code registry (PROMPT.md §11).
//! Run `UPDATE_SNAPSHOTS=1 cargo test --offline -p glass_diag` after adding a code.

use std::path::Path;

fn render() -> String {
    let mut out = String::from(
        "# Glass diagnostics\n\n\
         Generated from `crates/glass_diag/src/codes.rs` by `cargo test -p glass_diag`; don't edit by hand.\n\
         Codes are stable forever and never reused. `glass explain CODE` prints the same text.\n\n\
         | Prefix | Meaning |\n|---|---|\n\
         | `E` | error: the program doesn't compile |\n\
         | `W` | warning (only holes, `dbg`, `_` on a local enum, and missing `///` on `pub` items) |\n\
         | `R` | runtime panic |\n\
         | `T` | test failure |\n\n",
    );
    let groups = [
        ("E00", "Syntax"), ("E01", "Names, modules and items"), ("E02", "Calls and arguments"),
        ("E03", "Types"), ("E04", "Patterns and match"), ("E05", "Mutation, places and unused values"),
        ("E06", "Effects"), ("E07", "Contracts and tests"), ("E08", "Concurrency"),
        ("E09", "Packages and capabilities"), ("W", "Warnings"), ("R", "Runtime"), ("T", "Test failures"),
    ];
    for (prefix, title) in groups {
        let codes: Vec<_> = glass_diag::CODES.iter().filter(|c| c.code.starts_with(prefix)).collect();
        if codes.is_empty() {
            continue;
        }
        out += &format!("## {title}\n\n");
        for c in codes {
            out += &format!("### {}: {}\n\n{}\n\n", c.code, c.title, c.explain.trim_end());
        }
    }
    out
}

#[test]
fn diagnostics_md_is_current() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/DIAGNOSTICS.md");
    let want = render();
    if std::env::var_os("UPDATE_SNAPSHOTS").is_some() {
        std::fs::write(&path, &want).unwrap();
        return;
    }
    let have = std::fs::read_to_string(&path).unwrap_or_default();
    assert!(have == want, "docs/DIAGNOSTICS.md is out of date: run UPDATE_SNAPSHOTS=1 cargo test --offline -p glass_diag");
}

#[test]
fn every_code_is_in_a_group() {
    for c in glass_diag::CODES {
        assert!(
            ["E00", "E01", "E02", "E03", "E04", "E05", "E06", "E07", "E08", "E09", "W", "R", "T"].iter().any(|p| c.code.starts_with(p)),
            "{} is outside every documented range",
            c.code
        );
    }
}
