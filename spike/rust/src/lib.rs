//! A model of what Glass-generated code does at runtime, for the Phase 0 memory-model spike.
//!
//! Every heap value is reference-counted with `std::rc::Rc` and mutated through
//! `Rc::make_mut` (copy-on-write with a uniqueness check). Nothing here may be faster than
//! what a Glass compiler following PROMPT.md §9.1 could emit. Where the model is knowingly
//! *slower* than Glass would be, the comment says so (search for "MODEL GAP").

pub mod glist;
pub mod gmap;
pub mod gstr;
pub mod hash;
pub mod pool;

#[cfg(feature = "fastalloc")]
mod fastalloc;

use std::time::Instant;

/// Phase timer. Prints `phase <name> <seconds>` to stderr; `run.py` collects these lines
/// for the "where the time goes" section of the report (no `perf` on the machine).
pub struct Phases {
    last: Instant,
}

impl Phases {
    pub fn start() -> Phases {
        Phases { last: Instant::now() }
    }
    pub fn mark(&mut self, name: &str) {
        let now = Instant::now();
        eprintln!("phase {} {:.4}", name, (now - self.last).as_secs_f64());
        self.last = now;
    }
}

/// Glass `Int` addition: overflow panics. With `overflow-checks = true`, plain `+` on i64
/// already does this; the helper just names it at call sites that matter.
#[inline(always)]
pub fn iadd(a: i64, b: i64) -> i64 {
    a + b
}

/// SENSITIVITY EXPERIMENT ONLY: with `GLASS_SPIKE_EXIT_FAST=1`, skip the drops at the end of
/// `main` and exit. Glass values have no destructors, so freeing right before the process
/// exits is unobservable and a compiler may skip it. The main results always free everything.
pub fn exit_if_fast() {
    if std::env::var_os("GLASS_SPIKE_EXIT_FAST").is_some() {
        use std::io::Write;
        std::io::stdout().flush().ok();
        std::process::exit(0);
    }
}

pub fn arg_or<T: std::str::FromStr>(i: usize, default: T) -> T {
    std::env::args()
        .nth(i)
        .map(|s| s.parse().unwrap_or_else(|_| panic!("bad argument {s}")))
        .unwrap_or(default)
}
