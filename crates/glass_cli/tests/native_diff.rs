//! Differential tests of the native backend (Phase 10): every program in
//! `crates/glass_codegen/tests/corpus` runs on the VM (`glass run`) and natively
//! (`glass run --native`), and both must print the same stdout and exit with the same
//! status. Panic reports go to stderr; both must have the same `error[R....]` line.
//!
//! Also checks that every program in `examples/` runs natively like on the VM, that every
//! example's tests give the same `glass test` output natively (`--native`) as on the VM,
//! and that `glass build` writes a working binary with its grants baked in. Skipped (with a
//! note) when glass was built without the `llvm` feature.
//!
//! Every child process runs with resource limits (4 GiB of address space, 60 s of CPU), so
//! a runaway program fails its test instead of exhausting the machine. (Address space, not
//! memory: a native program reserves a 1 GiB main stack and lazily committed task stacks.)
//! Native programs also run with `GLASS_RT_LEAKS=1` and must free every value they made.

use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

/// Address space and CPU time for every child process.
const MEMORY_LIMIT: u64 = 4 << 30;
const CPU_SECONDS: u64 = 60;

/// Limits `cmd` (and everything it starts) to [`MEMORY_LIMIT`] and [`CPU_SECONDS`].
fn limited(mut cmd: Command) -> Command {
    unsafe {
        cmd.pre_exec(|| {
            let mem = libc::rlimit { rlim_cur: MEMORY_LIMIT, rlim_max: MEMORY_LIMIT };
            let cpu = libc::rlimit { rlim_cur: CPU_SECONDS, rlim_max: CPU_SECONDS };
            if libc::setrlimit(libc::RLIMIT_AS, &mem) != 0 || libc::setrlimit(libc::RLIMIT_CPU, &cpu) != 0 {
                return Err(std::io::Error::last_os_error());
            }
            Ok(())
        });
    }
    cmd
}

fn glass() -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_glass"));
    cmd.env("GLASS_RT_LEAKS", "1");
    limited(cmd)
}

/// Blocks a native program leaves allocated at exit: the runtime keeps a thread handle and
/// the stdout buffer.
const RUNTIME_BLOCKS: i64 = 2;

/// Checks the `GLASS_RT_LEAKS` line of a native run that exited normally.
fn check_leaks(path: &Path, native: &Output) -> Result<(), String> {
    if !matches!(native.status.code(), Some(0) | Some(1)) {
        return Ok(());
    }
    let err = String::from_utf8_lossy(&native.stderr);
    let Some(line) = err.lines().find(|l| l.ends_with("blocks live at exit")) else {
        // Status 1 without a report: the program didn't compile (no `main`, say).
        if native.status.code() == Some(1) {
            return Ok(());
        }
        return Err(format!("{}: no leak report on stderr:\n{err}", path.display()));
    };
    let n: i64 = line.split_whitespace().nth(1).and_then(|w| w.parse().ok()).unwrap_or(-1);
    if n > RUNTIME_BLOCKS {
        return Err(format!("{}: leaked {} blocks", path.display(), n - RUNTIME_BLOCKS));
    }
    if n < 0 {
        return Err(format!("{}: freed more blocks than it allocated ({line})", path.display()));
    }
    Ok(())
}

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn native_available() -> bool {
    let probe = root().join("crates/glass_codegen/tests/corpus/fib.gls");
    let out = glass().args(["run", "--native"]).arg(&probe).output().expect("run glass");
    let err = String::from_utf8_lossy(&out.stderr);
    if err.contains("built without LLVM") {
        eprintln!("note: glass was built without LLVM; skipping native differential tests");
        return false;
    }
    true
}

/// The first `error...` line. A stack overflow (R0012) is compared by code only: the VM
/// limits the number of calls, native code the size of the stack, so the messages differ.
fn first_error_line(stderr: &[u8]) -> Option<String> {
    let line = String::from_utf8_lossy(stderr).lines().find(|l| l.starts_with("error")).map(str::to_string)?;
    if line.starts_with("error[R0012]") {
        return Some("error[R0012]".to_string());
    }
    Some(line)
}

fn compare(path: &Path, vm: &Output, native: &Output) -> Result<(), String> {
    let name = path.display();
    if vm.stdout != native.stdout {
        return Err(format!(
            "{name}: stdout differs\n--- vm ---\n{}\n--- native ---\n{}\n--- native stderr ---\n{}",
            String::from_utf8_lossy(&vm.stdout),
            String::from_utf8_lossy(&native.stdout),
            String::from_utf8_lossy(&native.stderr)
        ));
    }
    if vm.status.code() != native.status.code() {
        return Err(format!(
            "{name}: exit status differs: vm {:?}, native {:?}\n--- native stderr ---\n{}",
            vm.status.code(),
            native.status.code(),
            String::from_utf8_lossy(&native.stderr)
        ));
    }
    if first_error_line(&vm.stderr) != first_error_line(&native.stderr) {
        return Err(format!(
            "{name}: first error line differs\n--- vm ---\n{}\n--- native ---\n{}",
            String::from_utf8_lossy(&vm.stderr),
            String::from_utf8_lossy(&native.stderr)
        ));
    }
    Ok(())
}

#[test]
fn corpus_matches_the_vm() {
    if !native_available() {
        return;
    }
    let dir = root().join("crates/glass_codegen/tests/corpus");
    let mut files: Vec<PathBuf> =
        std::fs::read_dir(&dir).expect("corpus dir").map(|e| e.expect("entry").path()).filter(|p| p.extension().is_some_and(|e| e == "gls")).collect();
    files.sort();
    assert!(files.len() >= 10, "corpus is missing");
    let mut failures = Vec::new();
    for f in &files {
        let vm = glass().arg("run").arg(f).output().expect("run vm");
        let native = glass().args(["run", "--native"]).arg(f).output().expect("run native");
        if let Err(e) = compare(f, &vm, &native).and_then(|()| check_leaks(f, &native)) {
            failures.push(e);
        }
    }
    assert!(failures.is_empty(), "{} of {} programs differ:\n\n{}", failures.len(), files.len(), failures.join("\n\n"));
}

/// The same corpus as release builds (`-O3`, no `ensures` checks): the optimizer must not
/// change what a program prints. Programs whose output depends on `ensures` are skipped.
#[test]
fn corpus_release_builds_match_the_vm() {
    if !native_available() {
        return;
    }
    let dir = root().join("crates/glass_codegen/tests/corpus");
    let mut files: Vec<PathBuf> =
        std::fs::read_dir(&dir).expect("corpus dir").map(|e| e.expect("entry").path()).filter(|p| p.extension().is_some_and(|e| e == "gls")).collect();
    files.sort();
    let tmp = std::env::temp_dir().join(format!("glass-release-corpus-{}", std::process::id()));
    std::fs::create_dir_all(&tmp).expect("tmp");
    let mut failures = Vec::new();
    for f in &files {
        if std::fs::read_to_string(f).is_ok_and(|s| s.contains("ensures")) {
            continue;
        }
        let exe = tmp.join(f.file_stem().expect("stem"));
        let built = glass().args(["build", "--release", "-o"]).arg(&exe).arg(f).output().expect("build");
        if !built.status.success() {
            failures.push(format!("{}: build failed\n{}", f.display(), String::from_utf8_lossy(&built.stderr)));
            continue;
        }
        let mut run = limited(Command::new(&exe));
        run.env("GLASS_RT_LEAKS", "1").stdin(std::process::Stdio::null());
        let native = run.output().expect("run binary");
        let vm = glass().arg("run").arg(f).output().expect("run vm");
        if let Err(e) = compare(f, &vm, &native).and_then(|()| check_leaks(f, &native)) {
            failures.push(e);
        }
    }
    let _ = std::fs::remove_dir_all(&tmp);
    assert!(failures.is_empty(), "{} of {} release builds differ:\n\n{}", failures.len(), files.len(), failures.join("\n\n"));
}

#[test]
fn examples_run_natively_like_on_the_vm() {
    if !native_available() {
        return;
    }
    let dir = root().join("examples");
    let mut files: Vec<PathBuf> =
        std::fs::read_dir(&dir).expect("examples dir").map(|e| e.expect("entry").path()).filter(|p| p.extension().is_some_and(|e| e == "gls")).collect();
    files.sort();
    let mut failures = Vec::new();
    for f in &files {
        let native = glass().args(["run", "--native"]).arg(f).output().expect("run native");
        let vm = glass().arg("run").arg(f).output().expect("run vm");
        if let Err(e) = compare(f, &vm, &native).and_then(|()| check_leaks(f, &native)) {
            failures.push(e);
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n\n"));
}

/// `glass test` output with the parts that may differ removed: the run time and the
/// `--native` in rerun hints.
fn normalize_test_output(out: &[u8]) -> String {
    String::from_utf8_lossy(out)
        .lines()
        .map(|l| {
            let l = l.replace("glass test --native ", "glass test ");
            match l.find("finished in ") {
                Some(i) => format!("{}finished in <time>", &l[..i]),
                None => l,
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Every example's tests, example and property tests alike, give the same report natively
/// as on the VM: the same cases, the same shrunk counterexamples, the same failures.
#[test]
fn example_tests_match_the_vm() {
    if !native_available() {
        return;
    }
    let dir = root().join("examples");
    let mut files: Vec<PathBuf> =
        std::fs::read_dir(&dir).expect("examples dir").map(|e| e.expect("entry").path()).filter(|p| p.extension().is_some_and(|e| e == "gls")).collect();
    files.sort();
    assert!(files.len() >= 10, "examples are missing");
    let mut failures = Vec::new();
    for f in &files {
        for seed in ["0", "7"] {
            let vm = glass().args(["test", "--seed", seed]).arg(f).output().expect("test vm");
            let native = glass().args(["test", "--native", "--seed", seed]).arg(f).output().expect("test native");
            let (a, b) = (normalize_test_output(&vm.stdout), normalize_test_output(&native.stdout));
            if a != b || vm.status.code() != native.status.code() {
                failures.push(format!(
                    "{} (seed {seed}): `glass test` differs (vm {:?}, native {:?})\n--- vm ---\n{a}\n--- native ---\n{b}\n--- native stderr ---\n{}",
                    f.display(),
                    vm.status.code(),
                    native.status.code(),
                    String::from_utf8_lossy(&native.stderr)
                ));
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n\n"));
}

/// Failing tests too: the same shrunk counterexample, power-assert values and panic report.
#[test]
fn failing_tests_report_like_the_vm() {
    if !native_available() {
        return;
    }
    let tmp = std::env::temp_dir().join(format!("glass-failing-tests-{}.gls", std::process::id()));
    std::fs::write(
        &tmp,
        "struct Range\n    requires lo <= hi\n{\n    lo: Int,\n    hi: Int,\n}\n\n\
         fn total(xs: List[Int]) -> Int {\n    xs.fold(0, fn(a, x) => a + x)\n}\n\n\
         test \"small sums\" for xs: List[Int] {\n    assert(total(xs) < 100)\n}\n\n\
         test \"ranges are narrow\" for r: Range {\n    assert(r.hi - r.lo < 50)\n}\n\n\
         test \"a panic\" {\n    let m: Map[String, Int] = Map.from([(\"a\", 1)])\n    print(\"before\")\n    print(m[\"b\"])\n}\n",
    )
    .expect("write");
    let vm = glass().args(["test"]).arg(&tmp).output().expect("test vm");
    let native = glass().args(["test", "--native"]).arg(&tmp).output().expect("test native");
    let _ = std::fs::remove_file(&tmp);
    assert_eq!(vm.status.code(), Some(1));
    assert_eq!(normalize_test_output(&vm.stdout), normalize_test_output(&native.stdout), "{}", String::from_utf8_lossy(&native.stderr));
}

/// A failed `assert` shows the same notes natively: the value of every part, even one whose
/// last other use came before the check (it must still be alive when the failure is
/// reported), and for `assert(a == b)` both sides and where they first differ.
#[test]
fn assert_notes_match_the_vm() {
    if !native_available() {
        return;
    }
    let tmp = std::env::temp_dir().join(format!("glass-assert-notes-{}.gls", std::process::id()));
    std::fs::write(
        &tmp,
        r#"struct Pt {
    x: Int,
    label: String,
}

fn scaled(xs: List[Int], k: Int) -> List[Int] {
    xs.map(fn(v) => v * k)
}

test "parts that die early" {
    let ys = scaled([1, 2, 3, 4], k: 1000)
    assert(ys.contains(5) || ys.len() > 10)
}

test "lists differ" {
    let xs = [1, 2, 3, 4]
    let ys = scaled(xs, k: 1).map(fn(v) => if v == 3 { 30 } else { v })
    assert(xs == ys)
}

test "strings differ" {
    let words = ["alpha", "beta"]
    let got = words.map(fn(w) => w.to_upper())
    assert(got == words)
}

test "structs differ" {
    let a = Pt { x: 2, label: "a long label that is not inline" }
    let b = Pt { x: 3, label: "another long label, not inline" }
    assert(a == b)
}

test "short circuit" {
    let xs = scaled([1, 2], k: 2)
    assert(xs.len() == 3 && xs == [2, 4, 6])
}

test "property" for n: Int in 0..100 {
    let half = n / 2
    assert(half * 2 == n)
}
"#,
    )
    .expect("write");
    let vm = glass().args(["test"]).arg(&tmp).output().expect("test vm");
    let native = glass().args(["test", "--native"]).arg(&tmp).output().expect("test native");
    let _ = std::fs::remove_file(&tmp);
    assert_eq!(vm.status.code(), Some(1));
    let vm_out = normalize_test_output(&vm.stdout);
    assert!(vm_out.contains("first difference at index 2: 3 vs 30"), "{vm_out}");
    assert!(vm_out.contains("field `label` differs"), "{vm_out}");
    assert_eq!(vm_out, normalize_test_output(&native.stdout), "{}", String::from_utf8_lossy(&native.stderr));
}

#[test]
fn build_writes_a_working_binary() {
    if !native_available() {
        return;
    }
    let tmp = std::env::temp_dir().join(format!("glass-build-test-{}", std::process::id()));
    std::fs::create_dir_all(&tmp).expect("tmp");
    let exe = tmp.join("fib");
    let src = root().join("crates/glass_codegen/tests/corpus/fib.gls");
    let out = glass().args(["build", "--release", "-o"]).arg(&exe).arg(&src).output().expect("build");
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let run = limited(Command::new(&exe)).output().expect("run binary");
    let vm = glass().arg("run").arg(&src).output().expect("run vm");
    assert_eq!(String::from_utf8_lossy(&run.stdout), String::from_utf8_lossy(&vm.stdout));
    let _ = std::fs::remove_dir_all(&tmp);
}

/// Effects run natively behind the VM's capability checks, with the grants baked in by
/// `glass build --allow` (and passed through by `glass run --native --allow`).
#[test]
fn grants_are_checked_and_baked_in() {
    if !native_available() {
        return;
    }
    let tmp = std::env::temp_dir().join(format!("glass-grants-{}", std::process::id()));
    std::fs::create_dir_all(&tmp).expect("tmp");
    let src = tmp.join("fs.gls");
    std::fs::write(&src, "use std.fs\n\nfn main() uses io, fs {\n    print(fs.read_text(\"data.txt\"))\n}\n").expect("write");
    std::fs::write(tmp.join("data.txt"), "hello").expect("write");
    let denied_vm = glass().arg("run").arg(&src).current_dir(&tmp).output().expect("run vm");
    let denied = glass().args(["run", "--native"]).arg(&src).current_dir(&tmp).output().expect("run native");
    assert_eq!(denied.status.code(), Some(101));
    assert_eq!(first_error_line(&denied.stderr), first_error_line(&denied_vm.stderr));
    assert!(first_error_line(&denied.stderr).is_some_and(|l| l.starts_with("error[R0009]")), "{}", String::from_utf8_lossy(&denied.stderr));
    let grant = format!("--allow=fs={}:read", tmp.display());
    let vm = glass().args(["run", &grant]).arg(&src).current_dir(&tmp).output().expect("run vm");
    let native = glass().args(["run", "--native", &grant]).arg(&src).current_dir(&tmp).output().expect("run native");
    compare(&src, &vm, &native).unwrap();
    assert_eq!(String::from_utf8_lossy(&native.stdout), "Ok(\"hello\")\n");
    let exe = tmp.join("fs");
    let built = glass().args(["build", &grant, "-o"]).arg(&exe).arg(&src).output().expect("build");
    assert!(built.status.success(), "{}", String::from_utf8_lossy(&built.stderr));
    let run = limited(Command::new(&exe)).current_dir(&tmp).output().expect("run binary");
    assert_eq!(String::from_utf8_lossy(&run.stdout), "Ok(\"hello\")\n", "{}", String::from_utf8_lossy(&run.stderr));
    let bad = glass().args(["build", "--allow", "fs=nowhere", "-o"]).arg(&exe).arg(&src).output().expect("build");
    assert_eq!(bad.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&bad.stderr).contains("E0904"));
    let _ = std::fs::remove_dir_all(&tmp);
}

/// Tasks on several threads (`glass run` uses a worker per core) share captured values,
/// return values derived from them, update Atoms, nest scopes and use one compiled Regex:
/// the output matches the VM's, and every value is freed (counts went atomic while tasks
/// ran).
#[test]
fn tasks_share_values_across_threads() {
    if !native_available() {
        return;
    }
    let mut failures = Vec::new();
    for (k, program) in [MT_PROGRAM, MT_REGEX_PROGRAM].iter().enumerate() {
        let src = std::env::temp_dir().join(format!("glass-mt-{}-{k}.gls", std::process::id()));
        std::fs::write(&src, program).expect("write");
        let vm = glass().arg("run").arg(&src).output().expect("run vm");
        for _ in 0..3 {
            let native = glass().args(["run", "--native"]).arg(&src).env("GLASS_RT_THREADS", "8").output().expect("run native");
            if let Err(e) = compare(&src, &vm, &native).and_then(|()| check_leaks(&src, &native)) {
                failures.push(e);
            }
        }
        let _ = std::fs::remove_file(&src);
    }
    assert!(failures.is_empty(), "{}", failures.join("\n\n"));
}

const MT_REGEX_PROGRAM: &str = r#"use std.regex

fn count(re: regex.Regex, k: Int) -> Int {
    var n = 0
    for i in 0..20000 {
        if re.is_match("id-${i * k}-x") {
            n += 1
        }
    }
    n
}

fn main() uses io {
    let re = regex.new(r"-\d*7\d*-").expect("pattern")
    let total = scope {
        let ts = (1..17).to_list().map(fn(k) => spawn count(re, k))
        ts.map(fn(t) => t.join()).sum()
    }
    let shown = (0..8).to_list().par_map(fn(i) => "${re.find_all("a7b-${i}7-")}:${i}")
    print(total)
    print(shown.join(","))
}
"#;

const MT_PROGRAM: &str = r#"use std.sync.{Atom}

struct Rec {
    name: String,
    tags: List[String],
    score: Int,
}

fn make(n: Int) -> List[Rec] {
    (0..n).to_list().map(fn(i) => Rec { name: "rec-${i}-with-a-long-name", tags: ["t${i % 7}", "u${i % 3}"], score: i * 37 % 101 })
}

fn work(recs: List[Rec], k: Int) -> List[String] {
    var out: List[String] = []
    for r in recs {
        if r.score % 16 == k {
            out.push(r.name + "/" + r.tags[0])
        }
    }
    out
}

fn main() uses io, state {
    let recs = make(20000)
    let counter = Atom.new(0)
    let empty: Map[String, Int] = [:]
    let names = Atom.new(empty)
    let results = scope {
        let tasks = (0..16).to_list().map(fn(k) => spawn {
            let mine = work(recs, k)
            for _s in mine {
                counter.update(fn(c) => c + 1)
            }
            names.update(fn(m) => {
                var m2 = m
                m2["k${k}"] = mine.len()
                m2
            })
            mine
        })
        tasks.map(fn(t) => t.join())
    }
    var total = 0
    for r in results {
        total += r.len()
    }
    print("total ${total} counter ${counter.get()}")
    let m = names.get()
    print(m.len())
    let lens = (0..16).to_list().map(fn(k) => m["k${k}"])
    print(lens)
    let squares = (0..100000).to_list().par_map(fn(i) => "${i * i}")
    print(squares.len())
    print(squares[99999])
    let joined = (0..2000).to_list().par_map(fn(i) => recs[i].tags.join(","))
    print(joined[1999])
    // nested scopes and sharing of a captured list
    let sums = scope {
        let ts = (0..8).to_list().map(fn(w) => spawn {
            let inner = scope {
                let a = spawn recs.filter(fn(r) => r.score == w).len()
                let b = spawn recs.map(fn(r) => r.tags[1]).filter(fn(t) => t == "u${w % 3}").len()
                a.join() + b.join()
            }
            inner
        })
        ts.map(fn(t) => t.join())
    }
    print(sums)
}
"#;
