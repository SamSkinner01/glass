//! Every `--json` output of the real `glass` binary validates against its schema in
//! `schemas/` (PROMPT.md §5).

use jsonschema::{Registry, Validator};
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::Command;

const BASE: &str = "https://glass-lang.dev/schemas/";

fn schemas_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../schemas")
}

fn load(name: &str) -> Value {
    let p = schemas_dir().join(format!("{name}.json"));
    serde_json::from_str(&std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))).unwrap()
}

fn schema_names() -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(schemas_dir())
        .unwrap()
        .flatten()
        .filter_map(|e| e.file_name().to_str()?.strip_suffix(".json").map(String::from))
        .collect();
    v.sort();
    v
}

/// A validator for `name.json`, with every schema in `schemas/` registered so `$ref`s resolve.
fn validator(name: &str) -> Validator {
    let mut reg = Registry::new();
    for n in schema_names() {
        reg = reg.add(format!("{BASE}{n}.json"), load(&n)).unwrap();
    }
    let reg = reg.prepare().unwrap();
    jsonschema::options().with_registry(&reg).build(&load(name)).unwrap_or_else(|e| panic!("{name}.json: {e}"))
}

fn dir(name: &str) -> PathBuf {
    let d = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("json_schemas_{name}"));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

struct Out {
    lines: Vec<Value>,
    code: i32,
    stderr: String,
}

/// Runs `glass --json ARGS` in `cwd`, checks every JSON line of stdout against `schema`
/// (lines that aren't JSON objects are skipped when `skip_plain`), and returns the lines.
fn glass(schema: &str, cwd: &Path, args: &[&str], skip_plain: bool) -> Out {
    let o = Command::new(env!("CARGO_BIN_EXE_glass"))
        .arg("--json")
        .args(args)
        .current_dir(cwd)
        .env("GLASS_HOME", cwd.join("glass_home"))
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&o.stdout).into_owned();
    let v = validator(schema);
    let mut lines = Vec::new();
    for l in stdout.lines() {
        let j: Value = match serde_json::from_str(l) {
            Ok(j) => j,
            Err(_) if skip_plain => continue,
            Err(e) => panic!("glass {args:?}: not JSON ({e}): {l}"),
        };
        if let Err(e) = v.validate(&j) {
            panic!("glass {args:?} against {schema}.json: {e}\nline: {l}");
        }
        lines.push(j);
    }
    Out { lines, code: o.status.code().unwrap_or(-1), stderr: String::from_utf8_lossy(&o.stderr).into_owned() }
}

fn write(d: &Path, name: &str, text: &str) -> String {
    let p = d.join(name);
    if let Some(parent) = p.parent() {
        std::fs::create_dir_all(parent).unwrap();
    }
    std::fs::write(&p, text).unwrap();
    name.to_string()
}

#[test]
fn every_schema_is_a_valid_schema() {
    let names = schema_names();
    assert!(names.len() >= 13, "{names:?}");
    for n in &names {
        let s = load(n);
        assert_eq!(s["$schema"], "https://json-schema.org/draft/2020-12/schema", "{n}");
        assert_eq!(s["$id"], format!("{BASE}{n}.json"), "{n}");
        assert!(s["description"].is_string(), "{n} needs a description");
        jsonschema::meta::validate(&s).unwrap_or_else(|e| panic!("{n}.json is not a valid schema: {e}"));
        validator(n);
    }
}

#[test]
fn every_subcommand_has_a_schema() {
    let names = schema_names();
    // The subcommands clap lists in `glass --help`: the indented names under `Commands:`.
    let help = Command::new(env!("CARGO_BIN_EXE_glass")).arg("--help").output().unwrap();
    let help = String::from_utf8_lossy(&help.stdout).into_owned();
    let subs: Vec<String> = help
        .lines()
        .skip_while(|l| !l.starts_with("Commands:"))
        .skip(1)
        .take_while(|l| l.starts_with("  "))
        .filter_map(|l| l.split_whitespace().next().map(String::from))
        .collect();
    // `lsp` speaks LSP over stdio, not --json.
    let expected = ["new", "check", "run", "test", "fmt", "build", "add", "fetch", "outline", "find", "explain", "lsp", "spec"];
    assert_eq!(subs, expected, "a subcommand was added or removed: add or remove its schema and its test here");
    for s in subs.iter().filter(|s| *s != "lsp") {
        assert!(names.contains(s), "no schemas/{s}.json");
    }
}

#[test]
fn check_success_errors_warnings_and_fixes() {
    let d = dir("check");
    write(&d, "ok.gls", "fn main() uses io {\n    print(\"hi\")\n}\n");
    let o = glass("check", &d, &["check", "ok.gls"], false);
    assert_eq!(o.code, 0);
    assert_eq!(o.lines.last().unwrap()["summary"]["effects"], serde_json::json!(["io"]));

    // An unused variable (a certain fix), a missing function and a type mismatch.
    write(&d, "bad.gls", "use std.io\nfn main() {\n    let x = 1\n    io.print(\"hi\")\n}\nfn f() -> Int { \"a\" }\n");
    let o = glass("check", &d, &["check", "bad.gls"], false);
    assert_eq!(o.code, 1);
    assert!(o.lines.iter().any(|l| l["fixes"].as_array().is_some_and(|f| f.iter().any(|f| f["certain"] == true))));
    assert_eq!(o.lines.last().unwrap()["summary"]["errors"], 3);

    // A warning, and --strict turning it into an error.
    write(&d, "warn.gls", "pub fn f() -> Int { 1 }\nfn main() uses io { print(\"x\") }\n");
    let o = glass("check", &d, &["check", "warn.gls"], false);
    assert!(o.lines.iter().any(|l| l["severity"] == "warning"), "{:?}", o.lines);
    glass("check", &d, &["check", "--strict", "warn.gls"], false);

    // --fix applies the certain fix and reports the count.
    let o = glass("check", &d, &["check", "--fix", "bad.gls"], false);
    assert!(o.lines.last().unwrap()["summary"]["fixed"].as_u64().unwrap() >= 1);

    // Missing path, and a parse error.
    let o = glass("check", &d, &["check", "nope.gls"], false);
    assert_eq!((o.code, o.lines[0]["code"].as_str()), (1, Some("E0911")));
    write(&d, "syntax.gls", "fn (");
    glass("check", &d, &["check", "syntax.gls"], false);
}

#[test]
fn check_allow_reports_unbounded_grants() {
    let d = dir("check_allow");
    write(&d, "ok.gls", "fn main() uses io {\n    print(\"hi\")\n}\n");
    let grants = |o: &Out| o.lines.last().unwrap()["summary"]["grants"].clone();
    // Without --allow: an empty list.
    let o = glass("check", &d, &["check", "ok.gls"], false);
    assert_eq!(grants(&o), serde_json::json!([]));
    // `proc` with an outgoing net grant is unbounded, with a reason; other grants never are.
    let o = glass("check", &d, &["check", "ok.gls", "--allow", "proc=curl", "--allow", "net=api.example.com", "--allow", "env=HOME"], false);
    assert_eq!(o.code, 0);
    let g = grants(&o);
    assert_eq!((g[0]["grant"].as_str(), g[0]["unbounded"].as_bool()), (Some("proc=curl"), Some(true)));
    assert!(g[0]["reason"].as_str().unwrap().contains("host names"), "{g}");
    assert_eq!((g[1]["unbounded"].as_bool(), g[2]["unbounded"].as_bool()), (Some(false), Some(false)));
    // `proc` alone is bounded wherever the OS sandbox's file rules work.
    let o = glass("check", &d, &["check", "ok.gls", "--allow", "proc=curl"], false);
    let enforced = cfg!(target_os = "linux") && glass_sandbox::probe().landlock_abi > 0;
    assert_eq!(grants(&o)[0]["unbounded"].as_bool(), Some(!enforced));
    // ... but not with an fs grant whose path doesn't exist: the OS grants its parent.
    let o = glass("check", &d, &["check", "ok.gls", "--allow", "proc=curl", "--allow", "fs=./not-yet/out:write"], false);
    assert_eq!(grants(&o)[0]["unbounded"].as_bool(), Some(true));
    if enforced {
        assert!(grants(&o)[0]["reason"].as_str().unwrap().contains("doesn't exist"));
    }
    // A malformed grant is E0904, as under `glass run`.
    let o = glass("check", &d, &["check", "ok.gls", "--allow", "fs=./data"], false);
    assert_eq!((o.code, o.lines[0]["code"].as_str()), (1, Some("E0904")));
    // Human output warns once per unbounded grant.
    let h = Command::new(env!("CARGO_BIN_EXE_glass"))
        .args(["check", "ok.gls", "--allow", "proc=curl", "--allow", "net=*", "--allow", "proc=git"])
        .current_dir(&d)
        .output()
        .unwrap();
    let err = String::from_utf8_lossy(&h.stderr);
    assert_eq!(err.matches("warning: --allow proc=").count(), 2, "{err}");
    assert!(err.contains("warning: --allow proc=curl is unbounded: "), "{err}");
}

#[test]
fn new_and_package_commands() {
    let d = dir("new");
    let o = glass("new", &d, &["new", "pk"], false);
    assert_eq!(o.lines[0]["created"], "pk");
    // A second `new` of the same name fails with a diagnostic.
    let o = glass("new", &d, &["new", "pk"], false);
    assert_eq!(o.code, 1);
    assert!(o.lines[0]["code"].is_string());
    let pk = d.join("pk");
    let o = glass("check", &pk, &["check"], false);
    assert_eq!(o.code, 0);
    let o = glass("test", &pk, &["test"], false);
    assert_eq!((o.code, o.lines.len()), (0, 2));
    let o = glass("find", &pk, &["find", "greeting"], false);
    assert!(o.lines.iter().any(|l| l["role"] == "definition") && o.lines.iter().any(|l| l["role"] == "use"));
    let o = glass("find", &pk, &["find", "zzz"], false);
    assert_eq!((o.code, o.lines.len()), (1, 0));
    let o = glass("find", &pk, &["find", "main", "--in", "nowhere"], false);
    assert_eq!(o.code, 1);
    let o = glass("fetch", &pk, &["fetch"], false);
    assert_eq!(o.lines[0]["packages"], serde_json::json!([]));
}

#[test]
fn test_passing_failing_property_and_panicking() {
    let d = dir("test");
    write(
        &d,
        "t.gls",
        "test \"fails plainly\" {\n    print(\"out\")\n    assert(1 + 1 == 3)\n}\n\
         test \"prop fails\" for x: Int {\n    assert(x < 5)\n}\n\
         test \"panics\" {\n    let xs: List[Int] = []\n    assert(xs[2] == 1)\n}\n\
         test \"passes\" { assert(true) }\n",
    );
    let o = glass("test", &d, &["test", "t.gls"], false);
    assert_eq!(o.code, 1);
    assert_eq!(o.lines.len(), 5);
    let prop = o.lines.iter().find(|l| l["test"] == "prop fails").unwrap();
    assert!(prop["counterexample"].is_array() && prop["failure"]["code"] == "T0002");
    assert_eq!(o.lines.iter().find(|l| l["test"] == "panics").unwrap()["panic_code"], "R0003");
    assert_eq!(o.lines.last().unwrap()["summary"]["failed"], 3);
    // --filter, --seed, a bad --allow and a program that doesn't check.
    let o = glass("test", &d, &["test", "t.gls", "--filter", "passes", "--seed", "7"], false);
    assert_eq!((o.code, o.lines.len()), (0, 2));
    assert_eq!(o.lines[0]["seed"], 7);
    glass("test", &d, &["test", "t.gls", "--allow", "bogus"], false);
    write(&d, "bad.gls", "fn f() -> Int { \"a\" }\n");
    let o = glass("test", &d, &["test", "bad.gls"], false);
    assert_eq!(o.code, 1);
    // Natively: the same record shapes (validated against the schema by `glass`).
    let o = glass("test", &d, &["test", "--native", "t.gls", "--filter", "passes"], false);
    assert_eq!((o.code, o.lines.len()), (0, 2), "{}", o.stderr);
}

#[test]
fn run_panic_and_compile_errors() {
    let d = dir("run");
    write(&d, "panic.gls", "fn main() uses io {\n    let xs: List[Int] = []\n    print(\"${xs[3]}\")\n}\n");
    let o = glass("run", &d, &["run", "panic.gls"], true);
    assert_eq!((o.code, o.lines.len()), (101, 1), "{}", o.stderr);
    assert_eq!(o.lines[0]["code"], "R0003");
    // The program's own output is skipped, not parsed.
    write(&d, "ok.gls", "fn main() uses io {\n    print(\"hello\")\n}\n");
    let o = glass("run", &d, &["run", "ok.gls"], true);
    assert_eq!((o.code, o.lines.len()), (0, 0));
    write(&d, "bad.gls", "fn main() { let y = 1 + \"a\" }\n");
    let o = glass("run", &d, &["run", "bad.gls"], true);
    assert_eq!(o.code, 1);
    assert!(!o.lines.is_empty());
    let o = glass("run", &d, &["run", "ok.gls", "--allow", "bogus"], true);
    assert_eq!(o.code, 1);
    let o = glass("run", &d, &["run", "nope.gls"], true);
    assert_eq!(o.lines[0]["code"], "E0911");
    let o = glass("run", &d, &["run", "--native", "ok.gls"], true);
    assert_eq!((o.code, o.lines.len()), (0, 0), "{}", o.stderr);
    write(&d, "lib.gls", "fn f() -> Int { 1 }\n");
    let o = glass("run", &d, &["run", "lib.gls"], true);
    assert_eq!(o.code, 1);
}

#[test]
fn build_current_output() {
    let d = dir("build");
    write(&d, "ok.gls", "fn main() uses io {\n    print(\"hello\")\n}\n");
    glass("build", &d, &["build", "ok.gls"], false);
    write(&d, "bad.gls", "fn main() { let y = 1 + \"a\" }\n");
    let o = glass("build", &d, &["build", "bad.gls"], false);
    assert_eq!(o.code, 1);
}

#[test]
fn fmt_outputs() {
    let d = dir("fmt");
    write(&d, "u.gls", "fn  main( ){ }\n");
    let o = glass("fmt", &d, &["fmt", "--check", "u.gls"], false);
    assert_eq!((o.code, o.lines[0]["status"].as_str()), (1, Some("would-change")));
    let o = glass("fmt", &d, &["fmt", "u.gls"], false);
    assert_eq!(o.lines[0]["status"], "formatted");
    let o = glass("fmt", &d, &["fmt", "u.gls"], false);
    assert_eq!((o.code, o.lines.len()), (0, 0));
    let o = glass("fmt", &d, &["fmt", "missing.gls"], false);
    assert_eq!((o.code, o.lines[0]["status"].as_str()), (1, Some("error")));
    write(&d, "s.gls", "fn (");
    let o = glass("fmt", &d, &["fmt", "s.gls"], false);
    assert_eq!(o.code, 1);
    assert!(o.lines[0]["code"].is_string());
}

#[test]
fn outline_find_explain_spec() {
    let d = dir("info");
    write(&d, "a.gls", "/// Adds.\npub fn add(a: Int, b: Int) -> Int { a + b }\nstruct P { x: Int }\nimpl P {\n    pub fn get(self) -> Int { self.x }\n}\nfn main() uses io { print(\"${add(a: 1, b: 2)}\") }\n");
    let o = glass("outline", &d, &["outline", "a.gls"], false);
    assert!(o.lines[0]["items"].as_array().unwrap().iter().any(|i| i["kind"] == "impl" && i["members"].is_array()));
    write(&d, "s.gls", "fn (");
    let o = glass("outline", &d, &["outline", "s.gls"], false);
    assert_eq!(o.code, 1);
    let o = glass("outline", &d, &["outline", "std.json"], false);
    assert_eq!((o.code, o.lines[0]["module"].as_str()), (0, Some("std.json")));
    let o = glass("outline", &d, &["outline", "std.nope"], false);
    assert_eq!((o.code, o.lines[0]["code"].as_str()), (1, Some("E0104")));
    let o = glass("outline", &d, &["outline", "missing"], false);
    assert_eq!(o.code, 1);
    let o = glass("find", &d, &["find", "add", "--in", "a.gls"], false);
    assert_eq!(o.code, 0);
    let o = glass("explain", &d, &["explain", "e0207"], false);
    assert_eq!(o.lines[0]["code"], "E0207");
    let o = glass("explain", &d, &["explain", "E9999"], false);
    assert_eq!((o.code, o.lines[0]["error"].is_string()), (1, true));
    let o = glass("spec", &d, &["spec"], false);
    assert!(o.lines[0]["language"].is_string());
}

fn git(dir: &Path, args: &[&str]) {
    let s = Command::new("git")
        .args(["-c", "user.email=a@b.c", "-c", "user.name=t"])
        .args(args)
        .current_dir(dir)
        .status()
        .unwrap();
    assert!(s.success(), "git {args:?}");
}

#[test]
fn add_and_fetch_with_a_local_repo() {
    if Command::new("git").arg("--version").output().is_err() {
        return;
    }
    let d = dir("add");
    let dep = d.join("dep");
    write(&dep, "glass.toml", "[package]\nname = \"depk\"\nlanguage = \"0.1\"\n\n[dependencies]\n");
    write(&dep, "src/lib.gls", "pub fn hi() -> String { \"hi\" }\n");
    git(&dep, &["init", "-q", "-b", "main"]);
    git(&dep, &["add", "-A"]);
    git(&dep, &["commit", "-qm", "init"]);
    let app = d.join("app");
    glass("new", &d, &["new", "app"], false);
    let url = format!("file://{}", dep.display());
    let o = glass("add", &app, &["add", &format!("{url}@main")], false);
    assert_eq!(o.code, 0, "{}", o.stderr);
    assert_eq!(o.lines[0]["added"]["name"], "depk");
    assert!(o.lines[0]["previous"].is_null());
    // Again: nothing changes, `previous` is filled in.
    let o = glass("add", &app, &["add", &format!("{url}@main")], false);
    assert!(o.lines[0]["previous"].is_object());
    let o = glass("fetch", &app, &["fetch"], false);
    assert_eq!(o.lines[0]["packages"][0]["status"], "cached");
    // Failures are diagnostics.
    let o = glass("add", &app, &["add", &format!("{url}@nope")], false);
    assert_eq!(o.code, 1);
    let o = glass("add", &app, &["add", "/not/a/url"], false);
    assert_eq!(o.code, 1);
}

#[test]
fn schemas_reject_wrong_shapes() {
    let bad = |schema: &str, v: Value| assert!(!validator(schema).is_valid(&v), "{schema} accepted {v}");
    bad("check", serde_json::json!({"summary": {"errors": 0}}));
    bad("check", serde_json::json!({"code": "E0001", "severity": "error"}));
    let summary = |grant: Value| serde_json::json!({"summary": {"errors": 0, "warnings": 0, "fixed": 0, "effects": [], "grants": [grant]}});
    bad("check", summary(serde_json::json!({"grant": "proc=curl", "unbounded": true})));
    bad("check", summary(serde_json::json!({"grant": "env=HOME", "unbounded": false, "reason": "?"})));
    assert!(validator("check").is_valid(&summary(serde_json::json!({"grant": "proc=curl", "unbounded": true, "reason": "r"}))));
    bad("test", serde_json::json!({"summary": {"passed": 1, "failed": 0, "filtered_out": 0, "seed": 0, "duration_ms": 0, "extra": 1}}));
    bad("find", serde_json::json!({"role": "call", "what": "", "file": "", "line": 1, "col": 1, "text": ""}));
    bad("fmt", serde_json::json!({"file": "a.gls", "status": "error"}));
    bad("explain", serde_json::json!({"code": "E0001"}));
}
