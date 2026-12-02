//! Panics as values.
//!
//! The runtime never calls Rust's `panic!` for a Glass-level failure. Every operation that can
//! panic in Glass (overflow, an index out of range, a denied capability, ...) returns
//! `Err(Panic)` instead. The VM turns that value into a Glass panic with a stack trace, and
//! native code does the same through the C ABI later.
//!
//! The `code` is an R-code from `glass_diag`'s registry (`glass explain R0002`).

use std::fmt;

/// The R-codes the runtime produces. Each one is registered in `glass_diag::codes`.
pub mod codes {
    /// `panic(...)` or a generic failed check.
    pub const PANIC: &str = "R0001";
    /// An `Int` operation overflowed.
    pub const OVERFLOW: &str = "R0002";
    /// An index or a slice range was out of bounds.
    pub const INDEX: &str = "R0003";
    /// `m[k]` on a missing key.
    pub const MISSING_KEY: &str = "R0004";
    /// Integer division or remainder by zero.
    pub const DIV_ZERO: &str = "R0005";
    /// `expect` on `None` or `Err`.
    pub const EXPECT: &str = "R0008";
    /// An effect was used without the matching `--allow` grant.
    pub const CAPABILITY: &str = "R0009";
    /// A shift amount outside 0..=63.
    pub const SHIFT: &str = "R0010";
    /// An argument outside the range a function accepts.
    pub const INVALID_ARG: &str = "R0013";
}

/// A Glass panic, carried as a value. `message` is the text shown after `panic: ` in the
/// report; it never ends with a newline.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Panic {
    pub code: &'static str,
    pub message: String,
}

/// The result type of runtime operations that can panic.
pub type RtResult<T> = Result<T, Panic>;

impl Panic {
    pub fn new(code: &'static str, message: impl Into<String>) -> Panic {
        Panic { code, message: message.into() }
    }

    /// R0001: a generic panic.
    pub fn generic(message: impl Into<String>) -> Panic {
        Panic::new(codes::PANIC, message)
    }

    /// R0002: integer overflow.
    pub fn overflow(message: impl Into<String>) -> Panic {
        Panic::new(codes::OVERFLOW, message)
    }

    /// R0003: index or range out of bounds.
    pub fn index(message: impl Into<String>) -> Panic {
        Panic::new(codes::INDEX, message)
    }

    /// R0005: division or remainder by zero.
    pub fn div_zero(message: impl Into<String>) -> Panic {
        Panic::new(codes::DIV_ZERO, message)
    }

    /// R0009: capability not granted. The message must name the `--allow` flag that grants it.
    pub fn capability(message: impl Into<String>) -> Panic {
        Panic::new(codes::CAPABILITY, message)
    }

    /// R0010: shift amount outside 0..=63.
    pub fn shift(message: impl Into<String>) -> Panic {
        Panic::new(codes::SHIFT, message)
    }

    /// R0013: an argument outside the accepted range.
    pub fn invalid_arg(message: impl Into<String>) -> Panic {
        Panic::new(codes::INVALID_ARG, message)
    }
}

impl fmt::Display for Panic {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for Panic {}
