//! The `glass` command (PROMPT.md §5). Each subcommand lives in `cmd/<name>.rs`.

mod cmd;
mod output;

use clap::{Parser, Subcommand};
use std::process::ExitCode;

#[derive(Parser)]
#[command(name = "glass", version, about = "The Glass toolchain", disable_help_subcommand = true)]
pub struct Cli {
    /// Machine-readable output (one JSON object per line).
    #[arg(long, global = true)]
    pub json: bool,
    #[command(subcommand)]
    pub command: Command,
}

#[derive(Subcommand)]
pub enum Command {
    /// Create a package.
    New(cmd::new::Args),
    /// Type-check without running.
    Check(cmd::check::Args),
    /// Run a program on the VM (or natively with --native).
    Run(cmd::run::Args),
    /// Run tests.
    Test(cmd::test::Args),
    /// Format code.
    Fmt(cmd::fmt::Args),
    /// Build a native executable.
    Build(cmd::build::Args),
    /// Add a git dependency pinned to its commit hash.
    Add(cmd::add::Args),
    /// Download dependencies.
    Fetch(cmd::fetch::Args),
    /// Print signatures, docs, effects and contracts without bodies.
    Outline(cmd::outline::Args),
    /// Find where a name is defined and used.
    Find(cmd::find::Args),
    /// Explain a diagnostic code.
    Explain(cmd::explain::Args),
    /// Run the language server.
    Lsp(cmd::lsp::Args),
    /// Print the language reference and the standard library listing.
    Spec(cmd::spec::Args),
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    let ctx = output::Ctx { json: cli.json };
    let code = match cli.command {
        Command::New(a) => cmd::new::run(&ctx, a),
        Command::Check(a) => cmd::check::run(&ctx, a),
        Command::Run(a) => cmd::run::run(&ctx, a),
        Command::Test(a) => cmd::test::run(&ctx, a),
        Command::Fmt(a) => cmd::fmt::run(&ctx, a),
        Command::Build(a) => cmd::build::run(&ctx, a),
        Command::Add(a) => cmd::add::run(&ctx, a),
        Command::Fetch(a) => cmd::fetch::run(&ctx, a),
        Command::Outline(a) => cmd::outline::run(&ctx, a),
        Command::Find(a) => cmd::find::run(&ctx, a),
        Command::Explain(a) => cmd::explain::run(&ctx, a),
        Command::Lsp(a) => cmd::lsp::run(&ctx, a),
        Command::Spec(a) => cmd::spec::run(&ctx, a),
    };
    ExitCode::from(code)
}
