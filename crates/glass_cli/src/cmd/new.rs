//! `glass new NAME`: create a package (PROMPT.md §5).
//!
//! `--json` prints `{"created": NAME, "dir": PATH, "files": [PATH, ...]}`.

use crate::output::Ctx;
use std::path::Path;

#[derive(clap::Args)]
pub struct Args {
    /// Package name, in snake_case. Creates the directory NAME.
    pub name: String,
}

pub fn run(ctx: &Ctx, args: Args) -> u8 {
    let cwd = match std::env::current_dir() {
        Ok(d) => d,
        Err(e) => {
            ctx.report(&[glass_diag::Diagnostic::new("E0911", format!("can't read the current directory: {e}"))]);
            return 1;
        }
    };
    match glass_pkg::new_package(&cwd, &args.name) {
        Ok(r) => {
            let rel = |p: &Path| p.strip_prefix(&cwd).unwrap_or(p).display().to_string();
            let files: Vec<String> = r.files.iter().map(|f| rel(f)).collect();
            if ctx.json {
                println!("{}", serde_json::json!({"created": args.name, "dir": rel(&r.dir), "files": files}));
            } else {
                println!("Created package `{}`:", args.name);
                for f in &files {
                    println!("  {f}");
                }
                println!("\nNext:\n  cd {}\n  glass run src/main.gls\n  glass test", rel(&r.dir));
            }
            0
        }
        Err(d) => {
            ctx.report(&[d]);
            1
        }
    }
}
