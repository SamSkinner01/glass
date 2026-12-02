//! `glass test --native`: a test executable runs one test per process (`exe K SEED`)
//! through `glass_vm`'s own test runner ([`glass_vm::proptest::run_test_with`]), so cases,
//! edge cases, shrinking, counterexamples and reports are the VM's (ADR-237). Each call
//! into Glass runs as a task, so a panic fails the case instead of ending the process.
//!
//! The outcome goes to the record file (`GLASS_RT_RECORD_FD`) as one JSON object:
//! `{"report": {name, passed, cases, failure, panic_code, counterexample}}`, where
//! `failure` is a Diagnostic with its file as an index into the program's sources.

use crate::panic::PanicRecord;
use crate::reflect::reflect;
use crate::start::source;
use glass_diag::{Diagnostic, SourceFile, Span};
use glass_ir::FuncId;
use glass_runtime::random::Rng;
use glass_vm::proptest::{name_hash, run_test_with, TestHost};
use glass_vm::{Failure, PanicReport, TraceFrame, Value};
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

/// The program's sources, as the VM's module has them.
pub fn files() -> Vec<Arc<SourceFile>> {
    let n = crate::start::program_info().map_or(0, |i| i.nsrcs as usize);
    (0..n).filter_map(source).collect()
}

/// The VM's report for a native panic.
pub fn panic_report(rec: &PanicRecord, files: &[Arc<SourceFile>]) -> PanicReport {
    let mut p = PanicReport::new(rec.code, rec.message.clone());
    if let Some((f, s, e)) = rec.place {
        p.file = files.get(f as usize).cloned();
        p.span = Span::new(s as usize, e as usize);
    }
    p.notes = rec.notes.clone();
    if rec.complete {
        // As the VM keeps them: the innermost TRACE_HEAD and outermost TRACE_TAIL frames.
        let n = rec.frames.len();
        let (head, tail) = (glass_vm::report::TRACE_HEAD, glass_vm::report::TRACE_TAIL);
        let keep: Vec<(usize, &String)> = if n > head + tail {
            p.omitted = n - head - tail;
            rec.frames.iter().enumerate().filter(|(i, _)| *i < head || *i >= n - tail).collect()
        } else {
            rec.frames.iter().enumerate().collect()
        };
        for (i, f) in keep {
            let mut fr = TraceFrame { function: f.clone(), file: None, span: Span::default(), args: Vec::new() };
            if i == 0 {
                fr.file = p.file.clone();
                fr.span = p.span;
            }
            p.trace.push(fr);
        }
    } else if let Some(t) = rec.trace() {
        p.notes.push(t);
    }
    p
}

/// A failure of a call into Glass.
pub fn failure(rec: &PanicRecord, files: &[Arc<SourceFile>]) -> Failure {
    match rec.exit {
        Some(c) => Failure::Exit(c),
        None => Failure::Panic(Box::new(panic_report(rec, files))),
    }
}

struct Host {
    files: Vec<Arc<SourceFile>>,
}

impl TestHost for Host {
    fn call(&mut self, f: FuncId, args: Vec<Value>) -> Result<Value, Failure> {
        let out: Rc<RefCell<Option<Value>>> = Rc::new(RefCell::new(None));
        let o = out.clone();
        let r = crate::sched::run_catching(Box::new(move || {
            let v = unsafe { reflect().call(f, &args) };
            *o.borrow_mut() = Some(v);
        }));
        match r {
            Ok(()) => Ok(out.borrow_mut().take().unwrap_or(Value::Unit)),
            Err(rec) => Err(failure(&rec, &self.files)),
        }
    }
}

fn diag_json(d: &Diagnostic, files: &[Arc<SourceFile>]) -> serde_json::Value {
    let file = d.file.as_ref().and_then(|f| files.iter().position(|g| Arc::ptr_eq(f, g) || g.name == f.name));
    serde_json::json!({
        "code": d.code,
        "message": d.message,
        "file": file,
        "start": d.span.start,
        "end": d.span.end,
        "labels": d.labels.iter().map(|(s, t)| serde_json::json!([s.start, s.end, t])).collect::<Vec<_>>(),
        "notes": d.notes,
    })
}

/// Runs test `k` with `seed` and records the outcome. Returns the exit status.
pub fn run(k: usize, seed: u64) -> i32 {
    let r = reflect();
    let Some(test) = r.tests.get(k) else { return 2 };
    let files = files();
    // As `Vm::run_test`: random and the scheduler start from `seed ^ hash(name)`.
    let mixed = seed ^ name_hash(&test.name);
    *crate::state::state().rng() = Rng::from_seed(mixed);
    crate::sched::reseed(mixed);
    let mut host = Host { files: files.clone() };
    let report = run_test_with(&mut host, &r.types, &files, test, seed);
    crate::show::flush_stdout();
    let rec = serde_json::json!({ "report": {
        "name": report.name,
        "passed": report.passed,
        "cases": report.cases,
        "failure": report.failure.as_ref().map(|d| diag_json(d, &files)),
        "panic_code": report.panic.as_ref().map(|p| p.code),
        "counterexample": report.counterexample,
    }});
    crate::start::write_test_record(&rec.to_string());
    0
}
