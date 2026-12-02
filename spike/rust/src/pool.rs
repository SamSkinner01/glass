//! `scope { spawn ... }` on a fixed pool of OS threads (no work stealing, no green threads).
//!
//! Model of `scope { let tasks = (0..n).map(fn(i) => spawn f(i)); tasks.map(fn(t) => t.join()) }`:
//! `min(n, cores)` worker threads pull task indices from a shared counter; results come back
//! in task order. Task results are plain values (`Send`). Reference-counted data built inside
//! a task stays inside it, so it uses non-atomic `Rc` (§4.12: task-local data is non-atomic).

use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

pub fn cores() -> usize {
    std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1)
}

pub fn scope_spawn<R: Send, F: Fn(usize) -> R + Sync>(n_tasks: usize, f: F) -> Vec<R> {
    let n_workers = cores().min(n_tasks).max(1);
    let next = AtomicUsize::new(0);
    let results: Vec<Mutex<Option<R>>> = (0..n_tasks).map(|_| Mutex::new(None)).collect();
    std::thread::scope(|s| {
        for _ in 0..n_workers {
            s.spawn(|| {
                loop {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    if i >= n_tasks {
                        break;
                    }
                    let r = f(i);
                    *results[i].lock().unwrap() = Some(r);
                }
            });
        }
    });
    results.into_iter().map(|m| m.into_inner().unwrap().unwrap()).collect()
}

/// A capture borrowed by every task of a `scope` (§9.1 item 5, "captures are
/// scope-borrowed"). The scope holds one reference for its whole duration, so tasks that
/// only read the value do no reference counting on it at all. Rust can't see that the task
/// code never touches the (non-atomic) counts, so this wrapper asserts it; the task code
/// that uses it only reads.
pub struct ScopeBorrow<'a, T>(pub &'a T);

unsafe impl<T> Sync for ScopeBorrow<'_, T> {}
unsafe impl<T> Send for ScopeBorrow<'_, T> {}

impl<'a, T> ScopeBorrow<'a, T> {
    /// (A method, so closures capture the whole wrapper rather than the inner reference.)
    #[inline(always)]
    pub fn get(&self) -> &'a T {
        self.0
    }
}

impl<T> Clone for ScopeBorrow<'_, T> {
    fn clone(&self) -> Self {
        ScopeBorrow(self.0)
    }
}
impl<T> Copy for ScopeBorrow<'_, T> {}
