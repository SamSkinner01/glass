//! `glass_codegen`: the native backend (PROMPT.md §9, Phase 10).
//!
//! # Pipeline
//!
//! 1. [`to_llvm_ir`] turns a lowered [`glass_ir::Module`] into LLVM IR **text**. This part is
//!    plain Rust and works without LLVM, so it is unit-testable everywhere.
//! 2. With the `llvm` cargo feature, [`build_executable`] parses that text with the system
//!    LLVM 22 (hand-written LLVM-C bindings in `llvm.rs`), runs the `default<O1>` (dev) or
//!    `default<O3>` (release) pipeline, writes an object file, and links it with `cc`
//!    against `libglass_rt_native.a`, the runtime (allocation, strings, collections,
//!    printing, panics).
//!
//! # Design
//!
//! * **Layout** (`layout.rs`): scalars in registers, structs/tuples inline, enums as tagged
//!   unions with recursive variants boxed, strings with small-string optimization, lists as
//!   one counted block with inline items.
//! * **Reference counting** (`ownership.rs`): Perceus-style, from liveness: releases at
//!   last use, moves instead of duplicates when an owner dies, borrowed locals for reads of
//!   parts, and inferred borrowed/owned parameters.
//! * **No unwinding**: a panic prints the report (same text as the VM) and exits with 101.
//! * **The stdlib** (`stdlib.rs`): `Bytes`, `Atom`, tasks and `par_map` natively; effects
//!   and the type-directed stdlib (files, HTTP, JSON, CSV, `cli.parse`, regexes, ...)
//!   through one generic runtime call that runs the VM's own implementation on converted
//!   values (`reflect.rs`, ADR-233/234).
//! * **Unsupported IR** is reported as [`Unsupported`] with its location before any code is
//!   written, so a program is never miscompiled (ADR-246 lists what's left).

mod chain;
mod emit;
mod helpers;
mod intrinsics;
mod layout;
mod ownership;
mod reflect;
mod runtime;
mod stdlib;
pub mod typeblob;

#[cfg(feature = "llvm")]
mod llvm;

pub use emit::{CgOptions, Unsupported};

use glass_ir::Module;
use std::path::{Path, PathBuf};

/// Compiles the program to LLVM IR text.
pub fn to_llvm_ir(m: &Module, opts: CgOptions) -> Result<String, Unsupported> {
    emit::Cg::new(m, opts).program()
}

/// Compiles a test executable to LLVM IR text: `exe K SEED` runs test `m.tests[tests[K]]`
/// (example or property test) through the runtime's copy of the VM's test runner.
pub fn tests_to_llvm_ir(m: &Module, tests: &[usize], opts: CgOptions, config: String) -> Result<String, Unsupported> {
    emit::Cg::new(m, opts).with_config(config).tests_program(tests)
}

/// The configuration baked into an executable: the `--seed` (empty for none), then each
/// `--allow` grant, as netstrings (`5:hello,`). The runtime reads it with
/// `glass_rt_native::start::parse_config`; a format this simple needs no JSON parser in
/// every executable (ADR-255).
pub fn config_bytes(grants: &[String], seed: Option<u64>) -> String {
    let mut out = String::new();
    let seed = seed.map_or(String::new(), |s| s.to_string());
    for field in std::iter::once(&seed).chain(grants) {
        out.push_str(&format!("{}:{field},", field.len()));
    }
    out
}

/// Compiles a test executable (see [`tests_to_llvm_ir`]) to `out`.
pub fn build_test_executable(m: &Module, tests: &[usize], out: &Path, opts: &BuildOptions) -> Result<(), BuildError> {
    let config = config_bytes(&opts.grants, None);
    let ir = tests_to_llvm_ir(m, tests, CgOptions { release: opts.release }, config).map_err(BuildError::Unsupported)?;
    if let Some(p) = &opts.emit_ir {
        std::fs::write(p, &ir).map_err(|e| BuildError::Io(format!("can't write {}: {e}", p.display())))?;
    }
    compile_ir(&ir, out, opts)
}

/// Whether this build can produce executables (the `llvm` feature).
pub fn llvm_available() -> bool {
    cfg!(feature = "llvm")
}

/// The LLVM version linked, if any.
pub fn llvm_version() -> Option<&'static str> {
    #[cfg(feature = "llvm")]
    {
        Some(llvm::version())
    }
    #[cfg(not(feature = "llvm"))]
    {
        None
    }
}

#[derive(Clone, Debug)]
pub struct BuildOptions {
    /// `--release`: `default<O3>` instead of `default<O1>`.
    pub release: bool,
    /// Tune for this machine's CPU (`GLASS_TARGET_CPU=native`).
    pub native_cpu: bool,
    /// Also write the generated LLVM IR here.
    pub emit_ir: Option<PathBuf>,
    /// `--allow` grants baked into the executable (checked by the runtime and enforced by
    /// the OS sandbox at startup).
    pub grants: Vec<String>,
    /// `--seed`: the seed of `std.random` (none: from the OS).
    pub seed: Option<u64>,
}

#[derive(Debug)]
pub enum BuildError {
    Unsupported(Unsupported),
    /// Built without the `llvm` feature.
    NoLlvm,
    /// LLVM rejected the module or failed (an internal error).
    Llvm(String),
    /// The runtime library is missing.
    Runtime(String),
    Link(String),
    Io(String),
}

impl std::fmt::Display for BuildError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            BuildError::Unsupported(u) => write!(f, "the native backend doesn't support {} yet", u.feature),
            BuildError::NoLlvm => write!(f, "this glass was built without LLVM (the `llvm` feature of glass_codegen)"),
            BuildError::Llvm(e) => write!(f, "internal error in the native backend: {e}"),
            BuildError::Runtime(e) => write!(f, "{e}"),
            BuildError::Link(e) => write!(f, "linking failed: {e}"),
            BuildError::Io(e) => write!(f, "{e}"),
        }
    }
}

/// Where `libglass_rt_native.a` is: `$GLASS_RT_NATIVE`; `../lib/glass/` from the running
/// executable, as in a release archive (`bin/glass`, `lib/glass/libglass_rt_native.a`);
/// next to the executable; or the copy built with this crate.
pub fn runtime_library() -> Result<PathBuf, String> {
    if let Some(p) = std::env::var_os("GLASS_RT_NATIVE") {
        let p = PathBuf::from(p);
        return if p.is_file() { Ok(p) } else { Err(format!("GLASS_RT_NATIVE={} doesn't exist", p.display())) };
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            // Cargo never writes this layout, so it can't be a stale build's copy.
            let packaged = dir.join("../lib/glass/libglass_rt_native.a");
            if packaged.is_file() {
                return Ok(packaged);
            }
            for cand in [dir.join("libglass_rt_native.a"), dir.join("../libglass_rt_native.a")] {
                if cand.is_file() && option_env!("GLASS_RT_NATIVE_LIB").is_none() {
                    return Ok(cand);
                }
            }
        }
    }
    if let Some(p) = option_env!("GLASS_RT_NATIVE_LIB") {
        let p = PathBuf::from(p);
        if p.is_file() {
            return Ok(p);
        }
    }
    Err("can't find the native runtime `libglass_rt_native.a`; build it with \
         `cargo build --release -p glass_rt_native` and set GLASS_RT_NATIVE to its path"
        .to_string())
}

/// The libraries the Rust runtime needs (`rustc --print native-static-libs`).
#[cfg(feature = "llvm")]
const SYSTEM_LIBS: &[&str] = &["-lgcc_s", "-lutil", "-lrt", "-lpthread", "-lm", "-ldl", "-lc"];

/// The libraries most programs need: [`SYSTEM_LIBS`] without `libm`, linked only if used.
/// GNU ld decides `--as-needed` before `--gc-sections` drops unused code, and the runtime
/// archive mentions `libm` functions from code most programs never reach, so `-lm` has to
/// be left out to be dropped. A program that does call into `libm` (`Float.pow`, `exp`,
/// ...) fails that link and is linked again with every library. Mapping `libm` costs about
/// 0.5 MiB of resident memory (ADR-255).
#[cfg(feature = "llvm")]
const LEAN_LIBS: &[&str] = &["-Wl,--as-needed", "-lgcc_s", "-lutil", "-lrt", "-lpthread", "-ldl", "-lc"];

/// Compiles `m` to an executable at `out`.
pub fn build_executable(m: &Module, out: &Path, opts: &BuildOptions) -> Result<(), BuildError> {
    let config = config_bytes(&opts.grants, opts.seed);
    let ir = emit::Cg::new(m, CgOptions { release: opts.release }).with_config(config).program().map_err(BuildError::Unsupported)?;
    if let Some(p) = &opts.emit_ir {
        std::fs::write(p, &ir).map_err(|e| BuildError::Io(format!("can't write {}: {e}", p.display())))?;
    }
    compile_ir(&ir, out, opts)
}

#[cfg(not(feature = "llvm"))]
fn compile_ir(_ir: &str, _out: &Path, _opts: &BuildOptions) -> Result<(), BuildError> {
    Err(BuildError::NoLlvm)
}

#[cfg(feature = "llvm")]
fn compile_ir(ir: &str, out: &Path, opts: &BuildOptions) -> Result<(), BuildError> {
    let rt = runtime_library().map_err(BuildError::Runtime)?;
    let obj = out.with_extension(format!("{}.o", std::process::id()));
    let eo = llvm::EmitOptions { opt_level: if opts.release { 3 } else { 1 }, native_cpu: opts.native_cpu };
    llvm::emit_object(ir, &obj, eo, false).map_err(BuildError::Llvm)?;
    let cc = std::env::var("GLASS_CC").unwrap_or_else(|_| "cc".to_string());
    let link = |libs: &[&str]| {
        std::process::Command::new(&cc).arg("-o").arg(out).arg(&obj).arg(&rt).args(libs).arg("-Wl,--gc-sections").output()
    };
    let output = match link(LEAN_LIBS) {
        Ok(o) if o.status.success() => Ok(o),
        _ => link(SYSTEM_LIBS),
    };
    let _ = std::fs::remove_file(&obj);
    match output {
        Ok(o) if o.status.success() => Ok(()),
        Ok(o) => Err(BuildError::Link(format!("{cc} failed: {}", String::from_utf8_lossy(&o.stderr).trim()))),
        Err(e) => Err(BuildError::Link(format!("can't run the linker `{cc}`: {e}"))),
    }
}
