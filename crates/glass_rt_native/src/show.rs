//! `Show` and printing. Generated code builds text in an [`Sb`] (a byte buffer it keeps on
//! its stack) with these primitives, which use the same formatting functions as the VM
//! (`glass_runtime::show`), so both engines print identically.

use crate::alloc;
use crate::list::{self, ListObj};
use crate::string::{self, GStr};
use crate::TypeInfo;
use std::cell::UnsafeCell;
use std::ptr;

/// A growable byte buffer, `{ptr, len, cap}` (24 bytes; generated code zero-initializes it).
#[repr(C)]
pub struct Sb {
    ptr: *mut u8,
    len: usize,
    cap: usize,
}

impl Sb {
    pub fn new() -> Sb {
        Sb { ptr: ptr::null_mut(), len: 0, cap: 0 }
    }

    #[inline]
    pub fn push(&mut self, b: &[u8]) {
        if self.len + b.len() > self.cap {
            self.grow(b.len());
        }
        unsafe {
            ptr::copy_nonoverlapping(b.as_ptr(), self.ptr.add(self.len), b.len());
        }
        self.len += b.len();
    }

    #[cold]
    fn grow(&mut self, extra: usize) {
        let want = alloc::usable_size((self.len + extra).max(self.cap * 2).max(32));
        unsafe {
            self.ptr = if self.ptr.is_null() { alloc::alloc(want) } else { alloc::realloc(self.ptr, self.cap, want) };
        }
        self.cap = want;
    }

    pub fn as_bytes(&self) -> &[u8] {
        if self.ptr.is_null() {
            &[]
        } else {
            unsafe { std::slice::from_raw_parts(self.ptr, self.len) }
        }
    }

    pub fn free(&mut self) {
        if !self.ptr.is_null() {
            unsafe { alloc::free(self.ptr, self.cap) };
            self.ptr = ptr::null_mut();
            self.len = 0;
            self.cap = 0;
        }
    }
}

impl Default for Sb {
    fn default() -> Self {
        Sb::new()
    }
}

#[no_mangle]
pub unsafe extern "C" fn glass_rt_sb_lit(sb: *mut Sb, p: *const u8, n: u64) {
    (*sb).push(std::slice::from_raw_parts(p, n as usize));
}

#[no_mangle]
pub unsafe extern "C" fn glass_rt_sb_int(sb: *mut Sb, v: i64) {
    let mut buf = itoa_buf(v);
    (*sb).push(buf.as_bytes_mut());
}

struct Itoa {
    buf: [u8; 20],
    start: usize,
}

impl Itoa {
    fn as_bytes_mut(&mut self) -> &[u8] {
        &self.buf[self.start..]
    }
}

#[inline]
fn itoa_buf(v: i64) -> Itoa {
    let mut buf = [0u8; 20];
    let mut i = 20;
    let neg = v < 0;
    let mut u = v.unsigned_abs();
    loop {
        i -= 1;
        buf[i] = b'0' + (u % 10) as u8;
        u /= 10;
        if u == 0 {
            break;
        }
    }
    if neg {
        i -= 1;
        buf[i] = b'-';
    }
    Itoa { buf, start: i }
}

#[no_mangle]
pub unsafe extern "C" fn glass_rt_sb_float(sb: *mut Sb, v: f64) {
    let mut s = String::new();
    glass_runtime::show::write_float(&mut s, v);
    (*sb).push(s.as_bytes());
}

#[no_mangle]
pub unsafe extern "C" fn glass_rt_sb_bool(sb: *mut Sb, b: bool) {
    (*sb).push(if b { b"true" } else { b"false" });
}

/// A `Char` as itself.
#[no_mangle]
pub unsafe extern "C" fn glass_rt_sb_char(sb: *mut Sb, c: u32) {
    let ch = char::from_u32(c).unwrap_or('\u{FFFD}');
    let mut b = [0u8; 4];
    (*sb).push(ch.encode_utf8(&mut b).as_bytes());
}

/// A `Char` quoted (`'a'`), as inside a list.
#[no_mangle]
pub unsafe extern "C" fn glass_rt_sb_char_quoted(sb: *mut Sb, c: u32) {
    let mut s = String::new();
    glass_runtime::show::write_quoted_char(&mut s, char::from_u32(c).unwrap_or('\u{FFFD}'));
    (*sb).push(s.as_bytes());
}

/// A `String` as itself.
#[no_mangle]
pub unsafe extern "C" fn glass_rt_sb_str(sb: *mut Sb, s: GStr) {
    (*sb).push(s.bytes());
}

/// A `String` quoted with Glass escapes.
#[no_mangle]
pub unsafe extern "C" fn glass_rt_sb_str_quoted(sb: *mut Sb, s: GStr) {
    let mut out = String::new();
    glass_runtime::show::write_quoted_str(&mut out, s.as_str());
    (*sb).push(out.as_bytes());
}

/// Ends the buffer as a `String` (the buffer is freed).
#[no_mangle]
pub unsafe extern "C" fn glass_rt_sb_finish(sb: *mut Sb) -> GStr {
    let b = &mut *sb;
    let s = string::from_bytes_counted(b.as_bytes(), std::str::from_utf8_unchecked(b.as_bytes()).chars().count());
    b.free();
    s
}

/// Shows a list: `[a, b]`.
#[no_mangle]
pub unsafe extern "C" fn glass_rt_show_list(sb: *mut Sb, l: *mut ListObj, ti: *const TypeInfo) {
    let t = &*ti;
    let show = t.show.expect("element type is Show");
    (*sb).push(b"[");
    for i in 0..(*l).len as usize {
        if i > 0 {
            (*sb).push(b", ");
        }
        show(sb, list::data(l).add(i * t.size as usize));
    }
    (*sb).push(b"]");
}

// ---- stdout and stderr ----

struct Out {
    buf: Vec<u8>,
}

struct OutCell(UnsafeCell<Out>);
// Locked by `with_out` whenever tasks run on several threads.
unsafe impl Sync for OutCell {}

static OUT: OutCell = OutCell(UnsafeCell::new(Out { buf: Vec::new() }));
static OUT_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// Runs `f` on the stdout buffer, locked while tasks run on several threads (when they
/// don't, only the calling thread runs Glass code).
fn with_out<R>(f: impl FnOnce(&mut Out) -> R) -> R {
    let _g = crate::mt().then(|| OUT_LOCK.lock().unwrap_or_else(|e| e.into_inner()));
    unsafe { f(&mut *OUT.0.get()) }
}

fn flush_out(o: &mut Out) {
    if !o.buf.is_empty() {
        write_fd(1, &o.buf);
        o.buf.clear();
    }
}

const FLUSH_AT: usize = 1 << 16;

fn write_fd(fd: i32, mut b: &[u8]) {
    while !b.is_empty() {
        let n = unsafe { libc::write(fd, b.as_ptr().cast(), b.len()) };
        if n < 0 {
            if std::io::Error::last_os_error().kind() == std::io::ErrorKind::Interrupted {
                continue;
            }
            return;
        }
        b = &b[n as usize..];
    }
}

/// Writes buffered stdout.
pub fn flush_stdout() {
    with_out(flush_out)
}

#[no_mangle]
pub extern "C" fn glass_rt_flush() {
    flush_stdout()
}

/// Appends to stdout (buffered).
pub fn out(b: &[u8]) {
    with_out(|o| {
        o.buf.extend_from_slice(b);
        if o.buf.len() >= FLUSH_AT {
            flush_out(o);
        }
    })
}

/// Writes to stderr, after flushing stdout so the two streams stay in order on a terminal.
pub fn err(b: &[u8]) {
    flush_stdout();
    write_fd(2, b);
}

/// `print` of a built line: the buffer and a newline (the buffer is freed).
#[no_mangle]
pub unsafe extern "C" fn glass_rt_sb_print(sb: *mut Sb) {
    let b = &mut *sb;
    b.push(b"\n");
    out(b.as_bytes());
    b.free();
}

/// `eprint` of a built line.
#[no_mangle]
pub unsafe extern "C" fn glass_rt_sb_eprint(sb: *mut Sb) {
    let b = &mut *sb;
    b.push(b"\n");
    err(b.as_bytes());
    b.free();
}

#[no_mangle]
pub unsafe extern "C" fn glass_rt_print_str(s: GStr) {
    with_out(|o| {
        o.buf.extend_from_slice(s.bytes());
        o.buf.push(b'\n');
        if o.buf.len() >= FLUSH_AT {
            flush_out(o);
        }
    })
}

#[no_mangle]
pub unsafe extern "C" fn glass_rt_print_int(v: i64) {
    let mut b = itoa_buf(v);
    with_out(|o| {
        o.buf.extend_from_slice(b.as_bytes_mut());
        o.buf.push(b'\n');
        if o.buf.len() >= FLUSH_AT {
            flush_out(o);
        }
    })
}

#[no_mangle]
pub unsafe extern "C" fn glass_rt_eprint_str(s: GStr) {
    let mut v = s.bytes().to_vec();
    v.push(b'\n');
    err(&v);
}

/// `main` returned `Err(e)`: `error: <e>` on stderr.
#[no_mangle]
pub unsafe extern "C" fn glass_rt_main_error(sb: *mut Sb) {
    let b = &mut *sb;
    let mut line = b"error: ".to_vec();
    line.extend_from_slice(b.as_bytes());
    line.push(b'\n');
    err(&line);
    b.free();
}

/// Buffered stdin, shared by `io.read_line` and `io.read_all`: a static buffer, so reading
/// input allocates nothing but the strings it returns. Native code runs on one thread.
struct Stdin {
    buf: [u8; 1 << 16],
    pos: usize,
    end: usize,
    eof: bool,
}

static mut STDIN: Stdin = Stdin { buf: [0; 1 << 16], pos: 0, end: 0, eof: false };
static STDIN_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// Refills the buffer; false at the end of input.
unsafe fn refill(s: &mut Stdin) -> bool {
    if s.eof {
        return false;
    }
    loop {
        let n = libc::read(0, s.buf.as_mut_ptr().cast(), s.buf.len());
        if n > 0 {
            s.pos = 0;
            s.end = n as usize;
            return true;
        }
        if n < 0 && *libc::__errno_location() == libc::EINTR {
            continue;
        }
        s.eof = true;
        return false;
    }
}

/// `io.read_line()`: writes the next line (without `\n` or `\r\n`) to `out` and returns
/// true, or returns false at the end of input. Flushes stdout first, so a prompt shows.
#[no_mangle]
pub unsafe extern "C" fn glass_rt_read_line(out: *mut GStr) -> bool {
    flush_stdout();
    let _g = crate::mt().then(|| STDIN_LOCK.lock().unwrap_or_else(|e| e.into_inner()));
    let s = &mut *std::ptr::addr_of_mut!(STDIN);
    let mut line: Vec<u8> = Vec::new();
    let mut any = false;
    loop {
        if s.pos == s.end && !refill(s) {
            break;
        }
        any = true;
        let chunk = &s.buf[s.pos..s.end];
        match chunk.iter().position(|&b| b == b'\n') {
            Some(i) => {
                line.extend_from_slice(&chunk[..i]);
                s.pos += i + 1;
                if line.last() == Some(&b'\r') {
                    line.pop();
                }
                *out = bytes_to_gstr(line);
                return true;
            }
            None => {
                line.extend_from_slice(chunk);
                s.pos = s.end;
            }
        }
    }
    if !any {
        return false;
    }
    *out = bytes_to_gstr(line);
    true
}

/// `io.read_all()`: the rest of stdin.
#[no_mangle]
pub unsafe extern "C" fn glass_rt_read_all() -> GStr {
    flush_stdout();
    let _g = crate::mt().then(|| STDIN_LOCK.lock().unwrap_or_else(|e| e.into_inner()));
    let s = &mut *std::ptr::addr_of_mut!(STDIN);
    let mut all: Vec<u8> = Vec::new();
    loop {
        if s.pos == s.end && !refill(s) {
            break;
        }
        all.extend_from_slice(&s.buf[s.pos..s.end]);
        s.pos = s.end;
    }
    bytes_to_gstr(all)
}

/// A string from bytes read from outside, replacing invalid UTF-8 like the VM.
fn bytes_to_gstr(buf: Vec<u8>) -> GStr {
    match String::from_utf8(buf) {
        Ok(s) => crate::string::from_str(&s),
        Err(e) => crate::string::from_str(&String::from_utf8_lossy(e.as_bytes())),
    }
}
