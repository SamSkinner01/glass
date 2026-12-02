//! `glass run` and `glass test` end to end: the real binary on the examples and on small
//! programs (Phase 4 acceptance).

use serde_json::Value;
use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::Command;

struct Out {
    stdout: String,
    stderr: String,
    code: i32,
}

fn glass(args: &[&str]) -> Out {
    let o = Command::new(env!("CARGO_BIN_EXE_glass")).args(args).output().unwrap();
    Out {
        stdout: String::from_utf8_lossy(&o.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&o.stderr).into_owned(),
        code: o.status.code().unwrap_or(-1),
    }
}

fn example(name: &str) -> String {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples").join(name).to_string_lossy().into_owned()
}

/// A fresh directory for one test.
fn dir(name: &str) -> PathBuf {
    let d = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("run_test_{name}"));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn write(dir: &Path, name: &str, text: &str) -> String {
    let p = dir.join(name);
    std::fs::write(&p, text).unwrap();
    p.to_string_lossy().into_owned()
}

#[test]
fn run_shapes_and_traffic_light() {
    let o = glass(&["run", &example("shapes.gls")]);
    assert_eq!((o.code, o.stderr.as_str()), (0, ""));
    assert_eq!(o.stdout, "0: a small circle with area 3.14\n1: a small square with area 4.00\n2: an empty shape with area 0.00\n5.0\n");
    let o = glass(&["run", &example("traffic_light.gls")]);
    assert_eq!((o.code, o.stdout.as_str()), (0, "green for 25 of 60 seconds\n"));
}

#[test]
fn run_csv_report_with_a_grant() {
    let d = dir("csv");
    let csv = write(&d, "sales.csv", "region,Amount (cents)\nnorth,1205\nsouth,99\nnorth,-7\n");
    let grant = format!("fs={}:read", d.display());
    let o = glass(&["run", &example("csv_report.gls"), "--allow", &grant, "--", &csv]);
    assert_eq!(o.code, 0, "{}", o.stderr);
    assert_eq!(o.stdout, "Sales report\n============\nnorth             11.98\nsouth              0.99\n");
    // No arguments: main returns Err.
    let o = glass(&["run", &example("csv_report.gls")]);
    assert_eq!((o.code, o.stderr.as_str()), (1, "error: usage: csv_report <file.csv>\n"));
    // No grant: a panic that names the flag.
    let o = glass(&["run", &example("csv_report.gls"), "--", &csv]);
    assert_eq!(o.code, 101);
    assert!(o.stderr.contains("error[R0009]") && o.stderr.contains("rerun with --allow fs="), "{}", o.stderr);
}

#[test]
fn run_cli_flags_and_dir_walk_with_grants() {
    let d = dir("cli_flags");
    let csv = write(&d, "scores.csv", "name,team,score\n\nada,red,9\nbob,blue,7\ncy,red,4\n");
    let grant = format!("fs={}:read", d.display());
    let o = glass(&["run", &example("cli_flags.gls"), "--allow", &grant, "--", "-n", "2", "-f", "3,1", "-d", ",", "-s", &csv]);
    assert_eq!((o.code, o.stderr.as_str(), o.stdout.as_str()), (0, "", "score,name\n9,ada\n"));
    // A usage error is an `Err` from main, not a panic.
    let o = glass(&["run", &example("cli_flags.gls"), "--", "-x"]);
    assert_eq!(o.code, 1);
    assert!(o.stderr.starts_with("error: unknown flag -x\nusage: cli_flags "), "{}", o.stderr);

    let d = dir("dir_walk");
    std::fs::create_dir_all(d.join("b")).unwrap();
    std::fs::create_dir_all(d.join(".hidden")).unwrap();
    write(&d, "a.gls", "0123456789");
    write(&d, "b/c.GLS", "01234");
    write(&d, "b/notes.md", &"x".repeat(2000));
    write(&d, ".hidden/skipped.md", &"x".repeat(9000));
    write(&d, "Makefile", "x\n");
    let grant = format!("fs={}:read", d.display());
    let o = glass(&["run", &example("dir_walk.gls"), "--allow", &grant, "--", &d.to_string_lossy()]);
    assert_eq!(o.code, 0, "{}", o.stderr);
    let want = "extension     files       size\nmd                1    2.0 KiB\ngls               2       15 B\n\
                (none)            1        2 B\ntotal             4    2.0 KiB\n";
    assert_eq!(o.stdout, want);
}

#[test]
fn run_interval_set_parallel_fetch_and_bank_ledger() {
    let o = glass(&["run", &example("interval_set.gls")]);
    assert_eq!((o.code, o.stderr.as_str()), (0, ""));
    assert_eq!(
        o.stdout,
        "monday:  0..45, 60..120\ntuesday: 45..60, 200..230\neither:  0..120, 200..230\n\
         minutes booked on either day: 150\nis minute 50 booked? true\n"
    );
    let o = glass(&["run", &example("parallel_fetch.gls")]);
    assert_eq!((o.code, o.stderr.as_str()), (0, ""));
    let paths: Vec<&str> = o.stdout.lines().map(|l| l.split_whitespace().next().unwrap_or("")).collect();
    assert_eq!(paths, ["/", "/docs", "/blog", "/about", "/docs/install", "/docs/tour", "/blog/glass-0.1", "failed:", "failed:"]);
    assert!(o.stdout.ends_with("failed: /old-post: not found\nfailed: /slow: timed out\n"), "{}", o.stdout);
    let o = glass(&["run", &example("bank_ledger.gls")]);
    assert_eq!((o.code, o.stderr.as_str()), (0, ""));
    assert!(o.stdout.contains("refused  Op.Withdraw(id: \"acc-2\", amount: 500)\n         because LedgerError.Frozen("), "{}", o.stdout);
    assert!(o.stdout.ends_with("acc-1 Ada       30.00\nacc-2 Grace     20.00\ntotal           50.00\n"), "{}", o.stdout);
}

/// Serves canned answers to `GET /users/<user>/repos` on 127.0.0.1, one connection at a time.
fn mock_api() -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for conn in listener.incoming() {
            let Ok(mut conn) = conn else { continue };
            let mut reader = BufReader::new(conn.try_clone().unwrap());
            let mut request_line = String::new();
            let _ = reader.read_line(&mut request_line);
            loop {
                let mut h = String::new();
                if reader.read_line(&mut h).unwrap_or(0) == 0 || h == "\r\n" {
                    break;
                }
            }
            let path = request_line.split_whitespace().nth(1).unwrap_or("").to_string();
            let (status, body) = match path.as_str() {
                "/users/ada/repos" => ("200 OK", r#"[{"name": "engine", "stars": 12}, {"name": "notes", "stars": 340}, {"name": "loom", "stars": 99}]"#),
                "/users/bad/repos" => ("200 OK", "<html>not json</html>"),
                _ => ("404 Not Found", r#"{"message": "Not Found"}"#),
            };
            let resp = format!(
                "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = conn.write_all(resp.as_bytes());
        }
    });
    port
}

#[test]
fn run_repos_against_a_local_mock() {
    let port = mock_api();
    let src = std::fs::read_to_string(example("repos.gls")).unwrap();
    let src = src.replace("https://api.example.com", &format!("http://127.0.0.1:{port}"));
    let d = dir("repos");
    let file = write(&d, "repos.gls", &src);
    let grant = format!("net=127.0.0.1:{port}");
    let o = glass(&["run", &file, "--allow", &grant, "--", "ada"]);
    assert_eq!(o.code, 0, "{}", o.stderr);
    assert_eq!(o.stdout, "notes: 340\nloom: 99\nengine: 12\n");
    let o = glass(&["run", &file, "--allow", &grant, "--", "ghost"]);
    assert_eq!((o.code, o.stderr.as_str()), (1, "error: FetchError.Status(code: 404)\n"));
    let o = glass(&["run", &file, "--allow", &grant, "--", "bad"]);
    assert_eq!(o.code, 1);
    assert!(o.stderr.starts_with("error: FetchError.BadJson(detail: "), "{}", o.stderr);
    let o = glass(&["run", &file, "--allow", &grant]);
    assert_eq!((o.code, o.stderr.as_str()), (1, "error: usage: repos <user>\n"));
    // Without the grant, the network is denied.
    let o = glass(&["run", &file, "--", "ada"]);
    assert_eq!(o.code, 101, "{}", o.stderr);
    assert!(o.stderr.contains("R0009"), "{}", o.stderr);
}

#[test]
fn run_reports_panics_with_traces_and_json() {
    let d = dir("panic");
    let file = write(
        &d,
        "boom.gls",
        "fn pick(xs: List[Int], i: Int) -> Int {\n    xs[i]\n}\n\nfn main() uses io {\n    print(pick([1, 2], i: 5))\n}\n",
    );
    let o = glass(&["run", &file]);
    assert_eq!(o.code, 101);
    assert!(o.stderr.contains("error[R0003]"), "{}", o.stderr);
    assert!(o.stderr.contains("boom.gls:2:5"), "{}", o.stderr);
    assert!(o.stderr.contains("0: pick(xs: [1, 2], i: 5) at "), "{}", o.stderr);
    assert!(o.stderr.contains("1: main at "), "{}", o.stderr);
    let o = glass(&["--json", "run", &file]);
    assert_eq!(o.code, 101);
    let v: Value = serde_json::from_str(o.stdout.trim()).unwrap();
    assert_eq!(v["code"], "R0003");
    assert_eq!(v["span"]["start"]["line"], 2);
}

/// `--native` compiles with LLVM and runs the executable with the grants baked in: same
/// output as the VM, including capability panics (`native_diff.rs` covers more).
#[test]
fn run_native_matches_the_vm_or_says_why_not() {
    let probe = glass(&["run", "--native", &example("shapes.gls")]);
    if probe.stderr.contains("built without LLVM") {
        assert_eq!(probe.code, 2);
        return;
    }
    let vm = glass(&["run", &example("shapes.gls")]);
    assert_eq!((probe.code, &probe.stdout), (0, &vm.stdout), "{}", probe.stderr);
    let d = dir("native");
    let file = write(&d, "panics.gls", "fn main() uses io {\n    let xs = [1]\n    print(xs[0])\n    print(xs[xs.len()])\n}\n");
    let o = glass(&["run", "--native", &file]);
    assert_eq!((o.code, o.stdout.as_str()), (101, "1\n"));
    assert!(o.stderr.starts_with("error[R0003]: panic: index 1 is out of range"), "{}", o.stderr);
    // Effects run natively, behind the same capability checks as on the VM.
    let csv = write(&d, "sales.csv", "region,Amount (cents)\nwest,1250\neast,300\n");
    let denied = glass(&["run", "--native", &example("csv_report.gls"), "--", &csv]);
    assert_eq!(denied.code, 101, "{}", denied.stderr);
    assert!(denied.stderr.starts_with("error[R0009]"), "{}", denied.stderr);
    let grant = format!("fs={}:read", d.display());
    let vm = glass(&["run", "--allow", &grant, &example("csv_report.gls"), "--", &csv]);
    let o = glass(&["run", "--native", "--allow", &grant, &example("csv_report.gls"), "--", &csv]);
    assert_eq!((o.code, &o.stdout), (vm.code, &vm.stdout), "{}", o.stderr);
    assert!(o.stdout.contains("west"), "{}", o.stdout);
}

#[test]
fn run_reports_check_errors() {
    let d = dir("bad");
    let file = write(&d, "bad.gls", "fn main() uses io {\n    print(1 + \"a\")\n}\n");
    let o = glass(&["run", &file]);
    assert_eq!(o.code, 1);
    assert!(o.stderr.contains("error[E"), "{}", o.stderr);
}

#[test]
fn test_examples_pass() {
    let examples = [
        ("word_count.gls", 2),
        ("shapes.gls", 2),
        ("traffic_light.gls", 2),
        ("csv_report.gls", 2),
        ("cli_flags.gls", 5),
        ("dir_walk.gls", 5),
        ("interval_set.gls", 6),
        ("parallel_fetch.gls", 4),
        ("bank_ledger.gls", 3),
    ];
    for (name, passed) in examples {
        let o = glass(&["test", &example(name)]);
        assert_eq!(o.code, 0, "{name}:\n{}{}", o.stdout, o.stderr);
        let want = format!("test result: ok. {passed} passed; 0 failed");
        assert!(o.stdout.contains(&want), "{name}:\n{}", o.stdout);
    }
    let o = glass(&["test", &example("word_count.gls")]);
    assert!(o.stdout.contains("test most frequent first, ties alphabetical ... ok\n"), "{}", o.stdout);
    assert!(o.stdout.contains("test never returns more than limit ... ok (100 cases)\n"), "{}", o.stdout);
}

const FAILING: &str = r#"
/// Sums a list, wrongly for long lists.
fn total(xs: List[Int]) -> Int {
    if xs.len() > 3 {
        xs.fold(0, fn(a, x) => a + x) + 1
    } else {
        xs.fold(0, fn(a, x) => a + x)
    }
}

test "small sums" {
    let xs = [1, 2]
    assert(total(xs) == 3)
}

test "sum matches fold" for xs: List[Int] {
    assert(total(xs) == xs.fold(0, fn(a, x) => a + x))
}

test "doubling" {
    let n = 4
    assert(n * 2 == 9)
}
"#;

/// Drops the timing from `glass test` output.
fn untimed(s: &str) -> String {
    s.lines().map(|l| l.split("; finished in").next().unwrap()).collect::<Vec<_>>().join("\n")
}

#[test]
fn test_failures_power_assert_and_seed_replay() {
    let d = dir("failing");
    let file = write(&d, "sums.gls", FAILING);
    let a = glass(&["test", &file, "--seed", "1234"]);
    assert_eq!(a.code, 1);
    assert!(a.stdout.contains("test small sums ... ok\n"), "{}", a.stdout);
    assert!(a.stdout.contains("test sum matches fold ... FAILED"), "{}", a.stdout);
    assert!(a.stdout.contains("error[T0002]: property \"sum matches fold\" failed"), "{}", a.stdout);
    assert!(a.stdout.contains("note: counterexample (shrunk): xs = ["), "{}", a.stdout);
    assert!(a.stdout.contains("rerun with --seed 1234"), "{}", a.stdout);
    assert!(a.stdout.contains("error[T0001]"), "{}", a.stdout);
    assert!(a.stdout.contains("`n * 2` = 8"), "{}", a.stdout);
    assert!(a.stdout.contains("test result: FAILED. 1 passed; 2 failed; 0 filtered out"), "{}", a.stdout);
    // The same seed replays exactly, alone or with the others.
    let b = glass(&["test", &file, "--seed", "1234"]);
    assert_eq!(untimed(&a.stdout), untimed(&b.stdout));
    let only = glass(&["test", &file, "--filter", "sum matches", "--seed", "1234"]);
    assert_eq!(only.code, 1);
    let shrunk = |s: &str| s.lines().find_map(|l| l.split_once("counterexample (shrunk): ").map(|(_, x)| x.to_string()));
    assert_eq!(shrunk(&a.stdout), shrunk(&only.stdout));
    assert!(only.stdout.contains("1 passed; 0 failed") || only.stdout.contains("0 passed; 1 failed; 2 filtered out"), "{}", only.stdout);
    // The shrunk counterexample is minimal: four zeros.
    assert_eq!(shrunk(&a.stdout).unwrap(), "xs = [0, 0, 0, 0]");
    assert!(!a.stdout.contains("`9` = 9"), "{}", a.stdout);
}

#[test]
fn test_json_output() {
    let d = dir("json");
    let file = write(&d, "sums.gls", FAILING);
    let o = glass(&["--json", "test", &file, "--seed", "7"]);
    assert_eq!(o.code, 1);
    let lines: Vec<Value> = o.stdout.lines().map(|l| serde_json::from_str(l).unwrap()).collect();
    assert_eq!(lines.len(), 4);
    assert_eq!(lines[0]["test"], "small sums");
    assert_eq!(lines[0]["status"], "passed");
    assert_eq!(lines[1]["status"], "failed");
    assert_eq!(lines[1]["failure"]["code"], "T0002");
    assert_eq!(lines[1]["cases"].as_u64().map(|c| c >= 1), Some(true));
    assert_eq!(lines[2]["failure"]["code"], "T0001");
    assert_eq!(lines[3]["summary"]["passed"], 1);
    assert_eq!(lines[3]["summary"]["failed"], 2);
    assert_eq!(lines[3]["summary"]["seed"], 7);
    let o = glass(&["--json", "test", &file, "--filter", "doubling"]);
    let lines: Vec<Value> = o.stdout.lines().map(|l| serde_json::from_str(l).unwrap()).collect();
    assert_eq!(lines.len(), 2);
    assert_eq!(lines[1]["summary"]["filtered_out"], 2);
}

#[test]
fn test_reports_panics_in_tests() {
    let d = dir("test_panic");
    let file = write(&d, "p.gls", "fn later() -> Int {\n    todo()\n}\n\ntest \"uses a hole\" {\n    assert(later() == 1)\n}\n");
    let o = glass(&["--json", "test", &file]);
    assert_eq!(o.code, 1);
    let first: Value = serde_json::from_str(o.stdout.lines().next().unwrap()).unwrap();
    assert_eq!(first["panic_code"], "R0007");
    // A panic fails the test as T0001; the panic's own code is kept alongside.
    assert_eq!(first["failure"]["code"], "T0001");
    assert!(first["failure"]["notes"].to_string().contains("R0007"), "{first}");
}

#[test]
fn run_seed_makes_random_repeatable() {
    let d = dir("seed");
    let file = write(
        &d,
        "dice.gls",
        "use std.random\n\nfn main() uses io, random {\n    print([1, 2, 3, 4, 5].map(fn(_) => random.int(min: 1, max: 1000000)))\n}\n",
    );
    let a = glass(&["run", &file, "--seed", "5"]);
    let b = glass(&["run", &file, "--seed", "5"]);
    let c = glass(&["run", &file, "--seed", "6"]);
    assert_eq!(a.code, 0, "{}", a.stderr);
    assert_eq!(a.stdout, b.stdout);
    assert_ne!(a.stdout, c.stdout);
}

/// `--contracts=all|requires|none` (LANGUAGE.md "When they're checked"), on the VM and natively.
#[test]
fn contracts_flag_selects_the_checks() {
    let d = dir("contracts");
    let f = write(
        &d,
        "c.gls",
        "struct Pos\n    requires v >= 0\n{\n    v: Int,\n}\n\nfn half(x: Int) -> Int\n    requires x >= 0\n    ensures result * 2 <= x\n{\n    x / 2 + 1\n}\n\nfn main() uses io {\n    print(half(4))\n    print(half(-3))\n    let p = Pos { v: -1 }\n    print(p.v)\n}\n",
    );
    let mut modes = vec![vec!["run"]];
    if glass(&["build", "--help"]).stdout.contains("--release") && !glass(&["run", "--native", &f]).stderr.contains("built without LLVM") {
        modes.push(vec!["run", "--native"]);
    }
    for base in modes {
        let run = |mode: &str| {
            let mut a = base.clone();
            a.extend(["--contracts", mode, f.as_str()]);
            glass(&a)
        };
        let all = run("all");
        assert_eq!(all.code, 101, "{base:?} all: {}", all.stderr);
        assert!(all.stderr.contains("ensures `result * 2 <= x`"), "{base:?}: {}", all.stderr);
        let req = run("requires");
        assert_eq!((req.code, req.stdout.as_str()), (101, "3\n"), "{base:?} requires: {}", req.stderr);
        assert!(req.stderr.contains("requires `x >= 0`"), "{base:?}: {}", req.stderr);
        let none = run("none");
        assert_eq!((none.code, none.stdout.as_str()), (0, "3\n0\n-1\n"), "{base:?} none: {}", none.stderr);
    }
}

/// `dbg` is a warning in `glass check` but an error (E0605) in `glass build --release`.
#[test]
fn release_builds_reject_dbg() {
    let d = dir("release_dbg");
    let f = write(&d, "d.gls", "fn main() uses io {\n    print(dbg(1 + 2))\n}\n");
    let exe = d.join("out").to_string_lossy().into_owned();
    let out = glass(&["build", "--release", &f, "-o", &exe]);
    assert_eq!(out.code, 1, "{}", out.stderr);
    assert!(out.stderr.contains("E0605") && out.stderr.contains("release builds"), "{}", out.stderr);
    assert_eq!(glass(&["check", &f]).code, 0);
}
