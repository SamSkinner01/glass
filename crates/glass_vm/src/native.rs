//! Native frames: stdlib functions that call Glass code, written as resumable state
//! machines so the VM never recurses in Rust (see [`crate::vm`]).
//!
//! A native frame returns a [`Step`]: call a closure (or a function) and resume me with the
//! result, or finish with a value, or fail. Each kind below documents its protocol.
//!
//! **Chains** (`Rvalue::Chain`, and `map`/`filter`/`flat_map`/`fold`/`any`/`all`/`find`
//! called directly) run element by element (PROMPT.md §6): one element goes through every
//! stage before the next is pulled, and pulling stops as soon as no later stage needs more
//! (`take` satisfied, `zip` exhausted, `any` decided). Impure lambdas get one-stage chains
//! from the lowering, which keeps the eager order observable.

use crate::bytecode::{CSink, CSource, CStage, ChainSite};
use crate::place::place_mut;
use crate::report::{Failure, Fault};
use crate::show::show_limited;
use crate::value::{total_cmp, type_confusion, MapObj, Obj, SetObj, Value};
use crate::vm::Vm;
use glass_ir::{FuncId, Type, TypeId, TypeTable};
use glass_runtime::num::int;
use std::cell::RefCell;
use std::rc::Rc;

pub(crate) enum Step {
    /// Call a function value with these arguments; resume with its result.
    Call(Value, Vec<Value>),
    /// Call a top-level function; resume with its result.
    CallFn(FuncId, Vec<Value>),
    Done(Value),
    Fail(Fault),
    /// Re-raise a failure that already has its location and trace (a task's panic).
    Raise(Failure),
    /// The task blocked (its state says on what); resume later with no input.
    Switch,
}

pub(crate) enum Native {
    Chain(Box<ChainState>),
    KeyBy(Box<KeyBy>),
    Wrap(Box<Wrap>),
    MapUpdate(Box<MapUpdate>),
    AtomUpdate(Box<AtomUpdate>),
    Invariants(Box<Invariants>),
    DecodeChecks(Box<DecodeChecks>),
    HttpServe(Box<crate::servers::HttpServe>),
    NetListen(Box<crate::servers::NetListen>),
    ParMap(Box<ParMap>),
    ParWorker(Box<ParWorker>),
}

impl Native {
    pub fn name(&self) -> &str {
        match self {
            Native::Chain(c) => c.name,
            Native::KeyBy(k) => match k.kind {
                KeyKind::SortedBy => "List.sorted_by",
                KeyKind::MinBy => "List.min_by",
                KeyKind::MaxBy => "List.max_by",
                KeyKind::GroupBy => "List.group_by",
            },
            Native::Wrap(w) => w.name,
            Native::MapUpdate(_) => "Map.update",
            Native::AtomUpdate(a) => {
                if a.get {
                    "Atom.update_and_get"
                } else {
                    "Atom.update"
                }
            }
            Native::Invariants(_) => "<invariant check>",
            Native::DecodeChecks(_) => "<decode invariant check>",
            Native::HttpServe(_) => "http.serve",
            Native::NetListen(_) => "net.listen",
            Native::ParMap(_) | Native::ParWorker(_) => "List.par_map",
        }
    }

    pub fn resume(&mut self, vm: &mut Vm, input: Option<Value>) -> Step {
        match self {
            Native::Chain(c) => c.resume(input),
            Native::KeyBy(k) => k.resume(input),
            Native::Wrap(w) => w.resume(input),
            Native::MapUpdate(m) => m.resume(vm, input),
            Native::AtomUpdate(a) => a.resume(vm, input),
            Native::Invariants(i) => i.resume(input),
            Native::DecodeChecks(d) => d.resume(input),
            Native::HttpServe(h) => h.resume(vm),
            Native::NetListen(n) => n.resume(vm),
            Native::ParMap(p) => p.resume(vm),
            Native::ParWorker(w) => w.resume(input),
        }
    }
}

// ---------------------------------------------------------------------------------------
// Chains

enum Src {
    Owned(std::vec::IntoIter<Value>),
    Shared(Rc<Obj>, usize),
    Set(Rc<SetObj>, usize),
    Range {
        next: i64,
        end: i64,
        inclusive: bool,
        done: bool,
    },
}

impl Src {
    fn from_value(v: Value) -> Src {
        match v {
            Value::List(rc) => match Rc::try_unwrap(rc) {
                Ok(mut o) => Src::Owned(std::mem::take(&mut o.0).into_iter()),
                Err(rc) => Src::Shared(rc, 0),
            },
            Value::Set(s) => Src::Set(s, 0),
            other => type_confusion("List or Set", &other),
        }
    }

    fn next(&mut self) -> Option<Value> {
        match self {
            Src::Owned(it) => it.next(),
            Src::Shared(o, i) => {
                let v = o.0.get(*i)?.clone();
                *i += 1;
                Some(v)
            }
            Src::Set(s, i) => {
                let v = s.get_index(*i)?.clone();
                *i += 1;
                Some(v)
            }
            Src::Range {
                next,
                end,
                inclusive,
                done,
            } => {
                if *done {
                    return None;
                }
                let n = *next;
                if (*inclusive && n > *end) || (!*inclusive && n >= *end) {
                    *done = true;
                    return None;
                }
                match n.checked_add(1) {
                    Some(x) => *next = x,
                    None => *done = true,
                }
                Some(Value::Int(n))
            }
        }
    }
}

enum StageSt {
    Map(Value),
    Filter(Value),
    FlatMap(Value, std::vec::IntoIter<Value>),
    Enumerate(i64),
    Zip(Src),
    Take(i64),
    Skip(i64),
}

enum SinkSt {
    ToList(Vec<Value>),
    Any(Value),
    All(Value),
    Find(Value),
    First,
    Fold(Value, Value),
    SumInt(i64),
    SumFloat(f64),
    Len(i64),
}

#[derive(Clone, Copy)]
enum Pending {
    Nothing,
    Stage(usize),
    Sink,
}

pub(crate) struct ChainState {
    name: &'static str,
    src: Src,
    stages: Vec<StageSt>,
    sink: SinkSt,
    cur: Option<(Value, usize)>,
    pending: Pending,
    /// Once set, nothing may enter stages at or before this index (a `take` was satisfied
    /// or a `zip` ran out): only `flat_map` buffers after it still drain.
    cut: Option<usize>,
    hold: Value,
}

pub(crate) struct ChainSpec {
    pub source: Value,
    pub range: Option<(i64, i64, bool)>,
    pub stages: Vec<StageSpec>,
    pub sink: SinkSpec,
}

pub(crate) enum StageSpec {
    Map(Value),
    Filter(Value),
    FlatMap(Value),
    Enumerate,
    Zip(Value),
    Take(i64),
    Skip(i64),
}

pub(crate) enum SinkSpec {
    ToList,
    Any(Value),
    All(Value),
    Find(Value),
    First,
    Fold(Value, Value),
    SumInt,
    SumFloat,
    Len,
}

pub(crate) fn chain(name: &'static str, spec: ChainSpec) -> Box<Native> {
    let src = match spec.range {
        Some((start, end, inclusive)) => Src::Range {
            next: start,
            end,
            inclusive,
            done: false,
        },
        None => Src::from_value(spec.source),
    };
    let mut cut = None;
    let stages: Vec<StageSt> = spec
        .stages
        .into_iter()
        .enumerate()
        .map(|(k, s)| match s {
            StageSpec::Map(f) => StageSt::Map(f),
            StageSpec::Filter(f) => StageSt::Filter(f),
            StageSpec::FlatMap(f) => StageSt::FlatMap(f, Vec::new().into_iter()),
            StageSpec::Enumerate => StageSt::Enumerate(0),
            StageSpec::Zip(other) => StageSt::Zip(Src::from_value(other)),
            StageSpec::Take(n) => {
                if n <= 0 {
                    cut = Some(cut.map_or(k, |c: usize| c.max(k)));
                }
                StageSt::Take(n.max(0))
            }
            StageSpec::Skip(n) => StageSt::Skip(n.max(0)),
        })
        .collect();
    let sink = match spec.sink {
        SinkSpec::ToList => SinkSt::ToList(Vec::new()),
        SinkSpec::Any(f) => SinkSt::Any(f),
        SinkSpec::All(f) => SinkSt::All(f),
        SinkSpec::Find(f) => SinkSt::Find(f),
        SinkSpec::First => SinkSt::First,
        SinkSpec::Fold(init, f) => SinkSt::Fold(f, init),
        SinkSpec::SumInt => SinkSt::SumInt(0),
        SinkSpec::SumFloat => SinkSt::SumFloat(0.0),
        SinkSpec::Len => SinkSt::Len(0),
    };
    Box::new(Native::Chain(Box::new(ChainState {
        name,
        src,
        stages,
        sink,
        cur: None,
        pending: Pending::Nothing,
        cut,
        hold: Value::Uninit,
    })))
}

/// Builds the chain of an `Op::Chain`, taking its operands out of the registers.
pub(crate) fn chain_from_site(regs: &mut [Value], base: usize, cs: &ChainSite) -> Box<Native> {
    let mut take = |r: u16| std::mem::take(&mut regs[base + r as usize]);
    let (source, range) = match cs.source {
        CSource::List(r) => (take(r), None),
        CSource::Range {
            start,
            end,
            inclusive,
        } => {
            let (s, e) = (take(start).as_int(), take(end).as_int());
            (Value::Uninit, Some((s, e, inclusive)))
        }
    };
    let stages = cs
        .stages
        .iter()
        .map(|s| match *s {
            CStage::Map(r) => StageSpec::Map(take(r)),
            CStage::Filter(r) => StageSpec::Filter(take(r)),
            CStage::FlatMap(r) => StageSpec::FlatMap(take(r)),
            CStage::Enumerate => StageSpec::Enumerate,
            CStage::Zip(r) => StageSpec::Zip(take(r)),
            CStage::Take(r) => StageSpec::Take(take(r).as_int()),
            CStage::Skip(r) => StageSpec::Skip(take(r).as_int()),
        })
        .collect();
    let sink = match cs.sink {
        CSink::ToList => SinkSpec::ToList,
        CSink::Any(r) => SinkSpec::Any(take(r)),
        CSink::All(r) => SinkSpec::All(take(r)),
        CSink::Find(r) => SinkSpec::Find(take(r)),
        CSink::First => SinkSpec::First,
        CSink::Fold { init, f } => {
            let i = take(init);
            SinkSpec::Fold(i, take(f))
        }
        CSink::SumInt => SinkSpec::SumInt,
        CSink::SumFloat => SinkSpec::SumFloat,
        CSink::Len => SinkSpec::Len,
    };
    chain(
        "<chain>",
        ChainSpec {
            source,
            range,
            stages,
            sink,
        },
    )
}

impl ChainState {
    fn cut_at(&mut self, k: usize) {
        self.cut = Some(self.cut.map_or(k, |c| c.max(k)));
    }

    /// The next element and the stage it enters.
    fn pull(&mut self) -> Option<(Value, usize)> {
        let floor = self.cut.unwrap_or(0);
        for j in (floor..self.stages.len()).rev() {
            if let StageSt::FlatMap(_, buf) = &mut self.stages[j] {
                if let Some(x) = buf.next() {
                    return Some((x, j + 1));
                }
            }
        }
        if self.cut.is_some() {
            return None;
        }
        self.src.next().map(|x| (x, 0))
    }

    fn finish(&mut self) -> Value {
        match std::mem::replace(&mut self.sink, SinkSt::Len(0)) {
            SinkSt::ToList(v) => Value::list(v),
            SinkSt::Any(_) => Value::Bool(false),
            SinkSt::All(_) => Value::Bool(true),
            SinkSt::Find(_) | SinkSt::First => Value::none(),
            SinkSt::Fold(_, acc) => acc,
            SinkSt::SumInt(s) => Value::Int(s),
            SinkSt::SumFloat(s) => Value::Float(s),
            SinkSt::Len(n) => Value::Int(n),
        }
    }

    fn resume(&mut self, input: Option<Value>) -> Step {
        if let Some(v) = input {
            match self.pending {
                Pending::Stage(k) => match &mut self.stages[k] {
                    StageSt::Map(_) => self.cur = Some((v, k + 1)),
                    StageSt::Filter(_) => {
                        let x = std::mem::take(&mut self.hold);
                        if v.as_bool() {
                            self.cur = Some((x, k + 1));
                        }
                    }
                    StageSt::FlatMap(_, buf) => *buf = v.into_list().into_iter(),
                    _ => unreachable!("no call pending"),
                },
                Pending::Sink => match &mut self.sink {
                    SinkSt::Any(_) => {
                        if v.as_bool() {
                            return Step::Done(Value::Bool(true));
                        }
                    }
                    SinkSt::All(_) => {
                        if !v.as_bool() {
                            return Step::Done(Value::Bool(false));
                        }
                    }
                    SinkSt::Find(_) => {
                        let x = std::mem::take(&mut self.hold);
                        if v.as_bool() {
                            return Step::Done(Value::some(x));
                        }
                    }
                    SinkSt::Fold(_, acc) => *acc = v,
                    _ => unreachable!("no call pending"),
                },
                Pending::Nothing => unreachable!("unexpected input"),
            }
            self.pending = Pending::Nothing;
        }
        loop {
            let (x, k) = match self.cur.take() {
                Some(c) => c,
                None => match self.pull() {
                    Some(c) => c,
                    None => return Step::Done(self.finish()),
                },
            };
            if k == self.stages.len() {
                match &mut self.sink {
                    SinkSt::ToList(v) => v.push(x),
                    SinkSt::Any(f) | SinkSt::All(f) => {
                        let f = f.clone();
                        self.pending = Pending::Sink;
                        return Step::Call(f, vec![x]);
                    }
                    SinkSt::Find(f) => {
                        let f = f.clone();
                        self.hold = x.clone();
                        self.pending = Pending::Sink;
                        return Step::Call(f, vec![x]);
                    }
                    SinkSt::First => return Step::Done(Value::some(x)),
                    SinkSt::Fold(f, acc) => {
                        let (f, a) = (f.clone(), std::mem::take(acc));
                        self.pending = Pending::Sink;
                        return Step::Call(f, vec![a, x]);
                    }
                    SinkSt::SumInt(s) => match int::add(*s, x.as_int()) {
                        Ok(v) => *s = v,
                        Err(p) => return Step::Fail(p.into()),
                    },
                    SinkSt::SumFloat(s) => *s += x.as_float(),
                    SinkSt::Len(n) => *n += 1,
                }
                continue;
            }
            match &mut self.stages[k] {
                StageSt::Map(f) | StageSt::FlatMap(f, _) => {
                    let f = f.clone();
                    self.pending = Pending::Stage(k);
                    return Step::Call(f, vec![x]);
                }
                StageSt::Filter(f) => {
                    let f = f.clone();
                    self.hold = x.clone();
                    self.pending = Pending::Stage(k);
                    return Step::Call(f, vec![x]);
                }
                StageSt::Enumerate(i) => {
                    self.cur = Some((Value::record(vec![Value::Int(*i), x]), k + 1));
                    *i += 1;
                }
                StageSt::Zip(other) => match other.next() {
                    Some(y) => self.cur = Some((Value::record(vec![x, y]), k + 1)),
                    None => self.cut_at(k),
                },
                StageSt::Take(rem) => {
                    if *rem > 0 {
                        *rem -= 1;
                        let done = *rem == 0;
                        self.cur = Some((x, k + 1));
                        if done {
                            self.cut_at(k);
                        }
                    } else {
                        self.cut_at(k);
                    }
                }
                StageSt::Skip(rem) => {
                    if *rem > 0 {
                        *rem -= 1;
                    } else {
                        self.cur = Some((x, k + 1));
                    }
                }
            }
        }
    }
}

// ---------------------------------------------------------------------------------------
// Key functions: sorted_by, min_by, max_by, group_by

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum KeyKind {
    SortedBy,
    MinBy,
    MaxBy,
    GroupBy,
}

/// Calls `key` on every element first, then sorts, picks or groups by the keys.
pub(crate) struct KeyBy {
    pub kind: KeyKind,
    pub items: Vec<Value>,
    pub keys: Vec<Value>,
    pub f: Value,
}

impl KeyBy {
    pub fn new(kind: KeyKind, items: Vec<Value>, f: Value) -> Box<Native> {
        let keys = Vec::with_capacity(items.len());
        Box::new(Native::KeyBy(Box::new(KeyBy {
            kind,
            items,
            keys,
            f,
        })))
    }

    fn resume(&mut self, input: Option<Value>) -> Step {
        if let Some(k) = input {
            self.keys.push(k);
        }
        let i = self.keys.len();
        if i < self.items.len() {
            return Step::Call(self.f.clone(), vec![self.items[i].clone()]);
        }
        let items = std::mem::take(&mut self.items);
        let keys = std::mem::take(&mut self.keys);
        Step::Done(match self.kind {
            KeyKind::SortedBy => {
                let mut idx: Vec<usize> = (0..items.len()).collect();
                idx.sort_by(|&a, &b| total_cmp(&keys[a], &keys[b]));
                let mut slots: Vec<Option<Value>> = items.into_iter().map(Some).collect();
                Value::list(
                    idx.into_iter()
                        .map(|i| slots[i].take().expect("each index once"))
                        .collect(),
                )
            }
            KeyKind::MinBy | KeyKind::MaxBy => {
                let mut best: Option<usize> = None;
                for i in 0..keys.len() {
                    let better = match best {
                        None => true,
                        Some(b) => {
                            let o = total_cmp(&keys[i], &keys[b]);
                            if self.kind == KeyKind::MinBy {
                                o.is_lt()
                            } else {
                                o.is_gt()
                            }
                        }
                    };
                    if better {
                        best = Some(i);
                    }
                }
                Value::option(best.map(|b| items[b].clone()))
            }
            KeyKind::GroupBy => {
                let mut groups: indexmap::IndexMap<Value, Vec<Value>, rustc_hash::FxBuildHasher> =
                    Default::default();
                for (k, v) in keys.into_iter().zip(items) {
                    groups.entry(k).or_default().push(v);
                }
                let m: MapObj = groups
                    .into_iter()
                    .map(|(k, v)| (k, Value::list(v)))
                    .collect();
                Value::map(m)
            }
        })
    }
}

// ---------------------------------------------------------------------------------------
// Option and Result combinators

#[derive(Clone, Copy)]
pub(crate) enum WrapKind {
    /// Wrap the result in `Some`.
    Some,
    /// Wrap the result in `Ok`.
    Ok,
    /// Wrap the result in `Err`.
    Err,
    /// Return the result as it is (`and_then`).
    Same,
}

/// Calls `f(arg)` once and wraps the result.
pub(crate) struct Wrap {
    pub name: &'static str,
    pub kind: WrapKind,
    pub f: Value,
    pub arg: Option<Value>,
}

impl Wrap {
    pub fn new(name: &'static str, kind: WrapKind, f: Value, arg: Value) -> Box<Native> {
        Box::new(Native::Wrap(Box::new(Wrap {
            name,
            kind,
            f,
            arg: Some(arg),
        })))
    }

    fn resume(&mut self, input: Option<Value>) -> Step {
        match input {
            None => Step::Call(self.f.clone(), vec![self.arg.take().expect("one call")]),
            Some(v) => Step::Done(match self.kind {
                WrapKind::Some => Value::some(v),
                WrapKind::Ok => Value::ok(v),
                WrapKind::Err => Value::err(v),
                WrapKind::Same => v,
            }),
        }
    }
}

// ---------------------------------------------------------------------------------------
// Map.update

/// `m.update(key:, default:, f)` on a place: the value was moved out of its slot (so `f`
/// gets it unique), and the result is stored back into the same slot.
pub(crate) struct MapUpdate {
    pub place: u32,
    pub key: Value,
    pub f: Value,
    pub arg: Option<Value>,
}

impl MapUpdate {
    fn resume(&mut self, vm: &mut Vm, input: Option<Value>) -> Step {
        let Some(v) = input else {
            return Step::Call(self.f.clone(), vec![self.arg.take().expect("one call")]);
        };
        let prog = vm.prog.clone();
        let n = vm.frames.len();
        let caller = &vm.frames[n - 2];
        let (base, proto) = (caller.base as usize, &prog.protos[caller.proto as usize]);
        let place = &proto.places[self.place as usize];
        match place_mut(&mut vm.regs, base, place, &prog.module.types, false) {
            Ok(Value::Map(rc)) => {
                Rc::make_mut(rc).insert(std::mem::take(&mut self.key), v);
                Step::Done(Value::Unit)
            }
            Ok(other) => type_confusion("Map", other),
            Err(f) => Step::Fail(f),
        }
    }
}

// ---------------------------------------------------------------------------------------
// Atom.update

/// The value is moved out of the cell while `f` runs, so `f` gets it unique. A panic in `f`
/// leaves the cell empty: later reads panic.
///
/// **Atomicity.** `f` is pure, so it has no effects: no task switch happens at an effect,
/// and it can't sleep, do I/O or touch an Atom. The one way it could block is a `scope` of
/// its own (`join`, the end of the scope, `par_map`). While the update runs, the scheduler
/// only runs the updating task and tasks it started ([`crate::sched`]); those are pure too.
/// So no other task observes or changes the cell between the read and the write.
pub(crate) struct AtomUpdate {
    pub atom: Rc<RefCell<Value>>,
    pub f: Value,
    pub get: bool,
}

impl AtomUpdate {
    fn resume(&mut self, vm: &mut Vm, input: Option<Value>) -> Step {
        match input {
            None => {
                let v = std::mem::take(&mut *self.atom.borrow_mut());
                if v.is_uninit() {
                    return Step::Fail(Fault::panic(
                        "this Atom is unusable: an earlier update panicked",
                    ));
                }
                if vm.atomic_depth == 0 {
                    vm.sched.begin_atomic();
                }
                vm.atomic_depth += 1;
                Step::Call(self.f.clone(), vec![v])
            }
            Some(v) => {
                vm.atomic_depth = vm.atomic_depth.saturating_sub(1);
                if vm.atomic_depth == 0 {
                    vm.sched.atomic_holder = None;
                }
                if self.get {
                    *self.atom.borrow_mut() = v.clone();
                    Step::Done(v)
                } else {
                    *self.atom.borrow_mut() = v;
                    Step::Done(Value::Unit)
                }
            }
        }
    }
}

// ---------------------------------------------------------------------------------------
// List.par_map

/// The tasks a VM `par_map` starts when `max_tasks` is 0. The VM runs every task on one OS
/// thread, so "one per core" buys nothing for pure work; 8 lets I/O-bound work overlap.
pub const PAR_MAP_DEFAULT_TASKS: usize = 8;

/// The state the workers of one `par_map` share (all on the VM thread).
pub(crate) struct ParShared {
    items: Vec<Value>,
    next: usize,
    results: Vec<Value>,
}

/// `xs.par_map(f, max_tasks)`: starts `min(max_tasks, len)` worker tasks in an internal
/// scope; each takes the next unclaimed item, calls `f`, stores the result at the item's
/// index, and repeats. The frame then waits for the scope as a `scope` block does, so a
/// panic in `f` cancels the other workers and is re-raised here, and no worker outlives the
/// call. Results keep the input order.
pub(crate) struct ParMap {
    shared: Rc<RefCell<ParShared>>,
    f: Value,
    max: usize,
    scope: Option<u32>,
}

impl ParMap {
    pub fn new(items: Vec<Value>, f: Value, max_tasks: usize) -> Box<Native> {
        let n = items.len();
        let max = if max_tasks == 0 {
            PAR_MAP_DEFAULT_TASKS
        } else {
            max_tasks
        };
        let shared = ParShared {
            items,
            next: 0,
            results: vec![Value::Uninit; n],
        };
        Box::new(Native::ParMap(Box::new(ParMap {
            shared: Rc::new(RefCell::new(shared)),
            f,
            max,
            scope: None,
        })))
    }

    fn resume(&mut self, vm: &mut Vm) -> Step {
        let s = match self.scope {
            Some(s) => s,
            None => {
                let n = self.shared.borrow().items.len();
                if n == 0 {
                    return Step::Done(Value::list(Vec::new()));
                }
                let s = vm.sched.open_scope(false);
                let proto = vm.frames.last().map_or(0, |f| f.proto);
                for _ in 0..self.max.min(n) {
                    let w = ParWorker {
                        shared: self.shared.clone(),
                        f: self.f.clone(),
                        idx: 0,
                    };
                    vm.spawn_native(s, Box::new(Native::ParWorker(Box::new(w))), proto);
                }
                self.scope = Some(s);
                s
            }
        };
        match vm.scope_exit(s, false) {
            Ok(true) => {
                self.scope = None;
                let results = std::mem::take(&mut self.shared.borrow_mut().results);
                Step::Done(Value::list(results))
            }
            Ok(false) => Step::Switch,
            Err(f) => {
                self.scope = None;
                Step::Raise(vm.wrap_child_failure(f))
            }
        }
    }
}

/// One `par_map` worker: the body of its task.
pub(crate) struct ParWorker {
    shared: Rc<RefCell<ParShared>>,
    f: Value,
    idx: usize,
}

impl ParWorker {
    fn resume(&mut self, input: Option<Value>) -> Step {
        let mut sh = self.shared.borrow_mut();
        if let Some(v) = input {
            sh.results[self.idx] = v;
        }
        if sh.next >= sh.items.len() {
            return Step::Done(Value::Unit);
        }
        let i = sh.next;
        sh.next += 1;
        self.idx = i;
        let x = std::mem::take(&mut sh.items[i]);
        Step::Call(self.f.clone(), vec![x])
    }
}

// ---------------------------------------------------------------------------------------
// Struct invariants

/// Calls each invariant clause of a struct value; a false one panics (R0006).
pub(crate) struct Invariants {
    value: Value,
    items: Vec<(FuncId, String)>,
    next: usize,
    type_name: String,
}

pub(crate) fn invariants(value: Value, ty: TypeId, types: &TypeTable) -> Box<Native> {
    let d = types.struct_def(ty);
    Box::new(Native::Invariants(Box::new(Invariants {
        value,
        items: d
            .invariants
            .iter()
            .map(|i| (i.func, i.clause.clone()))
            .collect(),
        next: 0,
        type_name: d.name.clone(),
    })))
}

impl Invariants {
    fn resume(&mut self, input: Option<Value>) -> Step {
        if let Some(ok) = input {
            if !ok.as_bool() {
                let clause = &self.items[self.next - 1].1;
                return Step::Fail(
                    Fault::new(
                        "R0006",
                        format!(
                            "contract violated: invariant `{clause}` of `{}`",
                            self.type_name
                        ),
                    )
                    .note("the value was built or changed here"),
                );
            }
        }
        if self.next < self.items.len() {
            self.next += 1;
            return Step::CallFn(self.items[self.next - 1].0, vec![self.value.clone()]);
        }
        Step::Done(Value::Unit)
    }
}

/// One invariant clause to check on a decoded value.
pub(crate) struct DecodeCheck {
    pub path: String,
    pub value: Value,
    pub func: FuncId,
    pub clause: String,
    pub type_name: String,
    /// The CSV line, for `csv.decode`.
    pub line: i64,
}

/// After `json.decode`/`csv.decode` built a value: checks the invariants of every struct in
/// it (innermost first) and returns `Ok(value)` or the decoder's invariant error.
pub(crate) struct DecodeChecks {
    pub result: Value,
    pub checks: Vec<DecodeCheck>,
    pub next: usize,
    pub csv: bool,
}

impl DecodeChecks {
    /// [`crate::host`]: the same steps outside the VM.
    pub(crate) fn resume_with(&mut self, input: Option<Value>) -> Step {
        self.resume(input)
    }

    fn resume(&mut self, input: Option<Value>) -> Step {
        if let Some(ok) = input {
            if !ok.as_bool() {
                let c = &self.checks[self.next - 1];
                let detail = format!("invariant `{}` of `{}` failed", c.clause, c.type_name);
                let err = if self.csv {
                    Value::variant(
                        1,
                        vec![Value::Int(c.line), Value::str(""), Value::str(detail)],
                    )
                } else {
                    Value::variant(2, vec![Value::str(c.path.clone()), Value::str(detail)])
                };
                return Step::Done(Value::err(err));
            }
        }
        if self.next < self.checks.len() {
            self.next += 1;
            let c = &self.checks[self.next - 1];
            return Step::CallFn(c.func, vec![c.value.clone()]);
        }
        Step::Done(Value::ok(std::mem::take(&mut self.result)))
    }
}

// ---------------------------------------------------------------------------------------
// Assertion diffs

/// A note for a failed `assert(a == b)`: both sides and where they first differ.
pub(crate) fn eq_diff(types: &TypeTable, a: &Value, at: TypeId, b: &Value, bt: TypeId) -> String {
    let mut s = format!(
        "left:  {}\nright: {}",
        show_limited(types, a, at, 400),
        show_limited(types, b, bt, 400)
    );
    match (a, b, types.get(at)) {
        (Value::List(x), Value::List(y), Type::List(e)) => {
            if x.0.len() != y.0.len() {
                s.push_str(&format!(
                    "\nthe lengths differ: {} vs {}",
                    x.0.len(),
                    y.0.len()
                ));
            }
            if let Some(i) = x.0.iter().zip(y.0.iter()).position(|(p, q)| p != q) {
                s.push_str(&format!(
                    "\nfirst difference at index {i}: {} vs {}",
                    show_limited(types, &x.0[i], *e, 100),
                    show_limited(types, &y.0[i], *e, 100)
                ));
            }
        }
        (Value::Record(x), Value::Record(y), Type::Struct(_)) => {
            let d = types.struct_def(at);
            for ((p, q), f) in x.0.iter().zip(y.0.iter()).zip(d.fields.iter()) {
                if p != q {
                    s.push_str(&format!(
                        "\nfield `{}` differs: {} vs {}",
                        f.name,
                        show_limited(types, p, f.ty, 100),
                        show_limited(types, q, f.ty, 100)
                    ));
                }
            }
        }
        _ => {}
    }
    s
}
