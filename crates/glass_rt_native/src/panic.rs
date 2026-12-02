//! Panics in native code (§4.6): the report (message, location with the source line, and a
//! stack trace of Glass function names) is rendered exactly like the VM's
//! (`glass_diag::render_human`), then the process exits with status 101 after flushing
//! stdout. Nothing unwinds (§9.1 item 11).

use crate::show::{err, flush_stdout};
use crate::start::source;
use crate::string::GStr;
use glass_diag::{Diagnostic, Span};
use glass_runtime::num::int;
use std::sync::OnceLock;

pub use crate::Site;

/// A panic, ready to report: what `glass_vm` calls a `PanicReport`, with the trace as
/// text.
#[derive(Clone, Debug)]
pub struct PanicRecord {
    pub code: &'static str,
    pub message: String,
    /// `(file, start, end)` in the program's sources.
    pub place: Option<(u32, u32, u32)>,
    pub notes: Vec<String>,
    /// The Glass functions on the stack, innermost first (empty: no trace).
    pub frames: Vec<String>,
    /// Whether `frames` is the whole stack (the walk is bounded).
    pub complete: bool,
    /// Not a panic: the program asked to exit with this status (`cli.parse` printing
    /// `--help`). Inside a test it fails the test, as on the VM.
    pub exit: Option<i32>,
}

impl PanicRecord {
    /// The report as a Diagnostic (the VM's `PanicReport::to_diagnostic` shape).
    pub fn diagnostic(&self) -> Diagnostic {
        let mut d = Diagnostic::new(self.code, format!("panic: {}", self.message));
        if let Some((f, s, e)) = self.place {
            if let Some(file) = source(f as usize) {
                d = d.at(&file, Span::new(s as usize, e as usize));
            }
        }
        for n in &self.notes {
            d = d.note(n.clone());
        }
        if let Some(t) = self.trace() {
            d = d.note(t);
        }
        d
    }

    /// `file:line:col` of the panic, as the VM prints a frame's location.
    pub fn location(&self) -> Option<String> {
        let (f, s, _) = self.place?;
        let file = source(f as usize)?;
        let p = file.position(s);
        Some(format!("{}:{}:{}", file.name, p.line, p.col))
    }

    /// The stack trace note: the innermost frame has the panic's location (outer frames
    /// have none: native code keeps no table of call sites).
    pub fn trace(&self) -> Option<String> {
        if self.frames.is_empty() {
            return None;
        }
        let mut frames = self.frames.clone();
        if let Some(loc) = self.location() {
            frames[0] = format!("{} at {loc}", frames[0]);
        }
        Some(trace_text(&frames, self.complete))
    }
}

/// Builds the panic (location and stack trace) and raises it.
#[cold]
pub(crate) fn panic_with(code: &'static str, message: String, notes: Vec<String>, site: *const Site) -> ! {
    let mut place = None;
    if !site.is_null() {
        let s = unsafe { &*site };
        if source(s.file as usize).is_some() {
            place = Some((s.file, s.start, s.end));
        }
    }
    let (frames, complete) = glass_frames();
    raise(PanicRecord { code, message, place, notes, frames, complete, exit: None })
}

/// Raises a panic: inside a task, the task fails (its scope's owner re-raises it);
/// otherwise the report is printed (or recorded for `glass test`) and the process exits
/// with 101.
pub fn raise(rec: PanicRecord) -> ! {
    if crate::sched::in_task() {
        unsafe { crate::sched::task_failed(Box::new(rec)) }
    }
    fatal(rec)
}

/// Reports `rec` and exits with 101, whatever is running.
pub fn fatal(rec: PanicRecord) -> ! {
    if let Some(c) = rec.exit {
        if !recorded(&rec) {
            flush_stdout();
        }
        unsafe { libc::_exit(c) }
    }
    if recorded(&rec) {
        // The test runner reports it.
        flush_stdout();
        unsafe { libc::_exit(101) }
    }
    let text = glass_diag::render_human(&rec.diagnostic(), false);
    flush_stdout();
    err(format!("{text}\n").as_bytes());
    unsafe { libc::_exit(101) }
}

/// An internal error in the runtime (a bug, not a Glass panic).
#[cold]
pub fn internal(what: &str) -> ! {
    fatal(PanicRecord {
        code: "R0001",
        message: format!("internal error: {what}"),
        place: None,
        notes: Vec::new(),
        frames: Vec::new(),
        complete: true,
        exit: None,
    })
}

/// The panic as one JSON object (`code`, `message`, `file` (an index into the program's
/// sources, or null), `start`, `end`, `notes`, `trace`).
pub fn record_json(rec: &PanicRecord) -> serde_json::Value {
    let (file, start, end) = match rec.place {
        Some((f, s, e)) => (serde_json::json!(f), s, e),
        None => (serde_json::Value::Null, 0, 0),
    };
    serde_json::json!({
        "code": rec.code, "message": rec.message, "file": file, "start": start, "end": end,
        "notes": rec.notes, "trace": rec.trace(), "exit": rec.exit,
    })
}

/// Under `glass test --native` (`GLASS_RT_RECORD_FD` names an inherited file), writes the
/// panic there instead of printing it. Installed by the test executables' start
/// ([`record_panics`]), so other executables don't link the JSON writer.
pub(crate) fn write_record(rec: &PanicRecord) -> bool {
    let text = serde_json::json!({ "panic": record_json(rec) }).to_string();
    crate::start::write_test_record(&text)
}

/// Where panics are reported instead of being printed (see [`write_record`]).
static RECORDER: OnceLock<fn(&PanicRecord) -> bool> = OnceLock::new();

/// Sends every panic to `f` (which returns whether it took it) instead of printing it.
pub(crate) fn record_panics(f: fn(&PanicRecord) -> bool) {
    let _ = RECORDER.set(f);
}

/// Gives `rec` to the recorder, if there is one; returns whether it took it.
fn recorded(rec: &PanicRecord) -> bool {
    RECORDER.get().is_some_and(|f| f(rec))
}

/// Frames shown from the inside of a deep stack, as on the VM (`glass_vm::report`).
const TRACE_HEAD: usize = 20;
/// Frames shown from the outside of a deep stack.
const TRACE_TAIL: usize = 10;
/// At most this many machine frames are walked: a runaway recursion is reported without
/// walking (or symbolizing) millions of frames.
const MAX_WALK: usize = 4096;

/// The stack trace note. A complete trace prints like the VM's: the innermost 20 frames,
/// `... N frames omitted ...`, and the outermost 10 with their real indices. When the
/// walk stopped early, the depth is unknown: the innermost 20, `... more frames omitted ...`
/// and the outermost Glass frame, `main`.
fn trace_text(frames: &[String], complete: bool) -> String {
    let mut t = String::from("stack trace (innermost first):");
    let n = frames.len();
    if complete && n > TRACE_HEAD + TRACE_TAIL {
        for (i, f) in frames.iter().enumerate().take(TRACE_HEAD) {
            t.push_str(&format!("\n  {i}: {f}"));
        }
        t.push_str(&format!("\n  ... {} frames omitted ...", n - TRACE_HEAD - TRACE_TAIL));
        for (i, f) in frames.iter().enumerate().skip(n - TRACE_TAIL) {
            t.push_str(&format!("\n  {i}: {f}"));
        }
    } else if !complete {
        for (i, f) in frames.iter().enumerate().take(TRACE_HEAD) {
            t.push_str(&format!("\n  {i}: {f}"));
        }
        t.push_str("\n  ... more frames omitted ...\n  main");
    } else {
        for (i, f) in frames.iter().enumerate() {
            t.push_str(&format!("\n  {i}: {f}"));
        }
    }
    t
}

#[repr(C)]
struct UnwindContext {
    _private: [u8; 0],
}

extern "C" {
    fn _Unwind_Backtrace(trace: extern "C" fn(*mut UnwindContext, *mut libc::c_void) -> i32, arg: *mut libc::c_void) -> i32;
    fn _Unwind_GetIPInfo(ctx: *mut UnwindContext, ip_before_insn: *mut i32) -> usize;
}

struct Walk {
    pcs: Vec<usize>,
    truncated: bool,
}

extern "C" fn walk_frame(ctx: *mut UnwindContext, arg: *mut libc::c_void) -> i32 {
    let w = unsafe { &mut *(arg as *mut Walk) };
    if w.pcs.len() >= MAX_WALK {
        w.truncated = true;
        return 5; // _URC_END_OF_STACK: stop here
    }
    let mut before = 0;
    let ip = unsafe { _Unwind_GetIPInfo(ctx, &mut before) };
    if ip == 0 {
        return 5;
    }
    // A return address points after the call: look up the call itself.
    w.pcs.push(if before != 0 { ip } else { ip - 1 });
    0
}

/// The Glass functions on the stack, innermost first, and whether that is all of them.
/// The walk is bounded ([`MAX_WALK`] frames); names come from the program's function
/// table, so stripped executables still have traces.
fn glass_frames() -> (Vec<String>, bool) {
    let Some(info) = crate::start::program_info() else { return (Vec::new(), true) };
    let mut w = Walk { pcs: Vec::with_capacity(MAX_WALK), truncated: false };
    unsafe {
        _Unwind_Backtrace(walk_frame, (&mut w as *mut Walk).cast());
    }
    let fns: &[crate::start::FnEntry] =
        if info.fns.is_null() { &[] } else { unsafe { std::slice::from_raw_parts(info.fns, info.nfns as usize) } };
    let mut sorted: Vec<(usize, usize)> = fns.iter().enumerate().map(|(i, f)| (f.addr, i)).collect();
    sorted.sort_unstable();
    let mut out: Vec<String> = Vec::new();
    for &pc in &w.pcs {
        if pc < info.text_lo || pc >= info.text_hi {
            continue;
        }
        let k = sorted.partition_point(|&(a, _)| a <= pc);
        if k == 0 {
            continue;
        }
        let f = &fns[sorted[k - 1].1];
        let name = unsafe { String::from_utf8_lossy(std::slice::from_raw_parts(f.name, f.name_len as usize)).into_owned() };
        if f.flags & 1 != 0 && (name.is_empty() || out.last() == Some(&name)) {
            continue;
        }
        out.push(name);
    }
    (out, !w.truncated)
}

#[cold]
pub(crate) fn panic_index(message: String, site: *const Site) -> ! {
    panic_with("R0003", message, Vec::new(), site)
}

fn leak_code(n: u32) -> &'static str {
    Box::leak(format!("R{n:04}").into_boxed_str())
}

/// A panic with a message: `code` is the R-code number (1 for `panic`, 7 for `todo`, 8 for
/// `expect`, ...).
#[no_mangle]
pub unsafe extern "C" fn glass_rt_panic(code: u32, msg: GStr, site: *const Site) -> ! {
    let m = msg.as_str().to_string();
    let text = if code == 7 {
        if m.is_empty() {
            "reached a todo() hole".to_string()
        } else {
            format!("todo: {m}")
        }
    } else {
        m
    };
    panic_with(leak_code(code), text, Vec::new(), site)
}

/// A panic with a constant message and an optional note (`note_len` 0: none).
#[no_mangle]
pub unsafe extern "C" fn glass_rt_panic_text(
    code: u32,
    msg: *const u8,
    len: u64,
    note: *const u8,
    note_len: u64,
    site: *const Site,
) -> ! {
    let m = String::from_utf8_lossy(std::slice::from_raw_parts(msg, len as usize)).into_owned();
    let notes = if note_len > 0 {
        vec![String::from_utf8_lossy(std::slice::from_raw_parts(note, note_len as usize)).into_owned()]
    } else {
        Vec::new()
    };
    panic_with(leak_code(code), m, notes, site)
}

/// An `Int` operation failed: `op` 0 `+`, 1 `-`, 2 `*`, 3 `/`, 4 `%`, 5 `<<`, 6 `>>`,
/// 7 negation, 8 `abs`, 9 `pow`, 10 `clamp` (`a` low, `b` high).
#[no_mangle]
pub extern "C" fn glass_rt_panic_int(op: u32, a: i64, b: i64, site: *const Site) -> ! {
    let r = match op {
        0 => int::add(a, b),
        1 => int::sub(a, b),
        2 => int::mul(a, b),
        3 => int::div(a, b),
        4 => int::rem(a, b),
        5 => int::shl(a, b),
        6 => int::shr(a, b),
        7 => int::neg(a),
        8 => int::abs(a),
        9 => int::pow(a, b),
        _ => int::clamp(0, a, b),
    };
    match r {
        Err(p) => panic_with(p.code, p.message, Vec::new(), site),
        Ok(_) => panic_with("R0001", format!("internal error: Int operation {op} did not fail"), Vec::new(), site),
    }
}

/// A failed `Float` operation from `glass_runtime` (to_int, clamp, to_fixed).
pub fn panic_rt(p: glass_runtime::Panic, site: *const Site) -> ! {
    panic_with(p.code, p.message, Vec::new(), site)
}

/// A panic whose notes were built in `notes` (separated by NUL bytes; the buffer is freed).
#[no_mangle]
pub unsafe extern "C" fn glass_rt_panic_notes(code: u32, msg: *const u8, len: u64, notes: *mut crate::show::Sb, site: *const Site) -> ! {
    let m = String::from_utf8_lossy(std::slice::from_raw_parts(msg, len as usize)).into_owned();
    let text = String::from_utf8_lossy((*notes).as_bytes()).into_owned();
    let list: Vec<String> = if text.is_empty() { Vec::new() } else { text.split('\0').map(str::to_string).collect() };
    panic_with(leak_code(code), m, list, site)
}

/// `assert(a == b)` failed: appends a note with both sides and where they first differ,
/// the VM's own (`glass_vm::native::eq_diff`). `a` and `b` point to values of the types
/// `at` and `bt`, which generated code registered for reflection.
#[no_mangle]
pub unsafe extern "C" fn glass_rt_assert_eq_diff(notes: *mut crate::show::Sb, a: *const u8, at: u32, b: *const u8, bt: u32) {
    let r = crate::reflect::reflect();
    let (at, bt) = (glass_ir::TypeId(at), glass_ir::TypeId(bt));
    let (va, vb) = (r.to_value(a, at), r.to_value(b, bt));
    let note = glass_vm::native::eq_diff(&r.types, &va, at, &vb, bt);
    (*notes).push(b"\0");
    (*notes).push(note.as_bytes());
}

/// `expect` failed (R0008): `note` holds the shown error of a `Result` (empty for `None`).
#[no_mangle]
pub unsafe extern "C" fn glass_rt_panic_expect(msg: GStr, note: *mut crate::show::Sb, site: *const Site, _unused: *const u8) -> ! {
    let n = if note.is_null() {
        "the value was None".to_string()
    } else {
        format!("the value was Err({})", String::from_utf8_lossy((*note).as_bytes()))
    };
    panic_with("R0008", format!("expect failed: {}", msg.as_str()), vec![n], site)
}

/// `a.pow(exp)`.
#[no_mangle]
pub extern "C" fn glass_rt_int_pow(a: i64, exp: i64, site: *const Site) -> i64 {
    match int::pow(a, exp) {
        Ok(v) => v,
        Err(p) => panic_with(p.code, p.message, Vec::new(), site),
    }
}
