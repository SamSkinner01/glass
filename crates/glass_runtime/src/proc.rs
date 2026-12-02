//! `std.proc` (STDLIB.md): running other programs behind the `proc` capability.
//!
//! The child gets an empty stdin (it can't consume the Glass program's input), inherits the
//! environment, and runs in the fs base directory (the working directory under `glass run`,
//! the test directory under `glass test`). Its output is captured whole and decoded lossily.
//! As §4.7 says, the child is constrained only by the OS sandbox, not by these checks.

use crate::caps::{resolve_path, Capabilities};
use crate::panic::RtResult;
use crate::show;
use std::fmt;
use std::path::Path;
use std::process::{Command, Stdio};

/// Mirrors Glass `proc.Output`. A non-zero `status` isn't an error.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Output {
    /// The exit code, or 128 + the signal number if a signal killed the child (the shell
    /// convention).
    pub status: i64,
    pub stdout: String,
    pub stderr: String,
}

/// Mirrors Glass `proc.ProcError`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProcError {
    NotFound { program: String },
    Failed { detail: String },
}

impl fmt::Display for ProcError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        use show::Field::Str;
        match self {
            ProcError::NotFound { program } => show::fmt_variant(f, "ProcError", "NotFound", &[("program", Str(program))]),
            ProcError::Failed { detail } => show::fmt_variant(f, "ProcError", "Failed", &[("detail", Str(detail))]),
        }
    }
}

impl std::error::Error for ProcError {}

/// `proc.run(program, args)`. A `program` without `/` is looked up on `PATH`; one with `/`
/// resolves against the fs base.
pub fn run(caps: &Capabilities, program: &str, args: &[String]) -> RtResult<Result<Output, ProcError>> {
    Ok(run_op(caps, program, args.to_vec())?())
}

/// [`run`], split for a scheduler: the capability check runs now, on the caller's thread;
/// the returned `Send` closure starts the program and waits for it, on any thread.
pub fn run_op(
    caps: &Capabilities,
    program: &str,
    args: Vec<String>,
) -> RtResult<impl FnOnce() -> Result<Output, ProcError> + Send + 'static> {
    caps.check_proc(program)?;
    let exe: std::ffi::OsString = if program.contains('/') {
        resolve_path(Path::new(program), caps.fs_base(), true).into_os_string()
    } else {
        program.into()
    };
    let cwd = caps.fs_base().to_path_buf();
    let program = program.to_owned();
    Ok(move || {
        let result = Command::new(exe)
            .args(&args)
            .current_dir(&cwd)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .output();
        match result {
            Ok(out) => Ok(Output {
                status: exit_status(&out.status),
                stdout: String::from_utf8_lossy(&out.stdout).into_owned(),
                stderr: String::from_utf8_lossy(&out.stderr).into_owned(),
            }),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Err(ProcError::NotFound { program }),
            Err(e) => Err(ProcError::Failed { detail: crate::fs::describe_io(&e) }),
        }
    })
}

fn exit_status(s: &std::process::ExitStatus) -> i64 {
    if let Some(code) = s.code() {
        return code as i64;
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        if let Some(sig) = s.signal() {
            return 128 + sig as i64;
        }
    }
    -1
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn denied_without_grant_and_scoped_to_program() {
        let none = Capabilities::none();
        assert_eq!(run(&none, "sh", &[]).unwrap_err().code, "R0009");
        let sh = Capabilities::from_flags(&["proc=sh"]).unwrap();
        assert_eq!(run(&sh, "echo", &["x".into()]).unwrap_err().code, "R0009");
        let out = run(&sh, "sh", &["-c".into(), "printf out; printf err >&2; exit 3".into()]).unwrap().unwrap();
        assert_eq!(out, Output { status: 3, stdout: "out".into(), stderr: "err".into() });
    }

    #[test]
    fn signals_stdin_and_cwd() {
        let c = Capabilities::from_flags(&["proc"]).unwrap();
        let killed = run(&c, "sh", &["-c".into(), "kill -TERM $$".into()]).unwrap().unwrap();
        assert_eq!(killed.status, 128 + 15);
        let stdin = run(&c, "sh", &["-c".into(), "cat; echo done".into()]).unwrap().unwrap();
        assert_eq!(stdin.stdout, "done\n");
        let t = crate::runtime::TempRoot::new("proc").unwrap();
        let mut in_dir = Capabilities::from_flags(&["proc"]).unwrap();
        in_dir.set_fs_base(t.path().to_path_buf());
        let pwd = run(&in_dir, "pwd", &[]).unwrap().unwrap();
        assert_eq!(Path::new(pwd.stdout.trim()).canonicalize().unwrap(), t.path().canonicalize().unwrap());
    }

    #[test]
    fn missing_program() {
        let c = Capabilities::from_flags(&["proc"]).unwrap();
        assert_eq!(
            run(&c, "glass-no-such-program-xyz", &[]).unwrap(),
            Err(ProcError::NotFound { program: "glass-no-such-program-xyz".into() })
        );
        assert_eq!(
            ProcError::NotFound { program: "x".into() }.to_string(),
            r#"ProcError.NotFound(program: "x")"#
        );
    }
}
