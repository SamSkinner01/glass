//! The VM's stdlib as plain functions on [`Value`]s, for hosts other than the VM: native
//! executables link `glass_vm` and call these, so `json`, `csv`, `cli` and the effect
//! results they build are byte-identical to `glass run` (ADR-233). Nothing here is used by
//! the VM itself.

use crate::codec;
use crate::native::{DecodeChecks, Native, Step};
use crate::value::Value;
use crate::vm::IOut;
use glass_ir::{FuncId, TypeId, TypeTable};
use glass_runtime::{fs, http, net};

pub use crate::codec::CliOutcome;

/// Runs a decoder's invariant checks through `check` (which calls an invariant function
/// and returns its `Bool`), as the VM's `DecodeChecks` frame does.
fn finish(out: IOut, check: &mut dyn FnMut(FuncId, Value) -> Value) -> Value {
    match out {
        IOut::Val(v) => v,
        IOut::Native(n) => match *n {
            Native::DecodeChecks(d) => run_checks(*d, check),
            _ => unreachable!("decoders only return values or invariant checks"),
        },
        _ => unreachable!("decoders don't block"),
    }
}

fn run_checks(mut d: DecodeChecks, check: &mut dyn FnMut(FuncId, Value) -> Value) -> Value {
    let mut input = None;
    loop {
        match d.resume_with(input.take()) {
            Step::Done(v) => return v,
            Step::CallFn(f, mut args) => input = Some(check(f, args.swap_remove(0))),
            _ => unreachable!("invariant checks only call functions"),
        }
    }
}

/// `json.encode(value, tag)` / `json.encode_pretty`.
pub fn json_encode(types: &TypeTable, v: &Value, ty: TypeId, tag: &str, pretty: bool) -> String {
    codec::json_encode(types, v, ty, tag, pretty)
}

/// `json.decode(text, tag)` into `ret = Result[T, JsonError]`.
pub fn json_decode(
    types: &TypeTable,
    text: &str,
    tag: &str,
    ret: TypeId,
    check: &mut dyn FnMut(FuncId, Value) -> Value,
) -> Value {
    finish(codec::json_decode(types, text, tag, ret), check)
}

/// `csv.decode(text)` into `ret = Result[List[T], CsvError]`.
pub fn csv_decode(
    types: &TypeTable,
    text: &str,
    ret: TypeId,
    check: &mut dyn FnMut(FuncId, Value) -> Value,
) -> Value {
    finish(codec::csv_decode(types, text, ret), check)
}

/// `csv.encode(rows)`.
pub fn csv_encode(types: &TypeTable, rows: &Value, list_ty: TypeId) -> String {
    codec::csv_encode(types, rows, list_ty)
}

/// `csv.parse(text)`.
pub fn csv_parse(text: &str) -> Value {
    match glass_runtime::csv::parse(text) {
        Ok(rows) => Value::ok(Value::list(
            rows.into_iter()
                .map(|r| Value::list(r.into_iter().map(Value::str).collect()))
                .collect(),
        )),
        Err(e) => Value::err(codec::csv_err(e)),
    }
}

/// `cli.parse(args)` into `ret = Result[T, CliError]`.
pub fn cli_parse(types: &TypeTable, args: &[String], ret: TypeId) -> CliOutcome {
    codec::cli_parse(types, args, ret)
}

pub fn fs_err(e: fs::FsError) -> Value {
    crate::intrinsics::fs_err(e)
}

pub fn net_err(e: net::NetError) -> Value {
    crate::intrinsics::net_err(e)
}

pub fn http_err(e: http::HttpError) -> Value {
    crate::intrinsics::http_err(e)
}

/// An `http.Request` value.
pub fn request_value(r: http::Request) -> Value {
    crate::intrinsics::request_value(r)
}

/// The runtime's response from an `http.Response` value.
pub fn response_from(v: &Value) -> http::Response {
    crate::intrinsics::response_from(v)
}

/// The value of `http.get`/`post`/`send`.
pub fn http_result(r: Result<http::Response, http::HttpError>) -> Value {
    crate::intrinsics::http_result(r)
}

/// The value of `proc.run`.
pub fn proc_result(
    r: Result<glass_runtime::proc::Output, glass_runtime::proc::ProcError>,
) -> Value {
    crate::intrinsics::proc_result(r)
}
