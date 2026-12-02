use crate::output::Ctx;

#[derive(clap::Args)]
pub struct Args {
    /// A diagnostic code such as E0207.
    pub code: String,
}

pub fn run(ctx: &Ctx, args: Args) -> u8 {
    match glass_diag::lookup(&args.code.to_ascii_uppercase()) {
        Some(c) => {
            if ctx.json {
                println!("{}", serde_json::json!({"code": c.code, "title": c.title, "explain": c.explain}));
            } else {
                print!("{}", glass_diag::explain(c.code).unwrap_or_default());
            }
            0
        }
        None => {
            ctx.error(&format!("unknown code `{}`", args.code));
            1
        }
    }
}
