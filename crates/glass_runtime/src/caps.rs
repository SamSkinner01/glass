//! Runtime capabilities (PROMPT.md §4.7, LANGUAGE.md §8).
//!
//! # Grants (`--allow`)
//!
//! | Flag | Grants |
//! |---|---|
//! | `fs=PATH:read` | read `PATH` and everything below it |
//! | `fs=PATH:write` | read and write `PATH` and everything below it |
//!
//! Bare `fs` and `fs=PATH` without `:read`/`:write` are rejected (ADR-204): the mode must
//! be stated. `fs=/:write` grants everything.
//! | `net`, `net=*` | connect to any host and port, and listen on any port |
//! | `net=HOST` | connect to `HOST` on any port (`HOST` is a name, an IPv4 address, or `[IPv6]`) |
//! | `net=HOST:PORT` | connect to `HOST` on `PORT` only |
//! | `net=listen:PORT` | accept connections on `PORT` (`0` lets the OS pick, for tests) |
//! | `env` / `env=NAME` | read any environment variable / just `NAME` |
//! | `proc` / `proc=PROGRAM` | run any program / just `PROGRAM` |
//! | `io`, `clock`, `random`, `state` | accepted and ignored: always granted |
//!
//! A malformed flag is a [`GrantError`] (E0904).
//!
//! # Checks
//!
//! Every effectful runtime function calls a `check_*` method first. A denial is a Glass
//! panic, R0009, whose message names the exact flag that would grant the access, e.g.
//! `capability net:evil.com:443 not granted; rerun with --allow net=evil.com`.
//!
//! **Paths** are resolved before they are checked: made absolute against the fs base (the
//! working directory under `glass run`, a fresh temporary directory under `glass test`),
//! with `.`, `..` and every symlink resolved the way the OS would resolve them, including
//! dangling symlinks (whose target is where a write would land). The fs functions then
//! operate on the resolved path, so what was checked is what is used. A race that swaps a
//! symlink between the check and the use is the OS sandbox's job (§4.7, `glass_sandbox`,
//! which reads the grants through [`Capabilities::grant_set`]).
//!
//! **Hosts** match exactly (case-insensitive, trailing dot ignored, IP literals compared in
//! canonical form). `localhost` and `127.0.0.1` are different grants.
//!
//! **Programs**: `proc=git` matches the program string `git` exactly (looked up on `PATH`
//! by the OS). `proc=./tools/x` or `proc=/usr/bin/x` (containing `/`) matches a program
//! that resolves to the same file. A child process is not constrained by these checks
//! (§4.7): see [`Capabilities::unbounded`].

use crate::panic::{Panic, RtResult};
use std::collections::VecDeque;
use std::ffi::OsString;
use std::fmt;
use std::net::IpAddr;
use std::path::{Component, Path, PathBuf};

/// Read or write access to a path. Write implies read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FsAccess {
    Read,
    Write,
}

impl FsAccess {
    fn name(self) -> &'static str {
        match self {
            FsAccess::Read => "read",
            FsAccess::Write => "write",
        }
    }
}

/// One parsed `--allow` flag.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Grant {
    /// `fs=PATH:read|:write`. `path: None` is everywhere (only built internally, for tests).
    Fs { path: Option<PathBuf>, write: bool },
    /// `net`, `net=*`: every host and port, and listening.
    NetAll,
    /// `net=HOST[:PORT]`. `host` is normalized ([`normalize_host`]).
    Net { host: String, port: Option<u16> },
    /// `net=listen:PORT`.
    Listen { port: u16 },
    /// `env`, `env=NAME`.
    Env { name: Option<String> },
    /// `proc`, `proc=PROGRAM`.
    Proc { program: Option<String> },
    /// `io`, `clock`, `random`, `state`: always granted, accepted for symmetry.
    Default(&'static str),
}

/// A malformed `--allow` flag. Report it as E0904.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GrantError {
    pub flag: String,
    pub message: String,
}

impl GrantError {
    /// The diagnostic code for this error.
    pub const CODE: &'static str = "E0904";

    fn new(flag: &str, message: impl Into<String>) -> GrantError {
        GrantError { flag: flag.to_owned(), message: message.into() }
    }
}

impl fmt::Display for GrantError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "invalid --allow {}: {}", self.flag, self.message)
    }
}

impl std::error::Error for GrantError {}

const GRANT_FORMS: &str =
    "grants look like fs=./data:read, fs=./out:write, fs=/:read, net=api.example.com, net=host:443, net=listen:8080, net=*, env=HOME, proc=git";

/// Lowercases a host name and drops a trailing dot; IP literals (with or without IPv6
/// brackets) become their canonical text form.
pub fn normalize_host(host: &str) -> String {
    let h = host.strip_prefix('[').and_then(|h| h.strip_suffix(']')).unwrap_or(host);
    if let Ok(ip) = h.parse::<IpAddr>() {
        return ip.to_string();
    }
    let h = h.strip_suffix('.').unwrap_or(h);
    h.to_ascii_lowercase()
}

/// How a host appears inside a flag: IPv6 addresses in brackets.
fn host_in_flag(host: &str) -> String {
    if host.contains(':') {
        format!("[{host}]")
    } else {
        host.to_owned()
    }
}

fn valid_host_name(h: &str) -> bool {
    !h.is_empty()
        && h.len() <= 253
        && h.split('.').all(|label| {
            !label.is_empty()
                && label.len() <= 63
                && label.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-' || c == b'_')
        })
}

fn parse_port(flag: &str, text: &str) -> Result<u16, GrantError> {
    text.parse::<u16>()
        .map_err(|_| GrantError::new(flag, format!("`{text}` is not a port number (0 to 65535)")))
}

/// Parses one `--allow` value (the part after `--allow `). `fs` paths are returned as
/// written; [`Capabilities::allow`] resolves them.
pub fn parse_grant(flag: &str) -> Result<Grant, GrantError> {
    let (effect, arg) = match flag.split_once('=') {
        Some((e, a)) => (e, Some(a)),
        None => (flag, None),
    };
    let empty = |what: &str| GrantError::new(flag, format!("`{effect}=` needs {what}; {GRANT_FORMS}"));
    match effect {
        "fs" => {
            let Some(arg) = arg else {
                return Err(GrantError::new(
                    flag,
                    "`fs` needs a path and an access mode: fs=./data:read or fs=./out:write",
                ));
            };
            if arg.is_empty() {
                return Err(empty("a path"));
            }
            let (path, write) = if let Some(p) = arg.strip_suffix(":read") {
                (p, false)
            } else if let Some(p) = arg.strip_suffix(":write") {
                (p, true)
            } else {
                return Err(GrantError::new(
                    flag,
                    format!("say whether the grant is for reading or writing: fs={arg}:read or fs={arg}:write"),
                ));
            };
            if path.is_empty() {
                return Err(empty("a path"));
            }
            Ok(Grant::Fs { path: Some(PathBuf::from(path)), write })
        }
        "net" => {
            let Some(arg) = arg else { return Ok(Grant::NetAll) };
            if arg == "*" {
                return Ok(Grant::NetAll);
            }
            if let Some(port) = arg.strip_prefix("listen:") {
                return Ok(Grant::Listen { port: parse_port(flag, port)? });
            }
            if arg == "listen" {
                return Err(GrantError::new(flag, "`net=listen` needs a port: net=listen:8080"));
            }
            if arg.is_empty() {
                return Err(empty("a host"));
            }
            let (host, port) = if let Some(rest) = arg.strip_prefix('[') {
                let (h, after) = rest
                    .split_once(']')
                    .ok_or_else(|| GrantError::new(flag, "an IPv6 address needs a closing `]`"))?;
                if h.parse::<std::net::Ipv6Addr>().is_err() {
                    return Err(GrantError::new(flag, format!("`{h}` is not an IPv6 address")));
                }
                let port = match after {
                    "" => None,
                    p => Some(parse_port(flag, p.strip_prefix(':').unwrap_or(p))?),
                };
                (h.to_owned(), port)
            } else if arg.matches(':').count() > 1 {
                return Err(GrantError::new(flag, "write an IPv6 address in brackets: net=[::1]:8080"));
            } else {
                match arg.split_once(':') {
                    Some((h, p)) => (h.to_owned(), Some(parse_port(flag, p)?)),
                    None => (arg.to_owned(), None),
                }
            };
            if host.parse::<IpAddr>().is_err() && !valid_host_name(host.strip_suffix('.').unwrap_or(&host)) {
                return Err(GrantError::new(flag, format!("`{host}` is not a host name or IP address")));
            }
            Ok(Grant::Net { host: normalize_host(&host), port })
        }
        "env" => match arg {
            None => Ok(Grant::Env { name: None }),
            Some("") => Err(empty("a variable name")),
            Some(n) => Ok(Grant::Env { name: Some(n.to_owned()) }),
        },
        "proc" => match arg {
            None => Ok(Grant::Proc { program: None }),
            Some("") => Err(empty("a program")),
            Some(p) => Ok(Grant::Proc { program: Some(p.to_owned()) }),
        },
        "io" | "clock" | "random" | "state" => {
            if arg.is_some() {
                return Err(GrantError::new(flag, format!("`{effect}` takes no value; it is always granted")));
            }
            let name = match effect {
                "io" => "io",
                "clock" => "clock",
                "random" => "random",
                _ => "state",
            };
            Ok(Grant::Default(name))
        }
        "time" => Err(GrantError::new(flag, "the effect is named `clock`, and it is always granted")),
        "" => Err(GrantError::new(flag, format!("empty grant; {GRANT_FORMS}"))),
        other => Err(GrantError::new(
            flag,
            format!("unknown effect `{other}` (effects: io, fs, net, env, clock, random, proc, state); {GRANT_FORMS}"),
        )),
    }
}

/// Resolves `path` the way the OS would: absolute against `base`, `.` and `..` applied, and
/// every symlink followed (dangling ones too), except the last component when `follow_final`
/// is false (for operations on the entry itself: `remove`, `rename`). Components that don't
/// exist are kept as written. A symlink loop stops resolution after 40 links; the OS then
/// reports the loop when the path is used.
pub fn resolve_path(path: &Path, base: &Path, follow_final: bool) -> PathBuf {
    let joined = if path.is_absolute() { path.to_path_buf() } else { base.join(path) };
    let mut queue: VecDeque<OsString> = VecDeque::new();
    let mut out = PathBuf::new();
    for c in joined.components() {
        match c {
            Component::Prefix(p) => out.push(p.as_os_str()),
            Component::RootDir => out.push(Component::RootDir.as_os_str()),
            Component::CurDir => {}
            Component::ParentDir => queue.push_back("..".into()),
            Component::Normal(n) => queue.push_back(n.to_os_string()),
        }
    }
    let mut links = 0;
    while let Some(name) = queue.pop_front() {
        if name == ".." {
            out.pop();
            continue;
        }
        let candidate = out.join(&name);
        let is_last = queue.is_empty();
        let is_link = std::fs::symlink_metadata(&candidate).map(|m| m.file_type().is_symlink()).unwrap_or(false);
        if is_link && (follow_final || !is_last) && links < 40 {
            if let Ok(target) = std::fs::read_link(&candidate) {
                links += 1;
                let mut rest: Vec<OsString> = Vec::new();
                for c in target.components() {
                    match c {
                        Component::Prefix(p) => {
                            out = PathBuf::from(p.as_os_str());
                        }
                        Component::RootDir => {
                            if !matches!(out.components().next(), Some(Component::Prefix(_))) {
                                out = PathBuf::new();
                            }
                            out.push(Component::RootDir.as_os_str());
                        }
                        Component::CurDir => {}
                        Component::ParentDir => rest.push("..".into()),
                        Component::Normal(n) => rest.push(n.to_os_string()),
                    }
                }
                for n in rest.into_iter().rev() {
                    queue.push_front(n);
                }
                continue;
            }
        }
        out = candidate;
    }
    out
}

#[derive(Debug, Clone)]
struct FsRule {
    root: PathBuf,
    write: bool,
}

#[derive(Debug, Clone)]
struct ProcRule {
    /// The program as granted (no `/`), or the resolved file (with `/`).
    program: String,
    resolved: Option<PathBuf>,
}

/// A plain copy of the grants that the OS sandbox (`glass_sandbox`) enforces: `fs`, `net`
/// and `proc`, with every path resolved. `env` has no OS-level counterpart and isn't here.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GrantSet {
    /// `Some(write)`: every path (a [`Grant::Fs`] without a path).
    pub fs_all: Option<bool>,
    /// Each `fs=PATH:...` root, resolved ([`resolve_path`]), and whether it's writable.
    /// Includes the `glass test` root.
    pub fs: Vec<(PathBuf, bool)>,
    /// `net`, `net=*`.
    pub net_all: bool,
    /// `net=HOST[:PORT]`, hosts normalized ([`normalize_host`]).
    pub connect: Vec<(String, Option<u16>)>,
    /// `net=listen:PORT`.
    pub listen: Vec<u16>,
    /// `proc`.
    pub proc_all: bool,
    /// `proc=PROGRAM`: the program as granted, and the resolved file when it contains `/`.
    /// A program without `/` is looked up on `PATH` when it runs.
    pub proc: Vec<(String, Option<PathBuf>)>,
}

/// The grants of a running program, plus the base directory that relative program paths
/// resolve against. Cheap to share by reference; immutable once the program starts.
#[derive(Debug, Clone)]
pub struct Capabilities {
    fs_all: Option<bool>,
    fs: Vec<FsRule>,
    net_all: bool,
    net: Vec<(String, Option<u16>)>,
    listen: Vec<u16>,
    env_all: bool,
    env: Vec<String>,
    proc_all: bool,
    proc: Vec<ProcRule>,
    /// Where relative paths in the program resolve.
    fs_base: PathBuf,
    /// Where relative paths in `--allow fs=...` resolve (the directory `glass` ran in).
    grant_base: PathBuf,
    /// Under `glass test`: the temporary fs root, for denial hints.
    test_root: Option<PathBuf>,
    flags: Vec<String>,
}

impl Capabilities {
    /// Only the default effects (`io`, `clock`, `random`, `state`); relative paths resolve
    /// against the current directory.
    pub fn none() -> Capabilities {
        let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("/"));
        Capabilities::with_base(cwd)
    }

    /// Only the default effects, with relative paths (in the program and in grants)
    /// resolving against `base`.
    pub fn with_base(base: PathBuf) -> Capabilities {
        Capabilities {
            fs_all: None,
            fs: Vec::new(),
            net_all: false,
            net: Vec::new(),
            listen: Vec::new(),
            env_all: false,
            env: Vec::new(),
            proc_all: false,
            proc: Vec::new(),
            fs_base: base.clone(),
            grant_base: base,
            test_root: None,
            flags: Vec::new(),
        }
    }

    /// Parses and applies each `--allow` value.
    pub fn from_flags<S: AsRef<str>>(flags: &[S]) -> Result<Capabilities, GrantError> {
        let mut caps = Capabilities::none();
        for f in flags {
            caps.allow(f.as_ref())?;
        }
        Ok(caps)
    }

    /// Parses and applies one `--allow` value.
    pub fn allow(&mut self, flag: &str) -> Result<(), GrantError> {
        let grant = parse_grant(flag)?;
        self.grant(grant);
        self.flags.push(flag.to_owned());
        Ok(())
    }

    /// Applies a parsed grant. Relative `fs` paths resolve against the grant base.
    pub fn grant(&mut self, grant: Grant) {
        match grant {
            Grant::Fs { path: None, write } => {
                self.fs_all = Some(self.fs_all.unwrap_or(false) || write);
            }
            Grant::Fs { path: Some(p), write } => {
                let root = resolve_path(&p, &self.grant_base, true);
                self.fs.push(FsRule { root, write });
            }
            Grant::NetAll => self.net_all = true,
            Grant::Net { host, port } => self.net.push((host, port)),
            Grant::Listen { port } => self.listen.push(port),
            Grant::Env { name: None } => self.env_all = true,
            Grant::Env { name: Some(n) } => self.env.push(n),
            Grant::Proc { program: None } => self.proc_all = true,
            Grant::Proc { program: Some(p) } => {
                let resolved = p.contains('/').then(|| resolve_path(Path::new(&p), &self.grant_base, true));
                self.proc.push(ProcRule { program: p, resolved });
            }
            Grant::Default(_) => {}
        }
    }

    /// Sets the directory that relative paths in the program resolve against.
    pub fn set_fs_base(&mut self, base: PathBuf) {
        self.fs_base = base;
    }

    /// The directory that relative paths in the program resolve against.
    pub fn fs_base(&self) -> &Path {
        &self.fs_base
    }

    /// Sets where relative `fs=` grant paths resolve (default: the current directory).
    /// Affects grants applied afterwards.
    pub fn set_grant_base(&mut self, base: PathBuf) {
        self.grant_base = base;
    }

    /// Test mode: relative paths resolve inside `root`, which is readable and writable.
    pub fn root_in_test_dir(&mut self, root: &Path) {
        let root = resolve_path(root, &self.grant_base, true);
        self.fs.push(FsRule { root: root.clone(), write: true });
        self.fs_base = root.clone();
        self.test_root = Some(root);
    }

    /// The `--allow` values applied so far, for baking into a binary (§4.7).
    pub fn flags(&self) -> &[String] {
        &self.flags
    }

    /// The `fs`, `net` and `proc` grants as plain data, for the OS sandbox.
    pub fn grant_set(&self) -> GrantSet {
        GrantSet {
            fs_all: self.fs_all,
            fs: self.fs.iter().map(|r| (r.root.clone(), r.write)).collect(),
            net_all: self.net_all,
            connect: self.net.clone(),
            listen: self.listen.clone(),
            proc_all: self.proc_all,
            proc: self.proc.iter().map(|r| (r.program.clone(), r.resolved.clone())).collect(),
        }
    }

    /// Grants that the runtime can't fully bound (§4.7): every `proc` grant, when any
    /// network access is also granted, because the child process can reach any host the OS
    /// sandbox allows. `glass check --json` reports these as `"unbounded"`, using the fuller
    /// analysis in `glass_sandbox::grant_report`, which also knows what the OS layer can
    /// express on this system.
    pub fn unbounded(&self) -> Vec<String> {
        let any_net = self.net_all || !self.net.is_empty() || !self.listen.is_empty();
        if !any_net {
            return Vec::new();
        }
        self.flags.iter().filter(|f| *f == "proc" || f.starts_with("proc=")).cloned().collect()
    }

    // ---- checks ----

    /// Checks read access and returns the resolved path to operate on.
    pub fn check_fs_read(&self, path: &str) -> RtResult<PathBuf> {
        self.check_fs(path, FsAccess::Read, true)
    }

    /// Checks write access and returns the resolved path to operate on.
    pub fn check_fs_write(&self, path: &str) -> RtResult<PathBuf> {
        self.check_fs(path, FsAccess::Write, true)
    }

    /// Resolves `path` ([`resolve_path`]) and checks `access` on the result.
    pub fn check_fs(&self, path: &str, access: FsAccess, follow_final: bool) -> RtResult<PathBuf> {
        let resolved = resolve_path(Path::new(path), &self.fs_base, follow_final);
        let want_write = access == FsAccess::Write;
        if let Some(write) = self.fs_all {
            if write || !want_write {
                return Ok(resolved);
            }
        }
        let mut read_only_cover = None;
        for rule in &self.fs {
            if resolved.starts_with(&rule.root) {
                if rule.write || !want_write {
                    return Ok(resolved);
                }
                read_only_cover = Some(&rule.root);
            }
        }
        let shown = resolved.display().to_string();
        let mut msg = format!("capability fs:{shown} ({}) not granted", access.name());
        if let Some(root) = read_only_cover {
            msg.push_str(&format!(" (only read access is granted, by --allow fs={}:read)", root.display()));
        }
        msg.push_str(&format!("; rerun with --allow fs={shown}:{}", access.name()));
        if let Some(root) = &self.test_root {
            msg.push_str(&format!(
                " (tests run with fs rooted in a fresh temporary directory, {}; relative paths resolve there)",
                root.display()
            ));
        }
        Err(Panic::capability(msg))
    }

    /// Checks an outgoing connection to `host:port`.
    pub fn check_connect(&self, host: &str, port: u16) -> RtResult<()> {
        if self.net_all {
            return Ok(());
        }
        let h = normalize_host(host);
        let mut other_port = false;
        for (gh, gp) in &self.net {
            if *gh == h {
                match gp {
                    None => return Ok(()),
                    Some(p) if *p == port => return Ok(()),
                    Some(_) => other_port = true,
                }
            }
        }
        let shown = host_in_flag(&h);
        let suggestion = if other_port { format!("{shown}:{port}") } else { shown.clone() };
        Err(Panic::capability(format!(
            "capability net:{shown}:{port} not granted; rerun with --allow net={suggestion}"
        )))
    }

    /// Checks accepting connections on `port`.
    pub fn check_listen(&self, port: u16) -> RtResult<()> {
        if self.net_all || self.listen.contains(&port) {
            return Ok(());
        }
        Err(Panic::capability(format!(
            "capability net:listen:{port} not granted; rerun with --allow net=listen:{port}"
        )))
    }

    /// Checks reading the environment variable `name`.
    pub fn check_env(&self, name: &str) -> RtResult<()> {
        if self.env_all || self.env.iter().any(|n| n == name) {
            return Ok(());
        }
        Err(Panic::capability(format!("capability env:{name} not granted; rerun with --allow env={name}")))
    }

    /// Checks running `program` (as passed to `proc.run`).
    pub fn check_proc(&self, program: &str) -> RtResult<()> {
        if self.proc_all {
            return Ok(());
        }
        let resolved = program.contains('/').then(|| resolve_path(Path::new(program), &self.fs_base, true));
        let ok = self.proc.iter().any(|rule| match (&rule.resolved, &resolved) {
            (None, None) => rule.program == program,
            (Some(a), Some(b)) => a == b,
            _ => false,
        });
        if ok {
            return Ok(());
        }
        Err(Panic::capability(format!(
            "capability proc:{program} not granted; rerun with --allow proc={program}"
        )))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runtime::TempRoot;

    fn caps(base: &Path, flags: &[&str]) -> Capabilities {
        let mut c = Capabilities::with_base(base.to_path_buf());
        for f in flags {
            c.allow(f).unwrap();
        }
        c
    }

    fn denied(r: RtResult<impl fmt::Debug>) -> String {
        let p = r.unwrap_err();
        assert_eq!(p.code, "R0009");
        p.message
    }

    #[test]
    fn parses_every_grant_form() {
        assert_eq!(parse_grant("fs=./data:read").unwrap(), Grant::Fs { path: Some("./data".into()), write: false });
        assert_eq!(parse_grant("fs=./out:write").unwrap(), Grant::Fs { path: Some("./out".into()), write: true });
        assert_eq!(parse_grant("fs=/tmp/x:write").unwrap(), Grant::Fs { path: Some("/tmp/x".into()), write: true });
        assert_eq!(parse_grant("net").unwrap(), Grant::NetAll);
        assert_eq!(parse_grant("net=*").unwrap(), Grant::NetAll);
        assert_eq!(parse_grant("net=API.Example.com").unwrap(), Grant::Net { host: "api.example.com".into(), port: None });
        assert_eq!(parse_grant("net=example.com.:443").unwrap(), Grant::Net { host: "example.com".into(), port: Some(443) });
        assert_eq!(parse_grant("net=127.0.0.1:8080").unwrap(), Grant::Net { host: "127.0.0.1".into(), port: Some(8080) });
        assert_eq!(parse_grant("net=[::1]:80").unwrap(), Grant::Net { host: "::1".into(), port: Some(80) });
        assert_eq!(parse_grant("net=[0:0::1]").unwrap(), Grant::Net { host: "::1".into(), port: None });
        assert_eq!(parse_grant("net=listen:8080").unwrap(), Grant::Listen { port: 8080 });
        assert_eq!(parse_grant("net=listen:0").unwrap(), Grant::Listen { port: 0 });
        assert_eq!(parse_grant("env").unwrap(), Grant::Env { name: None });
        assert_eq!(parse_grant("env=HOME").unwrap(), Grant::Env { name: Some("HOME".into()) });
        assert_eq!(parse_grant("proc").unwrap(), Grant::Proc { program: None });
        assert_eq!(parse_grant("proc=git").unwrap(), Grant::Proc { program: Some("git".into()) });
        for d in ["io", "clock", "random", "state"] {
            assert!(matches!(parse_grant(d).unwrap(), Grant::Default(_)));
        }
    }

    #[test]
    fn rejects_malformed_grants() {
        for (flag, hint) in [
            ("fs=", "needs a path"),
            ("fs", "needs a path and an access mode"),
            ("fs=./data", "fs=./data:read or fs=./data:write"),
            ("fs=:read", "needs a path"),
            ("net=", "needs a host"),
            ("net=listen", "needs a port"),
            ("net=listen:http", "not a port"),
            ("net=host:70000", "not a port"),
            ("net=::1", "brackets"),
            ("net=[::1", "closing"),
            ("net=[nope]", "not an IPv6"),
            ("net=bad host", "not a host name"),
            ("net=a..b", "not a host name"),
            ("env=", "variable name"),
            ("proc=", "program"),
            ("time", "named `clock`"),
            ("disk", "unknown effect `disk`"),
            ("io=1", "takes no value"),
            ("", "empty"),
        ] {
            let e = parse_grant(flag).unwrap_err();
            assert!(e.message.contains(hint), "{flag}: {}", e.message);
            assert_eq!(e.flag, flag);
        }
        assert_eq!(GrantError::CODE, "E0904");
    }

    #[test]
    fn denial_messages_name_the_flag() {
        let c = Capabilities::with_base(PathBuf::from("/srv/app"));
        assert_eq!(
            denied(c.check_connect("evil.com", 443)),
            "capability net:evil.com:443 not granted; rerun with --allow net=evil.com"
        );
        assert_eq!(
            denied(c.check_listen(8080)),
            "capability net:listen:8080 not granted; rerun with --allow net=listen:8080"
        );
        assert_eq!(denied(c.check_env("HOME")), "capability env:HOME not granted; rerun with --allow env=HOME");
        assert_eq!(denied(c.check_proc("git")), "capability proc:git not granted; rerun with --allow proc=git");
        assert_eq!(
            denied(c.check_fs_read("data/x.csv")),
            "capability fs:/srv/app/data/x.csv (read) not granted; rerun with --allow fs=/srv/app/data/x.csv:read"
        );
        assert_eq!(
            denied(c.check_connect("::1", 80)),
            "capability net:[::1]:80 not granted; rerun with --allow net=[::1]"
        );
    }

    #[test]
    fn net_scoped_to_host_and_port() {
        let c = caps(Path::new("/"), &["net=api.example.com", "net=db.internal:5432", "net=[::1]:8080"]);
        assert!(c.check_connect("api.example.com", 443).is_ok());
        assert!(c.check_connect("API.EXAMPLE.COM.", 80).is_ok());
        assert!(c.check_connect("db.internal", 5432).is_ok());
        assert!(c.check_connect("[::1]", 8080).is_ok());
        assert!(c.check_connect("0:0:0:0:0:0:0:1", 8080).is_ok());
        // Other hosts, other ports, look-alikes and subdomains are denied.
        assert!(c.check_connect("example.com", 443).is_err());
        assert!(c.check_connect("evil.api.example.com", 443).is_err());
        assert!(c.check_connect("api.example.com.evil.com", 443).is_err());
        let m = denied(c.check_connect("db.internal", 5433));
        assert!(m.ends_with("--allow net=db.internal:5433"), "{m}");
        assert!(c.check_connect("::1", 8081).is_err());
        // Connecting doesn't grant listening, and vice versa.
        assert!(c.check_listen(5432).is_err());
        let l = caps(Path::new("/"), &["net=listen:9000"]);
        assert!(l.check_listen(9000).is_ok());
        assert!(l.check_listen(9001).is_err());
        assert!(l.check_connect("localhost", 9000).is_err());
        let all = caps(Path::new("/"), &["net=*"]);
        assert!(all.check_connect("anything.example", 1).is_ok());
        assert!(all.check_listen(1234).is_ok());
    }

    #[test]
    fn env_and_proc_scoped() {
        let c = caps(Path::new("/"), &["env=HOME", "proc=git"]);
        assert!(c.check_env("HOME").is_ok());
        assert!(c.check_env("PATH").is_err());
        assert!(c.check_env("home").is_err());
        assert!(c.check_proc("git").is_ok());
        assert!(c.check_proc("gitk").is_err());
        assert!(c.check_proc("./git").is_err());
        assert!(c.check_proc("/usr/bin/git").is_err());
        let all = caps(Path::new("/"), &["env", "proc"]);
        assert!(all.check_env("ANY").is_ok());
        assert!(all.check_proc("anything").is_ok());
    }

    #[test]
    fn proc_paths_match_by_resolved_file() {
        let t = TempRoot::new("caps-proc").unwrap();
        let root = t.path();
        std::fs::create_dir(root.join("tools")).unwrap();
        std::fs::write(root.join("tools/run.sh"), "").unwrap();
        let c = caps(root, &["proc=./tools/run.sh"]);
        assert!(c.check_proc("./tools/run.sh").is_ok());
        assert!(c.check_proc("tools/../tools/run.sh").is_ok());
        assert!(c.check_proc(&root.join("tools/run.sh").display().to_string()).is_ok());
        assert!(c.check_proc("run.sh").is_err());
        assert!(c.check_proc("./tools/other.sh").is_err());
    }

    #[test]
    fn fs_scoped_to_path_and_access() {
        let t = TempRoot::new("caps-fs").unwrap();
        let root = t.path();
        for d in ["data", "data/sub", "out", "secret", "data2"] {
            std::fs::create_dir(root.join(d)).unwrap();
        }
        let c = caps(root, &["fs=data:read", "fs=./out:write"]);
        // Read grant: read inside, never write.
        assert!(c.check_fs_read("data/a.csv").is_ok());
        assert!(c.check_fs_read("data/sub/b.csv").is_ok());
        assert!(c.check_fs_read("data").is_ok());
        let m = denied(c.check_fs_write("data/a.csv"));
        assert!(m.contains("(write)") && m.contains("only read access") && m.ends_with("a.csv:write"), "{m}");
        // Write grant includes read.
        assert!(c.check_fs_write("out/report.txt").is_ok());
        assert!(c.check_fs_read("out/report.txt").is_ok());
        assert!(c.check_fs_write("out/new/dir/file").is_ok());
        // Siblings, prefixes-by-string and parents are outside.
        assert!(c.check_fs_read("secret/key").is_err());
        assert!(c.check_fs_read("data2/x").is_err());
        assert!(c.check_fs_read(".").is_err());
        assert!(c.check_fs_read("/etc/passwd").is_err());
        // `..` can't escape.
        assert!(c.check_fs_read("data/../secret/key").is_err());
        assert!(c.check_fs_read("data/sub/../../secret/key").is_err());
        assert!(c.check_fs_read("data/../data/sub/x").is_ok());
        assert!(c.check_fs_write("out/../out/x").is_ok());
        assert!(c.check_fs_write("out/missing/../../secret/x").is_err());
    }

    #[cfg(unix)]
    #[test]
    fn symlinks_cannot_escape() {
        use std::os::unix::fs::symlink;
        let t = TempRoot::new("caps-link").unwrap();
        let root = t.path();
        std::fs::create_dir(root.join("data")).unwrap();
        std::fs::create_dir(root.join("secret")).unwrap();
        std::fs::write(root.join("secret/key"), "k").unwrap();
        symlink(root.join("secret"), root.join("data/escape")).unwrap();
        symlink("../secret/key", root.join("data/key-link")).unwrap();
        symlink(root.join("secret/new-file"), root.join("data/dangling")).unwrap();
        symlink(root.join("data/inner"), root.join("data/ok-link")).unwrap();
        symlink("loop2", root.join("data/loop1")).unwrap();
        symlink("loop1", root.join("data/loop2")).unwrap();
        let c = caps(root, &["fs=data:write"]);
        // A directory link out of the grant.
        let m = denied(c.check_fs_read("data/escape/key"));
        assert!(m.contains("secret/key"), "{m}");
        // A relative file link out of the grant.
        assert!(c.check_fs_read("data/key-link").is_err());
        // A dangling link: writing would create the target outside the grant.
        assert!(c.check_fs_write("data/dangling").is_err());
        // A link that stays inside is fine.
        assert!(c.check_fs_write("data/ok-link").is_ok());
        // Operating on the link itself (remove, rename) doesn't follow it.
        assert!(c.check_fs("data/escape", FsAccess::Write, false).is_ok());
        assert!(c.check_fs("data/escape/key", FsAccess::Write, false).is_err());
        // Loops don't hang; the path stays inside the grant and the OS reports the loop.
        assert!(c.check_fs_read("data/loop1").is_ok());
        // A grant through a symlink grants its target.
        symlink(root.join("secret"), root.join("alias")).unwrap();
        let via = caps(root, &["fs=alias:read"]);
        assert!(via.check_fs_read("secret/key").is_ok());
        assert!(via.check_fs_read("alias/key").is_ok());
        assert!(via.check_fs_read("data/x").is_err());
    }

    #[test]
    fn fs_all_and_read_only_all() {
        let c = caps(Path::new("/"), &["fs=/:write"]);
        assert!(c.check_fs_write("/anywhere/x").is_ok());
        let mut r = Capabilities::with_base(PathBuf::from("/"));
        r.grant(Grant::Fs { path: None, write: false });
        assert!(r.check_fs_read("/x").is_ok());
        assert!(r.check_fs_write("/x").is_err());
    }

    #[test]
    fn test_root_resolves_relative_paths() {
        let t = TempRoot::new("caps-testroot").unwrap();
        let mut c = Capabilities::with_base(PathBuf::from("/nonexistent-cwd"));
        c.root_in_test_dir(t.path());
        let p = c.check_fs_write("out.txt").unwrap();
        assert!(p.starts_with(resolve_path(t.path(), Path::new("/"), true)));
        let m = denied(c.check_fs_read("/etc/hosts"));
        assert!(m.contains("temporary directory"), "{m}");
    }

    #[test]
    fn grant_set_copies_fs_net_and_proc() {
        let base = Path::new("/srv/app");
        let c = caps(base, &["fs=data:read", "fs=/out:write", "net=Example.com:443", "net=listen:80", "proc=git", "proc=./x", "env=HOME"]);
        let g = c.grant_set();
        assert_eq!(g.fs, [(PathBuf::from("/srv/app/data"), false), (PathBuf::from("/out"), true)]);
        assert_eq!((g.fs_all, g.net_all, g.proc_all), (None, false, false));
        assert_eq!(g.connect, [("example.com".to_owned(), Some(443))]);
        assert_eq!(g.listen, [80]);
        assert_eq!(g.proc, [("git".to_owned(), None), ("./x".to_owned(), Some(PathBuf::from("/srv/app/x")))]);
        let all = caps(base, &["net=*", "proc"]).grant_set();
        assert!(all.net_all && all.proc_all && all.fs.is_empty());
    }

    #[test]
    fn unbounded_proc_grants() {
        assert!(caps(Path::new("/"), &["proc=curl"]).unbounded().is_empty());
        assert_eq!(caps(Path::new("/"), &["proc=curl", "net=api.example.com"]).unbounded(), ["proc=curl"]);
        assert_eq!(caps(Path::new("/"), &["net=*", "proc"]).unbounded(), ["proc"]);
        let c = Capabilities::from_flags(&["env=HOME", "net=x.com"]).unwrap();
        assert_eq!(c.flags(), ["env=HOME", "net=x.com"]);
    }
}
