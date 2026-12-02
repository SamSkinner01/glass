//! What the OS layer allows, worked out from the grants before anything is restricted.
//!
//! [`plan`] reads the filesystem (which grant paths exist, where programs are on `PATH`,
//! which interpreter each program needs) but changes nothing, so it can be inspected and
//! tested on any machine. The Linux backend turns a [`Plan`] into Landlock rules and a
//! seccomp filter.
//!
//! # The system allowlist
//!
//! Besides the grants, a locked-down process may read these paths (those that exist). They
//! hold no user data, and the process or its children stop working without them:
//!
//! | Path | Why | When |
//! |---|---|---|
//! | `/usr/lib`, `/usr/lib64`, `/lib`, `/lib64` | shared libraries: `dlopen` (NSS modules for DNS) and child processes | always |
//! | `/etc/ld.so.cache` | the dynamic loader's index of those libraries | always |
//! | `/dev/null` (also writable) | `Stdio::null()` and shell redirections in child processes | always |
//! | `/dev/urandom`, `/dev/random` | randomness for programs that don't use `getrandom` | always |
//! | `/proc/self` | the process's own `/proc` entry (not its children's, whose pid differs) | always |
//! | `/etc/nsswitch.conf`, `/etc/hosts`, `/etc/resolv.conf` | host name lookups | a grant names a host |
//! | `/run/systemd/resolve` (also UNIX-socket connect) | `systemd-resolved`'s socket and the `resolv.conf` it manages | a grant names a host |
//! | `/etc/ssl`, `/etc/pki`, `$SSL_CERT_FILE`, `$SSL_CERT_DIR` | TLS root certificates (`std.http` loads them on the first `https://` request) | any outgoing `net` grant |
//!
//! Granted programs (`proc=PROGRAM`, resolved on `PATH` now) may be executed, together with
//! the interpreter each one names: an ELF program's dynamic loader (`PT_INTERP`) and a
//! script's `#!` interpreter (and, for `#!/usr/bin/env NAME`, `NAME` on `PATH`), to four
//! levels. Under `proc` (any program), execution isn't restricted by path, and the `PATH`
//! directories become readable so programs there can be loaded.

use crate::LockdownOptions;
use glass_runtime::caps::GrantSet;
use std::io::Read;
use std::net::IpAddr;
use std::path::{Path, PathBuf};

/// What a rule allows on a path and, for a directory, on everything beneath it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Access {
    /// Open files for reading, list directories.
    pub read: bool,
    /// Write and truncate files; beneath a directory, also create, rename and remove
    /// entries, and connect to UNIX sockets (as with Unix permissions, connecting to a
    /// socket file takes write access to it).
    pub write: bool,
    /// Execute the file (which also needs read access).
    pub execute: bool,
    /// Connect to UNIX sockets, without write access to files.
    pub connect_unix: bool,
}

impl Access {
    pub const READ: Access = Access { read: true, write: false, execute: false, connect_unix: false };
    pub const WRITE: Access = Access { read: true, write: true, execute: false, connect_unix: false };
    pub const EXECUTE: Access = Access { read: true, write: false, execute: true, connect_unix: false };
}

/// One path the OS layer allows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PathRule {
    pub path: PathBuf,
    pub access: Access,
    /// Where the rule comes from, for reports: `--allow fs=...`, `system: ...`, ...
    pub why: String,
}

/// Which ports an operation may use.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Ports {
    /// Not restricted.
    Any,
    /// Only these (sorted, without duplicates). Empty: none.
    Only(Vec<u16>),
}

impl Ports {
    fn only(mut ports: Vec<u16>) -> Ports {
        ports.sort_unstable();
        ports.dedup();
        Ports::Only(ports)
    }
}

/// Which socket families the process may create (seccomp).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sockets {
    /// Any family (`net=*`).
    Any,
    /// IPv4, IPv6 and the local families (a `net` grant other than `net=*`).
    Ip,
    /// Only local families: UNIX and netlink (no `net` grant).
    Local,
}

/// The network part of a [`Plan`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NetPlan {
    /// TCP `connect`: the granted ports, `Any` when a grant names no port.
    pub tcp_connect: Ports,
    /// TCP `bind`: the `net=listen:PORT` ports.
    pub tcp_bind: Ports,
    /// UDP `connect`/`sendto`: port 53 for DNS (and 0, which glibc's address sorting
    /// connects to) when a grant names a host; nothing otherwise.
    pub udp_send: Ports,
    /// UDP `bind`: port 0 (the automatic ephemeral bind before sending) for DNS.
    pub udp_bind: Ports,
    pub sockets: Sockets,
}

impl NetPlan {
    fn closed() -> NetPlan {
        NetPlan {
            tcp_connect: Ports::Only(Vec::new()),
            tcp_bind: Ports::Only(Vec::new()),
            udp_send: Ports::Only(Vec::new()),
            udp_bind: Ports::Only(Vec::new()),
            sockets: Sockets::Local,
        }
    }

    fn open() -> NetPlan {
        NetPlan { tcp_connect: Ports::Any, tcp_bind: Ports::Any, udp_send: Ports::Any, udp_bind: Ports::Any, sockets: Sockets::Any }
    }
}

/// A grant path that didn't exist, and the existing parent the OS layer allows instead.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Widened {
    pub grant: PathBuf,
    pub granted: PathBuf,
    pub write: bool,
}

/// Everything the OS layer will allow.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plan {
    pub paths: Vec<PathRule>,
    /// Some program may be executed (seccomp allows `execve`).
    pub exec: bool,
    /// Any program may be executed (`proc`): execution isn't restricted by path.
    pub exec_any: bool,
    pub net: NetPlan,
    /// Grant paths that didn't exist, widened to their nearest existing parent: Landlock
    /// can only attach a rule to something that exists, and the runtime allows creating
    /// the path, so the OS layer must not forbid it.
    pub widened: Vec<Widened>,
    /// Anything a reader should know: widened grants, programs not found.
    pub notes: Vec<String>,
}

/// Read-only system paths every locked-down process gets (see the module docs).
pub const SYSTEM_READ: &[(&str, &str)] = &[
    ("/usr/lib", "shared libraries"),
    ("/usr/lib64", "shared libraries"),
    ("/lib", "shared libraries"),
    ("/lib64", "shared libraries"),
    ("/etc/ld.so.cache", "the dynamic loader's library index"),
    ("/dev/urandom", "randomness"),
    ("/dev/random", "randomness"),
    ("/proc/self", "the process's own /proc entry"),
];

/// Read-only paths for host name lookups, when a grant names a host.
pub const DNS_READ: &[&str] = &["/etc/nsswitch.conf", "/etc/hosts", "/etc/resolv.conf"];

/// `systemd-resolved`'s directory: its UNIX socket (used by `nss-resolve`) and the
/// `resolv.conf` it manages (`/etc/resolv.conf` usually links there).
pub const RESOLVED_DIR: &str = "/run/systemd/resolve";

/// TLS root certificate stores, when an outgoing `net` grant exists. `$SSL_CERT_FILE` and
/// `$SSL_CERT_DIR` are added too.
pub const TLS_READ: &[&str] = &["/etc/ssl", "/etc/pki"];

/// How many interpreters deep [`exec_closure`] follows (`script -> env -> python -> ld.so`).
const MAX_INTERP_DEPTH: usize = 4;

/// Works out what the OS layer allows for `grants`.
pub fn plan(grants: &GrantSet, opts: &LockdownOptions) -> Plan {
    let mut p = Plan {
        paths: Vec::new(),
        exec: grants.proc_all || !grants.proc.is_empty(),
        exec_any: grants.proc_all,
        net: NetPlan::closed(),
        widened: Vec::new(),
        notes: Vec::new(),
    };

    // ---- files ----
    if let Some(write) = grants.fs_all {
        p.grant_path(Path::new("/"), write, "--allow fs");
    }
    for (root, write) in &grants.fs {
        let flag = format!("--allow fs={}:{}", root.display(), if *write { "write" } else { "read" });
        p.grant_path(root, *write, &flag);
    }
    for extra in &opts.extra_read {
        p.grant_path(extra, false, "LockdownOptions::extra_read");
    }
    for extra in &opts.extra_write {
        p.grant_path(extra, true, "LockdownOptions::extra_write");
    }
    for (path, why) in SYSTEM_READ {
        p.system(path, Access::READ, why);
    }
    p.system("/dev/null", Access::WRITE, "the null device");

    // ---- network ----
    let names_a_host = grants.connect.iter().any(|(h, _)| h.parse::<IpAddr>().is_err());
    let needs_dns = grants.net_all || names_a_host;
    if grants.net_all {
        p.net = NetPlan::open();
    } else if !grants.connect.is_empty() || !grants.listen.is_empty() {
        let tcp_connect = if grants.connect.iter().any(|(_, port)| port.is_none()) {
            Ports::Any
        } else {
            let mut ports: Vec<u16> = grants.connect.iter().filter_map(|(_, port)| *port).collect();
            if names_a_host {
                ports.push(53); // DNS falls back to TCP for long answers
            }
            Ports::only(ports)
        };
        let (udp_send, udp_bind) = if names_a_host { (vec![0, 53], vec![0]) } else { (Vec::new(), Vec::new()) };
        p.net = NetPlan {
            tcp_connect,
            tcp_bind: Ports::only(grants.listen.clone()),
            udp_send: Ports::only(udp_send),
            udp_bind: Ports::only(udp_bind),
            sockets: Sockets::Ip,
        };
    }
    if needs_dns {
        for path in DNS_READ {
            p.system(path, Access::READ, "host name lookups");
        }
        p.system(RESOLVED_DIR, Access { connect_unix: true, ..Access::READ }, "host name lookups (systemd-resolved)");
    }
    if grants.net_all || !grants.connect.is_empty() {
        for path in TLS_READ {
            p.system(path, Access::READ, "TLS root certificates");
        }
        for var in ["SSL_CERT_FILE", "SSL_CERT_DIR"] {
            if let Some(v) = std::env::var_os(var) {
                for path in std::env::split_paths(&v).filter(|p| p.is_absolute()) {
                    p.system(&path, Access::READ, &format!("TLS root certificates (${var})"));
                }
            }
        }
    }

    // ---- programs ----
    if grants.proc_all {
        for dir in path_dirs() {
            p.system(&dir, Access::READ, "programs on PATH (--allow proc)");
        }
    }
    for (program, resolved) in &grants.proc {
        let found = match resolved {
            Some(path) => path.exists().then(|| path.clone()),
            None => find_on_path(program),
        };
        let Some(exe) = found else {
            p.notes.push(format!("proc={program}: not found, so the OS sandbox doesn't allow running it"));
            continue;
        };
        let mut chain = Vec::new();
        exec_closure(&exe, 0, &mut chain);
        for (i, file) in chain.into_iter().enumerate() {
            let why = if i == 0 { format!("--allow proc={program}") } else { format!("interpreter for proc={program}") };
            p.paths.push(PathRule { path: file, access: Access::EXECUTE, why });
        }
    }
    p
}

impl Plan {
    /// A grant path: the path itself when it exists, else its nearest existing parent.
    fn grant_path(&mut self, root: &Path, write: bool, why: &str) {
        let access = if write { Access::WRITE } else { Access::READ };
        match std::fs::metadata(root) {
            Ok(_) => self.paths.push(PathRule { path: root.to_path_buf(), access, why: why.to_owned() }),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                let parent = nearest_existing_parent(root);
                self.notes.push(format!(
                    "{} doesn't exist, so the OS sandbox allows {} access to its nearest existing parent, {}",
                    root.display(),
                    if write { "write" } else { "read" },
                    parent.display()
                ));
                self.widened.push(Widened { grant: root.to_path_buf(), granted: parent.clone(), write });
                self.paths.push(PathRule { path: parent, access, why: format!("{why} (widened)") });
            }
            Err(e) => self.notes.push(format!("{}: {e}; the OS sandbox doesn't allow it", root.display())),
        }
    }

    /// A system path, if it exists.
    fn system(&mut self, path: impl AsRef<Path>, access: Access, why: &str) {
        let path = path.as_ref();
        if std::fs::metadata(path).is_ok() {
            self.paths.push(PathRule { path: path.to_path_buf(), access, why: format!("system: {why}") });
        }
    }
}

fn nearest_existing_parent(path: &Path) -> PathBuf {
    let mut p = path;
    while let Some(parent) = p.parent() {
        if std::fs::metadata(parent).is_ok() {
            return parent.to_path_buf();
        }
        p = parent;
    }
    PathBuf::from("/")
}

/// The directories on `PATH` (glibc's default when it's unset), as the OS searches them.
fn path_dirs() -> Vec<PathBuf> {
    match std::env::var_os("PATH") {
        Some(v) => std::env::split_paths(&v).map(|d| if d.as_os_str().is_empty() { PathBuf::from(".") } else { d }).collect(),
        None => vec![PathBuf::from("/bin"), PathBuf::from("/usr/bin")],
    }
}

/// Where the OS finds `program` (no `/`) on `PATH`: the first executable file.
pub fn find_on_path(program: &str) -> Option<PathBuf> {
    if program.contains('/') {
        let p = PathBuf::from(program);
        return is_executable(&p).then_some(p);
    }
    path_dirs().into_iter().map(|d| d.join(program)).find(|p| is_executable(p))
}

#[cfg(unix)]
fn is_executable(p: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(p).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
}

#[cfg(not(unix))]
fn is_executable(p: &Path) -> bool {
    p.is_file()
}

/// `exe` and every interpreter it needs to run, outermost first, without duplicates.
pub fn exec_closure(exe: &Path, depth: usize, out: &mut Vec<PathBuf>) {
    if depth > MAX_INTERP_DEPTH || out.iter().any(|p| p == exe) {
        return;
    }
    out.push(exe.to_path_buf());
    for next in interpreters(exe) {
        exec_closure(&next, depth + 1, out);
    }
}

/// The programs the kernel (or `env`) starts to run `exe`: an ELF file's dynamic loader, a
/// script's `#!` interpreter, and the program `#!/usr/bin/env` looks up.
fn interpreters(exe: &Path) -> Vec<PathBuf> {
    let Ok(mut f) = std::fs::File::open(exe) else { return Vec::new() };
    let mut head = [0u8; 256];
    let n = read_up_to(&mut f, &mut head);
    let head = &head[..n];
    if head.starts_with(b"\x7fELF") {
        return elf_interpreter(exe).into_iter().collect();
    }
    let Some(line) = head.strip_prefix(b"#!") else { return Vec::new() };
    let line = line.split(|&b| b == b'\n').next().unwrap_or_default();
    let line = String::from_utf8_lossy(line);
    let mut words = line.split_whitespace();
    let Some(interp) = words.next() else { return Vec::new() };
    let interp = PathBuf::from(interp);
    let mut out = vec![interp.clone()];
    if interp.file_name().is_some_and(|n| n == "env") {
        if let Some(found) = words.find(|w| !w.starts_with('-')).and_then(find_on_path) {
            out.push(found);
        }
    }
    out
}

fn read_up_to(f: &mut std::fs::File, buf: &mut [u8]) -> usize {
    let mut n = 0;
    while n < buf.len() {
        match f.read(&mut buf[n..]) {
            Ok(0) | Err(_) => break,
            Ok(k) => n += k,
        }
    }
    n
}

/// The `PT_INTERP` path of an ELF file (32- or 64-bit, either byte order), if it has one.
pub fn elf_interpreter(exe: &Path) -> Option<PathBuf> {
    use std::io::{Seek, SeekFrom};
    let mut f = std::fs::File::open(exe).ok()?;
    let mut h = [0u8; 64];
    if read_up_to(&mut f, &mut h) < 52 || &h[..4] != b"\x7fELF" {
        return None;
    }
    let wide = match h[4] {
        1 => false,
        2 => true,
        _ => return None,
    };
    let le = match h[5] {
        1 => true,
        2 => false,
        _ => return None,
    };
    let u16_at = |b: &[u8], o: usize| {
        let a = [b[o], b[o + 1]];
        if le { u16::from_le_bytes(a) } else { u16::from_be_bytes(a) }
    };
    let u32_at = |b: &[u8], o: usize| {
        let a = [b[o], b[o + 1], b[o + 2], b[o + 3]];
        if le { u32::from_le_bytes(a) } else { u32::from_be_bytes(a) }
    };
    let u64_at = |b: &[u8], o: usize| {
        let mut a = [0u8; 8];
        a.copy_from_slice(&b[o..o + 8]);
        if le { u64::from_le_bytes(a) } else { u64::from_be_bytes(a) }
    };
    let (phoff, phentsize, phnum) = if wide {
        (u64_at(&h, 0x20), u16_at(&h, 0x36) as usize, u16_at(&h, 0x38) as usize)
    } else {
        (u32_at(&h, 0x1c) as u64, u16_at(&h, 0x2a) as usize, u16_at(&h, 0x2c) as usize)
    };
    let min = if wide { 56 } else { 32 };
    if phentsize < min || phnum > 4096 {
        return None;
    }
    let mut ph = vec![0u8; phentsize];
    for i in 0..phnum {
        f.seek(SeekFrom::Start(phoff + (i * phentsize) as u64)).ok()?;
        if read_up_to(&mut f, &mut ph) < phentsize {
            return None;
        }
        const PT_INTERP: u32 = 3;
        if u32_at(&ph, 0) != PT_INTERP {
            continue;
        }
        let (offset, size) =
            if wide { (u64_at(&ph, 8), u64_at(&ph, 32)) } else { (u32_at(&ph, 4) as u64, u32_at(&ph, 16) as u64) };
        if size == 0 || size > 4096 {
            return None;
        }
        let mut path = vec![0u8; size as usize];
        f.seek(SeekFrom::Start(offset)).ok()?;
        if read_up_to(&mut f, &mut path) < path.len() {
            return None;
        }
        let end = path.iter().position(|&b| b == 0).unwrap_or(path.len());
        let path = String::from_utf8_lossy(&path[..end]).into_owned();
        return Some(PathBuf::from(path));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use glass_runtime::Capabilities;

    fn grants(flags: &[&str]) -> GrantSet {
        Capabilities::from_flags(flags).unwrap().grant_set()
    }

    fn plan_for(flags: &[&str]) -> Plan {
        plan(&grants(flags), &LockdownOptions::default())
    }

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("glass-sandbox-plan-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn no_grants_close_everything_but_the_system_list() {
        let p = plan_for(&[]);
        assert!(!p.exec && !p.exec_any);
        assert_eq!(p.net, NetPlan::closed());
        assert!(p.paths.iter().all(|r| r.why.starts_with("system: ")), "{:?}", p.paths);
        assert!(p.paths.iter().all(|r| !r.access.write || r.path == Path::new("/dev/null")));
        // No DNS or TLS files without a net grant.
        assert!(!p.paths.iter().any(|r| r.path.starts_with("/etc/hosts") || r.path.starts_with("/etc/ssl")));
    }

    #[test]
    fn fs_grants_and_widening() {
        let d = tmp("fs");
        std::fs::create_dir(d.join("data")).unwrap();
        let data = format!("fs={}:read", d.join("data").display());
        let out = format!("fs={}:write", d.join("out/new").display());
        let p = plan_for(&[&data, &out]);
        let rule = |path: &Path| p.paths.iter().find(|r| r.path == path).cloned();
        assert_eq!(rule(&d.join("data")).unwrap().access, Access::READ);
        // `out/new` doesn't exist: its nearest existing parent is granted instead.
        assert!(rule(&d.join("out/new")).is_none());
        assert_eq!(rule(&d).unwrap().access, Access::WRITE);
        assert_eq!(p.widened, [Widened { grant: d.join("out/new"), granted: d.clone(), write: true }]);
        assert!(p.notes.iter().any(|n| n.contains("doesn't exist")), "{:?}", p.notes);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn net_ports() {
        let p = plan_for(&["net=api.example.com:443", "net=127.0.0.1:8080", "net=listen:9000"]);
        assert_eq!(p.net.tcp_connect, Ports::Only(vec![53, 443, 8080]));
        assert_eq!(p.net.tcp_bind, Ports::Only(vec![9000]));
        assert_eq!(p.net.udp_send, Ports::Only(vec![0, 53]));
        assert_eq!(p.net.sockets, Sockets::Ip);
        // A host without a port: any connect port.
        assert_eq!(plan_for(&["net=example.com"]).net.tcp_connect, Ports::Any);
        // IP literals need no DNS.
        let ip = plan_for(&["net=127.0.0.1:80"]);
        assert_eq!(ip.net.tcp_connect, Ports::Only(vec![80]));
        assert_eq!(ip.net.udp_send, Ports::Only(vec![]));
        // Listening only: no outgoing connections at all.
        let l = plan_for(&["net=listen:0"]);
        assert_eq!((l.net.tcp_connect, l.net.tcp_bind), (Ports::Only(vec![]), Ports::Only(vec![0])));
        assert_eq!(plan_for(&["net=*"]).net, NetPlan::open());
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn dns_and_tls_files_with_a_host_grant() {
        let p = plan_for(&["net=example.com:443"]);
        for f in ["/etc/hosts", "/etc/resolv.conf"] {
            if Path::new(f).exists() {
                assert!(p.paths.iter().any(|r| r.path == Path::new(f)), "{f}");
            }
        }
    }

    #[cfg(unix)]
    #[test]
    fn programs_resolve_with_their_interpreters() {
        let Some(sh) = find_on_path("sh") else { return };
        let p = plan_for(&["proc=sh"]);
        assert!(p.exec && !p.exec_any);
        let exec: Vec<&PathRule> = p.paths.iter().filter(|r| r.access.execute).collect();
        assert_eq!(exec[0].path, sh);
        // A dynamically linked shell needs its loader too.
        if let Some(interp) = elf_interpreter(&std::fs::canonicalize(&sh).unwrap()) {
            assert!(exec.iter().any(|r| r.path == interp), "{exec:?}");
        }
        let missing = plan_for(&["proc=glass-no-such-program-xyz"]);
        assert!(missing.notes.iter().any(|n| n.contains("not found")));
        assert!(missing.exec, "seccomp still allows exec: the runtime grant is there");
    }

    #[cfg(unix)]
    #[test]
    fn scripts_name_their_interpreters() {
        use std::os::unix::fs::PermissionsExt;
        let d = tmp("script");
        let script = d.join("run.sh");
        std::fs::write(&script, "#!/bin/sh -e\necho hi\n").unwrap();
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
        let env_script = d.join("run.py");
        std::fs::write(&env_script, "#!/usr/bin/env -S sh -x\n").unwrap();
        let mut chain = Vec::new();
        exec_closure(&script, 0, &mut chain);
        assert_eq!(chain[..2], [script.clone(), PathBuf::from("/bin/sh")]);
        let mut chain = Vec::new();
        exec_closure(&env_script, 0, &mut chain);
        assert_eq!(chain[1], PathBuf::from("/usr/bin/env"));
        if let Some(sh) = find_on_path("sh") {
            assert!(chain.contains(&sh), "{chain:?}");
        }
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn proc_all_reads_path_dirs() {
        let p = plan_for(&["proc"]);
        assert!(p.exec && p.exec_any);
        assert!(p.paths.iter().any(|r| r.why.contains("PATH")) || path_dirs().iter().all(|d| !d.exists()));
    }

    #[test]
    fn elf_interpreter_of_non_elf_is_none() {
        let d = tmp("elf");
        let f = d.join("x");
        std::fs::write(&f, b"\x7fELF\x02\x01").unwrap();
        assert_eq!(elf_interpreter(&f), None);
        assert_eq!(elf_interpreter(&d.join("missing")), None);
        let _ = std::fs::remove_dir_all(&d);
    }
}
