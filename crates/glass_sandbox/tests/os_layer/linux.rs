//! Each scenario runs in a fresh child process: this binary, re-executed with
//! `GLASS_SANDBOX_SCENARIO` set. The child locks itself down and then probes with raw
//! `std::fs`, `std::net` and `std::process` calls (never `glass_runtime`'s checked ones, except
//! in the scenario that shows the runtime still works). A child exits 0 to pass and 77 to
//! skip, printing why (the kernel lacks a feature); anything else fails.

use glass_runtime::Capabilities;
use glass_sandbox::{lockdown, LockdownOptions, LockdownReport, Status};
use std::fmt::Debug;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream, UdpSocket};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::process::Command;

const SCENARIO: &str = "GLASS_SANDBOX_SCENARIO";
const DIR: &str = "GLASS_SANDBOX_DIR";
const SKIP: i32 = 77;

type Run = fn(&Path);

const SCENARIOS: &[(&str, Run)] = &[
    ("fs_read_outside_grants", fs_read_outside_grants),
    ("fs_write_under_read_grant", fs_write_under_read_grant),
    ("tcp_ports", tcp_ports),
    ("no_net_grant", no_net_grant),
    ("no_proc_grant", no_proc_grant),
    ("proc_grant", proc_grant),
    ("threads", threads),
    ("always_denied", always_denied),
    ("runtime_dns_and_tls_still_work", runtime_dns_and_tls_still_work),
    ("seccomp_alone", seccomp_alone),
    ("landlock_alone", landlock_alone),
    ("unix_sockets", unix_sockets),
];

pub fn main() {
    if let Ok(name) = std::env::var(SCENARIO) {
        let dir = PathBuf::from(std::env::var(DIR).expect("GLASS_SANDBOX_DIR"));
        let (_, run) = SCENARIOS.iter().find(|(n, _)| *n == name).expect("unknown scenario");
        run(&dir);
        std::process::exit(0);
    }
    parent();
}

// ---- the parent: one child per scenario ----

fn parent() {
    let filters: Vec<String> = std::env::args().skip(1).filter(|a| !a.starts_with('-')).collect();
    let verbose = std::env::args().any(|a| a == "--nocapture");
    let selected: Vec<&(&str, Run)> =
        SCENARIOS.iter().filter(|(n, _)| filters.is_empty() || filters.iter().any(|f| n.contains(f.as_str()))).collect();
    println!("\nrunning {} tests", selected.len());
    let base = Path::new(env!("CARGO_TARGET_TMPDIR")).join("glass_sandbox_os_layer");
    let exe = std::env::current_exe().unwrap();
    let (mut passed, mut skipped, mut failed) = (0, 0, Vec::new());
    for (name, _) in selected {
        let dir = base.join(name);
        let _ = std::fs::remove_dir_all(&dir);
        setup(&dir);
        let out = Command::new(&exe).env(SCENARIO, name).env(DIR, &dir).output().unwrap();
        let stdout = String::from_utf8_lossy(&out.stdout);
        let stderr = String::from_utf8_lossy(&out.stderr);
        match out.status.code() {
            Some(0) => {
                passed += 1;
                println!("test {name} ... ok");
            }
            Some(SKIP) => {
                skipped += 1;
                let why = stdout.lines().find_map(|l| l.strip_prefix("skip: ")).unwrap_or("?");
                println!("test {name} ... skipped: {why}");
            }
            _ => {
                println!("test {name} ... FAILED");
                failed.push((name, stdout.into_owned(), stderr.into_owned(), out.status));
                continue;
            }
        }
        if verbose {
            print!("{stdout}{stderr}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
    for (name, stdout, stderr, status) in &failed {
        println!("\n---- {name} ({status}) ----\n{stdout}{stderr}");
    }
    let result = if failed.is_empty() { "ok" } else { "FAILED" };
    println!("\ntest result: {result}. {passed} passed; {} failed; {skipped} skipped\n", failed.len());
    if !failed.is_empty() {
        std::process::exit(1);
    }
}

/// `granted/` (read grants), `secret/` (never granted), `out/` (write grants).
fn setup(dir: &Path) {
    std::fs::create_dir_all(dir.join("granted/sub")).unwrap();
    std::fs::create_dir_all(dir.join("secret")).unwrap();
    std::fs::create_dir_all(dir.join("out")).unwrap();
    std::fs::write(dir.join("granted/a.txt"), "granted").unwrap();
    std::fs::write(dir.join("granted/sub/b.txt"), "b").unwrap();
    std::fs::write(dir.join("secret/key"), "secret").unwrap();
}

// ---- helpers for the children ----

fn lock(flags: &[String]) -> LockdownReport {
    lock_with(flags, &LockdownOptions::default())
}

fn lock_with(flags: &[String], opts: &LockdownOptions) -> LockdownReport {
    let caps = Capabilities::from_flags(flags).unwrap();
    let report = lockdown(&caps, opts).unwrap_or_else(|e| panic!("lockdown: {e}"));
    print!("{report}");
    report
}

fn skip(why: &str) -> ! {
    println!("skip: {why}");
    std::process::exit(SKIP)
}

fn skip_unless(status: &Status, what: &str) {
    if let Status::NotEnforced(why) = status {
        skip(&format!("{what} not enforced: {why}"));
    }
}

/// The call failed with EACCES (Landlock) or EPERM (seccomp).
fn denied<T: Debug>(what: &str, r: std::io::Result<T>) {
    match r {
        Err(e) if matches!(e.raw_os_error(), Some(libc::EACCES) | Some(libc::EPERM)) => {
            println!("ok: {what} denied ({e})")
        }
        other => panic!("{what}: expected EACCES or EPERM, got {other:?}"),
    }
}

fn allowed<T>(what: &str, r: std::io::Result<T>) -> T {
    match r {
        Ok(v) => {
            println!("ok: {what} allowed");
            v
        }
        Err(e) => panic!("{what}: expected success, got {e}"),
    }
}

fn read_file(p: &Path) -> std::io::Result<String> {
    std::fs::read_to_string(p)
}

fn fs_grants(dir: &Path) -> Vec<String> {
    vec![format!("fs={}:read", dir.join("granted").display()), format!("fs={}:write", dir.join("out").display())]
}

// ---- scenarios ----

fn fs_read_outside_grants(dir: &Path) {
    let r = lock(&fs_grants(dir));
    skip_unless(&r.landlock_fs, "Landlock file rules");
    assert_eq!(allowed("read granted/a.txt", read_file(&dir.join("granted/a.txt"))), "granted");
    allowed("read granted/sub/b.txt", read_file(&dir.join("granted/sub/b.txt")));
    allowed("list granted/", std::fs::read_dir(dir.join("granted")));
    denied("read secret/key", read_file(&dir.join("secret/key")));
    denied("list the parent of the grants", std::fs::read_dir(dir));
    denied("read /etc/passwd", read_file(Path::new("/etc/passwd")));
    // The system allowlist stays readable.
    allowed("read /dev/urandom", std::fs::File::open("/dev/urandom"));
}

fn fs_write_under_read_grant(dir: &Path) {
    let r = lock(&fs_grants(dir));
    skip_unless(&r.landlock_fs, "Landlock file rules");
    denied("create granted/new.txt", std::fs::File::create(dir.join("granted/new.txt")));
    denied("open granted/a.txt for writing", std::fs::OpenOptions::new().append(true).open(dir.join("granted/a.txt")));
    denied("remove granted/a.txt", std::fs::remove_file(dir.join("granted/a.txt")));
    denied("make granted/d/", std::fs::create_dir(dir.join("granted/d")));
    denied("move granted/a.txt into out/", std::fs::rename(dir.join("granted/a.txt"), dir.join("out/a.txt")));
    denied("write secret/key", std::fs::write(dir.join("secret/key"), "x"));
    // The write grant allows writing, reading back, renaming and removing.
    allowed("write out/x.txt", std::fs::write(dir.join("out/x.txt"), "x"));
    assert_eq!(allowed("read out/x.txt", read_file(&dir.join("out/x.txt"))), "x");
    allowed("rename out/x.txt", std::fs::rename(dir.join("out/x.txt"), dir.join("out/y.txt")));
    allowed("make out/d/", std::fs::create_dir(dir.join("out/d")));
    allowed("copy a granted file into out/", std::fs::copy(dir.join("granted/a.txt"), dir.join("out/d/a.txt")));
    allowed("remove out/y.txt", std::fs::remove_file(dir.join("out/y.txt")));
}

fn free_port() -> u16 {
    TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port()
}

fn tcp_ports(_dir: &Path) {
    let granted = TcpListener::bind("127.0.0.1:0").unwrap();
    let other = TcpListener::bind("127.0.0.1:0").unwrap();
    let (p1, p2, listen) = (granted.local_addr().unwrap().port(), other.local_addr().unwrap().port(), free_port());
    let r = lock(&[format!("net=127.0.0.1:{p1}"), format!("net=listen:{listen}")]);
    skip_unless(&r.landlock_net, "Landlock network rules");
    allowed("connect to the granted port", TcpStream::connect(("127.0.0.1", p1)));
    denied("connect to another port", TcpStream::connect(("127.0.0.1", p2)));
    allowed("listen on the granted port", TcpListener::bind(("127.0.0.1", listen)));
    denied("listen on another port", TcpListener::bind("127.0.0.1:0"));
    if r.landlock_abi >= 10 {
        // IP literals need no DNS, so no UDP at all.
        denied("bind a UDP socket", UdpSocket::bind("127.0.0.1:0"));
    } else {
        println!("note: UDP port rules need Landlock ABI 10; not checked");
    }
}

fn no_net_grant(_dir: &Path) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let r = lock(&[]);
    if !r.seccomp.is_enforced() && r.landlock_abi < 10 {
        skip("needs seccomp, or Landlock ABI 10 for UDP");
    }
    denied("create a UDP socket", UdpSocket::bind("127.0.0.1:0"));
    denied("connect over TCP", TcpStream::connect(("127.0.0.1", port)));
    denied("listen over TCP", TcpListener::bind("127.0.0.1:0"));
}

fn no_proc_grant(_dir: &Path) {
    if !Path::new("/usr/bin/true").exists() {
        skip("no /usr/bin/true");
    }
    let r = lock(&[]);
    if !r.seccomp.is_enforced() {
        skip_unless(&r.landlock_fs, "seccomp and Landlock file rules");
    }
    denied("run /usr/bin/true", Command::new("/usr/bin/true").status());
}

fn same_file(a: &Path, b: &Path) -> bool {
    match (std::fs::metadata(a), std::fs::metadata(b)) {
        (Ok(x), Ok(y)) => (x.dev(), x.ino()) == (y.dev(), y.ino()),
        _ => false,
    }
}

fn proc_grant(_dir: &Path) {
    let t = Path::new("/usr/bin/true");
    if !t.exists() {
        skip("no /usr/bin/true");
    }
    // Another program that isn't the same file (coreutils may be one multi-call binary).
    let other = ["/usr/bin/false", "/bin/sh", "/usr/bin/env"].into_iter().map(Path::new).find(|p| p.exists() && !same_file(p, t));
    let r = lock(&["proc=/usr/bin/true".to_owned()]);
    let status = allowed("run the granted /usr/bin/true", Command::new(t).status());
    assert!(status.success());
    skip_unless(&r.landlock_fs, "Landlock file rules");
    match other {
        Some(p) => denied(&format!("run {}", p.display()), Command::new(p).status()),
        None => println!("note: no second program to try"),
    }
}

fn threads(dir: &Path) {
    use std::sync::mpsc;
    let (go, wait) = mpsc::channel::<()>();
    let (done, result) = mpsc::channel();
    let secret = dir.join("secret/key");
    let early_secret = secret.clone();
    // Started before lockdown: covered only if lockdown reaches every thread.
    let early = std::thread::spawn(move || {
        wait.recv().unwrap();
        done.send(read_file(&early_secret)).unwrap();
    });
    let r = lock(&fs_grants(dir));
    skip_unless(&r.landlock_fs, "Landlock file rules");
    go.send(()).unwrap();
    let early_result = result.recv().unwrap();
    early.join().unwrap();
    // Started after lockdown (glibc falls back from clone3 to clone).
    let granted = dir.join("granted/a.txt");
    let late = std::thread::spawn(move || (read_file(&secret), read_file(&granted))).join().unwrap();
    denied("read secret/key on a new thread", late.0);
    allowed("read granted/a.txt on a new thread", late.1);
    if r.all_threads {
        denied("read secret/key on a thread started before lockdown", early_result);
    } else {
        skip("this kernel can't restrict threads that already exist (Landlock ABI 8)");
    }
}

fn always_denied(_dir: &Path) {
    // Even with every grant the runtime has, these stay off.
    let r = lock(&["net=*".to_owned(), "proc".to_owned()]);
    skip_unless(&r.seccomp, "seccomp");
    let last = || std::io::Error::last_os_error();
    let check = |what: &str, ret: libc::c_long| {
        let r = if ret < 0 { Err(last()) } else { Ok(ret) };
        denied(what, r);
    };
    // SAFETY: each call either fails (what's tested) or has no effect on this process
    // worth worrying about in a test child.
    unsafe {
        check("ptrace(PTRACE_TRACEME)", libc::ptrace(libc::PTRACE_TRACEME, 0, 0, 0));
        check("unshare(CLONE_NEWUSER)", libc::unshare(libc::CLONE_NEWUSER) as libc::c_long);
        let mut params = [0u8; 120];
        check("io_uring_setup", libc::syscall(libc::SYS_io_uring_setup, 1, params.as_mut_ptr()));
        check("bpf", libc::syscall(libc::SYS_bpf, 0, std::ptr::null::<u8>(), 0));
        let c = 0u8;
        check("ioctl(TIOCSTI)", libc::ioctl(0, libc::TIOCSTI, &c as *const u8) as libc::c_long);
    }
}

fn runtime_dns_and_tls_still_work(dir: &Path) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let resolves = resolves("localhost", port);
    let certs_before = rustls_native_certs::load_native_certs().certs.len();
    let mut flags = vec![format!("net=localhost:{port}"), format!("fs={}:read", dir.join("granted").display())];
    let has_true = Path::new("/usr/bin/true").exists();
    if has_true {
        flags.push("proc=/usr/bin/true".into());
    }
    let caps = Capabilities::from_flags(&flags).unwrap();
    let r = lock(&flags);
    if resolves {
        let mut s = allowed("connect to localhost by name", TcpStream::connect(("localhost", port)));
        let (mut peer, _) = listener.accept().unwrap();
        peer.write_all(b"hi").unwrap();
        let mut buf = [0u8; 2];
        s.read_exact(&mut buf).unwrap();
        assert_eq!(&buf, b"hi");
    } else {
        println!("note: localhost doesn't resolve here; not checked");
    }
    if certs_before > 0 {
        let after = rustls_native_certs::load_native_certs().certs.len();
        assert_eq!(after, certs_before, "TLS roots readable after lockdown");
        println!("ok: {after} TLS root certificates still load");
    }
    let text = glass_runtime::fs::read_text(&caps, &dir.join("granted/a.txt").display().to_string()).unwrap();
    assert_eq!(text.unwrap(), "granted");
    println!("ok: glass_runtime::fs::read_text of a granted file");
    if has_true {
        let out = glass_runtime::proc::run(&caps, "/usr/bin/true", &[]).unwrap().unwrap();
        assert_eq!(out.status, 0);
        println!("ok: glass_runtime::proc::run of a granted program");
    }
    // The runtime layer still reports first, with its own error.
    let p = glass_runtime::fs::read_text(&caps, &dir.join("secret/key").display().to_string()).unwrap_err();
    assert_eq!(p.code, "R0009");
    if r.landlock_fs.is_enforced() {
        denied("raw read of secret/key", read_file(&dir.join("secret/key")));
    }
}

/// A kernel without Landlock: seccomp alone still blocks IP sockets, exec, and (since it
/// can't tell which UNIX sockets are safe) UNIX sockets.
fn seccomp_alone(dir: &Path) {
    // `require` refuses the result, but what could be applied stays applied.
    let caps = Capabilities::from_flags(&fs_grants(dir)).unwrap();
    let r = match lockdown(&caps, &LockdownOptions { skip_landlock: true, require: true, ..Default::default() }) {
        Err(glass_sandbox::SandboxError::NotEnforced(r)) => *r,
        other => panic!("`require` accepted a lockdown without Landlock: {other:?}"),
    };
    print!("{r}");
    assert!(matches!(r.landlock_fs, Status::NotEnforced(_)) && r.landlock_abi == 0, "{r}");
    skip_unless(&r.seccomp, "seccomp");
    assert!(r.notes.iter().any(|n| n.contains("UNIX sockets are refused")), "{r}");
    allowed("read secret/key (no Landlock)", read_file(&dir.join("secret/key")));
    denied("create a UDP socket", UdpSocket::bind("127.0.0.1:0"));
    std::env::set_current_dir(dir).unwrap();
    denied("connect to a UNIX socket", std::os::unix::net::UnixStream::connect("out/sock"));
    if Path::new("/usr/bin/true").exists() {
        denied("run /usr/bin/true", Command::new("/usr/bin/true").status());
    }
}

/// A kernel without seccomp: Landlock alone still blocks files, TCP, UDP (ABI 10) and exec.
fn landlock_alone(dir: &Path) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let r = lock_with(&fs_grants(dir), &LockdownOptions { skip_seccomp: true, ..Default::default() });
    assert!(matches!(r.seccomp, Status::NotEnforced(_)), "{r}");
    skip_unless(&r.landlock_fs, "Landlock file rules");
    denied("read secret/key", read_file(&dir.join("secret/key")));
    if Path::new("/usr/bin/true").exists() {
        denied("run /usr/bin/true", Command::new("/usr/bin/true").status());
    }
    if r.landlock_net.is_enforced() {
        denied("connect over TCP", TcpStream::connect(("127.0.0.1", port)));
    }
    if r.landlock_abi >= 10 {
        denied("bind a UDP socket", UdpSocket::bind("127.0.0.1:0"));
    }
}

/// UNIX sockets made outside the sandbox (here: before lockdown) are reachable only beneath
/// a write grant (Landlock ABI 9); abstract ones not at all (ABI 6).
fn unix_sockets(dir: &Path) {
    use std::os::linux::net::SocketAddrExt;
    use std::os::unix::net::{SocketAddr, UnixListener, UnixStream};
    // Relative paths: socket paths are limited to 108 bytes.
    std::env::set_current_dir(dir).unwrap();
    let _secret = UnixListener::bind("secret/sock").unwrap();
    let _out = UnixListener::bind("out/sock").unwrap();
    let name = format!("glass-sandbox-test-{}", std::process::id());
    let abstract_addr = SocketAddr::from_abstract_name(name.as_bytes()).unwrap();
    let _abstract = UnixListener::bind_addr(&abstract_addr).unwrap();
    let r = lock(&fs_grants(dir));
    if r.landlock_abi < 9 {
        skip("needs Landlock ABI 9 (without it seccomp refuses every UNIX socket; see seccomp_alone)");
    }
    denied("connect to secret/sock", UnixStream::connect("secret/sock"));
    allowed("connect to out/sock (beneath the write grant)", UnixStream::connect("out/sock"));
    denied("connect to an abstract socket from outside", UnixStream::connect_addr(&abstract_addr));
}

fn resolves(host: &str, port: u16) -> bool {
    use std::net::ToSocketAddrs;
    (host, port).to_socket_addrs().is_ok_and(|mut a| a.next().is_some())
}
