//! Helpers for the end-to-end tests: check, lower and run Glass source on the VM.
#![allow(dead_code)]

use glass_check::{check_source, CheckOptions};
use glass_lower::{lower, LowerOptions};
use glass_runtime::io::Stdio;
use glass_runtime::Runtime;
use glass_vm::{PanicReport, Program, TestReport, Vm, VmOptions};
use std::rc::Rc;

/// What a run produced.
pub struct Run {
    pub stdout: String,
    pub stderr: String,
    pub exit: i32,
    pub panic: Option<Box<PanicReport>>,
}

/// Checks and lowers `src`, panicking with the diagnostics if it doesn't check.
pub fn module(src: &str, opts: &LowerOptions) -> glass_ir::Module {
    let c = check_source("main.gls", src, CheckOptions::default());
    let errs: Vec<String> = c
        .diagnostics
        .iter()
        .filter(|d| d.is_error())
        .map(|d| {
            let line = d.file.as_ref().map(|f| f.position(d.span.start).line).unwrap_or(0);
            format!("{} line {line}: {}", d.code, d.message)
        })
        .collect();
    assert!(errs.is_empty(), "the program has errors:\n{}", errs.join("\n"));
    lower(&c, opts).unwrap_or_else(|e| panic!("lowering failed: {e}"))
}

/// Runs `main` with captured stdio, test-style (frozen clock, seeded random).
pub fn run_args(src: &str, args: &[&str]) -> Run {
    let m = module(src, &LowerOptions::run());
    let prog = Rc::new(Program::new(m).unwrap_or_else(|e| panic!("{e}")));
    let rt = Runtime::for_test(&[] as &[&str], 7).expect("runtime").with_stdio(Stdio::captured(""));
    let mut vm = Vm::new(prog, rt, VmOptions::default());
    let args: Vec<String> = args.iter().map(|s| s.to_string()).collect();
    let out = vm.run_main(&args);
    Run {
        stdout: vm.runtime().stdio.take_stdout(),
        stderr: vm.runtime().stdio.take_stderr(),
        exit: out.exit_code,
        panic: out.panic,
    }
}

pub fn run(src: &str) -> Run {
    run_args(src, &[])
}

/// Runs `main` and returns stdout, failing the test on a panic or a non-zero exit.
pub fn output(src: &str) -> String {
    let r = run(src);
    if let Some(p) = &r.panic {
        panic!("the program panicked: {}\nstdout:\n{}", p.render(), r.stdout);
    }
    assert_eq!(r.exit, 0, "exit status (stderr: {})", r.stderr);
    r.stdout
}

/// Runs every test of `src` with `seed`, each in a fresh test runtime.
pub fn tests(src: &str, seed: u64) -> Vec<TestReport> {
    let m = module(src, &LowerOptions::test());
    let prog = Rc::new(Program::new(m).unwrap_or_else(|e| panic!("{e}")));
    let n = prog.module.tests.len();
    (0..n)
        .map(|i| {
            let rt = Runtime::for_test(&[] as &[&str], seed).expect("runtime").with_stdio(Stdio::captured(""));
            let mut vm = Vm::new(prog.clone(), rt, VmOptions { sched_seed: Some(seed), ..VmOptions::default() });
            vm.run_test(i, seed)
        })
        .collect()
}
