//! `glass build [FILE] [--release] [--allow ...] [--seed N] [-o OUT]`: compile to a native
//! executable with LLVM (PROMPT.md §5, §9). The default output is `build/NAME`: NAME is the
//! package name, or the file's stem for a single file. Dev builds keep every contract;
//! `--release` drops `ensures` checks (keeping `requires` and invariants) and optimizes with
//! `-O3`. The `--allow` grants are baked into the binary: its runtime checks them like the
//! VM does, and it locks itself down with them (the OS sandbox) when it starts.
//!
//! Also the shared native path of `glass run --native` and `glass test --native`.
//!
//! Exit status: 0 on success, 1 when the program doesn't check, 2 when the native backend
//! can't compile it (an unsupported feature, named with its location, E0920), when this
//! glass was built without LLVM, or on an internal error.

use crate::output::Ctx;
use glass_diag::{Diagnostic, Span};
use glass_lower::{LowerOptions, Target};
use std::path::{Path, PathBuf};

#[derive(clap::Args)]
pub struct Args {
    /// File or package directory to build (default: the current package).
    pub file: Option<String>,
    /// Optimize fully and use release semantics (no `ensures` checks).
    #[arg(long)]
    pub release: bool,
    /// Which contracts to check at run time (default: `all`, or `requires` with --release).
    #[arg(long, value_enum)]
    pub contracts: Option<crate::cmd::Contracts>,
    /// Grants baked into the binary, e.g. fs=./data or net=api.example.com. Repeatable.
    #[arg(long = "allow")]
    pub allow: Vec<String>,
    /// Seed for `std.random` baked into the binary (default: a new seed each run).
    #[arg(long)]
    pub seed: Option<u64>,
    /// Output path (default: build/NAME).
    #[arg(short = 'o')]
    pub output: Option<String>,
    /// Print the lowered Glass IR instead of building.
    #[arg(long = "emit-ir", hide = true)]
    pub emit_ir: bool,
    /// Also write the generated LLVM IR to this file.
    #[arg(long = "emit-llvm", hide = true)]
    pub emit_llvm: Option<String>,
}

pub fn run(ctx: &Ctx, args: Args) -> u8 {
    if let Err(code) = check_grants(ctx, &args.allow) {
        return code;
    }
    let default = if args.release { crate::cmd::Contracts::Requires } else { crate::cmd::Contracts::All };
    let opts = args.contracts.unwrap_or(default).apply(LowerOptions { target: Target::Run, check_ensures: true, check_requires: true });
    let check_opts = glass_check::CheckOptions { strict: false, release: args.release };
    let module = match crate::cmd::run::load_module_with(ctx, args.file.as_deref(), opts, check_opts) {
        Ok(m) => m,
        Err(c) => return c,
    };
    if args.emit_ir {
        print!("{}", glass_ir::print_module(&module));
        return 0;
    }
    let out = match &args.output {
        Some(o) => PathBuf::from(o),
        None => default_output(args.file.as_deref()),
    };
    if let Some(dir) = out.parent() {
        if !dir.as_os_str().is_empty() {
            if let Err(e) = std::fs::create_dir_all(dir) {
                ctx.report(&[Diagnostic::new("E0911", format!("can't create {}: {e}", dir.display()))]);
                return 2;
            }
        }
    }
    let native = Native { release: args.release, grants: args.allow.clone(), seed: args.seed };
    let code = compile(ctx, &module, &out, &native, args.emit_llvm.as_deref().map(PathBuf::from));
    if code == 0 && !ctx.json {
        eprintln!("built {}", out.display());
    }
    code
}

/// `build/NAME` for the package or file.
fn default_output(file: Option<&str>) -> PathBuf {
    let path = match file {
        Some(f) => PathBuf::from(f),
        None => glass_pkg::current_package_root().unwrap_or_else(|_| PathBuf::from(".")),
    };
    if path.is_dir() {
        let name = glass_pkg::Manifest::load(&path).map(|m| m.name).unwrap_or_else(|_| "main".to_string());
        return path.join("build").join(name);
    }
    let stem = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "main".to_string());
    PathBuf::from("build").join(stem)
}

/// Checks `--allow` flags (E0904), as `glass run` does before running anything.
pub(crate) fn check_grants(ctx: &Ctx, allow: &[String]) -> Result<(), u8> {
    match glass_runtime::caps::Capabilities::from_flags(allow) {
        Ok(_) => Ok(()),
        Err(e) => {
            ctx.report(&[Diagnostic::new("E0904", e.to_string())]);
            Err(1)
        }
    }
}

/// What a native executable is built with.
pub(crate) struct Native {
    pub release: bool,
    /// `--allow` grants to bake in.
    pub grants: Vec<String>,
    /// `--seed` to bake in.
    pub seed: Option<u64>,
}

/// Compiles `module` to the executable `out`, reporting problems. Returns the exit status.
pub(crate) fn compile(ctx: &Ctx, module: &glass_ir::Module, out: &Path, native: &Native, emit_llvm: Option<PathBuf>) -> u8 {
    let native_cpu = std::env::var("GLASS_TARGET_CPU").is_ok_and(|v| v == "native");
    let opts = glass_codegen::BuildOptions {
        release: native.release,
        native_cpu,
        emit_ir: emit_llvm,
        grants: native.grants.clone(),
        seed: native.seed,
    };
    match glass_codegen::build_executable(module, out, &opts) {
        Ok(()) => 0,
        Err(glass_codegen::BuildError::Unsupported(u)) => {
            let mut d = Diagnostic::new("E0920", format!("the native backend doesn't support {} yet", u.feature));
            if let Some(f) = u.file {
                d = d.at(module.file(f), u.span);
            } else {
                let _ = Span::default();
            }
            d = d.note("run it on the VM instead: `glass run` (without `--native`)");
            ctx.report(&[d]);
            2
        }
        Err(e @ glass_codegen::BuildError::NoLlvm) => {
            ctx.error(&format!("{e}; use the VM (`glass run`) or rebuild glass with LLVM 22"));
            2
        }
        Err(e) => {
            ctx.error(&e.to_string());
            2
        }
    }
}

/// A scratch directory for `--native` executables, removed on drop.
pub(crate) struct TempDir(pub PathBuf);

impl TempDir {
    pub fn new() -> std::io::Result<TempDir> {
        let base = std::env::temp_dir();
        for i in 0..1000u32 {
            let p = base.join(format!("glass-native-{}-{i}", std::process::id()));
            match std::fs::create_dir(&p) {
                Ok(()) => return Ok(TempDir(p)),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(e),
            }
        }
        Err(std::io::Error::other("no free temporary directory name"))
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        // `GLASS_KEEP_NATIVE=1` keeps the executables and test records, for debugging.
        if std::env::var_os("GLASS_KEEP_NATIVE").is_some() {
            eprintln!("glass: kept {}", self.0.display());
            return;
        }
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Maps a child's exit status to ours (a signal becomes 128 + signal, like a shell).
pub(crate) fn exit_code(status: std::process::ExitStatus) -> u8 {
    if let Some(c) = status.code() {
        return (c & 0xff) as u8;
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        if let Some(s) = status.signal() {
            return (128 + s) as u8;
        }
    }
    1
}
