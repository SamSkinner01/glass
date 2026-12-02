use crate::output::Ctx;

pub const LANGUAGE: &str = include_str!("../../../../docs/LANGUAGE.md");
pub const STDLIB: &str = include_str!("../../../../docs/STDLIB.md");

#[derive(clap::Args)]
pub struct Args {}

pub fn run(ctx: &Ctx, _args: Args) -> u8 {
    if ctx.json {
        println!("{}", serde_json::json!({"language": LANGUAGE, "stdlib": STDLIB}));
    } else {
        print!("{LANGUAGE}\n\n{STDLIB}");
    }
    0
}
