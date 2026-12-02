//! What a running native program needs from the OS (the native side of
//! `glass_runtime::Runtime`): the grants baked into the executable, the clock and the
//! random generator, set up for a program or for `glass test` as on the VM:
//!
//! | | program | test executable |
//! |---|---|---|
//! | capabilities | the baked `--allow` grants | the grants, plus read/write on the test directory (`GLASS_RT_TEST_ROOT`) |
//! | clock | real | frozen at `DEFAULT_TEST_TIME_MS`, advanced by `sleep` |
//! | random | seeded from the OS, or the baked `--seed` | seeded with the test seed |

use glass_runtime::caps::Capabilities;
use glass_runtime::random::Rng;
use glass_runtime::time::{Clock, DEFAULT_TEST_TIME_MS};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};

pub struct State {
    pub caps: Arc<Capabilities>,
    pub clock: Clock,
    pub rng: Mutex<Rng>,
    pub test: bool,
    pub test_root: Option<PathBuf>,
}

static STATE: OnceLock<State> = OnceLock::new();

pub fn state() -> &'static State {
    STATE.get().expect("the runtime state is set up at start")
}

impl State {
    pub fn rng(&self) -> MutexGuard<'_, Rng> {
        self.rng.lock().unwrap_or_else(|e| e.into_inner())
    }
}

/// Sets up the state. A malformed grant can't happen (the compiler checked the flags), but
/// is reported like `glass run` would (E0904) if it does.
pub fn init(grants: &[String], seed: Option<u64>, test: bool) -> Result<&'static State, String> {
    let mut caps = Capabilities::from_flags(grants).map_err(|e| e.to_string())?;
    let mut test_root = None;
    if test {
        if let Some(root) = std::env::var_os("GLASS_RT_TEST_ROOT") {
            let root = PathBuf::from(root);
            caps.root_in_test_dir(&root);
            test_root = Some(root);
        }
    }
    let clock = if test { Clock::frozen(DEFAULT_TEST_TIME_MS) } else { Clock::real() };
    let rng = match seed {
        Some(s) => Rng::from_seed(s),
        None => Rng::from_entropy(),
    };
    let _ = STATE.set(State { caps: Arc::new(caps), clock, rng: Mutex::new(rng), test, test_root });
    Ok(state())
}
