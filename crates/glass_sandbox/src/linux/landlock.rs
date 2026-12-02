//! Landlock through raw system calls (`libc` has the syscall numbers; the structures and
//! flags are from `<linux/landlock.h>`). Rights a kernel's ABI doesn't know are left out of
//! the handled set, so they stay allowed: the ruleset degrades to what the kernel can do.

use super::{sys_err, Outcome};
use crate::plan::{Access, Plan, Ports};
use crate::{SandboxError, Status};
use std::ffi::CString;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::os::unix::ffi::OsStrExt;
use std::path::Path;

const CREATE_RULESET_VERSION: u32 = 1 << 0;
const RESTRICT_SELF_TSYNC: u32 = 1 << 3;
const RULE_PATH_BENEATH: libc::c_int = 1;
const RULE_NET_PORT: libc::c_int = 2;

const FS_EXECUTE: u64 = 1 << 0;
const FS_WRITE_FILE: u64 = 1 << 1;
const FS_READ_FILE: u64 = 1 << 2;
const FS_READ_DIR: u64 = 1 << 3;
const FS_REMOVE_DIR: u64 = 1 << 4;
const FS_REMOVE_FILE: u64 = 1 << 5;
const FS_MAKE_DIR: u64 = 1 << 7;
const FS_MAKE_REG: u64 = 1 << 8;
const FS_MAKE_SOCK: u64 = 1 << 9;
const FS_MAKE_FIFO: u64 = 1 << 10;
const FS_MAKE_SYM: u64 = 1 << 12;
/// ABI 2.
const FS_REFER: u64 = 1 << 13;
/// ABI 3.
const FS_TRUNCATE: u64 = 1 << 14;
/// ABI 5.
const FS_IOCTL_DEV: u64 = 1 << 15;
/// ABI 9.
const FS_RESOLVE_UNIX: u64 = 1 << 16;
/// The rights a rule on a file (not a directory) may hold.
const FS_FILE_RIGHTS: u64 = FS_EXECUTE | FS_WRITE_FILE | FS_READ_FILE | FS_TRUNCATE | FS_IOCTL_DEV | FS_RESOLVE_UNIX;

/// ABI 4.
const NET_BIND_TCP: u64 = 1 << 0;
const NET_CONNECT_TCP: u64 = 1 << 1;
/// ABI 10.
const NET_BIND_UDP: u64 = 1 << 2;
const NET_CONNECT_SEND_UDP: u64 = 1 << 3;

/// ABI 6.
const SCOPE_ABSTRACT_UNIX_SOCKET: u64 = 1 << 0;
const SCOPE_SIGNAL: u64 = 1 << 1;

/// The first three fields of `struct landlock_ruleset_attr`; the kernel accepts a prefix.
#[repr(C)]
struct RulesetAttr {
    handled_access_fs: u64,
    handled_access_net: u64,
    scoped: u64,
}

#[repr(C, packed)]
struct PathBeneathAttr {
    allowed_access: u64,
    parent_fd: i32,
}

#[repr(C)]
struct NetPortAttr {
    allowed_access: u64,
    port: u64,
}

/// The kernel's Landlock ABI version; 0 when Landlock isn't built in or isn't enabled.
pub fn abi() -> u32 {
    // SAFETY: the version query takes no attribute pointer.
    let r = unsafe {
        libc::syscall(libc::SYS_landlock_create_ruleset, std::ptr::null::<RulesetAttr>(), 0usize, CREATE_RULESET_VERSION)
    };
    if r < 0 {
        0
    } else {
        r as u32
    }
}

/// Every file right `abi` knows.
fn fs_rights(abi: u32) -> u64 {
    let mut r = (1 << 13) - 1;
    if abi >= 2 {
        r |= FS_REFER;
    }
    if abi >= 3 {
        r |= FS_TRUNCATE;
    }
    if abi >= 5 {
        r |= FS_IOCTL_DEV;
    }
    if abi >= 9 {
        r |= FS_RESOLVE_UNIX;
    }
    r
}

/// The Landlock rights for `access` on a directory or a file.
fn rights(access: Access, dir: bool) -> u64 {
    let mut r = 0;
    if access.read {
        r |= FS_READ_FILE;
        if dir {
            r |= FS_READ_DIR;
        }
    }
    if access.write {
        r |= FS_WRITE_FILE | FS_TRUNCATE | FS_RESOLVE_UNIX;
        if dir {
            r |= FS_REMOVE_DIR | FS_REMOVE_FILE | FS_MAKE_DIR | FS_MAKE_REG | FS_MAKE_SYM | FS_MAKE_FIFO | FS_MAKE_SOCK | FS_REFER;
        }
    }
    if access.execute {
        r |= FS_EXECUTE | FS_READ_FILE;
    }
    if access.connect_unix {
        r |= FS_RESOLVE_UNIX;
    }
    if !dir {
        r &= FS_FILE_RIGHTS;
    }
    r
}

/// The net rights to handle (deny unless a rule allows), for `abi`.
fn handled_net(plan: &Plan, abi: u32) -> u64 {
    let mut h = 0;
    let restricted = |p: &Ports| matches!(p, Ports::Only(_));
    if abi >= 4 {
        if restricted(&plan.net.tcp_bind) {
            h |= NET_BIND_TCP;
        }
        if restricted(&plan.net.tcp_connect) {
            h |= NET_CONNECT_TCP;
        }
    }
    if abi >= 10 {
        if restricted(&plan.net.udp_bind) {
            h |= NET_BIND_UDP;
        }
        if restricted(&plan.net.udp_send) {
            h |= NET_CONNECT_SEND_UDP;
        }
    }
    h
}

fn open_path(path: &Path) -> std::io::Result<OwnedFd> {
    let c = CString::new(path.as_os_str().as_bytes()).map_err(|_| std::io::Error::from_raw_os_error(libc::EINVAL))?;
    // SAFETY: `c` is a valid C string; O_PATH opens without reading.
    let fd = unsafe { libc::open(c.as_ptr(), libc::O_PATH | libc::O_CLOEXEC) };
    if fd < 0 {
        return Err(std::io::Error::last_os_error());
    }
    // SAFETY: `fd` was just opened and is owned here.
    Ok(unsafe { OwnedFd::from_raw_fd(fd) })
}

fn is_dir(fd: &OwnedFd) -> bool {
    // SAFETY: `st` is written by fstat.
    unsafe {
        let mut st: libc::stat = std::mem::zeroed();
        libc::fstat(fd.as_raw_fd(), &mut st) == 0 && (st.st_mode & libc::S_IFMT) == libc::S_IFDIR
    }
}

/// Builds the ruleset for `plan` and restricts the process. `threads` is how many threads
/// the process has now.
pub fn apply(plan: &Plan, abi: u32, threads: usize, out: &mut Outcome) -> Result<(), SandboxError> {
    let mut handled_fs = fs_rights(abi);
    if plan.exec_any {
        handled_fs &= !FS_EXECUTE;
    }
    let handled_net = handled_net(plan, abi);
    let scoped = if abi >= 6 { SCOPE_ABSTRACT_UNIX_SOCKET | SCOPE_SIGNAL } else { 0 };
    let attr = RulesetAttr { handled_access_fs: handled_fs, handled_access_net: handled_net, scoped };
    // SAFETY: `attr` is a valid prefix of `struct landlock_ruleset_attr`.
    let fd = unsafe {
        libc::syscall(libc::SYS_landlock_create_ruleset, &attr as *const RulesetAttr, std::mem::size_of::<RulesetAttr>(), 0u32)
    };
    if fd < 0 {
        return Err(sys_err("landlock_create_ruleset"));
    }
    // SAFETY: the kernel returned a new descriptor.
    let ruleset = unsafe { OwnedFd::from_raw_fd(fd as i32) };

    for rule in &plan.paths {
        let file = match open_path(&rule.path) {
            Ok(f) => f,
            Err(e) => {
                out.notes.push(format!("{} ({}): {e}; not allowed", rule.path.display(), rule.why));
                continue;
            }
        };
        let allowed = rights(rule.access, is_dir(&file)) & handled_fs;
        if allowed == 0 {
            continue;
        }
        let attr = PathBeneathAttr { allowed_access: allowed, parent_fd: file.as_raw_fd() };
        // SAFETY: `attr` matches `struct landlock_path_beneath_attr`; both fds are open.
        let r = unsafe {
            libc::syscall(libc::SYS_landlock_add_rule, ruleset.as_raw_fd(), RULE_PATH_BENEATH, &attr as *const PathBeneathAttr, 0u32)
        };
        if r < 0 {
            return Err(sys_err("landlock_add_rule (path)"));
        }
        if rule.path == Path::new("/proc/self") {
            // Keep the entry pinned: procfs makes a new inode for /proc/PID when its dentry
            // is evicted, and the rule would no longer match it.
            std::mem::forget(file);
        }
    }

    let add_port = |access: u64, port: u16| -> Result<(), SandboxError> {
        if handled_net & access == 0 {
            return Ok(());
        }
        let attr = NetPortAttr { allowed_access: access, port: port as u64 };
        // SAFETY: `attr` matches `struct landlock_net_port_attr`.
        let r = unsafe {
            libc::syscall(libc::SYS_landlock_add_rule, ruleset.as_raw_fd(), RULE_NET_PORT, &attr as *const NetPortAttr, 0u32)
        };
        if r < 0 {
            return Err(sys_err("landlock_add_rule (port)"));
        }
        Ok(())
    };
    for (ports, access) in [
        (&plan.net.tcp_connect, NET_CONNECT_TCP),
        (&plan.net.tcp_bind, NET_BIND_TCP),
        (&plan.net.udp_send, NET_CONNECT_SEND_UDP),
        (&plan.net.udp_bind, NET_BIND_UDP),
    ] {
        if let Ports::Only(list) = ports {
            for &p in list {
                add_port(access, p)?;
            }
        }
    }

    // Restrict every thread when the kernel can (ABI 8); otherwise only a single-threaded
    // process is covered by restricting the calling thread.
    let tsync = abi >= 8;
    if !tsync && threads > 1 {
        let why = format!(
            "the process already has {threads} threads, and Landlock ABI {abi} can only restrict the calling thread (all threads needs ABI 8); lock down before starting threads"
        );
        out.landlock_fs = Status::NotEnforced(why.clone());
        out.landlock_net = Status::NotEnforced(why.clone());
        out.landlock_scope = Status::NotEnforced(why);
        return Ok(());
    }
    let restrict = |flags: u32| unsafe { libc::syscall(libc::SYS_landlock_restrict_self, ruleset.as_raw_fd(), flags) };
    let mut all_threads = tsync;
    // SAFETY: the ruleset fd is open; no_new_privs is already set.
    let mut r = restrict(if tsync { RESTRICT_SELF_TSYNC } else { 0 });
    if r < 0 && tsync && std::io::Error::last_os_error().raw_os_error() == Some(libc::EINVAL) && threads <= 1 {
        all_threads = false;
        r = restrict(0);
    }
    if r < 0 {
        return Err(sys_err("landlock_restrict_self"));
    }
    out.landlock_threads = all_threads || threads <= 1;

    out.landlock_fs = if abi < 3 {
        Status::Partial(format!("Landlock ABI {abi} can't stop truncating a readable file (needs ABI 3)"))
    } else {
        Status::Enforced
    };
    if abi == 1 {
        out.notes.push("Landlock ABI 1 refuses every rename or link across directories, even within a write grant".into());
    }
    let wants_net_rules = !matches!(plan.net.sockets, crate::plan::Sockets::Any);
    let wants_udp_rules = matches!(plan.net.sockets, crate::plan::Sockets::Ip)
        && (matches!(plan.net.udp_send, Ports::Only(_)) || matches!(plan.net.udp_bind, Ports::Only(_)));
    out.landlock_net = if !wants_net_rules {
        Status::Enforced
    } else if abi < 4 {
        Status::NotEnforced(format!("Landlock ABI {abi} has no network rules (needs ABI 4)"))
    } else if abi < 10 && wants_udp_rules {
        Status::Partial(format!("Landlock ABI {abi} restricts TCP ports but not UDP (needs ABI 10)"))
    } else {
        Status::Enforced
    };
    out.landlock_scope = if abi < 6 {
        Status::NotEnforced(format!("Landlock ABI {abi} can't scope signals and abstract UNIX sockets (needs ABI 6)"))
    } else {
        Status::Enforced
    };
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rights_by_abi_and_kind() {
        assert_eq!(fs_rights(1), (1 << 13) - 1);
        assert_eq!(fs_rights(3) & FS_TRUNCATE, FS_TRUNCATE);
        assert_eq!(fs_rights(8) & FS_RESOLVE_UNIX, 0);
        assert_eq!(fs_rights(9) & FS_RESOLVE_UNIX, FS_RESOLVE_UNIX);
        // Files never get directory-only rights (the kernel rejects them).
        for a in [Access::READ, Access::WRITE, Access::EXECUTE] {
            assert_eq!(rights(a, false) & !FS_FILE_RIGHTS, 0);
        }
        assert_eq!(rights(Access::READ, true), FS_READ_FILE | FS_READ_DIR);
        assert_eq!(rights(Access::READ, true) & FS_EXECUTE, 0, "reading never allows executing");
        assert!(rights(Access::WRITE, true) & FS_MAKE_REG != 0);
        assert_eq!(rights(Access::EXECUTE, false), FS_EXECUTE | FS_READ_FILE);
    }

    #[test]
    fn handled_net_follows_the_plan() {
        let p = crate::plan(&Default::default(), &Default::default());
        assert_eq!(handled_net(&p, 3), 0);
        assert_eq!(handled_net(&p, 4), NET_BIND_TCP | NET_CONNECT_TCP);
        assert_eq!(handled_net(&p, 10), NET_BIND_TCP | NET_CONNECT_TCP | NET_BIND_UDP | NET_CONNECT_SEND_UDP);
        let mut all = p.clone();
        all.net.tcp_connect = Ports::Any;
        assert_eq!(handled_net(&all, 4), NET_BIND_TCP);
    }
}
