//! `glass.toml` diagnostics: one snapshot per mistake, showing the JSON a
//! tool sees, the human rendering, and the file after the certain fixes.
//!
//! Snapshots live in `tests/snapshots/`. Regenerate them with
//! `UPDATE_SNAPSHOTS=1 cargo test --offline -p glass_pkg`.

use glass_diag::{apply_certain_fixes, render_human, render_json_value, SourceFile};
use glass_pkg::Manifest;
use std::path::Path;

fn snapshot(name: &str, actual: &str) {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/snapshots").join(format!("{name}.snap"));
    if std::env::var_os("UPDATE_SNAPSHOTS").is_some() {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, actual).unwrap();
        return;
    }
    let expected = std::fs::read_to_string(&path)
        .unwrap_or_else(|_| panic!("missing snapshot {}; run with UPDATE_SNAPSHOTS=1 to create it", path.display()));
    if expected != actual {
        panic!("snapshot {name} differs (run with UPDATE_SNAPSHOTS=1 to accept)\n--- expected ---\n{expected}\n--- actual ---\n{actual}");
    }
}

/// Parses `src` as a manifest in `dir`, checks the codes, and snapshots.
fn check_in(name: &str, dir: &Path, expected_codes: &[&str], src: &str) {
    let file = SourceFile::new("glass.toml", src);
    let diags = match Manifest::parse(&file, dir) {
        Ok(_) => panic!("{name}: expected diagnostics"),
        Err(d) => d,
    };
    let codes: Vec<&str> = diags.iter().map(|d| d.code).collect();
    assert_eq!(codes, expected_codes, "{name}: {diags:#?}");
    let json: Vec<_> = diags.iter().map(render_json_value).collect();
    let human: String = diags.iter().map(|d| render_human(d, false)).collect::<Vec<_>>().join("\n");
    let (fixed, _) = apply_certain_fixes(src, &diags);
    let mut out = String::new();
    out.push_str("--- source\n");
    out.push_str(src);
    out.push_str("--- human\n");
    out.push_str(&human);
    out.push_str("--- json\n");
    out.push_str(&serde_json::to_string_pretty(&json).unwrap());
    out.push_str("\n--- after certain fixes\n");
    out.push_str(&fixed);
    snapshot(name, &out);
}

fn check(name: &str, expected_codes: &[&str], src: &str) {
    check_in(name, Path::new("/nonexistent"), expected_codes, src);
}

const H: &str = "9fceb02d0ae598e95dc970b74767f19372d61af8";

#[test]
fn toml_syntax_error() {
    check("toml_syntax_error", &["E0901"], "[package\nname = \"app\"\nlanguage = \"0.1\"\n");
}

#[test]
fn missing_package_section() {
    check("missing_package_section", &["E0901"], "[dependencies]\n");
}

#[test]
fn missing_name_and_language() {
    check("missing_name_and_language", &["E0901", "E0901"], "[package]\n");
}

#[test]
fn name_not_a_string() {
    check("name_not_a_string", &["E0901"], "[package]\nname = 5\nlanguage = \"0.1\"\n");
}

#[test]
fn package_version_key() {
    check("package_version_key", &["E0901"], "[package]\nname = \"app\"\nversion = \"0.1.0\"\nlanguage = \"0.1\"\n");
}

#[test]
fn invalid_package_name() {
    check("invalid_package_name", &["E0910"], "[package]\nname = \"My-App\"\nlanguage = \"0.1\"\n");
}

#[test]
fn unknown_language() {
    check("unknown_language", &["E0901"], "[package]\nname = \"app\"\nlanguage = \"2.0\"\n");
}

#[test]
fn unknown_section() {
    check(
        "unknown_section",
        &["E0901"],
        "[package]\nname = \"app\"\nlanguage = \"0.1\"\n\n[dev-dependencies]\nx = { path = \"../x\" }\n",
    );
}

#[test]
fn branch_instead_of_rev() {
    check(
        "branch_instead_of_rev",
        &["E0901"],
        "[package]\nname = \"app\"\nlanguage = \"0.1\"\n\n[dependencies]\ntextkit = { git = \"https://github.com/example/textkit\", branch = \"main\", effects = [] }\n",
    );
}

#[test]
fn tag_as_rev() {
    check(
        "tag_as_rev",
        &["E0901"],
        "[package]\nname = \"app\"\nlanguage = \"0.1\"\n\n[dependencies]\ntextkit = { git = \"https://github.com/example/textkit\", rev = \"v1.2\", effects = [] }\n",
    );
}

#[test]
fn short_rev() {
    check(
        "short_rev",
        &["E0901"],
        "[package]\nname = \"app\"\nlanguage = \"0.1\"\n\n[dependencies]\ntextkit = { git = \"https://github.com/example/textkit\", rev = \"9fceb02\", effects = [] }\n",
    );
}

#[test]
fn uppercase_rev() {
    check(
        "uppercase_rev",
        &["E0901"],
        &format!("[package]\nname = \"app\"\nlanguage = \"0.1\"\n\n[dependencies]\ntextkit = {{ git = \"https://github.com/example/textkit\", rev = \"{}\", effects = [] }}\n", H.to_uppercase()),
    );
}

#[test]
fn missing_effects() {
    check(
        "missing_effects",
        &["E0901"],
        &format!("[package]\nname = \"app\"\nlanguage = \"0.1\"\n\n[dependencies]\ntextkit = {{ git = \"https://github.com/example/textkit\", rev = \"{H}\" }}\n"),
    );
}

#[test]
fn unknown_effects() {
    check(
        "unknown_effects",
        &["E0602", "E0602"],
        &format!("[package]\nname = \"app\"\nlanguage = \"0.1\"\n\n[dependencies]\ntextkit = {{ git = \"https://github.com/example/textkit\", rev = \"{H}\", effects = [\"time\", \"nett\"] }}\n"),
    );
}

#[test]
fn version_requirement() {
    check("version_requirement", &["E0901"], "[package]\nname = \"app\"\nlanguage = \"0.1\"\n\n[dependencies]\ntextkit = \"1.2\"\n");
}

#[test]
fn git_and_path() {
    check(
        "git_and_path",
        &["E0901"],
        &format!("[package]\nname = \"app\"\nlanguage = \"0.1\"\n\n[dependencies]\ntextkit = {{ git = \"https://github.com/example/textkit\", rev = \"{H}\", path = \"../textkit\", effects = [] }}\n"),
    );
}

#[test]
fn unsafe_git_url() {
    check(
        "unsafe_git_url",
        &["E0901"],
        &format!("[package]\nname = \"app\"\nlanguage = \"0.1\"\n\n[dependencies]\ntextkit = {{ git = \"--upload-pack=touch /tmp/pwned\", rev = \"{H}\", effects = [] }}\n"),
    );
}

#[test]
fn bad_dependency_names() {
    check(
        "bad_dependency_names",
        &["E0910", "E0907"],
        "[package]\nname = \"app\"\nlanguage = \"0.1\"\n\n[dependencies]\ntext-kit = { path = \"../textkit\" }\nstd = { path = \"../mystd\" }\n",
    );
}

#[test]
fn dependency_collides_with_module() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join("src")).unwrap();
    std::fs::write(dir.path().join("src/textkit.gls"), "").unwrap();
    check_in(
        "dependency_collides_with_module",
        dir.path(),
        &["E0907"],
        "[package]\nname = \"app\"\nlanguage = \"0.1\"\n\n[dependencies]\ntextkit = { path = \"../textkit\" }\n",
    );
}

#[test]
fn two_commits_of_one_repository() {
    check(
        "two_commits_of_one_repository",
        &["E0905"],
        &format!(
            "[package]\nname = \"app\"\nlanguage = \"0.1\"\n\n[dependencies]\ntextkit = {{ git = \"https://github.com/example/textkit\", rev = \"{H}\", effects = [] }}\ntk2 = {{ git = \"https://github.com/example/textkit.git\", rev = \"{}\", effects = [] }}\n",
            "1".repeat(40)
        ),
    );
}

#[test]
fn every_error_in_one_pass() {
    check(
        "every_error_in_one_pass",
        &["E0901", "E0901", "E0602", "E0901"],
        "[package]\nname = \"app\"\nlanguage = \"0.1\"\nauthors = [\"me\"]\n\n[dependencies]\na = { git = \"https://x.org/a\", rev = \"main\", effects = [\"io\"] }\nb = { git = \"https://x.org/b\", rev = \"9fceb02d0ae598e95dc970b74767f19372d61af8\", effects = [\"files\"] }\nc = { path = \"../c\", tag = \"v1\" }\n",
    );
}
