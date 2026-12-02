//! With the `llvm` feature: links the system LLVM 22 (found with `llvm-config`; set
//! `LLVM_CONFIG` to choose another), and builds the native runtime `glass_rt_native` as an
//! optimized static library in a private target directory, recording its path in
//! `GLASS_RT_NATIVE_LIB`. (The runtime defines its own global allocator, so it can't be a
//! normal dependency of the compiler.)
//!
//! LLVM is linked as `libLLVM-22.so` unless `GLASS_LLVM_STATIC=1`, which links the parts the
//! backend uses (the IR reader, the optimization passes and the x86 target) statically, so a
//! release binary runs where LLVM isn't installed (`tools/release.sh`, ADR-258).

use std::path::PathBuf;
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-env-changed=LLVM_CONFIG");
    println!("cargo:rerun-if-env-changed=GLASS_LLVM_STATIC");
    println!("cargo:rerun-if-changed=build.rs");
    if std::env::var_os("CARGO_FEATURE_LLVM").is_none() {
        return;
    }
    let cfg = std::env::var("LLVM_CONFIG").unwrap_or_else(|_| "llvm-config".to_string());
    let run = |args: &[&str]| -> String {
        let out = Command::new(&cfg).args(args).output().unwrap_or_else(|e| {
            panic!(
                "the `llvm` feature needs LLVM 22's `{cfg}` ({e}); install LLVM 22, set LLVM_CONFIG, \
                 or build without the feature (`--no-default-features` on glass_cli)"
            )
        });
        String::from_utf8_lossy(&out.stdout).trim().to_string()
    };
    let version = run(&["--version"]);
    if !version.starts_with("22.") {
        panic!("glass_codegen's `llvm` feature needs LLVM 22, but {cfg} reports {version}");
    }
    let libdir = run(&["--libdir"]);
    println!("cargo:rustc-link-search=native={libdir}");
    if std::env::var("GLASS_LLVM_STATIC").is_ok_and(|v| v == "1") {
        // llvm-config lists the archives in link order, each after the ones that use it.
        for lib in run(&["--link-static", "--libs", "irreader", "passes", "x86"]).split_whitespace() {
            if let Some(name) = lib.strip_prefix("-l") {
                println!("cargo:rustc-link-lib=static={name}");
            }
        }
        // zlib, zstd and friends stay shared; the linker drops the ones nothing uses.
        for lib in run(&["--link-static", "--system-libs"]).split_whitespace() {
            if let Some(name) = lib.strip_prefix("-l") {
                println!("cargo:rustc-link-lib=dylib={name}");
            }
        }
        println!("cargo:rustc-link-lib=dylib=stdc++");
    } else {
        println!("cargo:rustc-link-lib=dylib=LLVM-22");
    }
    println!("cargo:rustc-env=GLASS_LLVM_VERSION={version}");
    build_runtime();
}

fn build_runtime() {
    let manifest = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").expect("manifest dir"));
    let crates = manifest.parent().expect("crates dir").to_path_buf();
    for dep in ["glass_rt_native", "glass_runtime", "glass_diag", "glass_vm", "glass_ir", "glass_sandbox"] {
        println!("cargo:rerun-if-changed={}", crates.join(dep).join("src").display());
        println!("cargo:rerun-if-changed={}", crates.join(dep).join("Cargo.toml").display());
    }
    // The runtime includes the reflection format from this crate.
    println!("cargo:rerun-if-changed={}", manifest.join("src/typeblob.rs").display());
    let out = PathBuf::from(std::env::var("OUT_DIR").expect("OUT_DIR")).join("rt");
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".to_string());
    let mut cmd = Command::new(cargo);
    cmd.args(["build", "--release", "--offline", "-p", "glass_rt_native", "--target-dir"])
        .arg(&out)
        .arg("--manifest-path")
        .arg(crates.parent().expect("workspace").join("Cargo.toml"))
        .env("CARGO_PROFILE_RELEASE_OVERFLOW_CHECKS", "false")
        .env("CARGO_PROFILE_RELEASE_DEBUG", "false")
        .env("CARGO_PROFILE_RELEASE_PANIC", "abort")
        .env("CARGO_PROFILE_RELEASE_CODEGEN_UNITS", "1")
        .env("CARGO_PROFILE_RELEASE_LTO", "true")
        .env_remove("RUSTFLAGS")
        .env_remove("CARGO_ENCODED_RUSTFLAGS")
        .env_remove("CARGO_TARGET_DIR")
        .env_remove("CARGO_BUILD_TARGET_DIR");
    let status = cmd.status().expect("run cargo to build the native runtime");
    if !status.success() {
        panic!("building the native runtime (glass_rt_native) failed");
    }
    let lib = out.join("release").join("libglass_rt_native.a");
    println!("cargo:rustc-env=GLASS_RT_NATIVE_LIB={}", lib.display());
}
