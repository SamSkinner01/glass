//! `glass lsp`: the language server over stdio (PROMPT.md §5.2). The
//! implementation is in the `glass_lsp` crate.

use crate::output::Ctx;

#[derive(clap::Args)]
pub struct Args {
    /// Accepted for clients that pass it (`vscode-languageclient` does); stdio is the only transport.
    #[arg(long)]
    pub stdio: bool,
}

pub fn run(_ctx: &Ctx, _args: Args) -> u8 {
    glass_lsp::run_stdio().clamp(0, 255) as u8
}
