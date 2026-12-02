pub mod add;
pub mod build;
pub mod check;
pub mod explain;
pub mod fetch;
pub mod find;
pub mod fmt;
pub mod lsp;
pub mod new;
pub mod outline;
pub mod run;
pub mod spec;
pub mod test;

/// `--contracts=all|requires|none` (LANGUAGE.md "When they're checked"): which contracts
/// run-time checks keep. Dev and test builds default to `all`, release builds to `requires`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, clap::ValueEnum)]
pub enum Contracts {
    /// `requires`, `ensures` and struct invariants.
    All,
    /// `requires` and invariants; `ensures` is skipped.
    Requires,
    /// No contract checks (a test's `requires` still filters its inputs).
    None,
}

impl Contracts {
    /// Applies the choice to lowering options.
    pub fn apply(self, mut opts: glass_lower::LowerOptions) -> glass_lower::LowerOptions {
        opts.check_ensures = self == Contracts::All;
        opts.check_requires = self != Contracts::None;
        opts
    }
}
