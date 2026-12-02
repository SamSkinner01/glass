//! Tasks and structured concurrency in native code (§4.12), ADR-236.
//!
//! * **Tasks are stackful coroutines** ([`crate::coro`]) run by *workers*: the Glass thread
//!   (worker 0, whose own stack is the *root* task: `main`, or the test runner) and, under
//!   `glass run` and in built executables, one more thread per core, started at the first
//!   `spawn` (M:N). A task runs on the first worker that picks it and stays there (no
//!   migration), so thread-local state never moves under running code.
//! * **One lock** guards the scheduler. It is held across every context switch: a task
//!   that blocks switches to its worker's scheduler with the lock held, and the task the
//!   scheduler resumes releases it. Glass code runs without it.
//! * **Reference counts** stay non-atomic while only one thread runs Glass code. Before a
//!   task first becomes runnable on another worker, `glass_rt_mt` is set and every count
//!   change becomes atomic; the root clears it when no task is left (at the end of a scope).
//! * **Blocking calls** (files, sockets, HTTP, subprocesses) run on helper threads and park
//!   only the calling task ([`blocking`]); `time.sleep` parks it on a timer. When no other
//!   task exists, or under `glass test`, they run inline.
//! * **Scheduling** is FIFO under `glass run`. Under `glass test` there is one worker and
//!   the next task is picked at random (seeded) at every spawn, effect and blocking point,
//!   so interleavings vary with the seed and replay exactly.
//! * **Scopes**: a task that panics cancels its siblings and its own descendants; the
//!   scope's owner re-raises the panic at its next `join` or at the end of the scope.
//!   Cancellation is cooperative: a cancelled task stops at its next effect call or `join`
//!   (a parked one stops at once; one blocked in a helper-thread call finishes the call
//!   first, and its scope waits for it). The values a stopped task held are not released.

use crate::coro::{self, Stack};
use crate::panic::PanicRecord;
use crate::TypeInfo;
use glass_runtime::random::Rng;
use std::any::Any;
use std::cell::{Cell, UnsafeCell};
use std::collections::{BinaryHeap, HashMap, VecDeque};
use std::ptr;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum St {
    Ready,
    Running,
    /// Waiting for a join, a scope, a timer or a helper-thread call.
    Blocked,
    /// Blocked in a helper-thread call (it can't be interrupted).
    Io,
    Done,
    Failed,
    Cancelled,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Wait {
    None,
    Join(*mut Task),
    Scope(*mut Scope),
    Timer(u64),
    Io,
    /// A server waiting for a request, a connection, or one of its handler tasks.
    Source,
}

const NO_HOME: usize = usize::MAX;

pub struct Task {
    sp: *mut u8,
    stack: Option<Stack>,
    st: St,
    wait: Wait,
    /// The worker it runs on, once picked.
    home: usize,
    /// The scope that started it (null for the root).
    scope: *mut Scope,
    body: Option<Box<dyn FnOnce(*mut Task)>>,
    result: Vec<u64>,
    result_ti: *const TypeInfo,
    result_set: bool,
    /// Set (under the lock) when cancelled; the task itself reads it without the lock.
    cancel: AtomicBool,
    waiters: Vec<*mut Task>,
    failure: Option<Box<PanicRecord>>,
    /// Open scopes this task owns.
    owned: Vec<*mut Scope>,
    io_result: Option<Box<dyn Any + Send>>,
    /// The event source this task waits on (a server), if any.
    source: Option<u64>,
    /// Runs when the task is cancelled while waiting (a server stops accepting).
    on_cancel: Option<Box<dyn FnOnce()>>,
    /// The Atom whose update is running in this task (poisoned if the task panics).
    updating: *mut u8,
    /// Something it serves happened while it wasn't waiting (a server's event or one of its
    /// handler tasks ended): its next [`Source::wait`] returns at once.
    notified: bool,
}

impl Task {
    fn new(scope: *mut Scope) -> Task {
        Task {
            sp: ptr::null_mut(),
            stack: None,
            st: St::Ready,
            wait: Wait::None,
            home: NO_HOME,
            scope,
            body: None,
            result: Vec::new(),
            result_ti: ptr::null(),
            result_set: false,
            cancel: AtomicBool::new(false),
            waiters: Vec::new(),
            failure: None,
            owned: Vec::new(),
            io_result: None,
            source: None,
            on_cancel: None,
            updating: ptr::null_mut(),
            notified: false,
        }
    }

    fn finished(&self) -> bool {
        matches!(self.st, St::Done | St::Failed | St::Cancelled)
    }

    fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }
}

pub struct Scope {
    owner: *mut Task,
    children: Vec<*mut Task>,
    unfinished: u32,
    failure: Option<Box<PanicRecord>>,
}

/// Scheduler state. Only touched with [`LOCK`] held.
struct Sched {
    /// Ready tasks no worker has picked yet (with one worker: every ready task).
    fresh: VecDeque<*mut Task>,
    /// `(deadline, seq)`, earliest first (as `Reverse`).
    timers: BinaryHeap<std::cmp::Reverse<(i64, u64)>>,
    timer_seq: u64,
    /// The task waiting for each pending timer (entries leave when the task stops).
    timer_tasks: HashMap<u64, usize>,
    /// Event sources (servers) by id, with the task that waits on each.
    sources: HashMap<u64, usize>,
    source_seq: u64,
    /// Finished coroutines whose stacks can be reused.
    dead: Vec<*mut Task>,
    pool: Vec<Stack>,
    /// Coroutines started and not finished.
    live: usize,
    pending_io: usize,
    rng: Rng,
    /// Monotonic start for real-time timers.
    epoch: Instant,
    /// Workers running a task right now (the root's own code not counted).
    busy: usize,
    /// The extra worker threads are running.
    started: bool,
}

/// What a worker's scheduler keeps (lock held, or the worker's own thread).
struct WorkerIn {
    /// The task running on this worker (the root on worker 0 when it runs its own code).
    cur: *mut Task,
    /// The scheduler's saved context: worker 0's is the root's stack in [`block`].
    sched_sp: *mut u8,
    /// Ready tasks that run on this worker.
    ready: VecDeque<*mut Task>,
}

struct Worker {
    idle: AtomicBool,
    /// Bumped to wake the worker (a futex word).
    word: AtomicU32,
    inner: UnsafeCell<WorkerIn>,
}

unsafe impl Sync for Worker {}
unsafe impl Send for Worker {}

struct Global {
    sched: UnsafeCell<Sched>,
    workers: Box<[Worker]>,
    root: *mut Task,
    /// Deterministic (seeded, random-pick) scheduling with a virtual clock: `glass test`.
    test: bool,
}

unsafe impl Sync for Global {}
unsafe impl Send for Global {}

static GLOBAL: OnceLock<Global> = OnceLock::new();

thread_local! {
    /// This thread's worker index (`usize::MAX`: not a worker).
    static ME: Cell<usize> = const { Cell::new(usize::MAX) };
}

// ---------------------------------------------------------------------------------------
// The lock and waiting

/// A lock that may be released by a different coroutine than the one that took it (on the
/// same thread): a futex word, 0 free, 1 held, 2 held with waiters.
struct RawLock {
    state: AtomicU32,
}

impl RawLock {
    const fn new() -> RawLock {
        RawLock { state: AtomicU32::new(0) }
    }

    #[inline]
    fn lock(&self) {
        if self.state.compare_exchange(0, 1, Ordering::Acquire, Ordering::Relaxed).is_err() {
            self.lock_slow();
        }
    }

    #[cold]
    fn lock_slow(&self) {
        for _ in 0..200 {
            if self.state.load(Ordering::Relaxed) == 0 && self.state.compare_exchange(0, 1, Ordering::Acquire, Ordering::Relaxed).is_ok() {
                return;
            }
            std::hint::spin_loop();
        }
        while self.state.swap(2, Ordering::Acquire) != 0 {
            futex_wait(&self.state, 2, None);
        }
    }

    #[inline]
    fn unlock(&self) {
        if self.state.swap(0, Ordering::Release) == 2 {
            futex_wake(&self.state, 1);
        }
    }
}

#[cfg(target_os = "linux")]
fn futex_wait(w: &AtomicU32, val: u32, timeout: Option<Duration>) {
    let ts;
    let tp = match timeout {
        Some(d) => {
            ts = libc::timespec { tv_sec: d.as_secs().min(1 << 30) as libc::time_t, tv_nsec: d.subsec_nanos() as libc::c_long };
            &ts as *const libc::timespec
        }
        None => ptr::null(),
    };
    unsafe {
        libc::syscall(libc::SYS_futex, w as *const AtomicU32, libc::FUTEX_WAIT | libc::FUTEX_PRIVATE_FLAG, val, tp);
    }
}

#[cfg(target_os = "linux")]
fn futex_wake(w: &AtomicU32, n: i32) {
    unsafe {
        libc::syscall(libc::SYS_futex, w as *const AtomicU32, libc::FUTEX_WAKE | libc::FUTEX_PRIVATE_FLAG, n);
    }
}

#[cfg(not(target_os = "linux"))]
fn futex_wait(w: &AtomicU32, val: u32, timeout: Option<Duration>) {
    let end = timeout.map(|d| Instant::now() + d);
    while w.load(Ordering::SeqCst) == val && end.is_none_or(|e| Instant::now() < e) {
        std::thread::sleep(Duration::from_micros(200));
    }
}

#[cfg(not(target_os = "linux"))]
fn futex_wake(_w: &AtomicU32, _n: i32) {}

static LOCK: RawLock = RawLock::new();

#[inline]
fn lock() {
    LOCK.lock()
}

#[inline]
fn unlock() {
    LOCK.unlock()
}

/// What other threads tell the workers.
enum Ev {
    /// A helper-thread call of this task returned.
    Io(usize, Box<dyn Any + Send>),
    /// Event source `id` has something (a request, a connection, an end).
    Wake(u64),
}

static EVENTS: Mutex<VecDeque<Ev>> = Mutex::new(VecDeque::new());

/// A blocking call run on a helper thread.
type Job = Box<dyn FnOnce() + Send>;

/// Jobs for the helper threads.
struct Helpers {
    q: Mutex<(VecDeque<Job>, usize, usize)>,
    cv: std::sync::Condvar,
}

static HELPERS: Helpers = Helpers { q: Mutex::new((VecDeque::new(), 0, 0)), cv: std::sync::Condvar::new() };
const MAX_HELPERS: usize = 256;
/// Under `glass test`, how long to wait for a call or server event before a due timer
/// fires instead (the clock is virtual).
const VIRTUAL_CALL_WAIT: Duration = Duration::from_millis(50);

/// Called from any thread (no scheduler lock needed).
fn send(e: Ev) {
    EVENTS.lock().unwrap_or_else(|e| e.into_inner()).push_back(e);
    wake_any();
}

fn submit(job: Job) {
    let mut g = HELPERS.q.lock().unwrap_or_else(|e| e.into_inner());
    g.0.push_back(job);
    // (queue, idle threads, threads). More queued jobs than idle threads to take them:
    // start another, or a job could wait behind one that blocks until it runs (a read whose
    // data the queued write sends), as the VM's pool does.
    if g.0.len() > g.1 && g.2 < MAX_HELPERS {
        g.2 += 1;
        let spawned = std::thread::Builder::new().name("glass-io".into()).stack_size(1 << 20).spawn(helper_loop);
        if spawned.is_err() {
            g.2 -= 1;
        }
    }
    drop(g);
    HELPERS.cv.notify_one();
}

fn helper_loop() {
    loop {
        let job = {
            let mut g = HELPERS.q.lock().unwrap_or_else(|e| e.into_inner());
            loop {
                if let Some(j) = g.0.pop_front() {
                    break j;
                }
                g.1 += 1;
                g = HELPERS.cv.wait(g).unwrap_or_else(|e| e.into_inner());
                g.1 -= 1;
            }
        };
        job();
    }
}

// ---------------------------------------------------------------------------------------
// Setup and access

/// How many workers `glass run` uses: one per core (`GLASS_RT_THREADS` overrides it).
fn worker_count() -> usize {
    if let Some(n) = std::env::var("GLASS_RT_THREADS").ok().and_then(|v| v.parse::<usize>().ok()) {
        return n.clamp(1, 1024);
    }
    std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1)
}

/// Sets up the scheduler. `test`: one worker, deterministic scheduling seeded with `seed`.
pub fn init(test: bool, seed: u64) {
    let n = if test || !coro::SUPPORTED { 1 } else { worker_count() };
    let root = Box::into_raw(Box::new(Task::new(ptr::null_mut())));
    unsafe {
        (*root).st = St::Running;
        (*root).home = 0;
    }
    let workers: Box<[Worker]> = (0..n)
        .map(|i| Worker {
            idle: AtomicBool::new(false),
            word: AtomicU32::new(0),
            inner: UnsafeCell::new(WorkerIn { cur: if i == 0 { root } else { ptr::null_mut() }, sched_sp: ptr::null_mut(), ready: VecDeque::new() }),
        })
        .collect();
    let sched = Sched {
        fresh: VecDeque::new(),
        timers: BinaryHeap::new(),
        timer_seq: 0,
        timer_tasks: HashMap::new(),
        sources: HashMap::new(),
        source_seq: 0,
        dead: Vec::new(),
        pool: Vec::new(),
        live: 0,
        pending_io: 0,
        rng: Rng::from_seed(seed ^ 0x5eed_7a5c),
        epoch: Instant::now(),
        busy: 0,
        started: false,
    };
    let _ = GLOBAL.set(Global { sched: UnsafeCell::new(sched), workers, root, test });
}

/// Makes the calling thread worker 0, whose stack is the root task (the Glass thread).
pub fn enter_main() {
    ME.with(|m| m.set(0));
}

#[inline]
fn global() -> Option<&'static Global> {
    GLOBAL.get()
}

#[inline]
fn g() -> &'static Global {
    GLOBAL.get().expect("the scheduler is set up at start")
}

/// The scheduler state (lock held).
#[allow(clippy::mut_from_ref)]
#[inline]
unsafe fn s() -> &'static mut Sched {
    &mut *g().sched.get()
}

#[inline]
fn me_idx() -> usize {
    ME.with(|m| m.get())
}

/// A worker's state (lock held, or its own thread).
#[allow(clippy::mut_from_ref)]
#[inline]
unsafe fn wk(i: usize) -> &'static mut WorkerIn {
    &mut *g().workers[i].inner.get()
}

/// The task running on this thread (null on threads that aren't workers).
#[inline]
unsafe fn cur() -> *mut Task {
    let i = me_idx();
    if i == usize::MAX || global().is_none() {
        return ptr::null_mut();
    }
    wk(i).cur
}

#[inline]
fn root() -> *mut Task {
    g().root
}

/// Frees the scheduler's buffers and pooled stacks (before the leak count at exit).
pub fn trim() {
    if global().is_none() {
        return;
    }
    lock();
    unsafe {
        reap();
        let sc = s();
        sc.pool = Vec::new();
        sc.fresh = VecDeque::new();
        sc.timers = BinaryHeap::new();
        sc.timer_tasks = HashMap::new();
        sc.sources = HashMap::new();
        sc.dead = Vec::new();
        (*root()).owned = Vec::new();
        (*root()).waiters = Vec::new();
        for i in 0..g().workers.len() {
            wk(i).ready = VecDeque::new();
        }
    }
    unlock();
}

/// Re-seeds the test scheduler (each test starts from its own seed, as on the VM).
pub fn reseed(seed: u64) {
    if global().is_none() {
        return;
    }
    lock();
    unsafe {
        s().rng = Rng::from_seed(seed);
    }
    unlock();
}

/// Whether the running code is a task other than the root.
pub fn in_task() -> bool {
    unsafe {
        let c = cur();
        !c.is_null() && c != root()
    }
}

/// Whether any task other than the root exists (lock held).
unsafe fn others() -> bool {
    s().live > 0
}

/// The stack bounds of the running task, if it is a coroutine (for the overflow handler).
pub fn current_stack() -> Option<(usize, usize)> {
    unsafe {
        let c = cur();
        if c.is_null() || c == root() {
            return None;
        }
        (*c).stack.as_ref().map(|st| st.bounds())
    }
}

/// The time timers use (lock held).
unsafe fn now_ms() -> i64 {
    if g().test {
        crate::state::state().clock.unix_ms()
    } else {
        s().epoch.elapsed().as_millis() as i64
    }
}

// ---------------------------------------------------------------------------------------
// Switching (all with the lock held)

unsafe extern "C" fn task_entry(arg: *mut u8) -> ! {
    // The scheduler that switched here holds the lock.
    let t = arg as *mut Task;
    unlock();
    if let Some(body) = (*t).body.take() {
        body(t);
    }
    lock();
    finish(t, St::Done);
    leave()
}

/// Leaves the current (finished) coroutine for good, to its worker's scheduler.
unsafe fn leave() -> ! {
    let mut dummy: *mut u8 = ptr::null_mut();
    coro::switch(&mut dummy, wk(me_idx()).sched_sp);
    unreachable!("a finished task was resumed")
}

/// Runs other tasks until the current one is ready again.
unsafe fn block() {
    let i = me_idx();
    let me = wk(i).cur;
    if me != root() {
        coro::switch(&mut (*me).sp, wk(i).sched_sp);
        return;
    }
    // The root's stack is worker 0's scheduler.
    loop {
        reap();
        if (*me).st == St::Running {
            return;
        }
        poll_events();
        match pick(0) {
            Some(t) if t == me => {
                (*me).st = St::Running;
                (*me).wait = Wait::None;
                return;
            }
            Some(t) => run_task(0, t),
            None => idle(0),
        }
    }
}

/// Switches worker `i`'s scheduler to `t` until `t` blocks or ends.
unsafe fn run_task(i: usize, t: *mut Task) {
    (*t).st = St::Running;
    (*t).wait = Wait::None;
    if (*t).home == NO_HOME {
        (*t).home = i;
    }
    let w = wk(i);
    let prev = w.cur;
    w.cur = t;
    s().busy += 1;
    coro::switch(&mut w.sched_sp, (*t).sp);
    s().busy -= 1;
    wk(i).cur = prev;
}

/// The loop of worker threads 1, 2, ...
fn worker_main(i: usize) {
    ME.with(|m| m.set(i));
    lock();
    unsafe {
        loop {
            reap();
            poll_events();
            match pick(i) {
                Some(t) => run_task(i, t),
                None => idle(i),
            }
        }
    }
}

/// Starts the other workers and makes counts atomic (before a task can run on them).
unsafe fn go_parallel() {
    if g().workers.len() < 2 {
        return;
    }
    crate::glass_rt_mt.store(1, Ordering::SeqCst);
    let sc = s();
    if sc.started {
        return;
    }
    sc.started = true;
    // The blocks a worker thread keeps for its lifetime aren't the program's (GLASS_RT_LEAKS).
    let before = crate::alloc::live_blocks();
    let ready = std::sync::Arc::new(AtomicUsize::new(0));
    let mut started = 0;
    for i in 1..g().workers.len() {
        let r = ready.clone();
        let spawned = std::thread::Builder::new().name(format!("glass-worker-{i}")).stack_size(1 << 20).spawn(move || {
            crate::alloc::warm_up();
            r.fetch_add(1, Ordering::SeqCst);
            drop(r);
            worker_main(i)
        });
        match spawned {
            Ok(_) => started += 1,
            Err(_) => break,
        }
    }
    while ready.load(Ordering::SeqCst) < started || std::sync::Arc::strong_count(&ready) > 1 {
        std::thread::yield_now();
    }
    drop(ready);
    crate::alloc::exclude(crate::alloc::live_blocks() - before);
}

/// Back to plain counts once only the root is left (called by the root, lock held).
unsafe fn maybe_serial() {
    if s().live == 0 && cur() == root() {
        crate::glass_rt_mt.store(0, Ordering::SeqCst);
    }
}

/// The next ready task for worker `i` (with one worker: FIFO, or seeded random under
/// `glass test`).
unsafe fn pick(i: usize) -> Option<*mut Task> {
    let sc = s();
    if g().workers.len() == 1 {
        loop {
            if sc.fresh.is_empty() {
                return None;
            }
            let t = if g().test {
                let k = sc.rng.below(sc.fresh.len() as u64) as usize;
                sc.fresh.remove(k)?
            } else {
                sc.fresh.pop_front()?
            };
            if (*t).st == St::Ready {
                return Some(t);
            }
        }
    }
    loop {
        let t = match wk(i).ready.pop_front() {
            Some(t) => t,
            None => sc.fresh.pop_front()?,
        };
        if (*t).st == St::Ready {
            return Some(t);
        }
    }
}

unsafe fn make_ready(t: *mut Task) {
    if matches!((*t).st, St::Blocked | St::Io) {
        (*t).st = St::Ready;
        queue(t);
    }
}

/// Queues a ready task and wakes a worker for it.
unsafe fn queue(t: *mut Task) {
    let home = (*t).home;
    if g().workers.len() == 1 || home == NO_HOME {
        s().fresh.push_back(t);
        wake_any();
    } else {
        wk(home).ready.push_back(t);
        wake(home);
    }
}

fn wake(i: usize) {
    let w = &g().workers[i];
    if w.idle.load(Ordering::SeqCst) {
        w.word.fetch_add(1, Ordering::SeqCst);
        futex_wake(&w.word, 1);
    }
}

/// Wakes one idle worker, if any.
fn wake_any() {
    let Some(gl) = global() else { return };
    for w in gl.workers.iter() {
        if w.idle.load(Ordering::SeqCst) {
            w.word.fetch_add(1, Ordering::SeqCst);
            futex_wake(&w.word, 1);
            return;
        }
    }
}

/// Frees the stacks of finished coroutines (never one still running: a finishing task
/// holds the lock until it has switched away).
unsafe fn reap() {
    let sc = s();
    while let Some(t) = sc.dead.pop() {
        if let Some(st) = (*t).stack.take() {
            if sc.pool.len() < 16 && st.size == coro::STACK_SIZE + coro::GUARD {
                st.discard();
                sc.pool.push(st);
            }
        }
    }
}

/// Takes the events other threads sent.
unsafe fn poll_events() {
    let sc = s();
    if sc.pending_io == 0 && sc.sources.is_empty() {
        return;
    }
    let events: Vec<Ev> = EVENTS.lock().unwrap_or_else(|e| e.into_inner()).drain(..).collect();
    for e in events {
        match e {
            Ev::Io(t, v) => {
                let t = t as *mut Task;
                sc.pending_io -= 1;
                (*t).io_result = Some(v);
                if (*t).cancelled() {
                    // An orphaned call returned: its task stops now.
                    finish(t, St::Cancelled);
                } else {
                    make_ready(t);
                }
            }
            Ev::Wake(id) => {
                if let Some(&t) = sc.sources.get(&id) {
                    let t = t as *mut Task;
                    if (*t).wait == Wait::Source {
                        make_ready(t);
                    } else {
                        (*t).notified = true;
                    }
                }
            }
        }
    }
}

/// Whether worker `i` has something to do (lock held).
unsafe fn has_work(i: usize) -> bool {
    let sc = s();
    !sc.fresh.is_empty()
        || !wk(i).ready.is_empty()
        || ((sc.pending_io > 0 || !sc.sources.is_empty()) && !EVENTS.lock().unwrap_or_else(|e| e.into_inner()).is_empty())
}

/// Nothing is ready on worker `i`: wait for a task, a timer, a helper-thread call or an
/// event source.
unsafe fn idle(i: usize) {
    let sc = s();
    if i == 0
        && sc.pending_io == 0
        && sc.timers.is_empty()
        && sc.sources.is_empty()
        && sc.busy == 0
        && sc.fresh.is_empty()
        && (0..g().workers.len()).all(|k| wk(k).ready.is_empty())
    {
        crate::panic::internal("every task is waiting for another (a deadlock in the scheduler)");
    }
    if g().test && sc.pending_io == 0 && sc.sources.is_empty() {
        // Virtual time: jump to the next deadline.
        if let Some(std::cmp::Reverse((at, _))) = sc.timers.peek().copied() {
            let now = now_ms();
            if at > now {
                crate::state::state().clock.advance(at - now);
            }
        }
    } else {
        // Under `glass test` the clock is virtual: wait a little for the call or event, then
        // let the clock jump to the timer (below), as the VM does.
        let test = g().test;
        let timeout = sc.timers.peek().map(|std::cmp::Reverse((at, _))| {
            let left = (*at - now_ms()).max(0) as u64;
            if test && left > 0 { VIRTUAL_CALL_WAIT } else { Duration::from_millis(left) }
        });
        if timeout != Some(Duration::ZERO) {
            let w = &g().workers[i];
            w.idle.store(true, Ordering::SeqCst);
            let seen = w.word.load(Ordering::SeqCst);
            if !has_work(i) {
                unlock();
                futex_wait(&w.word, seen, timeout);
                lock();
            }
            w.idle.store(false, Ordering::SeqCst);
        }
        poll_events();
        if test && !has_work(i) {
            if let Some(std::cmp::Reverse((at, _))) = s().timers.peek().copied() {
                let now = now_ms();
                if at > now {
                    crate::state::state().clock.advance(at - now);
                }
            }
        }
    }
    let sc = s();
    let now = now_ms();
    while let Some(std::cmp::Reverse((at, seq))) = sc.timers.peek().copied() {
        if at > now {
            break;
        }
        sc.timers.pop();
        if let Some(t) = sc.timer_tasks.remove(&seq) {
            let t = t as *mut Task;
            if (*t).st == St::Blocked && (*t).wait == Wait::Timer(seq) {
                make_ready(t);
            }
        }
    }
}

/// A task ended (`Done`, `Failed` or `Cancelled`): wake whoever waits for it.
unsafe fn finish(t: *mut Task, st: St) {
    if (*t).finished() {
        return;
    }
    (*t).st = st;
    // Forget what it waited on, so nothing points at it once it is freed.
    match (*t).wait {
        Wait::Timer(seq) => {
            s().timer_tasks.remove(&seq);
        }
        Wait::Join(x) => (*x).waiters.retain(|w| *w != t),
        _ => {}
    }
    if let Some(id) = (*t).source.take() {
        s().sources.remove(&id);
    }
    if (*t).stack.is_some() {
        s().live -= 1;
        s().dead.push(t);
    }
    for w in std::mem::take(&mut (*t).waiters) {
        if (*w).wait == Wait::Join(t) {
            make_ready(w);
        }
    }
    let sc = (*t).scope;
    if !sc.is_null() {
        (*sc).unfinished -= 1;
        let owner = (*sc).owner;
        if ((*sc).unfinished == 0 && (*owner).wait == Wait::Scope(sc)) || (*owner).wait == Wait::Source {
            make_ready(owner);
        } else if (*owner).source.is_some() {
            (*owner).notified = true;
        }
    }
}

/// Cancels `t` and everything below it.
unsafe fn cancel_task(t: *mut Task) {
    if (*t).finished() || (*t).cancelled() {
        return;
    }
    (*t).cancel.store(true, Ordering::Relaxed);
    for sc in (*t).owned.clone() {
        cancel_scope(sc);
    }
    if let Some(f) = (*t).on_cancel.take() {
        f();
    }
    match (*t).st {
        St::Ready | St::Blocked => finish(t, St::Cancelled),
        // A helper-thread call can't be interrupted: the task stops when it returns.
        St::Io => {}
        // The running task stops at its next effect or join.
        _ => {}
    }
}

unsafe fn cancel_scope(sc: *mut Scope) {
    for c in (*sc).children.clone() {
        cancel_task(c);
    }
}

/// Stops the current task because it was cancelled (lock held).
unsafe fn stop_cancelled() -> ! {
    let me = cur();
    for sc in (*me).owned.clone() {
        cancel_scope(sc);
    }
    finish(me, St::Cancelled);
    leave()
}

/// Whether the current task must stop.
unsafe fn must_stop(me: *mut Task) -> bool {
    me != root() && (*me).cancelled()
}

/// A cancellation point (effects and joins): a cancelled task stops here. Under `glass
/// test`, also a point where another ready task may run.
pub fn checkpoint() {
    unsafe {
        let me = cur();
        if me.is_null() {
            return;
        }
        if g().test {
            lock();
            if s().live == 0 {
                unlock();
                return;
            }
            if must_stop(me) {
                stop_cancelled();
            }
            if !s().fresh.is_empty() {
                (*me).st = St::Blocked;
                (*me).wait = Wait::None;
                make_ready(me);
                block();
                if must_stop(me) {
                    stop_cancelled();
                }
            }
            unlock();
        } else if must_stop(me) {
            lock();
            stop_cancelled();
        }
    }
}

/// The current task panicked: record it, cancel its siblings and descendants, and leave.
pub unsafe fn task_failed(rec: Box<PanicRecord>) -> ! {
    lock();
    let me = cur();
    if !(*me).updating.is_null() {
        crate::atom::poison((*me).updating);
    }
    for sc in (*me).owned.clone() {
        cancel_scope(sc);
    }
    let sc = (*me).scope;
    if !sc.is_null() {
        if (*sc).failure.is_none() {
            (*sc).failure = Some(rec.clone());
        }
        for c in (*sc).children.clone() {
            if c != me {
                cancel_task(c);
            }
        }
        // The owner may be joining a sibling (or serving): wake it so it re-raises.
        let owner = (*sc).owner;
        if matches!((*owner).wait, Wait::Join(_) | Wait::Source) {
            make_ready(owner);
        } else if (*owner).source.is_some() {
            (*owner).notified = true;
        }
    }
    (*me).failure = Some(rec);
    finish(me, St::Failed);
    leave()
}

/// Records the Atom whose update the current task runs (null: none).
pub fn set_updating(a: *mut u8) {
    unsafe {
        let me = cur();
        if !me.is_null() {
            (*me).updating = a;
        }
    }
}

// ---------------------------------------------------------------------------------------
// Scopes and tasks

#[no_mangle]
pub unsafe extern "C" fn glass_rt_scope_enter() -> *mut Scope {
    lock();
    let me = cur();
    let sc = Box::into_raw(Box::new(Scope { owner: me, children: Vec::new(), unfinished: 0, failure: None }));
    (*me).owned.push(sc);
    unlock();
    sc
}

/// Whether `sc` still has tasks running (other tasks change the count while this one blocks).
#[inline]
unsafe fn has_unfinished(sc: *const Scope) -> bool {
    ptr::read_volatile(ptr::addr_of!((*sc).unfinished)) > 0
}

/// The end of a scope (`cancel`: left early): waits for every task it started, then
/// re-raises the first panic among them.
#[no_mangle]
pub unsafe extern "C" fn glass_rt_scope_exit(sc: *mut Scope, cancel: bool) {
    lock();
    let me = cur();
    if cancel {
        cancel_scope(sc);
    }
    while has_unfinished(sc) {
        if must_stop(me) {
            stop_cancelled();
        }
        (*me).st = St::Blocked;
        (*me).wait = Wait::Scope(sc);
        block();
    }
    (*me).owned.retain(|x| *x != sc);
    let failure = (*sc).failure.take();
    free_scope(sc);
    maybe_serial();
    unlock();
    if let Some(f) = failure {
        crate::panic::raise(child_failure(*f));
    }
}

/// A task's panic, re-raised in the task that owns its scope (with the VM's note).
fn child_failure(mut f: PanicRecord) -> PanicRecord {
    const NOTE: &str = "the panic happened in a task; its scope cancelled the other tasks";
    if !f.notes.iter().any(|n| n == NOTE) {
        f.notes.push(NOTE.to_string());
    }
    f
}

/// Lock held.
unsafe fn free_scope(sc: *mut Scope) {
    // A child the owner cancelled while it was blocked finished just now, so its stack may
    // still be waiting in `dead`: free those stacks before the tasks (`reap` reads them).
    reap();
    for c in std::mem::take(&mut (*sc).children) {
        if !(*c).finished() {
            // Still running somewhere (can't happen after waiting): leak it.
            continue;
        }
        drop_task(c);
    }
    drop(Box::from_raw(sc));
}

/// Starts `body` as a task of `sc`.
pub unsafe fn spawn_fn(sc: *mut Scope, body: Box<dyn FnOnce(*mut Task)>, result_size: usize, result_ti: *const TypeInfo) -> *mut Task {
    spawn_sized(sc, body, result_size, result_ti, false)
}

/// [`spawn_fn`]; `big`: on a 256 MiB stack (a test body), so deep
/// recursion behaves as in `main`.
pub unsafe fn spawn_sized(
    sc: *mut Scope,
    body: Box<dyn FnOnce(*mut Task)>,
    result_size: usize,
    result_ti: *const TypeInfo,
    big: bool,
) -> *mut Task {
    let mut t = Box::new(Task::new(sc));
    t.result = vec![0u64; result_size.div_ceil(8).max(1)];
    t.result_ti = result_ti;
    let t = Box::into_raw(t);
    lock();
    (*sc).children.push(t);
    (*sc).unfinished += 1;
    if !coro::SUPPORTED {
        (*t).st = St::Running;
        unlock();
        body(t);
        lock();
        finish(t, St::Done);
        unlock();
        return t;
    }
    let pooled = if big { None } else { s().pool.pop() };
    let stack = match pooled {
        Some(st) => st,
        None => match Stack::new(if big { coro::BIG_STACK_SIZE } else { coro::STACK_SIZE }) {
            Some(st) => st,
            None => {
                unlock();
                crate::panic::internal("can't allocate a task stack")
            }
        },
    };
    (*t).sp = coro::init(stack.top(), task_entry, t.cast());
    (*t).stack = Some(stack);
    (*t).body = Some(body);
    s().live += 1;
    go_parallel();
    queue(t);
    if g().test {
        // As at a checkpoint: another ready task may run now.
        let me = cur();
        (*me).st = St::Blocked;
        (*me).wait = Wait::None;
        make_ready(me);
        block();
        if must_stop(me) {
            stop_cancelled();
        }
    }
    unlock();
    t
}

/// `spawn f()` in scope `sc`: `thunk(code, env, null, out)` calls the function value and
/// stores its result (`size` bytes, released with `ti`) in the task. The task owns the
/// function value.
#[no_mangle]
pub unsafe extern "C" fn glass_rt_spawn(
    sc: *mut Scope,
    thunk: crate::atom::ClosureThunk,
    code: *const u8,
    env: *mut u8,
    size: i64,
    ti: *const TypeInfo,
) -> *mut Task {
    let body = Box::new(move |t: *mut Task| {
        thunk(code, env, ptr::null(), (*t).result.as_mut_ptr().cast());
        (*t).result_set = true;
        release_env(env);
    });
    spawn_fn(sc, body, size.max(0) as usize, ti)
}

/// `xs.par_map(f, max_tasks)` (`xs` and `f` borrowed): `min(max_tasks, len)` worker tasks
/// (for `max_tasks: 0`, one per core, or 8 under `glass test` as on the VM) in an internal
/// scope take the next item, call `f` and store the result at the item's index. A panic in
/// `f` cancels the other workers and is re-raised here.
#[no_mangle]
pub unsafe extern "C" fn glass_rt_par_map(
    xs: *mut crate::list::ListObj,
    thunk: crate::atom::ClosureThunk,
    code: *const u8,
    env: *mut u8,
    in_size: i64,
    out_ti: *const TypeInfo,
    max_tasks: i64,
    site: *const crate::Site,
) -> *mut crate::list::ListObj {
    use crate::list;
    if max_tasks < 0 {
        let p = glass_runtime::Panic::invalid_arg(format!(
            "par_map(max_tasks: {max_tasks}): max_tasks must be 0 (one task per core) or more"
        ));
        crate::panic::panic_with(p.code, p.message, Vec::new(), site);
    }
    let n = (*xs).len as usize;
    if n == 0 {
        return list::empty();
    }
    let out_size = (*out_ti).size as usize;
    let out = list::alloc_list(n, out_size.max(1));
    let max = if max_tasks > 0 {
        max_tasks as usize
    } else if g().test || g().workers.len() < 2 {
        8
    } else {
        g().workers.len()
    };
    let next = std::sync::Arc::new(AtomicUsize::new(0));
    let sc = glass_rt_scope_enter();
    let (src, dst) = (list::data(xs) as usize, list::data(out) as usize);
    let in_size = in_size as usize;
    for _ in 0..max.min(n) {
        let next = next.clone();
        let body = Box::new(move |_t: *mut Task| loop {
            let i = next.fetch_add(1, Ordering::Relaxed);
            if i >= n {
                break;
            }
            let arg: *const u8 = (src as *const u8).add(i * in_size);
            thunk(code, env, &arg, (dst as *mut u8).add(i * out_size));
            checkpoint();
        });
        spawn_fn(sc, body, 0, ptr::null());
    }
    glass_rt_scope_exit(sc, false);
    (*out).len = n as i64;
    out
}

/// Releases a function value's capture block.
pub unsafe fn release_env(env: *mut u8) {
    if env.is_null() {
        return;
    }
    if crate::rc_dec(env as *mut i64) {
        let d = *(env.add(8) as *const unsafe extern "C" fn(*mut u8));
        d(env);
    }
}

/// `t.join()`: waits for `t` and copies its result (duplicated) to `out`. A panic in the
/// task's scope is re-raised here.
#[no_mangle]
pub unsafe extern "C" fn glass_rt_join(t: *mut Task, out: *mut u8) {
    lock();
    let me = cur();
    loop {
        if must_stop(me) {
            stop_cancelled();
        }
        let sc = (*t).scope;
        if !sc.is_null() {
            if let Some(f) = &(*sc).failure {
                let f = (**f).clone();
                unlock();
                crate::panic::raise(child_failure(f));
            }
        }
        match (*t).st {
            St::Done => {
                let ti = (*t).result_ti;
                if !ti.is_null() && (*ti).size > 0 {
                    ptr::copy_nonoverlapping((*t).result.as_ptr() as *const u8, out, (*ti).size as usize);
                    (*ti).dup_at(out);
                }
                unlock();
                return;
            }
            St::Failed => {
                let f = (*t).failure.clone().expect("a failed task has its panic");
                unlock();
                crate::panic::raise(child_failure(*f));
            }
            St::Cancelled => {
                unlock();
                crate::panic::internal("joined a cancelled task")
            }
            _ => {
                (*t).waiters.push(me);
                (*me).st = St::Blocked;
                (*me).wait = Wait::Join(t);
                block();
            }
        }
    }
}

/// A queue another thread fills, waking the task that waits on it (a server's requests).
pub struct Source<T> {
    id: u64,
    q: std::sync::Arc<Mutex<VecDeque<T>>>,
}

/// The sending side of a [`Source`]: `Send`.
pub struct SourceTx<T> {
    id: u64,
    q: std::sync::Arc<Mutex<VecDeque<T>>>,
}

impl<T> Clone for SourceTx<T> {
    fn clone(&self) -> Self {
        SourceTx { id: self.id, q: self.q.clone() }
    }
}

impl<T: Send> SourceTx<T> {
    pub fn push(&self, item: T) {
        self.q.lock().unwrap_or_else(|e| e.into_inner()).push_back(item);
        send(Ev::Wake(self.id));
    }
}

impl<T> Source<T> {
    /// A source the current task waits on.
    pub fn new() -> (Source<T>, SourceTx<T>) {
        lock();
        unsafe {
            let sc = s();
            sc.source_seq += 1;
            let id = sc.source_seq;
            let me = cur();
            sc.sources.insert(id, me as usize);
            (*me).source = Some(id);
            unlock();
            let q = std::sync::Arc::new(Mutex::new(VecDeque::new()));
            (Source { id, q: q.clone() }, SourceTx { id, q })
        }
    }

    pub fn drain(&self) -> Vec<T> {
        self.q.lock().unwrap_or_else(|e| e.into_inner()).drain(..).collect()
    }

    /// The queue itself, for an `on_cancel` that empties it.
    pub fn queue(&self) -> std::sync::Arc<Mutex<VecDeque<T>>> {
        self.q.clone()
    }

    /// Waits until the source has items or a task of a scope the current task owns ends.
    /// `on_cancel` runs if the waiting task is cancelled meanwhile.
    pub fn wait(&self, on_cancel: Box<dyn FnOnce()>) {
        unsafe {
            lock();
            let me = cur();
            if std::mem::take(&mut (*me).notified) || !self.q.lock().unwrap_or_else(|e| e.into_inner()).is_empty() {
                unlock();
                return;
            }
            // Cancelled while it was running (on another worker): nothing would wake it.
            if must_stop(me) {
                on_cancel();
                stop_cancelled();
            }
            (*me).on_cancel = Some(on_cancel);
            (*me).st = St::Blocked;
            (*me).wait = Wait::Source;
            block();
            (*me).wait = Wait::None;
            (*me).on_cancel = None;
            if must_stop(me) {
                stop_cancelled();
            }
            unlock();
        }
    }
}

impl<T> Drop for Source<T> {
    fn drop(&mut self) {
        if global().is_none() {
            return;
        }
        lock();
        unsafe {
            if let Some(t) = s().sources.remove(&self.id) {
                (*(t as *mut Task)).source = None;
            }
        }
        unlock();
    }
}

/// How a task ended.
pub enum Outcome {
    /// Its result (type `ti`) is at the pointer, owned by the task.
    Done(*mut u8),
    Failed,
    Cancelled,
}

/// The tasks of `sc` that have ended, taken out of the scope: release each with
/// [`free_task`] after reading its [`outcome`].
pub unsafe fn take_finished(sc: *mut Scope) -> Vec<*mut Task> {
    lock();
    let mut out = Vec::new();
    (*sc).children.retain(|c| {
        if (**c).finished() {
            out.push(*c);
            false
        } else {
            true
        }
    });
    unlock();
    out
}

/// How an ended task (from [`take_finished`]) ended.
pub unsafe fn outcome(t: *mut Task) -> Outcome {
    match (*t).st {
        St::Done => Outcome::Done((*t).result.as_mut_ptr().cast()),
        St::Failed => Outcome::Failed,
        _ => Outcome::Cancelled,
    }
}

/// Whether a task of `sc` panicked.
pub unsafe fn scope_failed(sc: *mut Scope) -> bool {
    lock();
    let f = (*sc).failure.is_some();
    unlock();
    f
}

/// Where a task stores its result.
pub unsafe fn result_ptr(t: *mut Task) -> *mut u8 {
    (*t).result.as_mut_ptr().cast()
}

/// The task's result is stored (released with the task).
pub unsafe fn set_result(t: *mut Task) {
    (*t).result_set = true;
}

/// Frees an ended task (from [`take_finished`]) and its result.
pub unsafe fn free_task(t: *mut Task) {
    // It may have finished on another worker a moment ago, its stack still in `dead`.
    lock();
    reap();
    unlock();
    drop_task(t);
}

/// Frees an ended task that is no longer in `dead`, and its result.
unsafe fn drop_task(t: *mut Task) {
    if (*t).st == St::Done && (*t).result_set && !(*t).result_ti.is_null() {
        (*(*t).result_ti).drop_at((*t).result.as_mut_ptr().cast());
    }
    drop(Box::from_raw(t));
}

/// Runs `body` as a task and waits for it: `Err` with its panic if it panicked. Panics
/// inside don't end the process. (The property-test runner runs each case this way.)
pub fn run_catching(body: Box<dyn FnOnce()>) -> Result<(), Box<PanicRecord>> {
    unsafe {
        let sc = glass_rt_scope_enter();
        spawn_sized(sc, Box::new(move |_| body()), 0, ptr::null(), true);
        lock();
        let me = cur();
        while has_unfinished(sc) {
            (*me).st = St::Blocked;
            (*me).wait = Wait::Scope(sc);
            block();
        }
        (*me).owned.retain(|x| *x != sc);
        let f = (*sc).failure.take();
        free_scope(sc);
        maybe_serial();
        unlock();
        match f {
            Some(f) => Err(f),
            None => Ok(()),
        }
    }
}

// ---------------------------------------------------------------------------------------
// Blocking calls and timers

/// Runs a blocking call: inline when nothing else could run meanwhile (or under `glass
/// test`, so a seed replays exactly), else on a helper thread while other tasks run.
pub fn blocking<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> T {
    checkpoint();
    unsafe {
        let me = cur();
        if me.is_null() {
            return f();
        }
        lock();
        // Under `glass test` a call runs inline, unless the test holds a socket it bound:
        // then its tasks may be that server's clients (ADR-252).
        if (g().test && glass_runtime::net::bound_sockets() == 0) || !others() {
            unlock();
            return f();
        }
        let id = me as usize;
        s().pending_io += 1;
        submit(Box::new(move || {
            let v: Box<dyn Any + Send> = Box::new(f());
            send(Ev::Io(id, v));
        }));
        (*me).st = St::Io;
        (*me).wait = Wait::Io;
        block();
        if must_stop(me) {
            stop_cancelled();
        }
        let v = (*me).io_result.take().expect("a finished call has its result");
        unlock();
        *v.downcast::<T>().expect("the call's result type")
    }
}

/// `time.sleep(ms)`.
#[no_mangle]
pub extern "C" fn glass_rt_sleep(ms: i64) {
    checkpoint();
    let ms = ms.max(0);
    unsafe {
        let me = cur();
        if me.is_null() {
            crate::state::state().clock.sleep(ms);
            return;
        }
        lock();
        if !others() {
            unlock();
            crate::state::state().clock.sleep(ms);
            return;
        }
        let sc = s();
        sc.timer_seq += 1;
        let seq = sc.timer_seq;
        sc.timers.push(std::cmp::Reverse((now_ms() + ms, seq)));
        sc.timer_tasks.insert(seq, me as usize);
        (*me).st = St::Blocked;
        (*me).wait = Wait::Timer(seq);
        block();
        if must_stop(me) {
            stop_cancelled();
        }
        unlock();
    }
}
