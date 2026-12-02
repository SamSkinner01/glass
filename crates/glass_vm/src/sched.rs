//! Tasks and structured concurrency (§4.12): M:1 green threads on the VM thread, with
//! blocking calls on helper threads ([`crate::reactor`], ADR-211).
//!
//! Each task owns a register stack and a frame stack; the running task's are in `Vm::regs`
//! and `Vm::frames`, and a switch swaps them. Tasks switch only when one blocks (`join`, the
//! end of a `scope`, `time.sleep`, a blocking call, a server waiting for requests) or, under
//! the deterministic test scheduler, at every effect and spawn.
//!
//! * **Scopes** count their unfinished children, so ending a scope of 10,000 tasks is O(1)
//!   per wake-up. A task that panics cancels its siblings and its own descendants, and the
//!   scope's owner re-raises the panic at its next `join` or at the end of the scope.
//! * **Cancellation** is immediate for a task parked in the VM (its frames are dropped). A
//!   task whose blocking call is running on a helper thread can't be interrupted: the call
//!   becomes an *orphan*, counted in every enclosing scope, and those scopes don't end until
//!   it returns. So no work outlives its scope, even after an early exit.
//! * **Slots are reused.** When a scope ends, its tasks' slots and its own go on free lists
//!   (no `Task` value can outlive its scope, so no stale id can be used); a server frees each
//!   request's task as soon as it has replied. A long-running server doesn't grow.
//! * **Timers** are a binary heap of deadlines on the monotonic clock (virtual under `glass
//!   test`, where the clock jumps to the next deadline instead of waiting).
//! * **The FIFO scheduler** (`glass run`) runs ready tasks in the order they became ready. The
//!   **test scheduler** picks a random ready task with a generator seeded from the test seed;
//!   blocking calls then run inline (unless the test bound a server socket, ADR-252), and
//!   events are only taken when nothing else can run, so a schedule replays exactly (see
//!   [`crate::reactor`]).
//! * **`Atom.update`** is atomic because its function is pure: it can't sleep, do I/O or
//!   touch an Atom. If it opens a `scope` of its own, only the updating task and the tasks
//!   started during the update run until it ends; joining a task started before it panics.

use crate::reactor::Event;
use crate::report::{Failure, Fault, PanicReport};
use crate::value::{type_confusion, Value};
use crate::vm::{Exit, Frame, Ret, Vm};
use glass_runtime::random::Rng;
use rustc_hash::FxHashMap;
use std::cmp::Reverse;
use std::collections::{BinaryHeap, VecDeque};
use std::time::Duration;

/// Under a virtual clock, how long (real time) the scheduler waits for a blocking call
/// before letting a due sleeper run instead.
const VIRTUAL_CALL_WAIT: Duration = Duration::from_millis(50);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Wait {
    /// `task.join()` on this task.
    Join(u32),
    /// The end of this scope: every child finished and no orphaned call is running.
    Scope(u32),
    /// A native frame (a server) waiting for a child of this scope to finish or for an event
    /// from one of its sources.
    Native(u32),
    /// `time.sleep`: the timer with this sequence number.
    Timer(u64),
    /// A blocking call running on a helper thread.
    Io(u64),
}

pub(crate) enum TState {
    Running,
    Ready,
    Blocked(Wait),
    Done(Value),
    Failed(Box<PanicReport>),
    Cancelled,
    /// An unused slot.
    Free,
}

impl TState {
    pub(crate) fn finished(&self) -> bool {
        matches!(
            self,
            TState::Done(_) | TState::Failed(_) | TState::Cancelled | TState::Free
        )
    }
}

pub(crate) struct TaskRec {
    pub(crate) regs: Vec<Value>,
    pub(crate) frames: Vec<Frame>,
    pub(crate) native_input: Option<Value>,
    /// A fault to raise when the task resumes (a blocking call that failed).
    pub(crate) fault: Option<Fault>,
    pub(crate) state: TState,
    pub(crate) scope: Option<u32>,
    /// Scopes this task opened that haven't been freed.
    owned: Vec<u32>,
    /// When the task was started (a counter that only grows, unlike slot ids).
    born: u64,
}

impl TaskRec {
    pub(crate) fn new(scope: Option<u32>) -> TaskRec {
        TaskRec {
            regs: Vec::new(),
            frames: Vec::new(),
            native_input: None,
            fault: None,
            state: TState::Ready,
            scope,
            owned: Vec::new(),
            born: 0,
        }
    }

    fn free() -> TaskRec {
        let mut t = TaskRec::new(None);
        t.state = TState::Free;
        t
    }
}

#[derive(Default)]
pub(crate) struct ScopeRec {
    owner: u32,
    children: Vec<u32>,
    /// Children not finished yet.
    unfinished: u32,
    /// Blocking calls of cancelled tasks below this scope that are still running.
    orphans: u32,
    failure: Option<Box<PanicReport>>,
    /// Children in the order they finished, for a native owner that collects them one by
    /// one (a server); `None` for ordinary scopes.
    finished: Option<Vec<u32>>,
}

impl ScopeRec {
    fn settled(&self) -> bool {
        self.unfinished == 0 && self.orphans == 0
    }
}

/// A blocking call in flight on a helper thread.
struct OpRec {
    task: u32,
    /// The absolute register that receives the result.
    dst: u32,
    /// Set when the task was cancelled: the scopes that wait for the call to return.
    orphan: Option<Vec<u32>>,
}

pub(crate) struct Sched {
    pub cur: u32,
    tasks: Vec<TaskRec>,
    free_tasks: Vec<u32>,
    scopes: Vec<ScopeRec>,
    free_scopes: Vec<u32>,
    ready: VecDeque<u32>,
    /// (deadline in monotonic nanoseconds, sequence number, task); stale entries (a woken or
    /// cancelled sleeper) are skipped when they reach the top.
    timers: BinaryHeap<Reverse<(i64, u64, u32)>>,
    seq: u64,
    ops: FxHashMap<u64, OpRec>,
    next_op: u64,
    /// Tasks that haven't finished, the root included.
    live: usize,
    /// The task inside `Atom.update`, if any: only it and the tasks started since may run.
    pub atomic_holder: Option<u32>,
    /// The birth counter when the update began.
    atomic_start: u64,
    /// Tasks started so far.
    born: u64,
    seed: Option<u64>,
    rng: Option<Rng>,
}

impl Sched {
    pub fn new(seed: Option<u64>) -> Sched {
        let mut s = Sched {
            cur: 0,
            tasks: Vec::new(),
            free_tasks: Vec::new(),
            scopes: Vec::new(),
            free_scopes: Vec::new(),
            ready: VecDeque::new(),
            timers: BinaryHeap::new(),
            seq: 0,
            ops: FxHashMap::default(),
            next_op: 0,
            live: 1,
            atomic_holder: None,
            atomic_start: 0,
            born: 0,
            seed,
            rng: None,
        };
        s.reset();
        s
    }

    pub fn set_seed(&mut self, seed: Option<u64>) {
        self.seed = seed;
        self.reset();
    }

    /// One running root task, nothing else.
    pub fn reset(&mut self) {
        self.cur = 0;
        self.tasks.clear();
        let mut root = TaskRec::new(None);
        root.state = TState::Running;
        self.tasks.push(root);
        self.free_tasks.clear();
        self.scopes.clear();
        self.free_scopes.clear();
        self.ready.clear();
        self.timers.clear();
        self.seq = 0;
        self.ops.clear();
        self.live = 1;
        self.atomic_holder = None;
        self.born = 0;
        self.rng = self.seed.map(|s| Rng::from_seed(s ^ 0x5eed_5c4e_d11e_0000));
    }

    /// The deterministic test scheduler is on.
    pub fn deterministic(&self) -> bool {
        self.rng.is_some()
    }

    /// Tasks that haven't finished, the root included.
    pub fn live(&self) -> usize {
        self.live
    }

    /// Blocking calls in flight (orphans included).
    pub fn in_flight(&self) -> usize {
        self.ops.len()
    }

    /// Whether a task is waiting for a blocking call (not counting orphans).
    fn awaited_calls(&self) -> bool {
        self.ops.values().any(|r| r.orphan.is_none())
    }

    /// Whether to switch tasks at an effect: only under the test scheduler, and only when
    /// another task could run.
    pub fn should_yield(&self, atomic_depth: u32) -> bool {
        self.rng.is_some() && atomic_depth == 0 && !self.ready.is_empty()
    }

    /// Puts the current task back in the ready queue.
    pub fn yield_current(&mut self) {
        let c = self.cur;
        self.tasks[c as usize].state = TState::Ready;
        self.ready.push_back(c);
    }

    pub(crate) fn state(&self, t: u32) -> &TState {
        &self.tasks[t as usize].state
    }

    pub(crate) fn block(&mut self, w: Wait) {
        let c = self.cur as usize;
        self.tasks[c].state = TState::Blocked(w);
    }

    /// Opens a scope owned by the current task. `track`: remember finished children for a
    /// native owner ([`Sched::take_finished`]).
    pub fn open_scope(&mut self, track: bool) -> u32 {
        let rec = ScopeRec {
            owner: self.cur,
            finished: track.then(Vec::new),
            ..ScopeRec::default()
        };
        let s = match self.free_scopes.pop() {
            Some(s) => {
                self.scopes[s as usize] = rec;
                s
            }
            None => {
                self.scopes.push(rec);
                self.scopes.len() as u32 - 1
            }
        };
        let c = self.cur as usize;
        self.tasks[c].owned.push(s);
        s
    }

    /// The current task starts `Atom.update`.
    pub(crate) fn begin_atomic(&mut self) {
        self.atomic_holder = Some(self.cur);
        self.atomic_start = self.born;
    }

    /// Whether task `t` may run during the current `Atom.update`: the updating task, and
    /// tasks started since it began (only those ran meanwhile, so they all descend from it,
    /// and they are pure like the update function).
    fn may_run_atomic(&self, t: u32, holder: u32) -> bool {
        t == holder || self.tasks[t as usize].born > self.atomic_start
    }

    /// Adds a ready task to `scope`.
    fn add_task(&mut self, scope: u32, mut task: TaskRec) -> u32 {
        self.born += 1;
        task.born = self.born;
        let id = match self.free_tasks.pop() {
            Some(id) => {
                self.tasks[id as usize] = task;
                id
            }
            None => {
                self.tasks.push(task);
                self.tasks.len() as u32 - 1
            }
        };
        let s = &mut self.scopes[scope as usize];
        s.children.push(id);
        s.unfinished += 1;
        self.live += 1;
        self.ready.push_back(id);
        id
    }

    pub(crate) fn wake(&mut self, t: u32) {
        let task = &mut self.tasks[t as usize];
        if let TState::Blocked(_) = task.state {
            task.state = TState::Ready;
            self.ready.push_back(t);
        }
    }

    /// Wakes a native frame waiting for events (a server whose source got one).
    pub(crate) fn wake_native(&mut self, t: u32) {
        if matches!(
            self.tasks.get(t as usize).map(|x| &x.state),
            Some(TState::Blocked(Wait::Native(_)))
        ) {
            self.wake(t);
        }
    }

    /// Bookkeeping after task `t` reached Done, Failed or Cancelled: the scope's count, and
    /// waking its owner if it waits for this.
    fn on_finished(&mut self, t: u32) {
        self.live -= 1;
        let Some(s) = self.tasks[t as usize].scope else {
            return;
        };
        let sc = &mut self.scopes[s as usize];
        sc.unfinished -= 1;
        if let Some(f) = &mut sc.finished {
            f.push(t);
        }
        let (owner, settled) = (sc.owner, sc.settled());
        match self.tasks[owner as usize].state {
            TState::Blocked(Wait::Join(x)) if x == t => self.wake(owner),
            TState::Blocked(Wait::Scope(x)) if x == s && settled => self.wake(owner),
            TState::Blocked(Wait::Native(x)) if x == s => self.wake(owner),
            _ => {}
        }
    }

    /// The task `t`, which the VM just stopped running, finished with `state`.
    fn finish(&mut self, t: u32, state: TState) {
        let task = &mut self.tasks[t as usize];
        task.state = state;
        task.regs = Vec::new();
        task.frames = Vec::new();
        task.native_input = None;
        task.fault = None;
        self.on_finished(t);
    }

    /// Cancels these tasks and everything they started. A cancelled task's frames are
    /// dropped at once; a blocking call it was waiting for becomes an orphan.
    fn cancel_tree(&mut self, roots: Vec<u32>) {
        let mut work = roots;
        let mut done = Vec::new();
        while let Some(t) = work.pop() {
            let task = &mut self.tasks[t as usize];
            if task.state.finished() {
                continue;
            }
            let prev = std::mem::replace(&mut task.state, TState::Cancelled);
            // Dropping the frames drops native frames too: a server stops accepting.
            let frames = std::mem::take(&mut task.frames);
            task.regs = Vec::new();
            task.native_input = None;
            task.fault = None;
            let owned = task.owned.clone();
            drop(frames);
            if let TState::Blocked(Wait::Io(op)) = prev {
                let chain = self.scope_chain(t);
                for &s in &chain {
                    self.scopes[s as usize].orphans += 1;
                }
                if let Some(rec) = self.ops.get_mut(&op) {
                    rec.orphan = Some(chain);
                }
            }
            if self.atomic_holder == Some(t) {
                self.atomic_holder = None;
            }
            for s in owned {
                work.extend(self.scopes[s as usize].children.iter().copied());
            }
            done.push(t);
        }
        if done.is_empty() {
            return;
        }
        for &t in &done {
            self.on_finished(t);
        }
        let tasks = &self.tasks;
        self.ready
            .retain(|&t| matches!(tasks[t as usize].state, TState::Ready));
    }

    /// The scopes enclosing task `t`, innermost first.
    fn scope_chain(&self, mut t: u32) -> Vec<u32> {
        let mut chain = Vec::new();
        while let Some(s) = self.tasks[t as usize].scope {
            chain.push(s);
            t = self.scopes[s as usize].owner;
        }
        chain
    }

    /// Frees a settled scope, its tasks' slots, and (transitively) scopes those tasks
    /// abandoned when they failed or were cancelled.
    fn free_scope(&mut self, s: u32) {
        let owner = self.scopes[s as usize].owner;
        self.tasks[owner as usize].owned.retain(|&x| x != s);
        let mut work = vec![s];
        while let Some(s) = work.pop() {
            if !self.scopes[s as usize].settled() {
                // Can't happen while the enclosing scope is settled; leak rather than reuse.
                continue;
            }
            let rec = std::mem::take(&mut self.scopes[s as usize]);
            for c in rec.children {
                let task = std::mem::replace(&mut self.tasks[c as usize], TaskRec::free());
                work.extend(task.owned);
                self.free_tasks.push(c);
            }
            self.free_scopes.push(s);
        }
    }

    /// Frees the slot of a finished child of a tracked scope (a server's request task).
    pub(crate) fn release_child(&mut self, s: u32, t: u32) {
        let sc = &mut self.scopes[s as usize];
        if let Some(i) = sc.children.iter().position(|&c| c == t) {
            sc.children.swap_remove(i);
        }
        let task = std::mem::replace(&mut self.tasks[t as usize], TaskRec::free());
        for o in task.owned {
            self.free_scope(o);
        }
        self.free_tasks.push(t);
    }

    /// Children of a tracked scope that finished since the last call, in finishing order.
    pub(crate) fn take_finished(&mut self, s: u32) -> Vec<u32> {
        self.scopes[s as usize]
            .finished
            .as_mut()
            .map(std::mem::take)
            .unwrap_or_default()
    }

    /// Whether a task in scope `s` panicked.
    pub(crate) fn scope_failed(&self, s: u32) -> bool {
        self.scopes[s as usize].failure.is_some()
    }

    fn pick(&mut self) -> Option<u32> {
        if let Some(h) = self.atomic_holder {
            let cands: Vec<usize> = (0..self.ready.len())
                .filter(|&i| {
                    let t = self.ready[i];
                    matches!(self.tasks[t as usize].state, TState::Ready)
                        && self.may_run_atomic(t, h)
                })
                .collect();
            let k = match (&mut self.rng, cands.len()) {
                (_, 0) => return None,
                (Some(rng), n) if n > 1 => rng.below(n as u64) as usize,
                _ => 0,
            };
            return self.ready.remove(cands[k]);
        }
        loop {
            let t = match &mut self.rng {
                Some(rng) if self.ready.len() > 1 => {
                    let i = rng.below(self.ready.len() as u64) as usize;
                    self.ready.remove(i)?
                }
                _ => self.ready.pop_front()?,
            };
            if matches!(self.tasks[t as usize].state, TState::Ready) {
                return Some(t);
            }
        }
    }

    /// Parks the current task on a timer at `deadline` (monotonic nanoseconds).
    fn add_timer(&mut self, deadline: i64) {
        self.seq += 1;
        let (seq, cur) = (self.seq, self.cur);
        self.timers.push(Reverse((deadline, seq, cur)));
        self.tasks[cur as usize].state = TState::Blocked(Wait::Timer(seq));
    }

    fn timer_live(&self, seq: u64, t: u32) -> bool {
        matches!(self.tasks[t as usize].state, TState::Blocked(Wait::Timer(x)) if x == seq)
    }

    /// The earliest live deadline (dropping stale entries on the way).
    fn next_deadline(&mut self) -> Option<i64> {
        while let Some(&Reverse((d, seq, t))) = self.timers.peek() {
            if self.timer_live(seq, t) {
                return Some(d);
            }
            self.timers.pop();
        }
        None
    }

    /// Wakes every sleeper whose deadline is at or before `now`, in deadline order.
    fn fire_timers(&mut self, now: i64) {
        while let Some(&Reverse((d, seq, t))) = self.timers.peek() {
            if d > now {
                break;
            }
            self.timers.pop();
            if self.timer_live(seq, t) {
                self.wake(t);
            }
        }
    }

    /// Registers a blocking call of the current task, which blocks on it.
    pub(crate) fn start_op(&mut self, dst: u32) -> u64 {
        self.next_op += 1;
        let op = self.next_op;
        let cur = self.cur;
        self.ops.insert(
            op,
            OpRec {
                task: cur,
                dst,
                orphan: None,
            },
        );
        self.tasks[cur as usize].state = TState::Blocked(Wait::Io(op));
        op
    }

    /// A call returned. `Some((task, dst))` if its task is waiting for the result; `None`
    /// for an orphan (whose scopes may now end) or an unknown call.
    pub(crate) fn finish_op(&mut self, op: u64) -> Option<(u32, u32)> {
        let rec = self.ops.remove(&op)?;
        match rec.orphan {
            None => Some((rec.task, rec.dst)),
            Some(chain) => {
                for s in chain {
                    let sc = &mut self.scopes[s as usize];
                    sc.orphans -= 1;
                    if sc.settled() {
                        let owner = sc.owner;
                        match self.tasks[owner as usize].state {
                            TState::Blocked(Wait::Scope(x) | Wait::Native(x)) if x == s => {
                                self.wake(owner)
                            }
                            _ => {}
                        }
                    }
                }
                None
            }
        }
    }
}

impl Vm {
    /// Runs the current (root) task and every task it starts until the root returns.
    pub(crate) fn run_loop(&mut self) -> Result<Value, Failure> {
        loop {
            let exit = match self.pending_fault.take() {
                Some(f) => Exit::Fail(self.failure(f)),
                None => self.exec(),
            };
            match exit {
                Exit::Top(v) => return Ok(v),
                Exit::TaskDone(v) => self.finish_task(v),
                Exit::Switch => {}
                Exit::Fail(Failure::Exit(c)) => return Err(Failure::Exit(c)),
                Exit::Fail(Failure::Panic(r)) => {
                    if self.sched.cur == 0 || r.code == "T0004" {
                        return Err(Failure::Panic(r));
                    }
                    self.fail_task(r);
                }
            }
            self.next_task()?;
        }
    }

    fn clear_current(&mut self) {
        self.regs.clear();
        self.frames.clear();
        self.native_input = None;
        self.pending_fault = None;
        if self.sched.atomic_holder == Some(self.sched.cur) {
            self.sched.atomic_holder = None;
            self.atomic_depth = 0;
        }
    }

    fn finish_task(&mut self, v: Value) {
        self.clear_current();
        let t = self.sched.cur;
        self.sched.finish(t, TState::Done(v));
    }

    fn fail_task(&mut self, report: Box<PanicReport>) {
        self.clear_current();
        let t = self.sched.cur;
        // Everything this task started is cancelled.
        let owned: Vec<u32> = self.sched.tasks[t as usize]
            .owned
            .iter()
            .flat_map(|&s| self.sched.scopes[s as usize].children.iter().copied())
            .collect();
        self.sched.cancel_tree(owned);
        if let Some(s) = self.sched.tasks[t as usize].scope {
            self.sched.scopes[s as usize]
                .failure
                .get_or_insert_with(|| report.clone());
            let siblings: Vec<u32> = self.sched.scopes[s as usize]
                .children
                .iter()
                .copied()
                .filter(|&c| c != t)
                .collect();
            self.sched.cancel_tree(siblings);
        }
        self.sched.finish(t, TState::Failed(report));
    }

    fn switch_to(&mut self, t: u32) {
        let cur = self.sched.cur;
        if t != cur {
            let c = &mut self.sched.tasks[cur as usize];
            if c.state.finished() {
                c.regs = Vec::new();
                c.frames = Vec::new();
                self.regs.clear();
                self.frames.clear();
            } else {
                c.regs = std::mem::take(&mut self.regs);
                c.frames = std::mem::take(&mut self.frames);
                c.native_input = self.native_input.take();
                c.fault = self.pending_fault.take();
            }
            let n = &mut self.sched.tasks[t as usize];
            self.regs = std::mem::take(&mut n.regs);
            self.frames = std::mem::take(&mut n.frames);
            self.native_input = n.native_input.take();
            self.pending_fault = n.fault.take();
            self.sched.cur = t;
        }
        if self.sched.atomic_holder.is_none() {
            // The updating task finished or was cancelled mid-update.
            self.atomic_depth = 0;
        }
        self.sched.tasks[t as usize].state = TState::Running;
    }

    /// Picks the next task to run, waiting for timers, blocking calls and server events when
    /// nothing is ready.
    ///
    /// Under the FIFO scheduler, finished calls and events are taken at every switch. Under
    /// the test scheduler they're only taken when nothing else can run, one at a time, and
    /// timers (virtual) fire first, so the program's own progress never races with them.
    fn next_task(&mut self) -> Result<(), Failure> {
        let det = self.sched.deterministic();
        loop {
            if self.past_deadline() {
                return Err(Failure::Panic(self.timeout_report()));
            }
            if !det {
                self.drain_events();
            }
            if !self.sched.timers.is_empty() {
                let now = self.rt.clock.now().nanos;
                self.sched.fire_timers(now);
            }
            if let Some(t) = self.sched.pick() {
                self.switch_to(t);
                return Ok(());
            }
            if self.sched.atomic_holder.is_some() {
                let mut r = PanicReport::new(
                    "R0001",
                    "deadlock: a task inside Atom.update waits for something that can't finish",
                );
                r.notes.push(
                    "the function passed to update must not wait for tasks started outside it"
                        .into(),
                );
                return Err(Failure::Panic(Box::new(r)));
            }
            let virt = self.rt.clock.is_virtual();
            let calls = self.sched.in_flight() > 0;
            if virt && self.sched.awaited_calls() {
                // Blocking calls take no virtual time, so their results come before any timer
                // fires; but don't wait forever when a sleeper is due, since the call may be
                // waiting for it (a read whose data a sleeping task will write).
                let timeout = self.sched.next_deadline().map(|_| VIRTUAL_CALL_WAIT);
                if self.wait_event(self.bounded_wait(timeout)) {
                    continue;
                }
            }
            if let Some(d) = self.sched.next_deadline() {
                let now = self.rt.clock.now().nanos;
                if d > now {
                    let wait = (d - now) as u64;
                    if virt {
                        self.rt.clock.advance(wait.div_ceil(1_000_000) as i64);
                    } else if calls || self.io.has_sources() {
                        self.wait_event(self.bounded_wait(Some(Duration::from_nanos(wait))));
                    } else if let Some(d) = self.bounded_wait(Some(Duration::from_nanos(wait))) {
                        std::thread::sleep(d);
                    }
                }
                continue;
            }
            if calls || self.io.has_sources() {
                self.wait_event(self.bounded_wait(None));
                continue;
            }
            let mut r = PanicReport::new("R0001", "deadlock: every task is waiting for another");
            r.notes
                .push("a task joined a task that can never finish".into());
            return Err(Failure::Panic(Box::new(r)));
        }
    }

    /// Blocks the VM thread until a helper thread or a server sends an event (or `timeout`
    /// passes), then handles it. Returns whether an event came.
    fn wait_event(&mut self, timeout: Option<Duration>) -> bool {
        let ev = match timeout {
            None => self.io.recv(),
            Some(d) => self.io.recv_timeout(d),
        };
        match ev {
            Some(ev) => {
                self.handle_event(ev);
                true
            }
            None => false,
        }
    }

    /// Handles every event that has already arrived.
    fn drain_events(&mut self) {
        while let Some(ev) = self.io.try_recv() {
            self.handle_event(ev);
        }
    }

    pub(crate) fn handle_event(&mut self, ev: Event) {
        match ev {
            Event::Done { op, finish } => {
                let Some((t, dst)) = self.sched.finish_op(op) else {
                    return;
                };
                match finish() {
                    Ok(v) => {
                        if t == self.sched.cur {
                            self.regs[dst as usize] = v;
                        } else {
                            self.sched.tasks[t as usize].regs[dst as usize] = v;
                        }
                    }
                    Err(f) => {
                        if t == self.sched.cur {
                            self.pending_fault = Some(f);
                        } else {
                            self.sched.tasks[t as usize].fault = Some(f);
                        }
                    }
                }
                self.sched.wake(t);
            }
            Event::Source { src, item } => {
                if let Some(owner) = self.io.push_source_item(src, item) {
                    self.sched.wake_native(owner);
                }
            }
        }
    }

    /// `time.sleep(ms)`. Returns `true` if the task was parked (the caller must switch).
    pub(crate) fn sleep(&mut self, ms: i64) -> bool {
        if ms <= 0 {
            return false;
        }
        if self.atomic_depth > 0 || (self.sched.live() == 1 && !self.io.has_sources()) {
            // Nothing else could run meanwhile.
            self.rt.clock.sleep(ms);
            return false;
        }
        let deadline = self
            .rt
            .clock
            .now()
            .nanos
            .saturating_add(ms.saturating_mul(1_000_000));
        self.sched.add_timer(deadline);
        true
    }

    /// A task record that starts by calling the function value `callee` with `args`.
    fn call_task(&self, scope: u32, callee: &Value, args: Vec<Value>) -> TaskRec {
        let Value::Closure(c) = callee else {
            type_confusion("a function value", callee)
        };
        let proto = &self.prog.protos[c.func as usize];
        let mut task = TaskRec::new(Some(scope));
        task.regs = vec![Value::Uninit; proto.nregs as usize];
        let np = proto.nparams as usize;
        for (i, a) in args.into_iter().enumerate() {
            task.regs[i] = a;
        }
        for (j, cap) in c.captures.iter().enumerate() {
            task.regs[np + j] = cap.clone();
        }
        task.frames.push(Frame {
            proto: c.func,
            pc: 0,
            base: 0,
            ret: Ret::TaskEnd,
            native: None,
        });
        task
    }

    /// `scope.spawn(body)`: a new ready task running `body()`.
    pub(crate) fn spawn(&mut self, scope: u32, body: Value) -> Result<u32, Fault> {
        Ok(self.spawn_call(scope, &body, Vec::new()))
    }

    /// A new ready task in `scope` running `callee(args)`.
    pub(crate) fn spawn_call(&mut self, scope: u32, callee: &Value, args: Vec<Value>) -> u32 {
        let task = self.call_task(scope, callee, args);
        self.sched.add_task(scope, task)
    }

    /// A new ready task in `scope` whose body is a native frame (a `par_map` worker).
    /// `proto` locates it in traces.
    pub(crate) fn spawn_native(
        &mut self,
        scope: u32,
        native: Box<crate::native::Native>,
        proto: u32,
    ) -> u32 {
        let mut task = TaskRec::new(Some(scope));
        task.frames.push(Frame {
            proto,
            pc: 0,
            base: 0,
            ret: Ret::TaskEnd,
            native: Some(native),
        });
        self.sched.add_task(scope, task)
    }

    /// `task.join()`: `Some(result)`, or `None` after blocking the current task.
    pub(crate) fn join(&mut self, t: u32) -> Result<Option<Value>, Failure> {
        let scope = self.sched.tasks[t as usize].scope;
        let scope_failure = || -> Option<Box<PanicReport>> {
            scope.and_then(|s| self.sched.scopes[s as usize].failure.clone())
        };
        match &self.sched.tasks[t as usize].state {
            TState::Done(v) => Ok(Some(v.clone())),
            TState::Failed(r) => Err(Failure::Panic(scope_failure().unwrap_or_else(|| r.clone()))),
            TState::Cancelled => Err(Failure::Panic(scope_failure().unwrap_or_else(|| {
                Box::new(PanicReport::new(
                    "R0001",
                    "joined a task that was cancelled",
                ))
            }))),
            TState::Free => Err(Failure::Panic(Box::new(PanicReport::new(
                "R0001",
                "internal error: joined a task after its scope ended",
            )))),
            _ => {
                let cur = self.sched.cur;
                if cur == t {
                    let r = PanicReport::new("R0001", "a task can't join itself");
                    return Err(Failure::Panic(Box::new(r)));
                }
                if let Some(h) = self.sched.atomic_holder {
                    if !self.sched.may_run_atomic(t, h) {
                        let r = PanicReport::new(
                            "R0001",
                            "a task can't wait inside Atom.update for a task started outside it",
                        );
                        return Err(Failure::Panic(Box::new(r)));
                    }
                }
                self.sched.block(Wait::Join(t));
                Ok(None)
            }
        }
    }

    /// The end of a scope: `Ok(true)` when every task has finished (the scope is then
    /// freed), `Ok(false)` after blocking the current task, `Err` with the first panic of a
    /// task in the scope. `cancel` cancels unfinished tasks first (an early exit).
    pub(crate) fn scope_exit(&mut self, s: u32, cancel: bool) -> Result<bool, Failure> {
        if cancel {
            let sc = &self.sched.scopes[s as usize];
            if sc.unfinished > 0 {
                let kids: Vec<u32> = sc.children.clone();
                self.sched.cancel_tree(kids);
            }
        }
        if !self.sched.scopes[s as usize].settled() {
            self.sched.block(Wait::Scope(s));
            return Ok(false);
        }
        let failure = self.sched.scopes[s as usize].failure.take();
        self.sched.free_scope(s);
        match failure {
            Some(r) => Err(Failure::Panic(r)),
            None => Ok(true),
        }
    }

    /// A panic from a task, re-raised in the task that owns its scope.
    pub(crate) fn wrap_child_failure(&self, f: Failure) -> Failure {
        match f {
            Failure::Panic(mut r) => {
                const NOTE: &str =
                    "the panic happened in a task; its scope cancelled the other tasks";
                if !r.notes.iter().any(|n| n == NOTE) {
                    r.notes.push(NOTE.to_string());
                }
                Failure::Panic(r)
            }
            other => other,
        }
    }
}
