//! `glass fmt [paths] [--check]`: canonical formatting (PROMPT.md §5).

use crate::output::Ctx;
use glass_diag::SourceFile;
use glass_fmt::FormatError;
use std::path::{Path, PathBuf};

#[derive(clap::Args)]
pub struct Args {
    /// Files or directories (default: every `.gls` file under the current directory).
    pub paths: Vec<String>,
    /// Don't write anything: list the files that would change, and exit with status 1 if any would.
    #[arg(long)]
    pub check: bool,
}

pub fn run(ctx: &Ctx, args: Args) -> u8 {
    let roots = if args.paths.is_empty() { vec![".".to_string()] } else { args.paths };
    let mut files = Vec::new();
    let mut failed = false;
    for r in &roots {
        let p = Path::new(r);
        if p.is_dir() {
            collect(p, &mut files);
        } else if p.is_file() {
            files.push(p.to_path_buf());
        } else {
            status(ctx, r, "error", Some("no such file or directory"));
            failed = true;
        }
    }
    let mut changed = 0usize;
    for path in &files {
        let name = path.display().to_string();
        let text = match std::fs::read_to_string(path) {
            Ok(t) => t,
            Err(e) => {
                status(ctx, &name, "error", Some(&e.to_string()));
                failed = true;
                continue;
            }
        };
        let file = SourceFile::new(name.clone(), text.clone());
        match glass_fmt::format_source(&file) {
            Ok(out) if out == text => {}
            Ok(out) => {
                changed += 1;
                if args.check {
                    status(ctx, &name, "would-change", None);
                } else if let Err(e) = std::fs::write(path, out) {
                    status(ctx, &name, "error", Some(&e.to_string()));
                    failed = true;
                } else {
                    status(ctx, &name, "formatted", None);
                }
            }
            Err(FormatError::Syntax(diags)) => {
                ctx.report(&diags);
                failed = true;
            }
            Err(e @ FormatError::Internal(_)) => {
                status(ctx, &name, "error", Some(&e.to_string()));
                failed = true;
            }
        }
    }
    if !ctx.json {
        let verb = if args.check { "would reformat" } else { "reformatted" };
        eprintln!("{verb} {changed} of {} file(s)", files.len());
    }
    if failed || (args.check && changed > 0) {
        1
    } else {
        0
    }
}

/// One line per file that changed or failed: JSON with `--json`, text otherwise.
fn status(ctx: &Ctx, file: &str, what: &str, message: Option<&str>) {
    if ctx.json {
        let mut v = serde_json::json!({"file": file, "status": what});
        if let Some(m) = message {
            v["message"] = serde_json::Value::String(m.to_string());
        }
        println!("{v}");
    } else {
        match message {
            Some(m) => eprintln!("{file}: {what}: {m}"),
            None => println!("{what}: {file}"),
        }
    }
}

/// Every `.gls` file under `dir`, skipping hidden directories and `target`.
fn collect(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    let mut entries: Vec<PathBuf> = rd.flatten().map(|e| e.path()).collect();
    entries.sort();
    for p in entries {
        let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
        if p.is_dir() {
            if !name.starts_with('.') && name != "target" && name != "node_modules" {
                collect(&p, out);
            }
        } else if p.extension().is_some_and(|e| e == "gls") {
            out.push(p);
        }
    }
}
