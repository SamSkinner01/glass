//! Panic reports: the message, the location, and a stack trace with argument values
//! (ADR-...: "Every panic report has the message, the source location and a stack trace").

use glass_diag::{Diagnostic, SourceFile, Span};
use glass_runtime::Panic;
use std::fmt::Write as _;
use std::sync::Arc;

/// One frame of a stack trace.
#[derive(Clone, Debug)]
pub struct TraceFrame {
    /// `fib`, `Point.translate`, `main.<lambda#1>`, or a stdlib function running Glass code
    /// (`List.map`).
    pub function: String,
    pub file: Option<Arc<SourceFile>>,
    /// The call (or, for the innermost frame, the failing operation).
    pub span: Span,
    /// Parameter names and their values as truncated `Show` output (dev mode only).
    pub args: Vec<(String, String)>,
}

impl TraceFrame {
    /// `main.gls:3:5`, or `None` for stdlib frames.
    pub fn location(&self) -> Option<String> {
        let f = self.file.as_ref()?;
        let p = f.position(self.span.start);
        Some(format!("{}:{}:{}", f.name, p.line, p.col))
    }
}

/// A Glass panic, with everything needed to show it.
#[derive(Clone, Debug)]
pub struct PanicReport {
    /// The R-code (`R0002` for an overflow, ...).
    pub code: &'static str,
    pub message: String,
    pub file: Option<Arc<SourceFile>>,
    pub span: Span,
    /// Innermost frame first. A deep stack keeps only the innermost [`TRACE_HEAD`] and
    /// the outermost [`TRACE_TAIL`] frames; `omitted` counts the ones in between, which
    /// come after `trace[TRACE_HEAD - 1]`.
    pub trace: Vec<TraceFrame>,
    pub omitted: usize,
    pub notes: Vec<String>,
}

/// Frames kept from the inside of a deep stack (where the panic happened).
pub const TRACE_HEAD: usize = 20;
/// Frames kept from the outside of a deep stack (how it started).
pub const TRACE_TAIL: usize = 10;

impl PanicReport {
    pub fn new(code: &'static str, message: impl Into<String>) -> PanicReport {
        PanicReport {
            code,
            message: message.into(),
            file: None,
            span: Span::default(),
            trace: Vec::new(),
            omitted: 0,
            notes: Vec::new(),
        }
    }

    /// `main.gls:3:5`, if the panic has a source location.
    pub fn location(&self) -> Option<String> {
        let f = self.file.as_ref()?;
        let p = f.position(self.span.start);
        Some(format!("{}:{}:{}", f.name, p.line, p.col))
    }

    /// The stack trace as text, one frame per line, innermost first.
    pub fn trace_text(&self) -> String {
        let mut s = String::new();
        for (k, fr) in self.trace.iter().enumerate() {
            let i = if self.omitted > 0 && k >= TRACE_HEAD {
                k + self.omitted
            } else {
                k
            };
            if self.omitted > 0 && k == TRACE_HEAD {
                let _ = writeln!(s, "  ... {} frames omitted ...", self.omitted);
            }
            let _ = write!(s, "  {i}: {}", fr.function);
            if !fr.args.is_empty() {
                s.push('(');
                for (k, (n, v)) in fr.args.iter().enumerate() {
                    if k > 0 {
                        s.push_str(", ");
                    }
                    let _ = write!(s, "{n}: {v}");
                }
                s.push(')');
            }
            if let Some(loc) = fr.location() {
                let _ = write!(s, " at {loc}");
            }
            s.push('\n');
        }
        s
    }

    /// The report in the diagnostic schema (for `--json` and the test runner). The trace is
    /// the last note.
    pub fn to_diagnostic(&self) -> Diagnostic {
        let mut d = Diagnostic::new(self.code, format!("panic: {}", self.message));
        if let Some(f) = &self.file {
            d = d.at(f, self.span);
        }
        for n in &self.notes {
            d = d.note(n.clone());
        }
        if !self.trace.is_empty() {
            d = d.note(format!(
                "stack trace (innermost first):\n{}",
                self.trace_text().trim_end()
            ));
        }
        d
    }

    /// Human-readable text, as `glass run` prints it.
    pub fn render(&self) -> String {
        glass_diag::render_human(&self.to_diagnostic(), false)
    }
}

impl std::fmt::Display for PanicReport {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "panic[{}]: {}", self.code, self.message)?;
        if let Some(loc) = self.location() {
            write!(f, " at {loc}")?;
        }
        Ok(())
    }
}

/// Why a VM call didn't return a value.
#[derive(Clone, Debug)]
pub enum Failure {
    /// A Glass panic.
    Panic(Box<PanicReport>),
    /// The program asked to exit (`cli.parse` printing `--help` exits with 0).
    Exit(i32),
}

impl Failure {
    /// The panic report, if this is a panic.
    pub fn panic(&self) -> Option<&PanicReport> {
        match self {
            Failure::Panic(p) => Some(p),
            Failure::Exit(_) => None,
        }
    }
}

impl std::fmt::Display for Failure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Failure::Panic(p) => write!(f, "{p}"),
            Failure::Exit(c) => write!(f, "exit({c})"),
        }
    }
}

/// Who a fault is reported against.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Blame {
    /// The current operation.
    Here,
    /// The caller's call site (a failed `requires`).
    Caller,
    /// Not a panic: exit the program with this status.
    Exit(i32),
}

/// A failure raised by an operation, before the VM adds the location and trace.
#[derive(Clone, Debug)]
pub(crate) struct Fault {
    pub code: &'static str,
    pub message: String,
    pub notes: Vec<String>,
    pub blame: Blame,
}

impl Fault {
    pub fn new(code: &'static str, message: impl Into<String>) -> Fault {
        Fault {
            code,
            message: message.into(),
            notes: Vec::new(),
            blame: Blame::Here,
        }
    }

    pub fn panic(message: impl Into<String>) -> Fault {
        Fault::new("R0001", message)
    }

    pub fn exit(code: i32) -> Fault {
        Fault {
            code: "R0001",
            message: String::new(),
            notes: Vec::new(),
            blame: Blame::Exit(code),
        }
    }

    pub fn note(mut self, n: impl Into<String>) -> Fault {
        self.notes.push(n.into());
        self
    }
}

impl From<Panic> for Fault {
    fn from(p: Panic) -> Fault {
        Fault::new(p.code, p.message)
    }
}
