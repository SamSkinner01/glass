//! `glass_vm`: the bytecode virtual machine behind `glass run` and `glass test`
//! (PROMPT.md §9, Phases 4 and 7).
//!
//! # Pipeline
//!
//! [`Program::new`] verifies a [`glass_ir::Module`] and compiles each function to a
//! [`bytecode::Proto`]; [`Vm::new`] pairs a program with a [`glass_runtime::Runtime`]; then
//! [`Vm::run_main`], [`Vm::call`] or [`Vm::run_tests`] run it.
//!
//! # Design
//!
//! * **Values** ([`Value`]) are 16 bytes: unboxed scalars, and `Rc` heap data with
//!   copy-on-write (`Rc::make_mut`) at every level of a place, so `m[k].push(x)` is in place
//!   when nothing else holds the map. Drop, `==`, hashing and Show are iterative.
//! * **Bytecode** is register-based (as in Lua 5): IR local `i` is register `i`, calls use
//!   overlapping register windows, and instructions are type-specialized (`AddI` checks
//!   overflow, `AddF` doesn't), with fused compare-and-branch and small-constant forms.
//! * **No Rust recursion for Glass calls**: frames live on a heap stack, and stdlib
//!   functions that call back into Glass (`map`, `sorted_by`, `Map.update`, invariant
//!   checks) are resumable *native frames* ([`native`]). 100,000-deep recursion is fine;
//!   the limit ([`VmOptions::max_frames`]) panics with R0012.
//! * **Tasks** are M:1 green threads with structured scopes ([`sched`]): a panicking task
//!   cancels its siblings and its scope re-raises the panic. Under `glass test` a seeded
//!   scheduler makes interleavings reproducible.
//! * **Blocking effects** (I/O, `proc.run`) run on a pool of helper threads and park only the
//!   calling task; `sleep` parks it on a timer heap; servers run a task per request
//!   ([`reactor`], [`servers`]). Under `glass test` blocking calls run inline instead, so a
//!   seed still replays exactly. `par_map` runs bounded worker tasks (`native::ParMap`).
//! * **Panics** carry an R-code, a location and a stack trace with argument values
//!   ([`PanicReport`], convertible to a [`glass_diag::Diagnostic`]).
//! * **Tests**: example and property tests with edge cases, ranges, `requires`, struct
//!   invariants and deterministic shrinking ([`proptest`]).

pub mod bytecode;
pub mod codec;
pub mod compile;
pub mod host;
pub mod intrinsics;
pub mod native;
pub mod place;
pub mod proptest;
pub mod reactor;
pub mod report;
pub mod sched;
pub mod servers;
pub mod show;
pub mod value;
pub mod vm;

pub use compile::CompileError;
pub use proptest::TestReport;
pub use report::{Failure, PanicReport, TraceFrame};
pub use value::Value;
pub use vm::{Program, Vm, VmOptions};

/// How `main` ended.
#[derive(Clone, Debug)]
pub struct MainOutcome {
    /// 0: success; 1: `main` returned `Err` (already printed as `error: ...` on stderr);
    /// 101: a panic (in `panic`, for the caller to print); other: an explicit exit.
    pub exit_code: i32,
    pub panic: Option<Box<PanicReport>>,
}

impl Vm {
    /// Runs `main` (with `args` if it takes `List[String]`). An `Err` returned by `main` is
    /// printed to stderr as `error: <Show of the error>`.
    pub fn run_main(&mut self, args: &[String]) -> MainOutcome {
        let prog = self.prog.clone();
        let Some(main) = prog.module.main else {
            let r = PanicReport::new("R0001", "the program has no `main` function");
            return MainOutcome {
                exit_code: 101,
                panic: Some(Box::new(r)),
            };
        };
        let f = prog.module.func(main);
        let argv = if f.nparams == 1 {
            vec![Value::list(
                args.iter().map(|a| Value::str(a.clone())).collect(),
            )]
        } else {
            Vec::new()
        };
        match self.call(main, argv) {
            Ok(v) => {
                let types = &prog.module.types;
                if let (Some((_, err_ty)), Value::Enum(glass_ir::RESULT_ERR, Some(p))) =
                    (types.result_parts(f.ret), &v)
                {
                    let shown = show::show(types, &p.0[0], err_ty);
                    self.rt.stdio.eprint(&format!("error: {shown}"));
                    return MainOutcome {
                        exit_code: 1,
                        panic: None,
                    };
                }
                MainOutcome {
                    exit_code: 0,
                    panic: None,
                }
            }
            Err(Failure::Exit(code)) => MainOutcome {
                exit_code: code,
                panic: None,
            },
            Err(Failure::Panic(p)) => MainOutcome {
                exit_code: 101,
                panic: Some(p),
            },
        }
    }
}
