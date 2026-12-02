//! `glass test [PATH] [--filter TEXT] [--seed N] [--allow ...] [--json]`: runs every test
//! (or those whose name contains TEXT) on the VM, each in a fresh test runtime (frozen
//! clock, seeded random, a temporary fs root) with the deterministic scheduler.
//!
//! Human output follows `cargo test`: one line per test, then each failure (power-assert
//! values, the shrunk counterexample and its seed, the stack trace, captured output), then
//! a summary. `--json` prints one object per test (failures as Diagnostics) and a summary
//! object. Exit status 1 if any test failed.

use crate::cmd::run::{load, setup_error};
use crate::output::Ctx;
use glass_diag::{render_human, render_json_value};
use glass_runtime::io::Stdio;
use glass_runtime::Runtime;
use glass_vm::{TestReport, Vm, VmOptions};
use std::io::IsTerminal;
use std::time::Instant;

/// The seed when `--seed` isn't given: tests are deterministic by default.
pub const DEFAULT_SEED: u64 = 0;

#[derive(clap::Args)]
pub struct Args {
    /// File or directory (default: the current package).
    pub path: Option<String>,
    /// Only run tests whose name contains TEXT.
    #[arg(long)]
    pub filter: Option<String>,
    /// Seed for property tests, `random` and the task scheduler (a failure prints it).
    #[arg(long)]
    pub seed: Option<u64>,
    /// Fail a test (T0004) that runs longer than this many milliseconds; 0 means no limit.
    #[arg(long = "timeout-ms", default_value_t = 10_000)]
    pub timeout_ms: u64,
    /// Grant a capability to the tests (net, env and proc are denied otherwise).
    #[arg(long = "allow")]
    pub allow: Vec<String>,
    #[arg(long)]
    pub native: bool,
    /// Which contracts to check (a test's own `requires` always filters its inputs).
    #[arg(long, value_enum, default_value_t = crate::cmd::Contracts::All)]
    pub contracts: crate::cmd::Contracts,
}

struct Outcome {
    report: TestReport,
    stdout: String,
    stderr: String,
    millis: f64,
}

pub fn run(ctx: &Ctx, args: Args) -> u8 {
    if args.native {
        return native::run(ctx, &args);
    }
    let prog = match load(ctx, args.path.as_deref(), args.contracts.apply(glass_lower::LowerOptions::test())) {
        Ok(p) => p,
        Err(code) => return code,
    };
    let seed = args.seed.unwrap_or(DEFAULT_SEED);
    let tests = &prog.module.tests;
    let selected: Vec<usize> =
        (0..tests.len()).filter(|&i| args.filter.as_deref().is_none_or(|f| tests[i].name.contains(f))).collect();
    let filtered_out = tests.len() - selected.len();
    let started = Instant::now();
    if !ctx.json {
        println!("\nrunning {} test{}", selected.len(), if selected.len() == 1 { "" } else { "s" });
    }
    let mut outcomes = Vec::new();
    for i in selected {
        let rt = match Runtime::for_test(&args.allow, seed) {
            Ok(rt) => rt.with_stdio(Stdio::captured("")),
            Err(e) => return setup_error(ctx, e),
        };
        let mut vm = Vm::new(prog.clone(), rt, VmOptions { sched_seed: Some(seed), test_timeout: (args.timeout_ms > 0).then(|| std::time::Duration::from_millis(args.timeout_ms)), ..VmOptions::default() });
        let t0 = Instant::now();
        let report = vm.run_test(i, seed);
        let millis = t0.elapsed().as_secs_f64() * 1000.0;
        let o = Outcome { report, stdout: vm.runtime().stdio.take_stdout(), stderr: vm.runtime().stdio.take_stderr(), millis };
        if ctx.json {
            print_json(&o);
        } else {
            let status = if o.report.passed { "ok" } else { "FAILED" };
            if o.report.cases > 1 {
                println!("test {} ... {status} ({} cases)", o.report.name, o.report.cases);
            } else {
                println!("test {} ... {status}", o.report.name);
            }
        }
        outcomes.push(o);
    }
    let passed = outcomes.iter().filter(|o| o.report.passed).count();
    let failed = outcomes.len() - passed;
    let secs = started.elapsed().as_secs_f64();
    if ctx.json {
        println!(
            "{}",
            serde_json::json!({ "summary": {
                "passed": passed, "failed": failed, "filtered_out": filtered_out,
                "seed": seed, "duration_ms": (secs * 1000.0).round() as u64,
            } })
        );
    } else {
        print_failures(&outcomes, seed);
        let result = if failed == 0 { "ok" } else { "FAILED" };
        println!("\ntest result: {result}. {passed} passed; {failed} failed; {filtered_out} filtered out; finished in {secs:.2}s\n");
    }
    if failed > 0 {
        1
    } else {
        0
    }
}

fn print_json(o: &Outcome) {
    let r = &o.report;
    let failure = r.failure.as_ref().map(render_json_value);
    println!(
        "{}",
        serde_json::json!({
            "test": r.name,
            "status": if r.passed { "passed" } else { "failed" },
            "cases": r.cases,
            "seed": r.seed,
            "duration_ms": (o.millis * 1000.0).round() / 1000.0,
            "failure": failure,
            "panic_code": r.panic.as_ref().map(|p| p.code),
            "counterexample": r.counterexample,
            "stdout": o.stdout,
            "stderr": o.stderr,
        })
    );
}

fn print_failures(outcomes: &[Outcome], seed: u64) {
    let failed: Vec<&Outcome> = outcomes.iter().filter(|o| !o.report.passed).collect();
    if failed.is_empty() {
        return;
    }
    let color = std::io::stdout().is_terminal() && std::env::var_os("NO_COLOR").is_none();
    println!("\nfailures:");
    for o in &failed {
        let r = &o.report;
        println!("\n---- {} ----", r.name);
        if let Some(d) = &r.failure {
            println!("{}", render_human(d, color).trim_end());
        }
        if !o.stdout.is_empty() {
            println!("---- {} stdout ----\n{}", r.name, o.stdout.trim_end());
        }
        if !o.stderr.is_empty() {
            println!("---- {} stderr ----\n{}", r.name, o.stderr.trim_end());
        }
        println!("rerun: glass test --filter {:?} --seed {seed}", r.name);
    }
    println!("\nfailures:");
    for o in &failed {
        println!("    {}", o.report.name);
    }
}

/// `glass test --native`: one test executable; each test runs in its own child process
/// (`exe K SEED`) with its own temporary fs root, locked down by the OS sandbox with the
/// grants plus that root. The child runs the test through the VM's own test runner (linked
/// into the runtime), so cases, shrinking and reports match the VM's, and writes the
/// outcome as JSON to an inherited file descriptor. Output has the same shape as on the VM.
mod native {
    use super::{Args, DEFAULT_SEED};
    use crate::cmd::build::{exit_code, TempDir};
    use crate::output::Ctx;
    use glass_diag::{render_human, render_json_value, Diagnostic, Span};
    use glass_ir::{FileId, Module, TestDef};
    use glass_lower::{LowerOptions, Target};
    use std::io::IsTerminal;
    use std::os::unix::process::CommandExt;
    use std::path::Path;
    use std::time::{Duration, Instant};

    struct Outcome {
        name: String,
        cases: u32,
        failure: Option<Diagnostic>,
        panic_code: Option<String>,
        counterexample: Option<Vec<String>>,
        stdout: String,
        stderr: String,
        millis: f64,
    }

    /// The fd the child writes its record to (`GLASS_RT_RECORD_FD`).
    const RECORD_FD: i32 = 3;

    fn unsupported(ctx: &Ctx, m: &Module, feature: &str, file: Option<FileId>, span: Span) -> u8 {
        let mut d = Diagnostic::new("E0920", format!("the native backend doesn't support {feature} yet"));
        if let Some(f) = file {
            d = d.at(m.file(f), span);
        }
        ctx.report(&[d.note("run the tests on the VM instead: `glass test` (without `--native`)")]);
        2
    }

    pub fn run(ctx: &Ctx, args: &Args) -> u8 {
        if let Err(e) = glass_runtime::caps::Capabilities::from_flags(&args.allow) {
            ctx.report(&[Diagnostic::new("E0904", e.to_string())]);
            return 1;
        }
        let opts = args.contracts.apply(LowerOptions { target: Target::Test, check_ensures: true, check_requires: true });
        let module = match crate::cmd::run::load_module(ctx, args.path.as_deref(), opts) {
            Ok(m) => m,
            Err(code) => return code,
        };
        let seed = args.seed.unwrap_or(DEFAULT_SEED);
        let tests = &module.tests;
        let selected: Vec<usize> =
            (0..tests.len()).filter(|&i| args.filter.as_deref().is_none_or(|f| tests[i].name.contains(f))).collect();
        let dir = match TempDir::new() {
            Ok(d) => d,
            Err(e) => {
                ctx.error(&format!("can't create a temporary directory: {e}"));
                return 2;
            }
        };
        let exe = dir.0.join("tests");
        let bo = glass_codegen::BuildOptions {
            release: false,
            native_cpu: false,
            emit_ir: None,
            grants: args.allow.clone(),
            seed: None,
        };
        if let Err(e) = glass_codegen::build_test_executable(&module, &selected, &exe, &bo) {
            match e {
                glass_codegen::BuildError::Unsupported(u) => return unsupported(ctx, &module, &u.feature, u.file, u.span),
                other => ctx.error(&other.to_string()),
            }
            return 2;
        }
        let filtered_out = tests.len() - selected.len();
        let timeout = (args.timeout_ms > 0).then(|| Duration::from_millis(args.timeout_ms));
        let started = Instant::now();
        if !ctx.json {
            println!("\nrunning {} test{}", selected.len(), if selected.len() == 1 { "" } else { "s" });
        }
        let mut outcomes = Vec::new();
        for (k, &i) in selected.iter().enumerate() {
            let o = match run_one(&module, &tests[i], &exe, k, seed, &dir.0, timeout) {
                Ok(o) => o,
                Err(e) => {
                    ctx.error(&format!("can't run the test executable: {e}"));
                    return 2;
                }
            };
            if ctx.json {
                println!(
                    "{}",
                    serde_json::json!({
                        "test": o.name,
                        "status": if o.failure.is_none() { "passed" } else { "failed" },
                        "cases": o.cases,
                        "seed": seed,
                        "duration_ms": (o.millis * 1000.0).round() / 1000.0,
                        "failure": o.failure.as_ref().map(render_json_value),
                        "panic_code": o.panic_code,
                        "counterexample": o.counterexample,
                        "stdout": o.stdout,
                        "stderr": o.stderr,
                    })
                );
            } else {
                let status = if o.failure.is_none() { "ok" } else { "FAILED" };
                if o.cases > 1 {
                    println!("test {} ... {status} ({} cases)", o.name, o.cases);
                } else {
                    println!("test {} ... {status}", o.name);
                }
            }
            outcomes.push(o);
        }
        let failed = outcomes.iter().filter(|o| o.failure.is_some()).count();
        let passed = outcomes.len() - failed;
        let secs = started.elapsed().as_secs_f64();
        if ctx.json {
            println!(
                "{}",
                serde_json::json!({ "summary": {
                    "passed": passed, "failed": failed, "filtered_out": filtered_out,
                    "seed": seed, "duration_ms": (secs * 1000.0).round() as u64,
                } })
            );
        } else {
            print_failures(&outcomes, seed);
            let result = if failed == 0 { "ok" } else { "FAILED" };
            println!("\ntest result: {result}. {passed} passed; {failed} failed; {filtered_out} filtered out; finished in {secs:.2}s\n");
        }
        if failed > 0 {
            1
        } else {
            0
        }
    }

    /// A Diagnostic from the child's JSON (its file is an index into the module's sources).
    fn diag_from(m: &Module, v: &serde_json::Value) -> Diagnostic {
        let code: &'static str = Box::leak(v["code"].as_str().unwrap_or("T0001").to_string().into_boxed_str());
        let mut d = Diagnostic::new(code, v["message"].as_str().unwrap_or(""));
        if let Some(f) = v["file"].as_u64() {
            if (f as usize) < m.files.len() {
                let span = Span::new(v["start"].as_u64().unwrap_or(0) as usize, v["end"].as_u64().unwrap_or(0) as usize);
                d = d.at(m.file(FileId(f as u32)), span);
            }
        }
        for l in v["labels"].as_array().into_iter().flatten() {
            let span = Span::new(l[0].as_u64().unwrap_or(0) as usize, l[1].as_u64().unwrap_or(0) as usize);
            d = d.label(span, l[2].as_str().unwrap_or(""));
        }
        for n in v["notes"].as_array().into_iter().flatten() {
            d = d.note(n.as_str().unwrap_or(""));
        }
        d
    }

    /// The VM's report for a panic the child recorded (outside the test runner: a stack
    /// overflow, an internal error).
    fn panic_report(m: &Module, r: &serde_json::Value) -> glass_vm::PanicReport {
        let code: &'static str = Box::leak(r["code"].as_str().unwrap_or("R0001").to_string().into_boxed_str());
        let mut p = glass_vm::PanicReport::new(code, r["message"].as_str().unwrap_or(""));
        if let Some(f) = r["file"].as_u64() {
            if (f as usize) < m.files.len() {
                p.file = Some(m.file(FileId(f as u32)).clone());
                p.span = Span::new(r["start"].as_u64().unwrap_or(0) as usize, r["end"].as_u64().unwrap_or(0) as usize);
            }
        }
        p.notes = r["notes"].as_array().into_iter().flatten().map(|n| n.as_str().unwrap_or("").to_string()).collect();
        if let Some(t) = r["trace"].as_str() {
            p.notes.push(t.to_string());
        }
        p
    }

    /// Runs test number `k` of the executable with its output in files (no pipes to drain),
    /// its record on fd 3, its own fs root, and the deadline enforced by killing it.
    #[allow(clippy::too_many_arguments)]
    fn run_one(m: &Module, test: &TestDef, exe: &Path, k: usize, seed: u64, dir: &Path, timeout: Option<Duration>) -> std::io::Result<Outcome> {
        let out_path = dir.join(format!("{k}.out"));
        let err_path = dir.join(format!("{k}.err"));
        let rec_path = dir.join(format!("{k}.record.json"));
        let root = glass_runtime::runtime::TempRoot::new("test")?;
        let rec = std::fs::File::create(&rec_path)?;
        let t0 = Instant::now();
        let mut cmd = std::process::Command::new(exe);
        cmd.arg(k.to_string())
            .arg(seed.to_string())
            .env("GLASS_RT_RECORD_FD", RECORD_FD.to_string())
            .env("GLASS_RT_TEST_ROOT", root.path())
            .stdin(std::process::Stdio::null())
            .stdout(std::fs::File::create(&out_path)?)
            .stderr(std::fs::File::create(&err_path)?);
        {
            use std::os::fd::AsRawFd;
            let fd = rec.as_raw_fd();
            unsafe {
                cmd.pre_exec(move || {
                    // dup2 onto itself keeps close-on-exec: clear it instead.
                    let r = if fd == RECORD_FD { libc::fcntl(fd, libc::F_SETFD, 0) } else { libc::dup2(fd, RECORD_FD) };
                    if r < 0 {
                        return Err(std::io::Error::last_os_error());
                    }
                    Ok(())
                });
            }
        }
        let mut child = cmd.spawn()?;
        drop(rec);
        let mut timed_out = false;
        let status = loop {
            if let Some(s) = child.try_wait()? {
                break s;
            }
            if timeout.is_some_and(|t| t0.elapsed() >= t) {
                let _ = child.kill();
                timed_out = true;
                break child.wait()?;
            }
            std::thread::sleep(Duration::from_millis(1).max(t0.elapsed() / 50).min(Duration::from_millis(20)));
        };
        let millis = t0.elapsed().as_secs_f64() * 1000.0;
        drop(root);
        let stdout = String::from_utf8_lossy(&std::fs::read(&out_path).unwrap_or_default()).into_owned();
        let stderr = String::from_utf8_lossy(&std::fs::read(&err_path).unwrap_or_default()).into_owned();
        let record: Option<serde_json::Value> =
            std::fs::read_to_string(&rec_path).ok().and_then(|t| serde_json::from_str(&t).ok());
        let name = test.name.clone();
        let mut o = Outcome { name: name.clone(), cases: 1, failure: None, panic_code: None, counterexample: None, stdout, stderr, millis };
        let mut report = glass_vm::TestReport {
            name: name.clone(),
            passed: true,
            cases: 1,
            seed,
            failure: None,
            panic: None,
            counterexample: None,
        };
        if timed_out {
            let ms = timeout.map(|t| t.as_millis()).unwrap_or(0);
            let mut p = glass_vm::PanicReport::new("T0004", format!("the test ran longer than {ms} ms"));
            p.notes.push("raise the limit with `glass test --timeout-ms N`".into());
            glass_vm::proptest::fail_example(&m.files, &mut report, test, glass_vm::Failure::Panic(Box::new(p)));
        } else if let Some(r) = record.as_ref().map(|r| &r["report"]).filter(|r| r.is_object()) {
            o.cases = r["cases"].as_u64().unwrap_or(1) as u32;
            if !r["passed"].as_bool().unwrap_or(false) {
                report.passed = false;
                report.failure = Some(diag_from(m, &r["failure"]));
                o.panic_code = r["panic_code"].as_str().map(str::to_string);
                o.counterexample =
                    r["counterexample"].as_array().map(|a| a.iter().map(|x| x.as_str().unwrap_or("").to_string()).collect());
            }
        } else if let Some(p) = record.as_ref().map(|r| &r["panic"]).filter(|r| r.is_object()) {
            let f = match p["exit"].as_i64() {
                Some(c) => glass_vm::Failure::Exit(c as i32),
                None => glass_vm::Failure::Panic(Box::new(panic_report(m, p))),
            };
            glass_vm::proptest::fail_example(&m.files, &mut report, test, f);
        } else {
            let c = exit_code(status);
            let mut d = Diagnostic::new("T0001", format!("test \"{name}\" failed: the program exited with status {c}"));
            if let Some(f) = test.file {
                d = d.at(m.file(f), test.span);
            }
            report.passed = false;
            report.failure = Some(d);
        }
        if !report.passed {
            if o.panic_code.is_none() {
                o.panic_code = report.panic.as_ref().map(|p| p.code.to_string());
            }
            o.failure = report.failure;
        }
        Ok(o)
    }

    fn print_failures(outcomes: &[Outcome], seed: u64) {
        let failed: Vec<&Outcome> = outcomes.iter().filter(|o| o.failure.is_some()).collect();
        if failed.is_empty() {
            return;
        }
        let color = std::io::stdout().is_terminal() && std::env::var_os("NO_COLOR").is_none();
        println!("\nfailures:");
        for o in &failed {
            println!("\n---- {} ----", o.name);
            if let Some(d) = &o.failure {
                println!("{}", render_human(d, color).trim_end());
            }
            if !o.stdout.is_empty() {
                println!("---- {} stdout ----\n{}", o.name, o.stdout.trim_end());
            }
            if !o.stderr.is_empty() {
                println!("---- {} stderr ----\n{}", o.name, o.stderr.trim_end());
            }
            println!("rerun: glass test --native --filter {:?} --seed {seed}", o.name);
        }
        println!("\nfailures:");
        for o in &failed {
            println!("    {}", o.name);
        }
    }
}
