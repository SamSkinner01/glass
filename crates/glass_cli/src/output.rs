//! Shared output helpers: every command prints diagnostics the same way.

use glass_diag::{render_human, render_json, Diagnostic};
use std::io::IsTerminal;

pub struct Ctx {
    pub json: bool,
}

impl Ctx {
    /// Prints diagnostics (JSON lines on stdout with --json, human text on stderr otherwise).
    /// Returns the number of errors.
    pub fn report(&self, diags: &[Diagnostic]) -> usize {
        let color = std::io::stderr().is_terminal() && std::env::var_os("NO_COLOR").is_none();
        for d in diags {
            if self.json {
                println!("{}", render_json(d));
            } else {
                eprintln!("{}", render_human(d, color));
            }
        }
        diags.iter().filter(|d| d.is_error()).count()
    }

    /// A problem without a diagnostic code (internal errors, `--native`): a JSON object on
    /// stdout with --json, `error: ...` on stderr otherwise.
    pub fn error(&self, message: &str) {
        if self.json {
            println!("{}", serde_json::json!({ "error": message }));
        } else {
            eprintln!("error: {message}");
        }
    }
}
