//! `glass find NAME`: where a name is defined, imported and used in the
//! current package (or the file or package given with `--in`).

use crate::output::Ctx;
use glass_check::{check_path, find, CheckOptions};
use std::path::PathBuf;

#[derive(clap::Args)]
pub struct Args {
    /// An item (`area`), a qualified name (`Point.distance`), a variant (`Shape.Circle`) or a field (`Point.x`).
    pub name: String,
    /// The file or package to search (default: the current package).
    #[arg(long = "in")]
    pub within: Option<String>,
}

pub fn run(ctx: &Ctx, args: Args) -> u8 {
    let path = match &args.within {
        Some(p) => PathBuf::from(p),
        None => match glass_pkg::current_package_root() {
            Ok(r) => r,
            Err(d) => {
                ctx.report(&[d]);
                return 1;
            }
        },
    };
    let checked = match check_path(&path, CheckOptions::default()) {
        Ok(c) => c,
        Err(diags) => {
            ctx.report(&diags);
            return 1;
        }
    };
    let found = find::find(&checked, &args.name);
    if ctx.json {
        for o in &found {
            println!("{}", o.to_json());
        }
    } else {
        for o in &found {
            println!("{}", o.to_text());
        }
        if found.is_empty() {
            eprintln!("no definition named `{}`", args.name);
        }
    }
    u8::from(found.is_empty())
}
