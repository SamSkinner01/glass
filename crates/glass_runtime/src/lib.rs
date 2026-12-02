//! The Glass runtime: every stdlib primitive and every OS access, as plain Rust.
//!
//! The bytecode VM calls into this crate for each stdlib primitive, and the LLVM backend will
//! link against it. Nothing here knows the VM's value representation:
//!
//! * values are Rust types ([`GlassStr`], [`GlassBytes`], `i64`, `f64`, `char`,
//!   [`json::JsonValue`], `Vec<T>`);
//! * **Glass panics are values**: operations that panic in Glass return
//!   `Err(`[`Panic`]`)` with an R-code, and the VM raises them with a stack trace;
//! * **Glass errors are Rust enums** that mirror the Glass error enums in `STDLIB.md` field for
//!   field ([`fs::FsError`], [`json::JsonError`], [`http::HttpError`], [`net::NetError`], ...),
//!   so the VM converts them one to one. Their `Display` is Glass's `Show` form, e.g.
//!   `FsError.NotFound(path: "a.csv")` (D2).
//! * Effectful functions take the [`Capabilities`] to check, and return
//!   `RtResult<Result<T, E>>`: the outer `Err` is a panic (a denied capability, R0009), the
//!   inner `Result` is the Glass `Result`.
//!
//! # Modules
//!
//! | Module | Glass surface |
//! |---|---|
//! | [`str`](mod@str), [`chars`], [`bytes`] | `String`, `Char`, `Bytes` |
//! | [`num`] | `Int` and `Float` operators and methods, `std.math` constants |
//! | [`show`] | printing (`Show`), float formatting, `to_fixed` |
//! | [`json`] | `std.json`: value tree, strict parser, writer, decode helpers |
//! | [`csv`] | `std.csv`: RFC 4180 parse and encode |
//! | [`caps`] | `--allow` grants and capability checks |
//! | [`fs`], [`env`](mod@env), [`proc`], [`io`] | `std.fs`, `std.env`, `std.proc`, `std.io` |
//! | [`time`], [`random`] | `std.time`, `std.random`, with deterministic test modes |
//! | [`net`], [`http`] | `std.net` (TCP), `std.http` (HTTP/1.1 client and server, HTTPS client) |
//! | [`regex`] | `std.regex` |
//! | [`runtime`] | [`Runtime`]: the state a running program needs, for `run` and `test` |
//!
//! Networking and file I/O are blocking. The VM runs them on helper threads so they park
//! only the calling task: the `*_op` functions ([`fs::read_text_op`], [`net::connect_op`],
//! [`http::send_op`], [`proc::run_op`], ...) check capabilities on the caller's thread and
//! return a `Send` closure that does the I/O (ADR-211).

pub mod bytes;
pub mod caps;
pub mod chars;
pub mod csv;
pub mod env;
pub mod fs;
pub mod http;
pub mod io;
pub mod json;
pub mod net;
pub mod num;
pub mod panic;
pub mod proc;
pub mod random;
pub mod regex;
pub mod runtime;
pub mod show;
pub mod str;
pub mod time;

pub use bytes::GlassBytes;
pub use caps::Capabilities;
pub use panic::{Panic, RtResult};
pub use runtime::Runtime;
pub use str::GlassStr;
