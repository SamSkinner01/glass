//! `glass outline PATH|std.MODULE [--brief]`: signatures, docs, effects and
//! contracts without bodies, in the format of `docs/STDLIB.md`.

use crate::output::Ctx;
use glass_check::outline;
use glass_diag::{Diagnostic, SourceFile};
use std::path::{Path, PathBuf};

#[derive(clap::Args)]
pub struct Args {
    /// A file, directory, or std.MODULE.
    pub target: String,
    /// One line per item, no docs (for std modules: the signatures-only listing).
    #[arg(long)]
    pub brief: bool,
}

pub fn run(ctx: &Ctx, args: Args) -> u8 {
    let t = args.target.as_str();
    if t == "std" || t.starts_with("std.") {
        return std_outline(ctx, t, args.brief);
    }
    let p = Path::new(t);
    let files: Vec<PathBuf> = if p.is_dir() {
        let mut v = Vec::new();
        collect(&if p.join("src").is_dir() { p.join("src") } else { p.to_path_buf() }, &mut v);
        v.sort();
        v
    } else if p.is_file() {
        vec![p.to_path_buf()]
    } else {
        ctx.report(&[Diagnostic::new("E0911", format!("{t}: no such file, directory or std module"))]);
        return 1;
    };
    let mut failed = false;
    for (i, path) in files.iter().enumerate() {
        let text = match std::fs::read_to_string(path) {
            Ok(t) => t,
            Err(e) => {
                ctx.report(&[Diagnostic::new("E0911", format!("can't read {}: {e}", path.display()))]);
                failed = true;
                continue;
            }
        };
        let file = SourceFile::new(path.display().to_string(), text);
        let (items, diags) = outline::outline_source(&file);
        if ctx.json {
            println!("{}", outline::render_json(&file, &items, &diags));
        } else {
            if files.len() > 1 {
                if i > 0 {
                    println!();
                }
                println!("// {}", file.name);
            }
            print!("{}", outline::render_text(&items, args.brief));
            ctx.report(&diags);
        }
        failed |= diags.iter().any(|d| d.is_error());
    }
    u8::from(failed)
}

fn std_outline(ctx: &Ctx, target: &str, brief: bool) -> u8 {
    use glass_check::stdlib::{documented, listing};
    let Some(brief_text) = listing(target) else {
        ctx.report(&[Diagnostic::new("E0104", format!("there is no module `{target}`"))]);
        return 1;
    };
    let docs = if brief { None } else { documented(target) };
    if ctx.json {
        // `listing` is always the signatures-only text; `documented` adds the `///` docs.
        let mut v = serde_json::json!({ "module": target, "listing": brief_text });
        if let Some(d) = &docs {
            v["documented"] = serde_json::Value::String(d.clone());
        }
        println!("{v}");
    } else {
        print!("{}", docs.as_deref().unwrap_or(&brief_text));
    }
    0
}

fn collect(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let p = e.path();
        if p.is_dir() {
            collect(&p, out);
        } else if p.extension().is_some_and(|x| x == "gls") {
            out.push(p);
        }
    }
}
