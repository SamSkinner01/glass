//! The OS sandbox layer (PROMPT.md §4.7, ADR-067): the process locks itself down with the
//! grants the runtime checks, so code that gets past the runtime (a miscompiled native
//! program, a memory-safety bug) still can't touch what wasn't granted.
//!
//! The runtime layer ([`glass_runtime::caps`]) stays the one that reports: it checks every
//! effectful call first and panics with the flag to add. This layer only bites on bugs,
//! and it fails a call with `EACCES` or `EPERM` rather than killing the process.
//!
//! # What it enforces on Linux
//!
//! | Grant | Landlock | seccomp |
//! |---|---|---|
//! | `fs=PATH:read` | open files and list directories only beneath granted paths | |
//! | `fs=PATH:write` | also write, truncate, create, rename and remove beneath them | |
//! | `net=HOST:PORT` | TCP connect only to granted ports (ABI 4); hosts can't be checked | |
//! | `net=HOST` | TCP connect to any port | |
//! | `net=listen:PORT` | TCP bind only to granted ports (ABI 4) | |
//! | no `net` grant | no TCP connect or bind (ABI 4), no UDP (ABI 10) | no IPv4 or IPv6 sockets (so no UDP either) |
//! | `proc=PROGRAM` | execute only that file (resolved on `PATH` now) and its interpreters | |
//! | no `proc` grant | nothing executable | no `execve`, `execveat` |
//! | always | no signals to, or abstract UNIX sockets of, processes outside the sandbox (ABI 6); connecting to UNIX sockets made outside it only beneath write grants (ABI 9) | no `ptrace`, `process_vm_*`, `kexec_*`, module loading, mounts, `bpf`, `perf_event_open`, `io_uring`, keyrings, `userfaultfd`, namespaces, `TIOCSTI`; below Landlock ABI 9, no UNIX sockets at all (the session bus could start code outside the sandbox) |
//!
//! Besides the grants, a small read-only system allowlist (see [`mod@plan`]) keeps shared
//! libraries, DNS and TLS working. A grant path that doesn't exist yet is widened to its
//! nearest existing parent, because Landlock rules attach to existing files. Landlock ABI
//! versions arrived in: 1, Linux 5.13; 4 (network), 6.7; 6 (scopes), 6.12.
//!
//! # Threads
//!
//! [`lockdown`] restricts every thread of the process: seccomp with
//! `SECCOMP_FILTER_FLAG_TSYNC`, Landlock with `LANDLOCK_RESTRICT_SELF_TSYNC` (ABI 8). On an
//! older kernel Landlock can only restrict the calling thread, so if the process already
//! has other threads, Landlock is skipped and the report says why. Call it before starting
//! any thread anyway: a file or socket a thread opened earlier stays usable.
//!
//! # Degrading
//!
//! On a kernel without Landlock, or with an older Landlock ABI, or without seccomp, the
//! available parts are applied and the [`LockdownReport`] says what wasn't enforced and why.
//! An unexpected failure of a system call is a [`SandboxError`]; so is anything left
//! unenforced when [`LockdownOptions::require`] is set.
//!
//! # Other platforms
//!
//! macOS (Seatbelt) isn't implemented yet; neither are other systems. [`lockdown`] changes
//! nothing there and returns a report that says so.

pub mod plan;

#[cfg(target_os = "linux")]
mod linux;

use glass_runtime::caps::GrantSet;
use glass_runtime::Capabilities;
use std::fmt;
use std::path::PathBuf;

pub use plan::{plan, Plan};

/// Options for [`lockdown`]. `Default` is what `glass run` and native binaries use.
#[derive(Debug, Clone, Default)]
pub struct LockdownOptions {
    /// More paths the process may read, as if granted with `fs=PATH:read`.
    pub extra_read: Vec<PathBuf>,
    /// More paths the process may read and write, as if granted with `fs=PATH:write`.
    pub extra_write: Vec<PathBuf>,
    /// Fail with [`SandboxError::NotEnforced`] unless every layer is fully enforced.
    pub require: bool,
    /// Don't apply Landlock (for tests and debugging).
    pub skip_landlock: bool,
    /// Don't apply seccomp (for tests and debugging).
    pub skip_seccomp: bool,
}

/// Whether one part of the sandbox is in force.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Status {
    Enforced,
    /// In force, with a gap described here.
    Partial(String),
    /// Not in force, and why.
    NotEnforced(String),
}

impl Status {
    pub fn is_enforced(&self) -> bool {
        matches!(self, Status::Enforced)
    }
}

impl fmt::Display for Status {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Status::Enforced => f.write_str("enforced"),
            Status::Partial(why) => write!(f, "partly enforced: {why}"),
            Status::NotEnforced(why) => write!(f, "not enforced: {why}"),
        }
    }
}

/// What [`lockdown`] put in force.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LockdownReport {
    /// `linux`, `macos`, ...
    pub platform: &'static str,
    /// The kernel's Landlock ABI version; 0 when Landlock is unavailable.
    pub landlock_abi: u32,
    /// Landlock file rules: reading, writing and executing only granted paths.
    pub landlock_fs: Status,
    /// Landlock network rules: TCP (and on ABI 10, UDP) ports.
    pub landlock_net: Status,
    /// Landlock scopes: signals and abstract UNIX sockets stay inside the sandbox.
    pub landlock_scope: Status,
    /// The seccomp filter: sockets, `execve` and the always-denied system calls.
    pub seccomp: Status,
    /// Whether the restrictions cover every thread of the process (not just the caller).
    pub all_threads: bool,
    /// Widened grants, programs that weren't found, and the like.
    pub notes: Vec<String>,
}

impl LockdownReport {
    /// A report for a platform without an OS sandbox.
    #[cfg_attr(target_os = "linux", allow(dead_code))]
    fn unsupported(platform: &'static str, why: &str) -> LockdownReport {
        let no = || Status::NotEnforced(why.to_owned());
        LockdownReport {
            platform,
            landlock_abi: 0,
            landlock_fs: no(),
            landlock_net: no(),
            landlock_scope: no(),
            seccomp: no(),
            all_threads: false,
            notes: Vec::new(),
        }
    }

    /// Every part as `(name, status)`.
    pub fn parts(&self) -> [(&'static str, &Status); 4] {
        [
            ("landlock_fs", &self.landlock_fs),
            ("landlock_net", &self.landlock_net),
            ("landlock_scope", &self.landlock_scope),
            ("seccomp", &self.seccomp),
        ]
    }

    /// Every part is fully enforced.
    pub fn fully_enforced(&self) -> bool {
        self.parts().iter().all(|(_, s)| s.is_enforced())
    }
}

impl fmt::Display for LockdownReport {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "OS sandbox ({}", self.platform)?;
        if self.landlock_abi > 0 {
            write!(f, ", Landlock ABI {}", self.landlock_abi)?;
        }
        writeln!(f, "):")?;
        for (name, status) in self.parts() {
            writeln!(f, "  {name}: {status}")?;
        }
        for note in &self.notes {
            writeln!(f, "  note: {note}")?;
        }
        Ok(())
    }
}

/// Why [`lockdown`] failed. The process may be partly restricted: exit.
#[derive(Debug)]
pub enum SandboxError {
    /// A system call failed in a way that isn't a missing kernel feature.
    Syscall { call: &'static str, error: std::io::Error },
    /// [`LockdownOptions::require`] is set and something wasn't enforced.
    NotEnforced(Box<LockdownReport>),
}

impl fmt::Display for SandboxError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SandboxError::Syscall { call, error } => write!(f, "couldn't set up the OS sandbox: {call} failed: {error}"),
            SandboxError::NotEnforced(report) => {
                let missing: Vec<String> = report
                    .parts()
                    .iter()
                    .filter(|(_, s)| !s.is_enforced())
                    .map(|(name, s)| format!("{name} {s}"))
                    .collect();
                write!(f, "the OS sandbox isn't fully enforced: {}", missing.join("; "))
            }
        }
    }
}

impl std::error::Error for SandboxError {}

/// Locks the process down to `caps`'s `fs`, `net` and `proc` grants. Irreversible; child
/// processes inherit it. See the crate docs for what's enforced and when to call it.
pub fn lockdown(caps: &Capabilities, opts: &LockdownOptions) -> Result<LockdownReport, SandboxError> {
    lockdown_grants(&caps.grant_set(), opts)
}

/// [`lockdown`] from a plain description of the grants.
pub fn lockdown_grants(grants: &GrantSet, opts: &LockdownOptions) -> Result<LockdownReport, SandboxError> {
    #[cfg(target_os = "linux")]
    let report = linux::lockdown(grants, opts)?;
    #[cfg(target_os = "macos")]
    let report = {
        let _ = grants;
        LockdownReport::unsupported("macos", "Seatbelt isn't implemented yet")
    };
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    let report = {
        let _ = grants;
        LockdownReport::unsupported(std::env::consts::OS, "this platform has no OS sandbox yet")
    };
    if opts.require && !report.fully_enforced() {
        return Err(SandboxError::NotEnforced(Box::new(report)));
    }
    Ok(report)
}

/// What this system's OS sandbox can do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Support {
    /// The Landlock ABI version; 0 when Landlock is unavailable (or not on Linux).
    pub landlock_abi: u32,
    /// Whether seccomp filters are available.
    pub seccomp: bool,
}

/// Probes the kernel without restricting anything.
pub fn probe() -> Support {
    #[cfg(target_os = "linux")]
    {
        Support { landlock_abi: linux::landlock::abi(), seccomp: linux::seccomp::supported() }
    }
    #[cfg(not(target_os = "linux"))]
    {
        Support { landlock_abi: 0, seccomp: false }
    }
}

/// One `--allow` flag, and why a child process can exceed it (§4.7), if it can.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GrantInfo {
    pub grant: String,
    /// `Some(reason)`: the grant is "unbounded".
    pub unbounded: Option<String>,
}

/// Each of `caps`'s flags, in order, with `proc` grants marked unbounded where a child
/// process could do more than the runtime allows the program itself. A child is limited
/// only by the OS sandbox, so a `proc` grant is unbounded when:
///
/// * an outgoing `net` grant exists (`net=HOST[:PORT]`, `net=*`): the OS can't check host
///   names, so the child can reach any host (on the granted ports);
/// * only `net=listen:PORT` is granted, but this kernel can't stop outgoing traffic
///   (Landlock ABI 4 for TCP, 10 for UDP);
/// * an `fs` grant names a path that doesn't exist (yet), so the OS layer grants its
///   nearest existing parent instead ([`Plan::widened`]);
/// * this system can't enforce the OS sandbox's file rules at all (no Landlock, or not
///   Linux).
///
/// What every child may also read, the system allowlist, is fixed and holds no user data,
/// so it doesn't make a grant unbounded.
pub fn grant_report(caps: &Capabilities) -> Vec<GrantInfo> {
    let grants = caps.grant_set();
    let reason = proc_unbounded(caps, &grants, &plan(&grants, &LockdownOptions::default()), probe());
    caps.flags()
        .iter()
        .map(|flag| {
            let is_proc = flag == "proc" || flag.starts_with("proc=");
            GrantInfo { grant: flag.clone(), unbounded: if is_proc { reason.clone() } else { None } }
        })
        .collect()
}

fn proc_unbounded(caps: &Capabilities, g: &GrantSet, plan: &Plan, support: Support) -> Option<String> {
    let net_flags: Vec<&str> = caps.flags().iter().filter(|f| *f == "net" || f.starts_with("net=")).map(String::as_str).collect();
    let mut why = Vec::new();
    if !cfg!(target_os = "linux") {
        why.push("this platform has no OS sandbox yet, so a child process can read and write any file and reach any host the user can".to_owned());
        return Some(why.join("; "));
    }
    if support.landlock_abi == 0 {
        why.push("Landlock isn't available on this system, so a child process can read and write any file the user can".to_owned());
    }
    let outgoing = g.net_all || !g.connect.is_empty();
    if outgoing {
        let ports: Vec<String> = if g.net_all || g.connect.iter().any(|(_, p)| p.is_none()) {
            Vec::new()
        } else {
            let mut p: Vec<u16> = g.connect.iter().filter_map(|(_, p)| *p).collect();
            p.sort_unstable();
            p.dedup();
            p.iter().map(u16::to_string).collect()
        };
        let on = match ports.len() {
            0 => String::new(),
            1 => format!(" on port {}", ports[0]),
            _ => format!(" on ports {}", ports.join(", ")),
        };
        let connects: Vec<&str> = net_flags.iter().copied().filter(|f| !f.starts_with("net=listen:")).collect();
        why.push(format!(
            "the OS sandbox can't check host names, so with {} a child process can connect to any host{on}",
            connects.join(", ")
        ));
    } else if !g.listen.is_empty() && support.landlock_abi > 0 && support.landlock_abi < 10 {
        let what = if support.landlock_abi < 4 { "connect to any host" } else { "send UDP to any host" };
        why.push(format!(
            "this kernel's Landlock (ABI {}) can't restrict that traffic, so with {} a child process can {what}",
            support.landlock_abi,
            net_flags.join(", ")
        ));
    }
    if support.landlock_abi > 0 {
        for w in &plan.widened {
            why.push(format!(
                "{} doesn't exist, so the OS sandbox grants its nearest existing parent, {}, and a child process can {} anything under it",
                w.grant.display(),
                w.granted.display(),
                if w.write { "write" } else { "read" }
            ));
        }
    }
    (!why.is_empty()).then(|| why.join("; "))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn report(flags: &[&str]) -> Vec<(String, Option<String>)> {
        grant_report(&Capabilities::from_flags(flags).unwrap()).into_iter().map(|g| (g.grant, g.unbounded)).collect()
    }

    fn landlock() -> bool {
        probe().landlock_abi > 0
    }

    #[test]
    fn proc_with_outgoing_net_is_unbounded() {
        let r = report(&["proc=curl", "net=api.example.com:443", "env=HOME"]);
        assert_eq!(r.len(), 3);
        let why = r[0].1.as_deref().unwrap();
        assert!(why.contains("can't check host names") && why.contains("net=api.example.com:443") && why.contains("port 443"), "{why}");
        assert_eq!((r[1].1.as_ref(), r[2].1.as_ref()), (None, None));
        let all = report(&["net=*", "proc"]);
        assert!(all[1].1.as_deref().unwrap().contains("any host"));
    }

    #[test]
    fn proc_alone_is_bounded_where_the_os_layer_works() {
        let r = report(&["proc=curl"]);
        assert_eq!(r[0].1.is_none(), cfg!(target_os = "linux") && landlock(), "{r:?}");
    }

    #[test]
    fn proc_with_a_missing_fs_path_is_unbounded() {
        let missing = std::env::temp_dir().join("glass-sandbox-no-such-dir/out");
        let flag = format!("fs={}:write", missing.display());
        let r = report(&["proc=git", &flag]);
        let why = r[0].1.as_deref().unwrap_or_default();
        if cfg!(target_os = "linux") && landlock() {
            assert!(why.contains("doesn't exist") && why.contains("write anything"), "{why}");
        } else {
            assert!(!why.is_empty());
        }
        assert_eq!(r[1].1, None);
    }

    #[test]
    fn report_display_and_require() {
        let r = LockdownReport::unsupported("plan9", "no sandbox");
        assert!(!r.fully_enforced());
        let text = r.to_string();
        assert!(text.contains("landlock_fs: not enforced: no sandbox") && text.contains("seccomp"), "{text}");
        let e = SandboxError::NotEnforced(Box::new(r));
        assert!(e.to_string().contains("isn't fully enforced"), "{e}");
    }
}
