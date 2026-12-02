//! The effect bridge (ADR-234): stdlib calls that native code doesn't inline (files,
//! environment, subprocesses, HTTP and sockets, JSON, CSV, `cli.parse`, regexes, time,
//! random) arrive here as one generic call with their operands and types. The operands are
//! converted to `glass_vm` values ([`crate::reflect`]), the call does exactly what the VM's
//! intrinsic does (the same `glass_runtime` functions and the same result values, built by
//! `glass_vm::host`), and the result is written back as a native value.
//!
//! Capability checks run here, on the Glass thread, before anything happens, so a denied
//! effect panics with the VM's R0009 message. Blocking work runs through
//! [`sched::blocking`] (a helper thread when other tasks could run meanwhile).

use crate::panic::{panic_with, PanicRecord, Site};
use crate::reflect::reflect;
use crate::sched;
use crate::state::state;
use glass_ir::{Intrinsic, TypeId};
use glass_runtime::{fs, http, net, regex, time, GlassBytes, RtResult};
use glass_vm::host;
use glass_vm::value::{Handle, Value};
use std::rc::Rc;
use std::sync::Arc;

/// Raises a runtime panic (a denied capability, an invalid argument) at `site`.
fn rt<T>(r: RtResult<T>, site: *const Site) -> T {
    match r {
        Ok(v) => v,
        Err(p) => panic_with(p.code, p.message, Vec::new(), site),
    }
}

fn strings(items: Vec<String>) -> Value {
    Value::list(items.into_iter().map(Value::str).collect())
}

fn map_pairs(m: &Value) -> Vec<(String, String)> {
    m.as_map().iter().map(|(k, v)| (k.as_str().to_string(), v.as_str().to_string())).collect()
}

fn fs_result<T>(r: Result<T, fs::FsError>, ok: impl FnOnce(T) -> Value) -> Value {
    match r {
        Ok(v) => Value::ok(ok(v)),
        Err(e) => Value::err(host::fs_err(e)),
    }
}

fn net_result<T>(r: Result<T, net::NetError>, ok: impl FnOnce(T) -> Value) -> Value {
    match r {
        Ok(v) => Value::ok(ok(v)),
        Err(e) => Value::err(host::net_err(e)),
    }
}

fn handle(v: &Value) -> &Handle {
    match v {
        Value::Handle(h) => h,
        other => glass_vm::value::type_confusion("a handle", other),
    }
}

fn conn(v: &Value) -> net::Conn {
    match handle(v) {
        Handle::Conn(c) => c.clone(),
        _ => glass_vm::value::type_confusion("Conn", v),
    }
}

fn regex_of(v: &Value) -> &regex::Regex {
    match handle(v) {
        Handle::Regex(r) => r,
        _ => glass_vm::value::type_confusion("Regex", v),
    }
}

/// Ends the program with `code` (inside a test: fails the test, as on the VM).
pub fn exit(code: i32) -> ! {
    crate::panic::raise(PanicRecord {
        code: "R0001",
        message: format!("exit({code})"),
        place: None,
        notes: Vec::new(),
        frames: Vec::new(),
        complete: true,
        exit: Some(code),
    })
}

/// Calls the invariant function `f` on a decoded value.
fn check(f: glass_ir::FuncId, v: Value) -> Value {
    unsafe { reflect().call(f, &[v]) }
}

/// `Intrinsic::ALL[index](args...)`: `argv[i]` points at operand `i` (borrowed) of type
/// `tys[i]`; the owned result (type `ret`) is written to `out`.
#[no_mangle]
pub unsafe extern "C" fn glass_rt_intrinsic(
    index: u32,
    argv: *const *const u8,
    tys: *const u32,
    nargs: u32,
    ret: u32,
    out: *mut u8,
    site: *const Site,
) {
    let intr = Intrinsic::ALL[index as usize];
    let r = reflect();
    // `json.decode` of common shapes skips the bridge's copies of the text and the result.
    if intr == Intrinsic::JsonDecode && crate::jsonfast::decode(r, &*(*argv as *const crate::string::GStr), TypeId(ret), out) {
        return;
    }
    let arg_tys: Vec<TypeId> = (0..nargs as usize).map(|i| TypeId(*tys.add(i))).collect();
    let a: Vec<Value> = arg_tys.iter().enumerate().map(|(i, t)| r.to_value(*argv.add(i), *t)).collect();
    let ret = TypeId(ret);
    if intr.effect().is_some() {
        sched::checkpoint();
    }
    let v = eval(intr, a, &arg_tys, ret, site);
    r.write_value(&v, ret, out);
}

fn eval(intr: Intrinsic, mut a: Vec<Value>, arg_tys: &[TypeId], ret: TypeId, site: *const Site) -> Value {
    use Intrinsic::*;
    let st = state();
    let caps = &*st.caps;
    let types = &reflect().types;
    let i = |v: &Value| v.as_int();
    match intr {
        // ---- fs, env, proc ----
        FsReadText => {
            let op = rt(fs::read_text_op(caps, a[0].as_str()), site);
            fs_result(sched::blocking(op), Value::str)
        }
        FsReadBytes => {
            let op = rt(fs::read_bytes_op(caps, a[0].as_str()), site);
            fs_result(sched::blocking(op), |b| Value::Bytes(GlassBytes::from_vec(b)))
        }
        FsWriteText => {
            let op = rt(fs::write_bytes_op(caps, a[0].as_str(), a[1].as_str().as_bytes().to_vec()), site);
            fs_result(sched::blocking(op), |_| Value::Unit)
        }
        FsAppendText => {
            let op = rt(fs::append_text_op(caps, a[0].as_str(), a[1].as_str().to_owned()), site);
            fs_result(sched::blocking(op), |_| Value::Unit)
        }
        FsWriteBytes => {
            let op = rt(fs::write_bytes_op(caps, a[0].as_str(), a[1].as_bytes().as_slice().to_vec()), site);
            fs_result(sched::blocking(op), |_| Value::Unit)
        }
        FsExists => Value::Bool(rt(fs::exists(caps, a[0].as_str()), site)),
        FsIsDir => Value::Bool(rt(fs::is_dir(caps, a[0].as_str()), site)),
        FsSize => {
            let op = rt(fs::size_op(caps, a[0].as_str()), site);
            fs_result(sched::blocking(op), Value::Int)
        }
        FsListDir => {
            let op = rt(fs::list_dir_op(caps, a[0].as_str()), site);
            fs_result(sched::blocking(op), strings)
        }
        FsWalk => {
            let op = rt(fs::walk_op(caps, a[0].as_str()), site);
            fs_result(sched::blocking(op), strings)
        }
        FsMakeDir => fs_result(rt(fs::make_dir(caps, a[0].as_str()), site), |_| Value::Unit),
        FsCopy => {
            let op = rt(fs::copy_op(caps, a[0].as_str(), a[1].as_str()), site);
            fs_result(sched::blocking(op), |_| Value::Unit)
        }
        FsRename => fs_result(rt(fs::rename(caps, a[0].as_str(), a[1].as_str()), site), |_| Value::Unit),
        FsRemove => fs_result(rt(fs::remove(caps, a[0].as_str()), site), |_| Value::Unit),
        EnvGet => Value::option(rt(glass_runtime::env::get(caps, a[0].as_str()), site).map(Value::str)),
        ProcRun => {
            let args: Vec<String> = a[1].as_list().iter().map(|s| s.as_str().to_string()).collect();
            let op = rt(glass_runtime::proc::run_op(caps, a[0].as_str(), args), site);
            host::proc_result(sched::blocking(op))
        }

        // ---- json, csv, cli ----
        JsonEncode | JsonEncodePretty => {
            Value::str(host::json_encode(types, &a[0], arg_tys[0], a[1].as_str(), intr == JsonEncodePretty))
        }
        JsonDecode => host::json_decode(types, a[0].as_str(), a[1].as_str(), ret, &mut check),
        CsvDecode => host::csv_decode(types, a[0].as_str(), ret, &mut check),
        CsvEncode => Value::str(host::csv_encode(types, &a[0], arg_tys[0])),
        CsvParse => host::csv_parse(a[0].as_str()),
        CliParse => {
            let args: Vec<String> = a[0].as_list().iter().map(|s| s.as_str().to_string()).collect();
            match host::cli_parse(types, &args, ret) {
                host::CliOutcome::Value(v) => v,
                host::CliOutcome::Help(text) => {
                    crate::show::out(format!("{}\n", text.trim_end()).as_bytes());
                    exit(0)
                }
            }
        }

        // ---- http, net ----
        HttpGet | HttpPost | HttpSend => {
            let (method, url, body, headers, timeout) = match intr {
                HttpGet => ("GET", a[0].as_str(), "", &a[1], i(&a[2])),
                HttpPost => ("POST", a[0].as_str(), a[1].as_str(), &a[2], i(&a[3])),
                _ => (a[0].as_str(), a[1].as_str(), a[2].as_str(), &a[3], i(&a[4])),
            };
            let op = rt(http::send_op(st.caps.clone(), method, url, body, &map_pairs(headers), timeout), site);
            host::http_result(rt(sched::blocking(op), site))
        }
        NetConnect => {
            let op = rt(net::connect_op(caps, a[0].as_str(), i(&a[1]), i(&a[2])), site);
            net_result(sched::blocking(op), |c| Value::Handle(Rc::new(Handle::Conn(c))))
        }
        ConnRead => {
            let (c, max) = (conn(&a[0]), i(&a[1]));
            let r = rt(sched::blocking(move || c.read(max)), site);
            net_result(r, |b| Value::Bytes(GlassBytes::from_vec(b)))
        }
        ConnReadLine => {
            let c = conn(&a[0]);
            net_result(sched::blocking(move || c.read_line()), |l| Value::option(l.map(Value::str)))
        }
        ConnWrite => {
            let (c, data) = (conn(&a[0]), a[1].as_bytes().as_slice().to_vec());
            net_result(sched::blocking(move || c.write(&data)), |_| Value::Unit)
        }
        ConnWriteText => {
            let (c, text) = (conn(&a[0]), a[1].as_str().to_owned());
            net_result(sched::blocking(move || c.write_text(&text)), |_| Value::Unit)
        }
        ConnClose => {
            conn(&a[0]).close();
            Value::Unit
        }
        HttpListen => match rt(http::Server::bind(caps, i(&a[0]), a[1].as_str()), site) {
            Ok(s) => Value::ok(Value::Handle(Rc::new(Handle::Server(Arc::new(s))))),
            Err(e) => Value::err(host::http_err(e)),
        },
        ServerPort => match handle(&a[0]) {
            Handle::Server(s) => Value::Int(s.port() as i64),
            _ => glass_vm::value::type_confusion("Server", &a[0]),
        },
        NetListen => match rt(net::Listener::bind(caps, i(&a[0]), a[1].as_str()), site) {
            Ok(l) => Value::ok(Value::Handle(Rc::new(Handle::Listener(Arc::new(l))))),
            Err(e) => Value::err(host::net_err(e)),
        },
        ListenerPort => match handle(&a[0]) {
            Handle::Listener(l) => Value::Int(l.port() as i64),
            _ => glass_vm::value::type_confusion("Listener", &a[0]),
        },

        // ---- time, random, regex ----
        TimeNow => Value::Handle(Rc::new(Handle::Instant(st.clock.now()))),
        TimeUnixMs => Value::Int(st.clock.unix_ms()),
        TimeFormatIso => Value::str(time::format_iso(i(&a[0]))),
        TimeParseIso => Value::option(time::parse_iso(a[0].as_str()).map(Value::Int)),
        InstantElapsedMs => match handle(&a[0]) {
            Handle::Instant(t) => Value::Int(st.clock.elapsed_ms(*t)),
            _ => glass_vm::value::type_confusion("Instant", &a[0]),
        },
        RandomInt => Value::Int(rt(st.rng().int(i(&a[0]), i(&a[1])), site)),
        RandomFloat => Value::Float(st.rng().float()),
        RandomChoice => {
            let items = a[0].as_list();
            let k = st.rng().choice_index(items.len());
            Value::option(k.map(|k| items[k].clone()))
        }
        RandomShuffled => {
            let mut items = std::mem::take(&mut a[0]).into_list();
            st.rng().shuffle(&mut items);
            Value::list(items)
        }
        RegexNew => match regex::Regex::new(a[0].as_str()) {
            Ok(r) => Value::ok(Value::Handle(Rc::new(Handle::Regex(r)))),
            Err(regex::RegexError::Invalid { pattern, detail }) => {
                Value::err(Value::variant(0, vec![Value::str(pattern), Value::str(detail)]))
            }
        },
        RegexIsMatch => Value::Bool(regex_of(&a[0]).is_match(a[1].as_str())),
        RegexFind => Value::option(
            regex_of(&a[0])
                .find(a[1].as_str())
                .map(|m| Value::record(vec![Value::str(m.text), Value::Int(m.start), Value::Int(m.end)])),
        ),
        RegexFindAll => strings(regex_of(&a[0]).find_all(a[1].as_str())),
        RegexCaptures => Value::option(regex_of(&a[0]).captures(a[1].as_str()).map(strings)),
        RegexReplaceAll => Value::str(regex_of(&a[0]).replace_all(a[1].as_str(), a[2].as_str())),
        RegexSplit => strings(regex_of(&a[0]).split(a[1].as_str())),
        other => crate::panic::internal(&format!("`{}` isn't an effect-bridge call", other.name())),
    }
}

/// `random.int(min, max)` without the bridge (it's common in loops).
#[no_mangle]
pub extern "C" fn glass_rt_random_int(min: i64, max: i64, site: *const Site) -> i64 {
    sched::checkpoint();
    rt(state().rng().int(min, max), site)
}

/// `random.float()`.
#[no_mangle]
pub extern "C" fn glass_rt_random_float() -> f64 {
    sched::checkpoint();
    state().rng().float()
}

/// `time.unix_ms()`.
#[no_mangle]
pub extern "C" fn glass_rt_time_unix_ms() -> i64 {
    sched::checkpoint();
    state().clock.unix_ms()
}
