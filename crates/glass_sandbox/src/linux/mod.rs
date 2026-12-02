//! Linux: Landlock for files, TCP/UDP ports and scopes; seccomp for sockets, `execve` and
//! the always-denied calls. Both need `no_new_privs`, which this sets (so a setuid program
//! started by a `proc` grant runs without its privileges).

pub mod landlock;
pub mod seccomp;

use crate::plan::plan;
use crate::{LockdownOptions, LockdownReport, SandboxError, Status};
use glass_runtime::caps::GrantSet;

/// What the backends found, folded into the report.
pub struct Outcome {
    pub landlock_fs: Status,
    pub landlock_net: Status,
    pub landlock_scope: Status,
    pub landlock_threads: bool,
    pub notes: Vec<String>,
}

pub fn sys_err(call: &'static str) -> SandboxError {
    SandboxError::Syscall { call, error: std::io::Error::last_os_error() }
}

/// The process's thread count, from `/proc` (1 if it can't be read).
fn thread_count() -> usize {
    std::fs::read_dir("/proc/self/task").map(|d| d.count()).unwrap_or(1)
}

pub fn lockdown(grants: &GrantSet, opts: &LockdownOptions) -> Result<LockdownReport, SandboxError> {
    let plan = plan(grants, opts);
    let abi = if opts.skip_landlock { 0 } else { landlock::abi() };
    let threads = thread_count();
    let mut out = Outcome {
        landlock_fs: Status::NotEnforced(String::new()),
        landlock_net: Status::NotEnforced(String::new()),
        landlock_scope: Status::NotEnforced(String::new()),
        landlock_threads: false,
        notes: plan.notes.clone(),
    };

    // SAFETY: PR_SET_NO_NEW_PRIVS takes no pointers.
    if unsafe { libc::prctl(libc::PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0) } != 0 {
        return Err(sys_err("prctl(PR_SET_NO_NEW_PRIVS)"));
    }

    if opts.skip_landlock || abi == 0 {
        let why = if opts.skip_landlock {
            "skipped (LockdownOptions::skip_landlock)".to_owned()
        } else {
            "this kernel has no Landlock, or it isn't enabled (see /sys/kernel/security/lsm)".to_owned()
        };
        out.landlock_fs = Status::NotEnforced(why.clone());
        out.landlock_net = Status::NotEnforced(why.clone());
        out.landlock_scope = Status::NotEnforced(why);
    } else {
        landlock::apply(&plan, abi, threads, &mut out)?;
    }

    let mut seccomp_all_threads = true;
    let seccomp = if opts.skip_seccomp {
        Status::NotEnforced("skipped (LockdownOptions::skip_seccomp)".into())
    } else if !seccomp::supported() {
        Status::NotEnforced("this kernel has no seccomp filters".into())
    } else {
        // UNIX sockets are safe to allow only if Landlock limits which ones can be reached.
        let unix_ok = abi >= 9 && out.landlock_fs.is_enforced();
        if !unix_ok {
            out.notes.push(
                "UNIX sockets are refused: this kernel's Landlock can't limit which ones a process connects to (needs ABI 9)"
                    .into(),
            );
        }
        match seccomp::build(&plan, &seccomp::families(&plan, unix_ok)) {
            None => Status::NotEnforced(format!("no seccomp filter for {}", std::env::consts::ARCH)),
            Some(prog) => match seccomp::install(&prog, threads) {
                Ok(all) => {
                    seccomp_all_threads = all;
                    Status::Enforced
                }
                Err(error) => return Err(SandboxError::Syscall { call: "seccomp(SECCOMP_SET_MODE_FILTER)", error }),
            },
        }
    };

    let landlock_on = !matches!(out.landlock_fs, Status::NotEnforced(_));
    let seccomp_on = seccomp.is_enforced();
    let all_threads = (landlock_on || seccomp_on)
        && (!landlock_on || out.landlock_threads)
        && (!seccomp_on || seccomp_all_threads || threads <= 1);
    Ok(LockdownReport {
        platform: "linux",
        landlock_abi: abi,
        landlock_fs: out.landlock_fs,
        landlock_net: out.landlock_net,
        landlock_scope: out.landlock_scope,
        seccomp,
        all_threads,
        notes: out.notes,
    })
}
