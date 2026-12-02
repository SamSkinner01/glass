//! [`Runtime`]: everything a running Glass program needs from the OS, in one place, set up
//! for `glass run` or for the deterministic `glass test` environment (PROMPT.md §4.9):
//!
//! | | `glass run` | `glass test` |
//! |---|---|---|
//! | capabilities | the `--allow` grants | the `--allow` grants, plus read/write on a fresh temporary directory |
//! | relative paths | the working directory | the temporary directory |
//! | clock | real | frozen at [`DEFAULT_TEST_TIME_MS`], advanced only by `sleep` |
//! | random | seeded from the OS | seeded with the test seed (printed on failure) |
//! | stdio | real | real (a harness can pass [`Stdio::captured`]) |
//!
//! `net`, `env` and `proc` stay denied in both modes unless granted.

use crate::caps::{Capabilities, GrantError};
use crate::io::Stdio;
use crate::panic::RtResult;
use crate::random::{entropy_seed, Rng};
use crate::time::{Clock, DEFAULT_TEST_TIME_MS};
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

/// Which command the program runs under.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Run,
    Test,
}

/// Why a runtime couldn't be set up.
#[derive(Debug)]
pub enum SetupError {
    /// A malformed `--allow` flag (E0904).
    Grant(GrantError),
    /// The test directory couldn't be created.
    Io(std::io::Error),
}

impl fmt::Display for SetupError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SetupError::Grant(e) => e.fmt(f),
            SetupError::Io(e) => write!(f, "couldn't create the test directory: {e}"),
        }
    }
}

impl std::error::Error for SetupError {}

impl From<GrantError> for SetupError {
    fn from(e: GrantError) -> Self {
        SetupError::Grant(e)
    }
}

/// A uniquely named directory under the system temp dir, deleted (with its contents) on
/// drop. The `glass test` fs root.
#[derive(Debug)]
pub struct TempRoot {
    path: PathBuf,
}

impl TempRoot {
    /// Creates `<tmp>/glass-<label>-<random>`.
    pub fn new(label: &str) -> std::io::Result<TempRoot> {
        let base = std::env::temp_dir();
        let mut rng = Rng::from_seed(entropy_seed());
        for _ in 0..16 {
            let path = base.join(format!("glass-{label}-{:016x}", rng.next_u64()));
            match std::fs::create_dir(&path) {
                Ok(()) => return Ok(TempRoot { path }),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(e),
            }
        }
        Err(std::io::Error::new(std::io::ErrorKind::AlreadyExists, "no free temporary directory name"))
    }

    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for TempRoot {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.path);
    }
}

/// The OS-facing state of one running program. Share it by reference (it is `Sync`).
pub struct Runtime {
    pub caps: Capabilities,
    pub clock: Clock,
    pub rng: Mutex<Rng>,
    pub stdio: Stdio,
    mode: Mode,
    test_root: Option<TempRoot>,
}

impl Runtime {
    /// `glass run --allow ...`: real clock, OS-seeded random, real stdio.
    pub fn for_run<S: AsRef<str>>(flags: &[S]) -> Result<Runtime, SetupError> {
        Ok(Runtime {
            caps: Capabilities::from_flags(flags)?,
            clock: Clock::real(),
            rng: Mutex::new(Rng::from_entropy()),
            stdio: Stdio::real(),
            mode: Mode::Run,
            test_root: None,
        })
    }

    /// `glass test --seed N --allow ...`: a fresh temporary fs root (deleted when the runtime
    /// is dropped), a clock frozen at [`DEFAULT_TEST_TIME_MS`], and random seeded with `seed`.
    pub fn for_test<S: AsRef<str>>(flags: &[S], seed: u64) -> Result<Runtime, SetupError> {
        let mut caps = Capabilities::from_flags(flags)?;
        let root = TempRoot::new("test").map_err(SetupError::Io)?;
        caps.root_in_test_dir(root.path());
        Ok(Runtime {
            caps,
            clock: Clock::frozen(DEFAULT_TEST_TIME_MS),
            rng: Mutex::new(Rng::from_seed(seed)),
            stdio: Stdio::real(),
            mode: Mode::Test,
            test_root: Some(root),
        })
    }

    /// Replaces the standard streams (e.g. with [`Stdio::captured`]).
    pub fn with_stdio(mut self, stdio: Stdio) -> Runtime {
        self.stdio = stdio;
        self
    }

    /// Replaces the clock (e.g. a test frozen at another instant).
    pub fn with_clock(mut self, clock: Clock) -> Runtime {
        self.clock = clock;
        self
    }

    pub fn mode(&self) -> Mode {
        self.mode
    }

    /// Under `glass test`, the temporary directory relative paths resolve in.
    pub fn test_root(&self) -> Option<&Path> {
        self.test_root.as_ref().map(TempRoot::path)
    }

    /// The random generator, locked.
    pub fn rng(&self) -> MutexGuard<'_, Rng> {
        self.rng.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// `random.int(min:, max:)`.
    pub fn random_int(&self, min: i64, max: i64) -> RtResult<i64> {
        self.rng().int(min, max)
    }

    /// `random.float()`.
    pub fn random_float(&self) -> f64 {
        self.rng().float()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_runtime_is_deterministic_and_sandboxed() {
        let a = Runtime::for_test(&["env=HOME"], 1234).unwrap();
        let b = Runtime::for_test::<&str>(&[], 1234).unwrap();
        assert_eq!(a.mode(), Mode::Test);
        assert_eq!(a.random_int(0, 1_000_000).unwrap(), b.random_int(0, 1_000_000).unwrap());
        assert_eq!(a.clock.unix_ms(), DEFAULT_TEST_TIME_MS);
        let root = a.test_root().unwrap().to_path_buf();
        assert!(root.is_dir());
        assert_ne!(a.test_root(), b.test_root());
        // fs works inside the root; net, proc and ungranted env are denied.
        assert!(a.caps.check_fs_write("x.txt").is_ok());
        assert!(a.caps.check_connect("example.com", 80).is_err());
        assert!(a.caps.check_proc("ls").is_err());
        assert!(a.caps.check_env("HOME").is_ok());
        assert!(b.caps.check_env("HOME").is_err());
        drop(a);
        assert!(!root.exists(), "the test root is removed");
    }

    #[test]
    fn shared_state_is_thread_safe() {
        fn send_sync<T: Send + Sync>() {}
        send_sync::<Runtime>();
        send_sync::<Capabilities>();
        send_sync::<crate::net::Conn>();
        send_sync::<crate::regex::Regex>();
        send_sync::<crate::json::JsonValue>();
    }

    #[test]
    fn run_runtime_uses_grants() {
        let r = Runtime::for_run(&["net=example.com"]).unwrap();
        assert_eq!(r.mode(), Mode::Run);
        assert!(!r.clock.is_virtual());
        assert!(r.caps.check_connect("example.com", 443).is_ok());
        assert!(matches!(Runtime::for_run(&["bogus"]), Err(SetupError::Grant(_))));
        let _ = r.random_float();
    }
}
