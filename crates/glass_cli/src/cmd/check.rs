//! `glass check [PATH] [--fix] [--strict] [--allow GRANT ...]`: type-check without running
//! (PROMPT.md §5).
//!
//! PATH is a package directory, a file in a package (the package is checked
//! and that file's diagnostics are shown), or a lone file. Without PATH, the
//! current package. `--fix` applies certain fixes and re-checks until nothing
//! changes (at most 10 rounds), writes the files, then reports what's left.
//!
//! `--allow` takes the grants a run would get, validated as `glass run` does (E0904). The
//! summary lists each one, marking `proc` grants that a child process could exceed as
//! `"unbounded"` (§4.7, [`glass_sandbox::grant_report`]); human output warns about those.

use crate::output::Ctx;
use glass_check::{check_path, CheckOptions, Checked};
use glass_diag::{apply_certain_fixes, Diagnostic, Severity};
use glass_runtime::caps::GrantError;
use glass_runtime::Capabilities;
use std::path::PathBuf;

#[derive(clap::Args)]
pub struct Args {
    /// File or directory (default: the current package).
    pub path: Option<String>,
    /// Apply fixes the compiler is sure of.
    #[arg(long)]
    pub fix: bool,
    /// Treat warnings as errors.
    #[arg(long)]
    pub strict: bool,
    /// A grant a run would get, e.g. proc=curl; reports grants a child process could exceed.
    /// Repeatable.
    #[arg(long = "allow")]
    pub allow: Vec<String>,
}

const MAX_ROUNDS: usize = 10;

pub fn run(ctx: &Ctx, args: Args) -> u8 {
    let opts = CheckOptions { strict: args.strict, release: false };
    let caps = match Capabilities::from_flags(&args.allow) {
        Ok(c) => c,
        Err(e) => {
            ctx.report(&[Diagnostic::new(GrantError::CODE, e.to_string())]);
            return 1;
        }
    };
    let grants = glass_sandbox::grant_report(&caps);
    let path = match &args.path {
        Some(p) => PathBuf::from(p),
        None => match glass_pkg::current_package_root() {
            Ok(r) => r,
            Err(d) => {
                ctx.report(&[d]);
                return 1;
            }
        },
    };
    if !path.exists() {
        ctx.report(&[Diagnostic::new("E0911", format!("{}: no such file or directory", path.display()))]);
        return 1;
    }
    let mut checked = match check_path(&path, opts) {
        Ok(c) => c,
        Err(diags) => {
            ctx.report(&diags);
            return 1;
        }
    };
    let mut fixed = 0usize;
    if args.fix {
        for _ in 0..MAX_ROUNDS {
            match apply_round(&checked) {
                Ok(0) => break,
                Ok(n) => fixed += n,
                Err(d) => {
                    ctx.report(&[d]);
                    return 1;
                }
            }
            checked = match check_path(&path, opts) {
                Ok(c) => c,
                Err(diags) => {
                    ctx.report(&diags);
                    return 1;
                }
            };
        }
    }
    let errors = ctx.report(&checked.diagnostics);
    let warnings = checked.diagnostics.iter().filter(|d| d.severity == Severity::Warning).count();
    let effects: Vec<&str> = checked.program_effects().names();
    if ctx.json {
        let grants: Vec<serde_json::Value> = grants
            .iter()
            .map(|g| {
                let mut o = serde_json::json!({ "grant": g.grant, "unbounded": g.unbounded.is_some() });
                if let Some(reason) = &g.unbounded {
                    o["reason"] = reason.as_str().into();
                }
                o
            })
            .collect();
        println!(
            "{}",
            serde_json::json!({ "summary": { "errors": errors, "warnings": warnings, "fixed": fixed, "effects": effects, "grants": grants } })
        );
    } else {
        for g in &grants {
            if let Some(reason) = &g.unbounded {
                eprintln!("warning: --allow {} is unbounded: {reason}", g.grant);
            }
        }
        let files = checked.root_files.len();
        let mut line = format!("checked {files} file{}: {errors} error{}, {warnings} warning{}", plural(files), plural(errors), plural(warnings));
        if args.fix {
            line.push_str(&format!("; applied {fixed} fix{}", if fixed == 1 { "" } else { "es" }));
        }
        eprintln!("{line}");
    }
    if errors > 0 {
        1
    } else {
        0
    }
}

fn plural(n: usize) -> &'static str {
    if n == 1 {
        ""
    } else {
        "s"
    }
}

/// Applies the certain fixes of one check to the files on disk; returns how many.
fn apply_round(c: &Checked) -> Result<usize, Diagnostic> {
    let mut total = 0;
    for (i, f) in c.root_files.iter().enumerate() {
        let Some(Some(path)) = c.paths.get(i) else { continue };
        let diags: Vec<Diagnostic> = c.diagnostics.iter().filter(|d| d.file.as_ref().is_some_and(|x| x.name == f.name)).cloned().collect();
        let (text, n) = apply_certain_fixes(&f.text, &diags);
        if n > 0 && text != f.text {
            std::fs::write(path, text).map_err(|e| Diagnostic::new("E0911", format!("can't write {}: {e}", path.display())))?;
            total += n;
        }
    }
    Ok(total)
}
