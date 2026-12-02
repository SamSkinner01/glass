//! The seccomp-bpf filter. Denied calls fail with `EPERM` (`clone3` with `ENOSYS`, so the
//! C library falls back to `clone`, whose flags the filter can inspect); nothing is
//! killed, so the runtime layer's errors still come first and this layer only bites on
//! bugs.
//!
//! The filter is built for x86_64 and aarch64 (little-endian). A call made with another
//! architecture's convention (32-bit `int 0x80`, x32) is refused outright, since its
//! numbers mean other calls.
#![cfg_attr(not(all(any(target_arch = "x86_64", target_arch = "aarch64"), target_endian = "little")), allow(dead_code))]

use crate::plan::{Plan, Sockets};

/// `struct sock_filter` instructions.
pub type Program = Vec<libc::sock_filter>;

#[cfg(all(target_arch = "x86_64", target_endian = "little"))]
const AUDIT_ARCH: u32 = 0xC000_003E; // EM_X86_64 | 64-bit | little-endian
#[cfg(all(target_arch = "aarch64", target_endian = "little"))]
const AUDIT_ARCH: u32 = 0xC000_00B7; // EM_AARCH64 | 64-bit | little-endian

const LD_W_ABS: u16 = (libc::BPF_LD | libc::BPF_W | libc::BPF_ABS) as u16;
const JEQ_K: u16 = (libc::BPF_JMP | libc::BPF_JEQ | libc::BPF_K) as u16;
const JGE_K: u16 = (libc::BPF_JMP | libc::BPF_JGE | libc::BPF_K) as u16;
const JSET_K: u16 = (libc::BPF_JMP | libc::BPF_JSET | libc::BPF_K) as u16;
const RET_K: u16 = (libc::BPF_RET | libc::BPF_K) as u16;

/// Offsets into `struct seccomp_data` (little-endian: an argument's low 32 bits first).
const OFF_NR: u32 = 0;
const OFF_ARCH: u32 = 4;
const fn off_arg(i: u32) -> u32 {
    16 + 8 * i
}

pub const ALLOW: u32 = libc::SECCOMP_RET_ALLOW;
pub const EPERM: u32 = libc::SECCOMP_RET_ERRNO | (libc::EPERM as u32 & libc::SECCOMP_RET_DATA);
pub const ENOSYS: u32 = libc::SECCOMP_RET_ERRNO | (libc::ENOSYS as u32 & libc::SECCOMP_RET_DATA);

/// Namespace flags of `clone` (all in the low 32 bits).
const CLONE_NEW_ANY: u32 = 0x0000_0080 // CLONE_NEWTIME
    | 0x0002_0000 // CLONE_NEWNS
    | 0x0200_0000 // CLONE_NEWCGROUP
    | 0x0400_0000 // CLONE_NEWUTS
    | 0x0800_0000 // CLONE_NEWIPC
    | 0x1000_0000 // CLONE_NEWUSER
    | 0x2000_0000 // CLONE_NEWPID
    | 0x4000_0000; // CLONE_NEWNET
const TIOCSTI: u32 = 0x5412;
const TIOCLINUX: u32 = 0x541C;

/// Calls no Glass program needs that widen the kernel's attack surface or reach other
/// processes: debugging and memory access across processes, kernel replacement and
/// modules, mounts, eBPF, perf, io_uring (its operations bypass this filter), keyrings,
/// `userfaultfd`, and namespaces (which unlock code paths that usually need privileges).
#[cfg(any(target_arch = "x86_64", target_arch = "aarch64"))]
pub const ALWAYS_DENIED: &[(libc::c_long, &str)] = &[
    (libc::SYS_ptrace, "ptrace"),
    (libc::SYS_process_vm_readv, "process_vm_readv"),
    (libc::SYS_process_vm_writev, "process_vm_writev"),
    (libc::SYS_kexec_load, "kexec_load"),
    (libc::SYS_kexec_file_load, "kexec_file_load"),
    (libc::SYS_init_module, "init_module"),
    (libc::SYS_finit_module, "finit_module"),
    (libc::SYS_delete_module, "delete_module"),
    (libc::SYS_reboot, "reboot"),
    (libc::SYS_swapon, "swapon"),
    (libc::SYS_swapoff, "swapoff"),
    (libc::SYS_acct, "acct"),
    (libc::SYS_quotactl, "quotactl"),
    (libc::SYS_mount, "mount"),
    (libc::SYS_umount2, "umount2"),
    (libc::SYS_pivot_root, "pivot_root"),
    (libc::SYS_chroot, "chroot"),
    (libc::SYS_move_mount, "move_mount"),
    (libc::SYS_open_tree, "open_tree"),
    (libc::SYS_fsopen, "fsopen"),
    (libc::SYS_fsconfig, "fsconfig"),
    (libc::SYS_fsmount, "fsmount"),
    (libc::SYS_fspick, "fspick"),
    (libc::SYS_mount_setattr, "mount_setattr"),
    (libc::SYS_open_by_handle_at, "open_by_handle_at"),
    (libc::SYS_unshare, "unshare"),
    (libc::SYS_setns, "setns"),
    (libc::SYS_bpf, "bpf"),
    (libc::SYS_perf_event_open, "perf_event_open"),
    (libc::SYS_userfaultfd, "userfaultfd"),
    (libc::SYS_keyctl, "keyctl"),
    (libc::SYS_add_key, "add_key"),
    (libc::SYS_request_key, "request_key"),
    (libc::SYS_io_uring_setup, "io_uring_setup"),
    (libc::SYS_io_uring_enter, "io_uring_enter"),
    (libc::SYS_io_uring_register, "io_uring_register"),
    #[cfg(target_arch = "x86_64")]
    (libc::SYS_iopl, "iopl"),
    #[cfg(target_arch = "x86_64")]
    (libc::SYS_ioperm, "ioperm"),
];

/// Which socket families the filter lets `socket` create.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Families {
    Any,
    Only(Vec<u32>),
    AllBut(Vec<u32>),
}

/// The socket families for `plan`. `unix_ok`: Landlock restricts which UNIX sockets the
/// process can connect to (ABI 9). Without that, UNIX sockets are refused outright, since a
/// connection to the session bus or a container daemon could start code outside the
/// sandbox.
pub fn families(plan: &Plan, unix_ok: bool) -> Families {
    let unix = libc::AF_UNIX as u32;
    let netlink = libc::AF_NETLINK as u32;
    let mut local = vec![netlink];
    if unix_ok {
        local.push(unix);
    }
    match plan.net.sockets {
        Sockets::Any if unix_ok => Families::Any,
        Sockets::Any => Families::AllBut(vec![unix]),
        Sockets::Ip => {
            local.extend([libc::AF_INET as u32, libc::AF_INET6 as u32]);
            Families::Only(local)
        }
        Sockets::Local => Families::Only(local),
    }
}

fn stmt(code: u16, k: u32) -> libc::sock_filter {
    libc::sock_filter { code, jt: 0, jf: 0, k }
}

fn jump(code: u16, k: u32, jt: u8, jf: u8) -> libc::sock_filter {
    libc::sock_filter { code, jt, jf, k }
}

/// The filter for `plan`; `None` on an architecture it isn't built for.
pub fn build(plan: &Plan, families: &Families) -> Option<Program> {
    #[cfg(all(any(target_arch = "x86_64", target_arch = "aarch64"), target_endian = "little"))]
    {
        let mut p: Program = vec![
            stmt(LD_W_ABS, OFF_ARCH),
            jump(JEQ_K, AUDIT_ARCH, 1, 0),
            stmt(RET_K, EPERM),
            stmt(LD_W_ABS, OFF_NR),
        ];
        #[cfg(target_arch = "x86_64")]
        {
            // x32 calls: the same numbers with bit 30 set.
            p.push(jump(JGE_K, 0x4000_0000, 0, 1));
            p.push(stmt(RET_K, EPERM));
        }
        let mut deny = |nr: libc::c_long, action: u32| {
            p.push(jump(JEQ_K, nr as u32, 0, 1));
            p.push(stmt(RET_K, action));
        };
        for (nr, _) in ALWAYS_DENIED {
            deny(*nr, EPERM);
        }
        deny(libc::SYS_clone3, ENOSYS);
        if !plan.exec {
            deny(libc::SYS_execve, EPERM);
            deny(libc::SYS_execveat, EPERM);
        }
        // socket(domain, ...): only the allowed families.
        let (list, allow_listed) = match families {
            Families::Any => (Vec::new(), None),
            Families::Only(l) => (l.clone(), Some(true)),
            Families::AllBut(l) => (l.clone(), Some(false)),
        };
        if let Some(allow_listed) = allow_listed {
            let k = list.len();
            p.push(jump(JEQ_K, libc::SYS_socket as u32, 0, (k + 3) as u8));
            p.push(stmt(LD_W_ABS, off_arg(0)));
            for (i, fam) in list.iter().enumerate() {
                // A match jumps to the second return.
                p.push(jump(JEQ_K, *fam, (k - i) as u8, 0));
            }
            let (unlisted, listed) = if allow_listed { (EPERM, ALLOW) } else { (ALLOW, EPERM) };
            p.push(stmt(RET_K, unlisted));
            p.push(stmt(RET_K, listed));
        }
        // clone(flags, ...): no new namespaces.
        p.push(jump(JEQ_K, libc::SYS_clone as u32, 0, 4));
        p.push(stmt(LD_W_ABS, off_arg(0)));
        p.push(jump(JSET_K, CLONE_NEW_ANY, 0, 1));
        p.push(stmt(RET_K, EPERM));
        p.push(stmt(RET_K, ALLOW));
        // ioctl(fd, request): no faking terminal input (TIOCSTI) or console control, which
        // could type commands into the shell that started the program. The kernel reads
        // the request as 32 bits, so comparing the low half is exact.
        p.push(jump(JEQ_K, libc::SYS_ioctl as u32, 0, 5));
        p.push(stmt(LD_W_ABS, off_arg(1)));
        p.push(jump(JEQ_K, TIOCSTI, 2, 0));
        p.push(jump(JEQ_K, TIOCLINUX, 1, 0));
        p.push(stmt(RET_K, ALLOW));
        p.push(stmt(RET_K, EPERM));
        p.push(stmt(RET_K, ALLOW));
        Some(p)
    }
    #[cfg(not(all(any(target_arch = "x86_64", target_arch = "aarch64"), target_endian = "little")))]
    {
        let _ = (plan, families, stmt, jump);
        None
    }
}

/// Whether the kernel has seccomp filters.
pub fn supported() -> bool {
    // SAFETY: PR_GET_SECCOMP takes no pointers.
    let mode = unsafe { libc::prctl(libc::PR_GET_SECCOMP, 0, 0, 0, 0) };
    if mode < 0 {
        return false;
    }
    let action = libc::SECCOMP_RET_ERRNO;
    // SAFETY: `action` outlives the call.
    unsafe { libc::syscall(libc::SYS_seccomp, libc::SECCOMP_GET_ACTION_AVAIL, 0u32, &action as *const u32) == 0 }
}

/// Installs `prog` on every thread (TSYNC). Returns `Ok(false)` when only the calling thread
/// could be covered (a kernel without TSYNC, single-threaded process).
pub fn install(prog: &Program, threads: usize) -> std::io::Result<bool> {
    let fprog = libc::sock_fprog { len: prog.len() as u16, filter: prog.as_ptr() as *mut libc::sock_filter };
    let set = |flags: libc::c_ulong| -> libc::c_long {
        // SAFETY: `fprog` points into `prog`, which outlives the call; no_new_privs is set.
        unsafe { libc::syscall(libc::SYS_seccomp, libc::SECCOMP_SET_MODE_FILTER, flags, &fprog as *const libc::sock_fprog) }
    };
    let r = set(libc::SECCOMP_FILTER_FLAG_TSYNC);
    if r == 0 {
        return Ok(true);
    }
    if r > 0 {
        // The id of a thread that couldn't be synchronized (it has a diverging filter).
        return Err(std::io::Error::other(format!("thread {r} couldn't be synchronized")));
    }
    let e = std::io::Error::last_os_error();
    if e.raw_os_error() == Some(libc::EINVAL) && threads <= 1 && set(0) == 0 {
        return Ok(false);
    }
    Err(e)
}

/// Runs `prog` on one call, the way the kernel would (for tests): the action it returns.
#[cfg(test)]
pub fn simulate(prog: &Program, arch: u32, nr: u32, args: [u64; 6]) -> u32 {
    let word = |off: u32| -> u32 {
        match off {
            OFF_NR => nr,
            OFF_ARCH => arch,
            o if (16..64).contains(&o) => {
                let a = args[((o - 16) / 8) as usize];
                if (o - 16) % 8 == 0 { a as u32 } else { (a >> 32) as u32 }
            }
            o => panic!("unexpected load at {o}"),
        }
    };
    let (mut acc, mut pc) = (0u32, 0usize);
    loop {
        let i = prog[pc];
        pc += 1;
        match i.code {
            LD_W_ABS => acc = word(i.k),
            RET_K => return i.k,
            JEQ_K | JGE_K | JSET_K => {
                let taken = match i.code {
                    JEQ_K => acc == i.k,
                    JGE_K => acc >= i.k,
                    _ => acc & i.k != 0,
                };
                pc += if taken { i.jt as usize } else { i.jf as usize };
            }
            c => panic!("unexpected opcode {c:#x}"),
        }
        assert!(pc < prog.len(), "ran off the end of the filter");
    }
}

#[cfg(all(test, any(target_arch = "x86_64", target_arch = "aarch64"), target_endian = "little"))]
mod tests {
    use super::*;
    use glass_runtime::Capabilities;

    fn filter(flags: &[&str], unix_ok: bool) -> Program {
        let plan = crate::plan(&Capabilities::from_flags(flags).unwrap().grant_set(), &Default::default());
        build(&plan, &families(&plan, unix_ok)).unwrap()
    }

    fn call(p: &Program, nr: libc::c_long, args: [u64; 6]) -> u32 {
        simulate(p, AUDIT_ARCH, nr as u32, args)
    }

    const INET: u64 = libc::AF_INET as u64;
    const INET6: u64 = libc::AF_INET6 as u64;
    const UNIX: u64 = libc::AF_UNIX as u64;

    #[test]
    fn no_grants() {
        let p = filter(&[], true);
        assert!(p.len() < 255);
        assert_eq!(call(&p, libc::SYS_read, [0; 6]), ALLOW);
        assert_eq!(call(&p, libc::SYS_execve, [0; 6]), EPERM);
        assert_eq!(call(&p, libc::SYS_execveat, [0; 6]), EPERM);
        assert_eq!(call(&p, libc::SYS_socket, [INET, 2, 0, 0, 0, 0]), EPERM);
        assert_eq!(call(&p, libc::SYS_socket, [INET6, 1, 0, 0, 0, 0]), EPERM);
        assert_eq!(call(&p, libc::SYS_socket, [UNIX, 1, 0, 0, 0, 0]), ALLOW);
        assert_eq!(call(&p, libc::SYS_socket, [libc::AF_PACKET as u64, 3, 0, 0, 0, 0]), EPERM);
        for (nr, name) in ALWAYS_DENIED {
            assert_eq!(call(&p, *nr, [0; 6]), EPERM, "{name}");
        }
        assert_eq!(call(&p, libc::SYS_clone3, [0; 6]), ENOSYS);
        // Threads and processes, but no namespaces.
        let thread = (libc::CLONE_VM | libc::CLONE_FS | libc::CLONE_FILES | libc::CLONE_SIGHAND | libc::CLONE_THREAD) as u64;
        assert_eq!(call(&p, libc::SYS_clone, [thread, 0, 0, 0, 0, 0]), ALLOW);
        assert_eq!(call(&p, libc::SYS_clone, [libc::SIGCHLD as u64, 0, 0, 0, 0, 0]), ALLOW);
        assert_eq!(call(&p, libc::SYS_clone, [libc::CLONE_NEWUSER as u64 | libc::SIGCHLD as u64, 0, 0, 0, 0, 0]), EPERM);
        // Terminal injection, even with junk in the high bits.
        assert_eq!(call(&p, libc::SYS_ioctl, [0, TIOCSTI as u64, 0, 0, 0, 0]), EPERM);
        assert_eq!(call(&p, libc::SYS_ioctl, [0, (1 << 32) | TIOCSTI as u64, 0, 0, 0, 0]), EPERM);
        assert_eq!(call(&p, libc::SYS_ioctl, [0, 0x5401 /* TCGETS */, 0, 0, 0, 0]), ALLOW);
        // Another architecture's numbering.
        assert_eq!(simulate(&p, 0x4000_0003, libc::SYS_read as u32, [0; 6]), EPERM);
        #[cfg(target_arch = "x86_64")]
        assert_eq!(call(&p, 0x4000_0000 | libc::SYS_read, [0; 6]), EPERM);
    }

    #[test]
    fn grants_open_their_calls() {
        let p = filter(&["net=example.com:443", "proc=git"], true);
        assert_eq!(call(&p, libc::SYS_execve, [0; 6]), ALLOW);
        assert_eq!(call(&p, libc::SYS_socket, [INET, 2, 0, 0, 0, 0]), ALLOW);
        assert_eq!(call(&p, libc::SYS_socket, [INET6, 1, 0, 0, 0, 0]), ALLOW);
        assert_eq!(call(&p, libc::SYS_socket, [libc::AF_VSOCK as u64, 1, 0, 0, 0, 0]), EPERM);
        let all = filter(&["net=*"], true);
        assert_eq!(call(&all, libc::SYS_socket, [libc::AF_VSOCK as u64, 1, 0, 0, 0, 0]), ALLOW);
    }

    #[test]
    fn unix_sockets_need_landlock_abi_9() {
        let p = filter(&[], false);
        assert_eq!(call(&p, libc::SYS_socket, [UNIX, 1, 0, 0, 0, 0]), EPERM);
        assert_eq!(call(&p, libc::SYS_socket, [libc::AF_NETLINK as u64, 3, 0, 0, 0, 0]), ALLOW);
        let all = filter(&["net=*"], false);
        assert_eq!(call(&all, libc::SYS_socket, [UNIX, 1, 0, 0, 0, 0]), EPERM);
        assert_eq!(call(&all, libc::SYS_socket, [INET, 1, 0, 0, 0, 0]), ALLOW);
    }
}
