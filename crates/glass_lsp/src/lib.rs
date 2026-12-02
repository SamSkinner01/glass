//! `glass lsp`: the Glass language server (PROMPT.md §5.2).
//!
//! JSON-RPC 2.0 over stdio with `Content-Length` framing ([`rpc`]), full
//! document sync, and every §5.2 feature: diagnostics as you type (debounced,
//! with quick fixes and links to `glass explain`), completion, hover,
//! signature help, inlay hints, navigation, rename, formatting, code
//! actions, a "Run test" code lens and semantic tokens with an `effectful`
//! modifier.
//!
//! # Architecture
//!
//! - [`analysis`]: per project (a package found through `glass.toml`, or a
//!   lone file), the syntax trees and the checked program, updated
//!   incrementally through signature fingerprints and
//!   `glass_check::Checked::recheck_item`.
//! - [`query`]: what is under a position: the item, the body, the symbol
//!   (local, item, field, variant, parameter, module) and every reference to
//!   a symbol.
//! - [`features`]: one module per LSP feature, each a pure function of a
//!   project and a position.
//! - [`server`]: the message loop: a reader thread feeds a channel; the main
//!   thread applies edits, answers requests (bringing the project up to date
//!   first, so answers always match the text) and publishes diagnostics
//!   150 ms after the last edit.
//!
//! Positions: the checker works in byte offsets; LSP positions count UTF-16
//! code units ([`text::LineIndex`]).

pub mod analysis;
pub mod features;
pub mod query;
pub mod rpc;
pub mod server;
pub mod text;

pub use server::{serve, Server};


/// Runs the server on stdin/stdout until `exit`. Returns the process exit
/// code: 0 after `shutdown` then `exit`, 1 otherwise.
pub fn run_stdio() -> i32 {
    serve(std::io::stdin(), std::io::stdout())
}
