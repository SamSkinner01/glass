//! Blocking effects off the VM thread (ADR-211): a pool of helper OS threads, the events
//! they send back, and the event sources of running servers.
//!
//! # Blocking calls
//!
//! An intrinsic that may block (`http.get`/`post`/`send`, `net.connect`, `Conn` reads and
//! writes, `fs` reads, writes, `copy`, `list_dir` and `walk`, `proc.run`) returns a `Job`
//! instead of a value. The capability check has already run on the VM thread (the runtime's
//! `*_op` functions check first and return a closure), so a denial panics in the calling
//! task before anything is dispatched; `http` redirects are checked again, hop by hop, on the
//! helper. A job owns plain `Send` copies of its arguments (`String`, `Vec<u8>`, a cloned
//! `Conn`) and produces plain `Send` results, which a `Finish` closure turns into VM values
//! back on the VM thread. `Rc` values never cross threads.
//!
//! * **`glass run` (FIFO scheduler):** the job goes to the helper pool and the calling task
//!   blocks on it; other tasks keep running. When the call returns, its result is written
//!   into the task's destination register and the task becomes ready. If no other task
//!   exists the call simply runs inline (no thread hop for a sequential script).
//! * **`glass test` (seeded scheduler):** the job runs **inline** on the VM thread. A blocking
//!   call takes no virtual time and the interleaving depends only on the seed, so a test
//!   replays exactly. The exception is a test holding a socket it bound with `http.listen`
//!   or `net.listen` (ADR-252): its tasks may be the server's clients, so while the socket
//!   is open, calls go to the helper pool as under `glass run` and the server's tasks run
//!   meanwhile. Such a test depends on the network's timing, so its seed fixes the order
//!   of ready tasks but not when replies arrive.
//!
//! # The helper pool
//!
//! One pool per process, shared by every VM. It starts empty, adds a thread when a job is
//! queued and no thread is idle (up to [`MAX_HELPERS`]), and a thread that stays idle for
//! [`IDLE_EXIT`] exits. Beyond the cap, jobs wait in the queue.
//!
//! # Servers
//!
//! `http.listen` and `net.listen` bind on the VM thread (capability check); `serve` accepts on a
//! helper thread that sends each request or connection to the VM as an `Event::Source`. The
//! serving task runs every request in its own task ([`crate::servers`]).

use crate::report::Fault;
use crate::value::Value;
use glass_runtime::{http, net, Capabilities, Panic};
use rustc_hash::FxHashMap;
use std::cell::RefCell;
use std::collections::VecDeque;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::rc::{Rc, Weak};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::time::Duration;

/// The most helper threads the process runs at once.
pub const MAX_HELPERS: usize = 256;
/// An idle helper thread exits after this long.
pub const IDLE_EXIT: Duration = Duration::from_secs(10);
const HELPER_STACK: usize = 1 << 20;

/// Turns a finished call's `Send` result into a value, on the VM thread.
pub(crate) type Finish = Box<dyn FnOnce() -> Result<Value, Fault> + Send>;

/// A blocking call: runs anywhere, returns a [`Finish`].
pub(crate) struct Job(Box<dyn FnOnce() -> Finish + Send>);

impl Job {
    /// `work` runs on a helper thread (or inline); `convert` builds the Glass value from
    /// its result on the VM thread.
    pub(crate) fn new<R: Send + 'static>(
        work: impl FnOnce() -> R + Send + 'static,
        convert: fn(R) -> Result<Value, Fault>,
    ) -> Job {
        Job(Box::new(move || {
            let r = work();
            Box::new(move || convert(r)) as Finish
        }))
    }

    /// Runs the call. A Rust panic inside the runtime becomes an internal-error fault.
    pub(crate) fn run(self) -> Finish {
        match catch_unwind(AssertUnwindSafe(self.0)) {
            Ok(f) => f,
            Err(_) => Box::new(|| Err(Fault::panic("internal error: a blocking call crashed"))),
        }
    }
}

/// The reply channel of one HTTP request: the connection thread waits on it.
pub(crate) type Reply = mpsc::Sender<glass_runtime::RtResult<http::Response>>;

/// Something a server's accept loop sends to the VM.
pub(crate) enum SourceItem {
    Request(http::Request, Reply),
    Conn(net::Conn),
    /// The HTTP server stopped; `Some` if it stopped because of a panic (an invalid
    /// response from a handler).
    HttpStopped(Option<Panic>),
    /// `net.listen` couldn't accept any more.
    AcceptFailed(net::NetError),
}

/// What helper threads send to the VM thread.
pub(crate) enum Event {
    /// Blocking call `op` returned.
    Done { op: u64, finish: Finish },
    /// An item for event source `src`.
    Source { src: u64, item: SourceItem },
}

/// The queue a server's native frame drains. The VM holds it weakly: when the frame is
/// dropped (the server task finished or was cancelled), its source goes away.
pub(crate) type SourceQueue = Rc<RefCell<VecDeque<SourceItem>>>;

struct SourceRec {
    owner: u32,
    queue: Weak<RefCell<VecDeque<SourceItem>>>,
}

/// The VM side of the reactor: the event channel, the live event sources, and a shareable
/// copy of the capabilities for calls that check again on the helper (`http` redirects).
pub(crate) struct Reactor {
    tx: Sender<Event>,
    rx: Receiver<Event>,
    sources: FxHashMap<u64, SourceRec>,
    next_src: u64,
    caps: Option<Arc<Capabilities>>,
    /// The `Server`s and `Listener`s this VM bound, while some copy of them lives (ADR-252).
    listeners: Vec<Weak<crate::value::Handle>>,
}

impl Reactor {
    pub(crate) fn new() -> Reactor {
        let (tx, rx) = mpsc::channel();
        Reactor {
            tx,
            rx,
            sources: FxHashMap::default(),
            next_src: 0,
            caps: None,
            listeners: Vec::new(),
        }
    }

    /// `http.listen` or `net.listen` bound a socket.
    pub(crate) fn note_listener(&mut self, h: &Rc<crate::value::Handle>) {
        self.listeners.push(Rc::downgrade(h));
    }

    /// Whether a socket this VM bound is still open, so a task of a test may be its client.
    pub(crate) fn has_listeners(&mut self) -> bool {
        if !self.listeners.is_empty() {
            self.listeners.retain(|l| l.strong_count() > 0);
        }
        !self.listeners.is_empty()
    }

    /// Forgets every source and pending event (a new top-level call). Helpers still
    /// running a call from the previous run send to a channel nobody reads.
    pub(crate) fn reset(&mut self, calls_in_flight: bool) {
        if calls_in_flight || !self.sources.is_empty() {
            let (tx, rx) = mpsc::channel();
            self.tx = tx;
            self.rx = rx;
        } else {
            while self.rx.try_recv().is_ok() {}
        }
        self.sources.clear();
    }

    pub(crate) fn sender(&self) -> Sender<Event> {
        self.tx.clone()
    }

    pub(crate) fn recv(&self) -> Option<Event> {
        self.rx.recv().ok()
    }

    pub(crate) fn recv_timeout(&self, d: Duration) -> Option<Event> {
        self.rx.recv_timeout(d).ok()
    }

    pub(crate) fn try_recv(&self) -> Option<Event> {
        self.rx.try_recv().ok()
    }

    /// Registers an event source whose items wake task `owner`.
    pub(crate) fn add_source(&mut self, owner: u32, queue: &SourceQueue) -> u64 {
        self.next_src += 1;
        self.sources.insert(
            self.next_src,
            SourceRec {
                owner,
                queue: Rc::downgrade(queue),
            },
        );
        self.next_src
    }

    /// Whether a server is running (so waiting for events makes sense).
    pub(crate) fn has_sources(&mut self) -> bool {
        if !self.sources.is_empty() {
            self.sources.retain(|_, s| s.queue.strong_count() > 0);
        }
        !self.sources.is_empty()
    }

    /// Queues an item for its source; returns the task to wake. Items for a source that is
    /// gone are dropped (a dropped HTTP reply makes the connection answer 500).
    pub(crate) fn push_source_item(&mut self, src: u64, item: SourceItem) -> Option<u32> {
        let rec = self.sources.get(&src)?;
        match rec.queue.upgrade() {
            Some(q) => {
                q.borrow_mut().push_back(item);
                Some(rec.owner)
            }
            None => {
                self.sources.remove(&src);
                None
            }
        }
    }

    /// The capabilities as an `Arc`, for helper threads (copied once per run).
    pub(crate) fn caps(&mut self, caps: &Capabilities) -> Arc<Capabilities> {
        self.caps
            .get_or_insert_with(|| Arc::new(caps.clone()))
            .clone()
    }

    /// The capabilities changed (`Vm::runtime_mut`).
    pub(crate) fn forget_caps(&mut self) {
        self.caps = None;
    }
}

impl crate::vm::Vm {
    /// Runs a blocking call whose result goes to absolute register `dst`: inline under the
    /// test scheduler, inside `Atom.update`, or when no other task could run meanwhile;
    /// otherwise on a helper thread. `Ok(Some(v))`: the result, now. `Ok(None)`: the
    /// current task is blocked on the call and the caller must switch.
    pub(crate) fn blocking(&mut self, job: Job, dst: u32) -> Result<Option<Value>, Fault> {
        let alone = self.sched.live() == 1 && !self.io.has_sources();
        // A test holding a bound socket may be its own server's client (ADR-252).
        let inline = self.sched.deterministic() && (alone || !self.io.has_listeners());
        if inline && self.atomic_depth == 0 {
            if let Some(deadline) = self.deadline {
                // Still synchronous, so the interleaving stays a function of the seed, but on
                // a helper thread so a call that never returns (a read whose peer is another
                // task of this test) ends at the test's deadline instead of hanging (T0004).
                let (tx, rx) = std::sync::mpsc::channel();
                pool().submit(Box::new(move || {
                    let _ = tx.send(job.run());
                }));
                let left = deadline.saturating_duration_since(std::time::Instant::now());
                return match rx.recv_timeout(left) {
                    Ok(finish) => finish().map(Some),
                    Err(_) => Err(self
                        .timeout_fault()
                        .note("it was blocked in a network or process call; under `glass test` a task can reach another task over a socket only through a server bound with `http.listen` or `net.listen`")),
                };
            }
        }
        if inline || self.atomic_depth > 0 || alone {
            return (job.run())().map(Some);
        }
        let op = self.sched.start_op(dst);
        submit(job, op, self.io.sender());
        Ok(None)
    }
}

/// Runs `job` on a helper thread and sends its result to `tx` as `Event::Done { op }`.
pub(crate) fn submit(job: Job, op: u64, tx: Sender<Event>) {
    pool().submit(Box::new(move || {
        let finish = job.run();
        let _ = tx.send(Event::Done { op, finish });
    }));
}

// ---------------------------------------------------------------------------------------
// The helper pool

type Work = Box<dyn FnOnce() + Send>;

struct PoolState {
    queue: VecDeque<Work>,
    /// Threads waiting for work.
    idle: usize,
    threads: usize,
}

struct Pool {
    state: Mutex<PoolState>,
    cv: Condvar,
}

fn pool() -> &'static Pool {
    static POOL: OnceLock<Pool> = OnceLock::new();
    POOL.get_or_init(|| Pool {
        state: Mutex::new(PoolState {
            queue: VecDeque::new(),
            idle: 0,
            threads: 0,
        }),
        cv: Condvar::new(),
    })
}

impl Pool {
    fn lock(&self) -> std::sync::MutexGuard<'_, PoolState> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn submit(&'static self, work: Work) {
        let mut st = self.lock();
        st.queue.push_back(work);
        // More queued jobs than idle threads to take them: start another thread.
        if st.queue.len() > st.idle && st.threads < MAX_HELPERS {
            let spawned = std::thread::Builder::new()
                .name("glass-io".into())
                .stack_size(HELPER_STACK)
                .spawn(move || self.worker());
            if spawned.is_ok() {
                st.threads += 1;
            }
        }
        drop(st);
        self.cv.notify_one();
    }

    fn worker(&'static self) {
        let mut st = self.lock();
        loop {
            if let Some(work) = st.queue.pop_front() {
                drop(st);
                work();
                st = self.lock();
                continue;
            }
            st.idle += 1;
            let (guard, timeout) = self
                .cv
                .wait_timeout(st, IDLE_EXIT)
                .unwrap_or_else(|e| e.into_inner());
            st = guard;
            st.idle -= 1;
            if timeout.timed_out() && st.queue.is_empty() {
                st.threads -= 1;
                return;
            }
        }
    }
}
