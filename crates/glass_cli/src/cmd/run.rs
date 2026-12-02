//! `glass run [FILE] [--allow ...] [--seed N] [-- ARGS]`: check, lower and run `main` on the
//! bytecode VM (PROMPT.md §4.6, §5).
//!
//! Exit status: 0 on success, 1 when `main` returns `Err(e)` (printed as `error: e`) or the
//! program doesn't check, 101 on a panic (printed with its stack trace; a Diagnostic line on
//! stdout with `--json`), 2 for internal errors. With `--native` the program is compiled
//! with LLVM (a dev build with the grants and seed baked in, see `build.rs`) and run as a
//! child process; its exit status is passed through, and a program the native backend can't
//! compile exits with 2.

use crate::output::Ctx;
use glass_check::{check_path, CheckOptions};
use glass_diag::{render_json, Diagnostic};
use glass_lower::{lower, LowerOptions, Target};
use glass_runtime::runtime::SetupError;
use glass_runtime::Runtime;
use glass_vm::{Program, Vm, VmOptions};
use std::path::PathBuf;
use std::rc::Rc;

#[derive(clap::Args)]
pub struct Args {
    /// File to run (default: the package's main).
    pub file: Option<String>,
    /// Grant a capability, e.g. fs=./data or net=api.example.com. Repeatable.
    #[arg(long = "allow")]
    pub allow: Vec<String>,
    /// Seed for `std.random`, so a run can be repeated.
    #[arg(long)]
    pub seed: Option<u64>,
    /// Compile to native code first.
    #[arg(long)]
    pub native: bool,
    /// Which contracts to check at run time.
    #[arg(long, value_enum, default_value_t = crate::cmd::Contracts::All)]
    pub contracts: crate::cmd::Contracts,
    /// Arguments passed to main.
    #[arg(last = true)]
    pub args: Vec<String>,
}

/// Checks PATH (default: the current package) and lowers it with `opts`. On failure the
/// problems are reported and the exit status is returned.
pub(crate) fn load(ctx: &Ctx, path: Option<&str>, opts: LowerOptions) -> Result<Rc<Program>, u8> {
    let module = load_module(ctx, path, opts)?;
    match Program::new(module) {
        Ok(p) => Ok(Rc::new(p)),
        Err(e) => {
            ctx.error(&format!("internal error: {e}"));
            Err(2)
        }
    }
}

/// Checks PATH (default: the current package) and lowers it with `opts`, returning the IR
/// module. On failure the problems are reported and the exit status is returned.
pub(crate) fn load_module(ctx: &Ctx, path: Option<&str>, opts: LowerOptions) -> Result<glass_ir::Module, u8> {
    load_module_with(ctx, path, opts, CheckOptions::default())
}

/// [`load_module`] with explicit check options (`glass build --release` rejects `dbg`).
pub(crate) fn load_module_with(ctx: &Ctx, path: Option<&str>, opts: LowerOptions, check_opts: CheckOptions) -> Result<glass_ir::Module, u8> {
    let target = opts.target;
    let path = match path {
        Some(p) => PathBuf::from(p),
        None => match glass_pkg::current_package_root() {
            Ok(r) => r,
            Err(d) => {
                ctx.report(&[d]);
                return Err(1);
            }
        },
    };
    if !path.exists() {
        ctx.report(&[Diagnostic::new("E0911", format!("{}: no such file or directory", path.display()))]);
        return Err(1);
    }
    let checked = match check_path(&path, check_opts) {
        Ok(c) => c,
        Err(diags) => {
            ctx.report(&diags);
            return Err(1);
        }
    };
    if checked.error_count() > 0 {
        let errors: Vec<Diagnostic> = checked.diagnostics.iter().filter(|d| d.is_error()).cloned().collect();
        ctx.report(&errors);
        return Err(1);
    }
    if target == Target::Run && glass_lower::find_main(&checked).is_none() {
        ctx.error(&format!("{} has no `fn main`; use `glass test` to run its tests", path.display()));
        return Err(1);
    }
    match lower(&checked, &opts) {
        Ok(m) => Ok(m),
        Err(e) => {
            ctx.error(&format!("internal error: {e}"));
            Err(2)
        }
    }
}

/// Reports a bad `--allow` flag (E0904) or a runtime setup failure.
pub(crate) fn setup_error(ctx: &Ctx, e: SetupError) -> u8 {
    match e {
        SetupError::Grant(g) => {
            ctx.report(&[Diagnostic::new("E0904", g.to_string())]);
            1
        }
        SetupError::Io(e) => {
            ctx.error(&format!("couldn't set up the runtime: {e}"));
            2
        }
    }
}

pub fn run(ctx: &Ctx, args: Args) -> u8 {
    if args.native {
        return run_native(ctx, &args);
    }
    let prog = match load(ctx, args.file.as_deref(), args.contracts.apply(LowerOptions::run())) {
        Ok(p) => p,
        Err(code) => return code,
    };
    let rt = match Runtime::for_run(&args.allow) {
        Ok(rt) => rt,
        Err(e) => return setup_error(ctx, e),
    };
    if let Some(seed) = args.seed {
        *rt.rng() = glass_runtime::random::Rng::from_seed(seed);
    }
    // The OS backstop (ADR-226): from here on the process can touch only what the grants
    // allow, even if a bug let the program escape the runtime's checks.
    if let Err(e) = glass_sandbox::lockdown(&rt.caps, &glass_sandbox::LockdownOptions::default()) {
        ctx.error(&e.to_string());
        return 2;
    }
    let mut vm = Vm::new(prog, rt, VmOptions::default());
    let out = vm.run_main(&args.args);
    if let Some(p) = &out.panic {
        if ctx.json {
            println!("{}", render_json(&p.to_diagnostic()));
        } else {
            eprintln!("{}", p.render());
        }
    }
    match out.exit_code {
        0 => 0,
        c if (0..=255).contains(&c) => c as u8,
        _ => 1,
    }
}

/// `glass run --native`: compile to a temporary executable (with the grants and seed baked
/// in) and run it.
fn run_native(ctx: &Ctx, args: &Args) -> u8 {
    use crate::cmd::build::{check_grants, compile, exit_code, Native, TempDir};
    if let Err(code) = check_grants(ctx, &args.allow) {
        return code;
    }
    let module = match load_module(ctx, args.file.as_deref(), args.contracts.apply(LowerOptions::run())) {
        Ok(m) => m,
        Err(code) => return code,
    };
    let dir = match TempDir::new() {
        Ok(d) => d,
        Err(e) => {
            ctx.error(&format!("can't create a temporary directory: {e}"));
            return 2;
        }
    };
    let exe = dir.0.join("main");
    let native = Native { release: false, grants: args.allow.clone(), seed: args.seed };
    let code = compile(ctx, &module, &exe, &native, None);
    if code != 0 {
        return code;
    }
    match std::process::Command::new(&exe).args(&args.args).status() {
        Ok(status) => exit_code(status),
        Err(e) => {
            ctx.error(&format!("can't run {}: {e}", exe.display()));
            2
        }
    }
}
