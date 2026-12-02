//! Program start: the C `main` that generated code defines calls [`glass_rt_start`], which
//! registers the program's source files (for panic reports), sets up the runtime state from
//! the configuration baked into the executable (grants, seed: [`crate::state`]), locks the
//! process down with those grants (`glass_sandbox`, before any thread starts), builds
//! `args`, and runs the Glass `main` on a thread with a large stack (1 GiB reserved,
//! committed lazily), so deep recursion and deep recursive values behave as on the VM. A
//! stack overflow is reported as a panic (R0012).
//!
//! A test executable (`glass test --native`) starts through [`glass_rt_start_tests`] and runs
//! `exe K SEED`: test number `K` of the reflected test list, through `glass_vm`'s test runner
//! ([`crate::testrun`]). Only that entry refers to the test runner and the JSON it reports
//! in, so other executables don't link them (ADR-255).

use crate::list::{self, ListObj};
use crate::panic::panic_with;
use crate::show::flush_stdout;
use crate::string::{self, GStr};
use glass_diag::SourceFile;
use std::sync::{Arc, OnceLock};

/// One source file of the program: its display name and text.
#[repr(C)]
pub struct SrcEntry {
    pub name: *const u8,
    pub name_len: u64,
    pub text: *const u8,
    pub text_len: u64,
}

struct Sources {
    ptr: *const SrcEntry,
    len: usize,
}
unsafe impl Send for Sources {}
unsafe impl Sync for Sources {}

static SOURCES: OnceLock<Sources> = OnceLock::new();

/// Source file `i`, for a panic report.
pub fn source(i: usize) -> Option<Arc<SourceFile>> {
    let s = SOURCES.get()?;
    if i >= s.len {
        return None;
    }
    unsafe {
        let e = &*s.ptr.add(i);
        let name = String::from_utf8_lossy(std::slice::from_raw_parts(e.name, e.name_len as usize)).into_owned();
        let text = String::from_utf8_lossy(std::slice::from_raw_parts(e.text, e.text_len as usize)).into_owned();
        Some(SourceFile::new(name, text))
    }
}

const STACK: usize = 1 << 30;

struct SendPtr(*mut ListObj);
unsafe impl Send for SendPtr {}

static mut STACK_LO: usize = 0;
static mut STACK_HI: usize = 0;

/// One Glass function, for stack traces: generated code lists every function it emits in
/// the `glass_text` section.
#[repr(C)]
pub struct FnEntry {
    pub addr: usize,
    pub name: *const u8,
    pub name_len: u64,
    /// 1 for the entry function (it stands for `main` when `main` was inlined into it).
    pub flags: u64,
}

/// What generated code tells the runtime about the program (`@glass.info`).
#[repr(C)]
pub struct ProgramInfo {
    pub srcs: *const SrcEntry,
    pub nsrcs: u64,
    pub fns: *const FnEntry,
    pub nfns: u64,
    /// The bounds of the `glass_text` section, where all Glass functions are.
    pub text_lo: usize,
    pub text_hi: usize,
    /// Types, layouts and callable functions for the runtime (null: none needed).
    pub reflect: *const crate::reflect::ReflectInfo,
    /// The configuration `glass build` baked in (`glass_codegen::config_bytes`): netstrings,
    /// the seed (empty for none) and then each grant.
    pub config: *const u8,
    pub config_len: u64,
    /// 1 for a test executable (which starts through [`glass_rt_start_tests`]).
    pub test: u64,
}

/// The baked configuration.
struct Config {
    grants: Vec<String>,
    seed: Option<u64>,
}

fn config(info: &ProgramInfo) -> Config {
    let bytes = if info.config.is_null() {
        &[][..]
    } else {
        unsafe { std::slice::from_raw_parts(info.config, info.config_len as usize) }
    };
    match parse_config(bytes) {
        Some((seed, grants)) => Config { grants, seed },
        None => fail_start("the executable's baked-in configuration is damaged"),
    }
}

/// Reads `glass_codegen::config_bytes`: netstrings (`5:hello,`), the seed (empty for none)
/// and then each grant. `None` if malformed. Nothing baked in is no seed and no grants.
pub fn parse_config(mut b: &[u8]) -> Option<(Option<u64>, Vec<String>)> {
    let mut fields = Vec::new();
    while !b.is_empty() {
        let colon = b.iter().position(|&c| c == b':')?;
        let len: usize = std::str::from_utf8(&b[..colon]).ok()?.parse().ok()?;
        let rest = &b[colon + 1..];
        if rest.len() <= len || rest[len] != b',' {
            return None;
        }
        fields.push(String::from_utf8(rest[..len].to_vec()).ok()?);
        b = &rest[len + 1..];
    }
    let mut fields = fields.into_iter();
    let seed = match fields.next() {
        None => None,
        Some(s) if s.is_empty() => None,
        Some(s) => Some(s.parse().ok()?),
    };
    Some((seed, fields.collect()))
}

/// The file descriptor `glass test --native` reads the outcome from (`GLASS_RT_RECORD_FD`).
static RECORD_FD: OnceLock<i32> = OnceLock::new();

/// Under `glass test --native`, writes `text` (one JSON object) as the test's record and
/// returns true; otherwise returns false.
pub fn write_test_record(text: &str) -> bool {
    let Some(&fd) = RECORD_FD.get() else { return false };
    let b = text.as_bytes();
    let mut off = 0;
    while off < b.len() {
        let n = unsafe { libc::write(fd, b[off..].as_ptr().cast(), b.len() - off) };
        if n <= 0 {
            break;
        }
        off += n as usize;
    }
    true
}

fn fail_start(msg: &str) -> ! {
    flush_stdout();
    crate::show::err(format!("glass: {msg}\n").as_bytes());
    unsafe { libc::_exit(2) }
}

struct Info(*const ProgramInfo);
unsafe impl Send for Info {}
unsafe impl Sync for Info {}

static INFO: OnceLock<Info> = OnceLock::new();

/// The program's function table and the bounds of its code.
pub fn program_info() -> Option<&'static ProgramInfo> {
    INFO.get().map(|i| unsafe { &*i.0 })
}

/// Runs the program. `entry` calls the Glass `main` with the argument list and returns the
/// exit status.
#[no_mangle]
pub unsafe extern "C" fn glass_rt_start(
    argc: i32,
    argv: *const *const libc::c_char,
    entry: extern "C" fn(*mut ListObj) -> i32,
    info: *const ProgramInfo,
) -> i32 {
    start(argc, argv, entry, info, None)
}

/// Runs a test executable: `exe K SEED` runs test `K` with that seed. Under
/// `glass test --native`, results and panics go to the record file it names.
#[no_mangle]
pub unsafe extern "C" fn glass_rt_start_tests(
    argc: i32,
    argv: *const *const libc::c_char,
    entry: extern "C" fn(*mut ListObj) -> i32,
    info: *const ProgramInfo,
) -> i32 {
    if let Some(fd) = std::env::var("GLASS_RT_RECORD_FD").ok().and_then(|v| v.parse::<i32>().ok()) {
        let _ = RECORD_FD.set(fd);
        crate::panic::record_panics(crate::panic::write_record);
    }
    start(argc, argv, entry, info, Some(crate::testrun::run))
}

/// Starts the program; `tests` runs test `K` with a seed in a test executable.
unsafe fn start(
    argc: i32,
    argv: *const *const libc::c_char,
    entry: extern "C" fn(*mut ListObj) -> i32,
    info: *const ProgramInfo,
    tests: Option<fn(usize, u64) -> i32>,
) -> i32 {
    let _ = INFO.set(Info(info));
    let _ = SOURCES.set(Sources { ptr: (*info).srcs, len: (*info).nsrcs as usize });
    let test = tests.is_some();
    let mut argv_s: Vec<String> = Vec::new();
    for i in 1..argc.max(0) as usize {
        let c = std::ffi::CStr::from_ptr(*argv.add(i));
        argv_s.push(c.to_string_lossy().into_owned());
    }
    let cfg = config(&*info);
    // A test executable gets `K SEED`; its random generator is seeded per test.
    let (test_index, seed) = if test {
        let k = argv_s.first().and_then(|a| a.parse::<usize>().ok());
        let seed = argv_s.get(1).and_then(|a| a.parse::<u64>().ok()).unwrap_or(0);
        (k, Some(seed))
    } else {
        (None, cfg.seed)
    };
    let st = match crate::state::init(&cfg.grants, seed, test) {
        Ok(st) => st,
        Err(e) => fail_start(&e),
    };
    // The OS sandbox, before any thread starts (glass_sandbox, ADR-067).
    let mut opts = glass_sandbox::LockdownOptions::default();
    if let Some(root) = &st.test_root {
        opts.extra_write.push(root.clone());
    }
    if let Err(e) = glass_sandbox::lockdown(&st.caps, &opts) {
        fail_start(&e.to_string());
    }
    crate::sched::init(test, seed.unwrap_or(0));
    // Not for test executables: a failed case abandons what its task held.
    let leaks = !test && std::env::var_os("GLASS_RT_LEAKS").is_some();
    if leaks {
        // The reflection table (decoded on first use) lives as long as the program, like
        // the rest of the runtime's state: decode it before counting starts.
        if !(*info).reflect.is_null() {
            crate::reflect::reflect();
        }
        crate::alloc::count_blocks();
    }
    let base = crate::alloc::live_blocks();
    let args: Vec<GStr> = if test { Vec::new() } else { argv_s.iter().map(|a| string::from_str(a)).collect() };
    let list = SendPtr(string::list_of_strs(args.into_iter()));
    let handle = std::thread::Builder::new().name("glass-main".into()).stack_size(STACK).spawn(move || {
        let l = list;
        crate::sched::enter_main();
        install_overflow_handler();
        let code = match (tests, test_index) {
            (Some(run), Some(k)) => {
                let _ = l;
                run(k, seed.unwrap_or(0))
            }
            (Some(_), None) => 2,
            (None, _) => entry(l.0),
        };
        flush_stdout();
        crate::sched::trim();
        (code, crate::alloc::live_blocks())
    });
    let code = match handle {
        Ok(h) => {
            let (code, _) = h.join().unwrap_or((101, 0));
            if leaks {
                // Every value the program made is freed by now: what's left is runtime
                // bookkeeping (the thread handle, the stdout buffer), a small constant.
                eprintln!("glass: {} blocks live at exit", crate::alloc::live_blocks() - base);
            }
            code
        }
        Err(_) => {
            // Couldn't reserve the large stack: run on this thread.
            crate::sched::enter_main();
            let l = list::empty();
            entry(l)
        }
    };
    flush_stdout();
    code
}

/// Records this thread's stack and catches SIGSEGV on an alternate stack, so overflowing
/// the stack is a panic (R0012) instead of a crash.
unsafe fn install_overflow_handler() {
    let mut attr: libc::pthread_attr_t = std::mem::zeroed();
    if libc::pthread_getattr_np(libc::pthread_self(), &mut attr) == 0 {
        let mut addr: *mut libc::c_void = std::ptr::null_mut();
        let mut size: libc::size_t = 0;
        libc::pthread_attr_getstack(&attr, &mut addr, &mut size);
        STACK_LO = addr as usize;
        STACK_HI = addr as usize + size;
        libc::pthread_attr_destroy(&mut attr);
    }
    // The report is rendered on this stack: give it room (committed lazily).
    let alt_size = 1 << 20;
    let alt = libc::mmap(
        std::ptr::null_mut(),
        alt_size,
        libc::PROT_READ | libc::PROT_WRITE,
        libc::MAP_PRIVATE | libc::MAP_ANONYMOUS,
        -1,
        0,
    );
    if alt == libc::MAP_FAILED {
        return;
    }
    let ss = libc::stack_t { ss_sp: alt, ss_flags: 0, ss_size: alt_size };
    libc::sigaltstack(&ss, std::ptr::null_mut());
    let mut sa: libc::sigaction = std::mem::zeroed();
    sa.sa_sigaction = on_segv as *const () as usize;
    sa.sa_flags = libc::SA_SIGINFO | libc::SA_ONSTACK;
    libc::sigemptyset(&mut sa.sa_mask);
    libc::sigaction(libc::SIGSEGV, &sa, std::ptr::null_mut());
    libc::sigaction(libc::SIGBUS, &sa, std::ptr::null_mut());
}

extern "C" fn on_segv(_sig: i32, info: *mut libc::siginfo_t, _ctx: *mut libc::c_void) {
    let addr = unsafe { (*info).si_addr() } as usize;
    let guard = 1 << 20;
    if let Some((lo, hi)) = crate::sched::current_stack() {
        // A task's stack: reported without switching stacks (the process ends).
        if addr + guard >= lo && addr < hi {
            crate::panic::fatal(crate::panic::PanicRecord {
                code: "R0012",
                message: "stack overflow: the call stack is too deep".into(),
                place: None,
                notes: vec!["look for recursion without a base case, or rewrite deep recursion as a loop".into()],
                frames: Vec::new(),
                complete: true,
                exit: None,
            });
        }
    }
    let (lo, hi) = unsafe { (STACK_LO, STACK_HI) };
    if lo != 0 && addr + guard >= lo && addr < hi {
        panic_with(
            "R0012",
            "stack overflow: the call stack is too deep".into(),
            vec!["look for recursion without a base case, or rewrite deep recursion as a loop".into()],
            std::ptr::null(),
        );
    }
    let msg = b"glass: internal error: segmentation fault in native code\n";
    unsafe {
        libc::write(2, msg.as_ptr().cast(), msg.len());
        libc::_exit(134);
    }
}

#[cfg(test)]
mod tests {
    use super::parse_config;

    #[test]
    fn baked_config_round_trips() {
        let grants = vec!["net=api.example.com".to_string(), "fs.read=/tmp/a,b:c".to_string(), String::new(), "héllo".to_string()];
        for seed in [None, Some(0), Some(u64::MAX)] {
            let bytes = glass_codegen_config(&grants, seed);
            assert_eq!(parse_config(bytes.as_bytes()), Some((seed, grants.clone())));
        }
        assert_eq!(parse_config(b""), Some((None, vec![])));
        assert_eq!(parse_config(b"0:,"), Some((None, vec![])));
        for bad in [&b"3:ab,"[..], b"x:,", b"2:ab", b"2:abc", b"1:x,", b"0:,1:a"] {
            assert_eq!(parse_config(bad), None, "{:?}", String::from_utf8_lossy(bad));
        }
    }

    /// The format `glass_codegen::config_bytes` writes (that crate isn't a dependency here).
    fn glass_codegen_config(grants: &[String], seed: Option<u64>) -> String {
        let seed = seed.map_or(String::new(), |s| s.to_string());
        std::iter::once(&seed).chain(grants).map(|f| format!("{}:{f},", f.len())).collect()
    }
}
