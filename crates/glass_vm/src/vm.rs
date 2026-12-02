//! The interpreter: programs, frames, the dispatch loop, calls and returns.
//!
//! Glass calls never recurse in Rust. Every call pushes a [`Frame`] on `frames` and the loop
//! in [`Vm::exec`] continues with the callee; `Ret` pops it. Stdlib functions that call Glass
//! code (`map`, `sorted_by`, `Map.update`, invariant checks, ...) are *native frames*: state
//! machines on the same stack that ask the loop to call a closure and are resumed with its
//! result ([`crate::native`]). So a deep recursion only costs heap, and a task can be
//! suspended anywhere, even inside `tasks.map(fn(t) => t.join())`.

use crate::bytecode::*;
use crate::compile::{compile_function, CompileError};
use crate::native::{Native, Step};
use crate::place::{eval_binop, place_mut, read_place};
use crate::reactor::{Job, Reactor};
use crate::report::{Blame, Failure, Fault, PanicReport, TraceFrame, TRACE_HEAD, TRACE_TAIL};
use crate::sched::Sched;
use crate::show::{show_limited, write_show};
use crate::value::{compare, type_confusion, values_eq, Closure, MapObj, Obj, Value};
use glass_ir::{CheckKind, FuncId, Module, Type};
use glass_runtime::num::int;
use glass_runtime::{Panic, Runtime};
use std::rc::Rc;
use std::time::{Duration, Instant};

/// A compiled program: the IR module (for type metadata, names and sources) and one
/// [`Proto`] per function.
pub struct Program {
    pub module: Module,
    pub protos: Vec<Proto>,
}

impl Program {
    /// Verifies and compiles a module.
    pub fn new(module: Module) -> Result<Program, CompileError> {
        if let Err(errs) = glass_ir::verify(&module) {
            let msgs: Vec<String> = errs
                .iter()
                .take(10)
                .map(|e| format!("{}: {}", e.func_name, e.message))
                .collect();
            return Err(CompileError(format!(
                "the IR doesn't verify:\n{}",
                msgs.join("\n")
            )));
        }
        Program::new_unverified(module)
    }

    /// Compiles without verifying (for IR known to be valid).
    pub fn new_unverified(module: Module) -> Result<Program, CompileError> {
        let protos = (0..module.functions.len())
            .map(|i| compile_function(&module, FuncId(i as u32)))
            .collect::<Result<Vec<_>, _>>()?;
        Ok(Program { module, protos })
    }

    pub fn proto(&self, f: FuncId) -> &Proto {
        &self.protos[f.index()]
    }
}

/// Run-time options.
#[derive(Clone, Debug)]
pub struct VmOptions {
    /// Show argument values in stack traces (dev builds: `run`, `test`).
    pub trace_args: bool,
    /// The deepest call stack allowed before a stack-overflow panic (R0012).
    pub max_frames: usize,
    /// `Some(seed)`: the deterministic test scheduler, which picks the next task with a
    /// generator seeded from `seed`, switches tasks at every effect, and runs blocking calls
    /// inline. `None`: FIFO, with blocking calls on helper threads.
    pub sched_seed: Option<u64>,
    /// The wall-clock limit for one test (`run_test`), after which it fails with T0004.
    /// `None`: no limit.
    pub test_timeout: Option<Duration>,
}

/// Default for [`VmOptions::test_timeout`].
pub const DEFAULT_TEST_TIMEOUT: Duration = Duration::from_secs(10);

/// Instructions between deadline checks: well under a millisecond of work.
const TICKS: u32 = 1 << 16;

impl Default for VmOptions {
    fn default() -> VmOptions {
        VmOptions {
            trace_args: true,
            max_frames: 1_000_000,
            sched_seed: None,
            test_timeout: Some(DEFAULT_TEST_TIMEOUT),
        }
    }
}

/// Where a frame's result goes.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Ret {
    /// An absolute register of the caller.
    Reg(u32),
    /// Nowhere.
    Discard,
    /// To the native frame below, as its next input.
    Native,
    /// Back to Rust: the end of a top-level call.
    Top,
    /// The end of a task.
    TaskEnd,
    /// A `var self` method: local 0 is written back to the caller's place, then the result
    /// goes to the call site's destination (`callmut_sites[site]` of the caller).
    Writeback(u32),
}

pub(crate) struct Frame {
    pub proto: u32,
    pub pc: u32,
    pub base: u32,
    pub ret: Ret,
    /// A native frame (its `proto` is the caller's, for locations).
    pub native: Option<Box<Native>>,
}

/// What stopped [`Vm::exec`].
pub(crate) enum Exit {
    Top(Value),
    TaskDone(Value),
    /// The current task blocked (its state says on what) or yielded.
    Switch,
    Fail(Failure),
}

/// What an intrinsic produced.
pub(crate) enum IOut {
    Val(Value),
    Native(Box<Native>),
    /// `time.sleep(ms)`.
    Sleep(i64),
    /// A call that may block (I/O, a subprocess): run it off the VM thread.
    Block(Job),
}

/// The virtual machine. One per program run (or per test).
pub struct Vm {
    pub(crate) prog: Rc<Program>,
    pub(crate) rt: Runtime,
    pub(crate) opts: VmOptions,
    pub(crate) regs: Vec<Value>,
    pub(crate) frames: Vec<Frame>,
    pub(crate) native_input: Option<Value>,
    pub(crate) sched: Sched,
    /// Inside `Atom.update`: only the updating task and its descendants run.
    pub(crate) atomic_depth: u32,
    /// A fault to raise in the current task before it continues (a failed blocking call).
    pub(crate) pending_fault: Option<Fault>,
    pub(crate) io: Reactor,
    /// When the running test must stop (wall clock), if it has a limit.
    pub(crate) deadline: Option<Instant>,
}

const MAX_REGS: usize = 1 << 25;

impl Vm {
    pub fn new(prog: Rc<Program>, rt: Runtime, opts: VmOptions) -> Vm {
        let sched = Sched::new(opts.sched_seed);
        Vm {
            prog,
            rt,
            opts,
            regs: Vec::new(),
            frames: Vec::new(),
            native_input: None,
            sched,
            atomic_depth: 0,
            pending_fault: None,
            io: Reactor::new(),
            deadline: None,
        }
    }

    pub fn program(&self) -> &Rc<Program> {
        &self.prog
    }

    pub fn runtime(&self) -> &Runtime {
        &self.rt
    }

    pub fn runtime_mut(&mut self) -> &mut Runtime {
        self.io.forget_caps();
        &mut self.rt
    }

    pub fn options(&self) -> &VmOptions {
        &self.opts
    }

    /// Calls a function with arguments and runs it (and any tasks it starts) to the end.
    pub fn call(&mut self, f: FuncId, args: Vec<Value>) -> Result<Value, Failure> {
        self.reset();
        let proto = &self.prog.protos[f.index()];
        assert_eq!(
            proto.nparams as usize,
            args.len(),
            "{} takes {} arguments",
            proto.name,
            proto.nparams
        );
        assert_eq!(
            proto.ncaptures, 0,
            "{} is a lambda: use call_closure",
            proto.name
        );
        let n = proto.nregs as usize;
        self.regs.resize(n, Value::Uninit);
        for (i, a) in args.into_iter().enumerate() {
            self.regs[i] = a;
        }
        self.frames.push(Frame {
            proto: f.0,
            pc: 0,
            base: 0,
            ret: Ret::Top,
            native: None,
        });
        let r = self.run_loop();
        self.reset();
        r
    }

    /// Calls a function value (a closure or a function) with arguments.
    pub fn call_closure(&mut self, closure: &Value, args: Vec<Value>) -> Result<Value, Failure> {
        self.reset();
        if let Err(f) = self.push_closure(closure, args, 0, Ret::Top) {
            return Err(self.failure(f));
        }
        let r = self.run_loop();
        self.reset();
        r
    }

    /// Clears the stack and the scheduler (after a call, or a panic).
    pub(crate) fn reset(&mut self) {
        self.regs.clear();
        self.frames.clear();
        self.native_input = None;
        self.pending_fault = None;
        let in_flight = self.sched.in_flight() > 0;
        self.sched.reset();
        self.io.reset(in_flight);
        self.atomic_depth = 0;
    }

    fn ensure_regs(&mut self, n: usize) -> Result<(), Fault> {
        if self.regs.len() < n {
            if n > MAX_REGS {
                return Err(Fault::new(
                    "R0012",
                    "stack overflow: the call stack is too deep",
                ));
            }
            let target = n.max(self.regs.len() * 2).min(MAX_REGS.max(n));
            self.regs.resize(target, Value::Uninit);
        }
        Ok(())
    }

    fn check_depth(&self) -> Result<(), Fault> {
        if self.frames.len() >= self.opts.max_frames {
            Err(Fault::new(
                "R0012",
                format!(
                    "stack overflow: more than {} nested calls",
                    self.opts.max_frames
                ),
            )
            .note("look for recursion without a base case, or rewrite deep recursion as a loop"))
        } else {
            Ok(())
        }
    }

    /// Pushes a frame for function `func` whose arguments are already at `base..`.
    pub(crate) fn push_fn(&mut self, func: u32, base: usize, ret: Ret) -> Result<(), Fault> {
        self.check_depth()?;
        let nregs = self.prog.protos[func as usize].nregs as usize;
        self.ensure_regs(base + nregs)?;
        self.frames.push(Frame {
            proto: func,
            pc: 0,
            base: base as u32,
            ret,
            native: None,
        });
        Ok(())
    }

    /// Pushes a frame calling a function value with `args`, starting at register `base`.
    pub(crate) fn push_closure(
        &mut self,
        callee: &Value,
        args: Vec<Value>,
        base: usize,
        ret: Ret,
    ) -> Result<(), Fault> {
        let Value::Closure(c) = callee else {
            type_confusion("a function value", callee)
        };
        self.check_depth()?;
        let proto = &self.prog.protos[c.func as usize];
        let (nparams, nregs) = (proto.nparams as usize, proto.nregs as usize);
        debug_assert_eq!(nparams, args.len(), "{}: argument count", proto.name);
        self.ensure_regs(base + nregs)?;
        for (i, a) in args.into_iter().enumerate() {
            self.regs[base + i] = a;
        }
        for (j, cap) in c.captures.iter().enumerate() {
            self.regs[base + nparams + j] = cap.clone();
        }
        self.frames.push(Frame {
            proto: c.func,
            pc: 0,
            base: base as u32,
            ret,
            native: None,
        });
        Ok(())
    }

    /// Pushes a native frame that starts its callees at `base`.
    pub(crate) fn push_native(
        &mut self,
        native: Box<Native>,
        base: usize,
        ret: Ret,
        proto: u32,
    ) -> Result<(), Fault> {
        self.check_depth()?;
        self.frames.push(Frame {
            proto,
            pc: 0,
            base: base as u32,
            ret,
            native: Some(native),
        });
        Ok(())
    }

    /// Delivers a finished frame's result.
    fn deliver(&mut self, ret: Ret, v: Value) -> Option<Exit> {
        match ret {
            Ret::Reg(r) => {
                self.regs[r as usize] = v;
                None
            }
            Ret::Discard => None,
            Ret::Native => {
                self.native_input = Some(v);
                None
            }
            Ret::Top => Some(Exit::Top(v)),
            Ret::TaskEnd => Some(Exit::TaskDone(v)),
            Ret::Writeback(_) => unreachable!("write-back on a native frame"),
        }
    }

    fn step_native(&mut self, fi: usize) -> Option<Exit> {
        let mut native = self.frames[fi].native.take().expect("native frame");
        let input = self.native_input.take();
        let step = native.resume(self, input);
        match step {
            Step::Call(callee, args) => {
                let base = self.frames[fi].base as usize;
                self.frames[fi].native = Some(native);
                if let Err(f) = self.push_closure(&callee, args, base, Ret::Native) {
                    return Some(Exit::Fail(self.failure(f)));
                }
                None
            }
            Step::CallFn(func, args) => {
                let base = self.frames[fi].base as usize;
                self.frames[fi].native = Some(native);
                let r = self.ensure_regs(base + args.len()).and_then(|_| {
                    for (i, a) in args.into_iter().enumerate() {
                        self.regs[base + i] = a;
                    }
                    self.push_fn(func.0, base, Ret::Native)
                });
                if let Err(f) = r {
                    return Some(Exit::Fail(self.failure(f)));
                }
                None
            }
            Step::Done(v) => {
                let f = self.frames.pop().expect("native frame");
                self.deliver(f.ret, v)
            }
            Step::Fail(fault) => {
                self.frames[fi].native = Some(native);
                Some(Exit::Fail(self.failure(fault)))
            }
            Step::Raise(failure) => {
                self.frames[fi].native = Some(native);
                Some(Exit::Fail(failure))
            }
            Step::Switch => {
                self.frames[fi].native = Some(native);
                Some(Exit::Switch)
            }
        }
    }

    /// Runs the current task until it returns, blocks or fails.
    pub(crate) fn exec(&mut self) -> Exit {
        let prog = self.prog.clone();
        let types = &prog.module.types;
        let mut ticks = TICKS;
        'frame: loop {
            let Some(fi) = self.frames.len().checked_sub(1) else {
                unreachable!("exec with an empty stack")
            };
            if self.frames[fi].native.is_some() {
                match self.step_native(fi) {
                    Some(exit) => return exit,
                    None => continue 'frame,
                }
            }
            let (pid, mut pc, base) = {
                let f = &self.frames[fi];
                (f.proto as usize, f.pc as usize, f.base as usize)
            };
            let proto = &prog.protos[pid];
            let code = &proto.code[..];

            macro_rules! r {
                ($i:expr) => {
                    self.regs[base + $i as usize]
                };
            }
            macro_rules! fail {
                ($f:expr) => {{
                    let fault = $f;
                    self.frames[fi].pc = pc as u32;
                    return Exit::Fail(self.failure(fault));
                }};
            }
            macro_rules! tryf {
                ($e:expr) => {
                    match $e {
                        Ok(v) => v,
                        Err(e) => fail!(Fault::from(e)),
                    }
                };
            }
            macro_rules! int {
                ($i:expr) => {
                    match &r!($i) {
                        Value::Int(x) => *x,
                        other => type_confusion("Int", other),
                    }
                };
            }
            macro_rules! float {
                ($i:expr) => {
                    match &r!($i) {
                        Value::Float(x) => *x,
                        other => type_confusion("Float", other),
                    }
                };
            }
            macro_rules! boolean {
                ($i:expr) => {
                    match &r!($i) {
                        Value::Bool(x) => *x,
                        other => type_confusion("Bool", other),
                    }
                };
            }
            macro_rules! take {
                ($i:expr) => {
                    std::mem::take(&mut r!($i))
                };
            }

            loop {
                ticks -= 1;
                if ticks == 0 {
                    ticks = TICKS;
                    if self.past_deadline() {
                        fail!(self.timeout_fault());
                    }
                }
                let op = code[pc];
                pc += 1;
                match op {
                    Op::Nop => {}
                    Op::Copy { dst, src } => {
                        let v = r!(src).clone();
                        r!(dst) = v;
                    }
                    Op::Move { dst, src } => {
                        let v = take!(src);
                        r!(dst) = v;
                    }
                    Op::LoadK { dst, k } => r!(dst) = proto.consts[k as usize].clone(),
                    Op::LoadInt { dst, v } => r!(dst) = Value::Int(v as i64),
                    Op::LoadUnit { dst } => r!(dst) = Value::Unit,
                    Op::AddI { dst, a, b } => {
                        let (x, y) = (int!(a), int!(b));
                        match x.checked_add(y) {
                            Some(v) => r!(dst) = Value::Int(v),
                            None => fail!(Fault::from(int::add(x, y).unwrap_err())),
                        }
                    }
                    Op::SubI { dst, a, b } => {
                        let (x, y) = (int!(a), int!(b));
                        match x.checked_sub(y) {
                            Some(v) => r!(dst) = Value::Int(v),
                            None => fail!(Fault::from(int::sub(x, y).unwrap_err())),
                        }
                    }
                    Op::MulI { dst, a, b } => {
                        let (x, y) = (int!(a), int!(b));
                        match x.checked_mul(y) {
                            Some(v) => r!(dst) = Value::Int(v),
                            None => fail!(Fault::from(int::mul(x, y).unwrap_err())),
                        }
                    }
                    Op::DivI { dst, a, b } => {
                        let v = tryf!(int::div(int!(a), int!(b)));
                        r!(dst) = Value::Int(v);
                    }
                    Op::RemI { dst, a, b } => {
                        let v = tryf!(int::rem(int!(a), int!(b)));
                        r!(dst) = Value::Int(v);
                    }
                    Op::AddIK { dst, a, k } => {
                        let x = int!(a);
                        match x.checked_add(k as i64) {
                            Some(v) => r!(dst) = Value::Int(v),
                            None => fail!(Fault::from(int::add(x, k as i64).unwrap_err())),
                        }
                    }
                    Op::SubIK { dst, a, k } => {
                        let x = int!(a);
                        match x.checked_sub(k as i64) {
                            Some(v) => r!(dst) = Value::Int(v),
                            None => fail!(Fault::from(int::sub(x, k as i64).unwrap_err())),
                        }
                    }
                    Op::IntOp { dst, a, b, op } => {
                        let (x, y) = (int!(a), int!(b));
                        let v = match op {
                            IntOp::Shl => tryf!(int::shl(x, y)),
                            IntOp::Shr => tryf!(int::shr(x, y)),
                            IntOp::And => x & y,
                            IntOp::Or => x | y,
                            IntOp::Xor => x ^ y,
                        };
                        r!(dst) = Value::Int(v);
                    }
                    Op::NegI { dst, a } => {
                        let v = tryf!(int::neg(int!(a)));
                        r!(dst) = Value::Int(v);
                    }
                    Op::BitNot { dst, a } => {
                        let v = !int!(a);
                        r!(dst) = Value::Int(v);
                    }
                    Op::AddF { dst, a, b } => {
                        let v = float!(a) + float!(b);
                        r!(dst) = Value::Float(v);
                    }
                    Op::SubF { dst, a, b } => {
                        let v = float!(a) - float!(b);
                        r!(dst) = Value::Float(v);
                    }
                    Op::MulF { dst, a, b } => {
                        let v = float!(a) * float!(b);
                        r!(dst) = Value::Float(v);
                    }
                    Op::DivF { dst, a, b } => {
                        let v = float!(a) / float!(b);
                        r!(dst) = Value::Float(v);
                    }
                    Op::RemF { dst, a, b } => {
                        let v = glass_runtime::num::float::rem(float!(a), float!(b));
                        r!(dst) = Value::Float(v);
                    }
                    Op::NegF { dst, a } => {
                        let v = -float!(a);
                        r!(dst) = Value::Float(v);
                    }
                    Op::Not { dst, a } => {
                        let v = !boolean!(a);
                        r!(dst) = Value::Bool(v);
                    }
                    Op::CmpI { dst, a, b, op } => {
                        let v = op.int(int!(a), int!(b));
                        r!(dst) = Value::Bool(v);
                    }
                    Op::CmpIK { dst, a, k, op } => {
                        let v = op.int(int!(a), k as i64);
                        r!(dst) = Value::Bool(v);
                    }
                    Op::CmpF { dst, a, b, op } => {
                        let v = op.float(float!(a), float!(b));
                        r!(dst) = Value::Bool(v);
                    }
                    Op::CmpV { dst, a, b, op } => {
                        let (x, y) = (&r!(a), &r!(b));
                        let v = match op {
                            Cmp::Eq => values_eq(x, y),
                            Cmp::Ne => !values_eq(x, y),
                            _ => match compare(x, y, false) {
                                Some(o) => match op {
                                    Cmp::Lt => o.is_lt(),
                                    Cmp::Le => o.is_le(),
                                    Cmp::Gt => o.is_gt(),
                                    _ => o.is_ge(),
                                },
                                None => false,
                            },
                        };
                        r!(dst) = Value::Bool(v);
                    }
                    Op::Concat {
                        dst,
                        a,
                        b,
                        kind,
                        mv,
                    } => {
                        let left = if mv { take!(a) } else { r!(a).clone() };
                        let v = concat(kind, left, &r!(b));
                        r!(dst) = v;
                    }
                    Op::Jmp { t } => pc = t as usize,
                    Op::JmpIf { c, t } => {
                        if boolean!(c) {
                            pc = t as usize;
                        }
                    }
                    Op::JmpIfNot { c, t } => {
                        if !boolean!(c) {
                            pc = t as usize;
                        }
                    }
                    Op::JCmpI { a, b, op, t } => {
                        if op.int(int!(a), int!(b)) {
                            pc = t as usize;
                        }
                    }
                    Op::JCmpIK { a, k, op, t } => {
                        if op.int(int!(a), k as i64) {
                            pc = t as usize;
                        }
                    }
                    Op::Switch { v, table } => {
                        let tag = match &r!(v) {
                            Value::Enum(t, _) => *t,
                            other => type_confusion("an enum", other),
                        };
                        let t = proto.switch_tables[table as usize]
                            .get(tag as usize)
                            .copied()
                            .unwrap_or(u32::MAX);
                        if t == u32::MAX {
                            fail!(Fault::panic(format!(
                                "internal error: no switch case for variant {tag}"
                            )));
                        }
                        pc = t as usize;
                    }
                    Op::SwitchInt { v, table } => {
                        let key = match &r!(v) {
                            Value::Int(i) => *i,
                            Value::Char(c) => *c as i64,
                            Value::Bool(b) => *b as i64,
                            other => type_confusion("Int, Char or Bool", other),
                        };
                        let (cases, default) = &proto.int_tables[table as usize];
                        pc = match cases.binary_search_by_key(&key, |c| c.0) {
                            Ok(i) => cases[i].1 as usize,
                            Err(_) => *default as usize,
                        };
                    }
                    Op::Ret { src } => {
                        let v = take!(src);
                        let f = self.frames.pop().expect("frame");
                        let selfv = if let Ret::Writeback(_) = f.ret {
                            take!(0)
                        } else {
                            Value::Uninit
                        };
                        let n = proto.nregs as usize;
                        for x in &mut self.regs[base..base + n] {
                            *x = Value::Uninit;
                        }
                        if let Ret::Writeback(site) = f.ret {
                            let cf = self.frames.last().expect("caller");
                            let (cbase, cproto) =
                                (cf.base as usize, &prog.protos[cf.proto as usize]);
                            let s = &cproto.callmut_sites[site as usize];
                            let place = &cproto.places[s.place as usize];
                            match place_mut(&mut self.regs, cbase, place, types, false) {
                                Ok(slot) => *slot = selfv,
                                Err(fault) => return Exit::Fail(self.failure(fault)),
                            }
                            if let Some(d) = s.dst {
                                self.regs[cbase + d as usize] = v;
                            }
                            continue 'frame;
                        }
                        match self.deliver(f.ret, v) {
                            None => continue 'frame,
                            Some(exit) => return exit,
                        }
                    }
                    Op::Call {
                        dst,
                        func,
                        base: cb,
                    } => {
                        self.frames[fi].pc = pc as u32;
                        let nb = base + cb as usize;
                        if let Err(f) =
                            self.push_fn(func, nb, Ret::Reg((base + dst as usize) as u32))
                        {
                            fail!(f);
                        }
                        continue 'frame;
                    }
                    Op::CallClosure {
                        dst,
                        f,
                        base: cb,
                        n,
                    } => {
                        self.frames[fi].pc = pc as u32;
                        let nb = base + cb as usize;
                        let args: Vec<Value> = (0..n as usize)
                            .map(|i| std::mem::take(&mut self.regs[nb + i]))
                            .collect();
                        let callee = r!(f).clone();
                        if let Err(e) = self.push_closure(
                            &callee,
                            args,
                            nb,
                            Ret::Reg((base + dst as usize) as u32),
                        ) {
                            fail!(e);
                        }
                        continue 'frame;
                    }
                    Op::Intr { dst, site } => {
                        let s = &proto.intr_sites[site as usize];
                        let nb = base + s.base as usize;
                        let mut args: [Value; 5] = Default::default();
                        for (i, a) in args.iter_mut().enumerate().take(s.n as usize) {
                            *a = std::mem::take(&mut self.regs[nb + i]);
                        }
                        let out = match self.intrinsic(s, &mut args[..s.n as usize]) {
                            Ok(o) => o,
                            Err(f) => fail!(f),
                        };
                        let dst_abs = base + dst as usize;
                        match out {
                            IOut::Val(v) => self.regs[dst_abs] = v,
                            IOut::Native(nat) => {
                                self.frames[fi].pc = pc as u32;
                                let nbase = base + proto.call_area as usize;
                                if let Err(f) = self.push_native(
                                    nat,
                                    nbase,
                                    Ret::Reg(dst_abs as u32),
                                    pid as u32,
                                ) {
                                    fail!(f);
                                }
                                continue 'frame;
                            }
                            IOut::Sleep(ms) => {
                                self.regs[dst_abs] = Value::Unit;
                                self.frames[fi].pc = pc as u32;
                                if self.sleep(ms) {
                                    return Exit::Switch;
                                }
                            }
                            IOut::Block(job) => {
                                self.frames[fi].pc = pc as u32;
                                match self.blocking(job, dst_abs as u32) {
                                    Ok(Some(v)) => self.regs[dst_abs] = v,
                                    Ok(None) => return Exit::Switch,
                                    Err(f) => fail!(f),
                                }
                            }
                        }
                        if s.intr.effect().is_some() && self.sched.should_yield(self.atomic_depth) {
                            self.frames[fi].pc = pc as u32;
                            self.sched.yield_current();
                            return Exit::Switch;
                        }
                    }
                    Op::CallMut { site } => {
                        let s = &proto.callmut_sites[site as usize];
                        let place = &proto.places[s.place as usize];
                        let nb = base + s.base as usize;
                        match &s.callee {
                            CMutCallee::Func(func) => {
                                let slot =
                                    match place_mut(&mut self.regs, base, place, types, false) {
                                        Ok(slot) => slot,
                                        Err(f) => fail!(f),
                                    };
                                let v = std::mem::take(slot);
                                self.regs[nb] = v;
                                self.frames[fi].pc = pc as u32;
                                if let Err(f) = self.push_fn(*func, nb, Ret::Writeback(site)) {
                                    fail!(f);
                                }
                                continue 'frame;
                            }
                            CMutCallee::Intrinsic(i) => {
                                let mut args: [Value; 4] = Default::default();
                                for (k, a) in args.iter_mut().enumerate().take(s.n as usize) {
                                    *a = std::mem::take(&mut self.regs[nb + k]);
                                }
                                let out = match self.mut_intrinsic(
                                    *i,
                                    base,
                                    place,
                                    &mut args[..s.n as usize],
                                    s.place,
                                ) {
                                    Ok(o) => o,
                                    Err(f) => fail!(f),
                                };
                                match out {
                                    IOut::Val(v) => {
                                        if let Some(d) = s.dst {
                                            r!(d) = v;
                                        }
                                    }
                                    IOut::Native(nat) => {
                                        self.frames[fi].pc = pc as u32;
                                        let ret = match s.dst {
                                            Some(d) => Ret::Reg((base + d as usize) as u32),
                                            None => Ret::Discard,
                                        };
                                        let nbase = base + proto.call_area as usize;
                                        if let Err(f) =
                                            self.push_native(nat, nbase, ret, pid as u32)
                                        {
                                            fail!(f);
                                        }
                                        continue 'frame;
                                    }
                                    IOut::Sleep(_) | IOut::Block(_) => {
                                        unreachable!("a blocking mutating intrinsic")
                                    }
                                }
                            }
                        }
                    }
                    Op::MakeRecord { dst, base: b, n } => {
                        let items = self.take_range(base + b as usize, n as usize);
                        r!(dst) = Value::Record(Rc::new(Obj(items)));
                    }
                    Op::MakeVariant {
                        dst,
                        tag,
                        base: b,
                        n,
                    } => {
                        let v = if n == 0 {
                            Value::Enum(tag as u32, None)
                        } else {
                            Value::Enum(
                                tag as u32,
                                Some(Rc::new(Obj(self.take_range(base + b as usize, n as usize)))),
                            )
                        };
                        r!(dst) = v;
                    }
                    Op::MakeList { dst, base: b, n } => {
                        let items = self.take_range(base + b as usize, n as usize);
                        r!(dst) = Value::List(Rc::new(Obj(items)));
                    }
                    Op::MakeMap { dst, base: b, n } => {
                        let items = self.take_range(base + b as usize, 2 * n as usize);
                        let mut m =
                            MapObj::with_capacity_and_hasher(n as usize, Default::default());
                        let mut it = items.into_iter();
                        while let (Some(k), Some(v)) = (it.next(), it.next()) {
                            m.insert(k, v);
                        }
                        r!(dst) = Value::Map(Rc::new(m));
                    }
                    Op::MakeClosure {
                        dst,
                        func,
                        base: b,
                        n,
                    } => {
                        let captures = self.take_range(base + b as usize, n as usize);
                        r!(dst) = Value::Closure(Rc::new(Closure { func, captures }));
                    }
                    Op::GetField { dst, src, i } => {
                        let v = r!(src).fields()[i as usize].clone();
                        r!(dst) = v;
                    }
                    Op::GetIndex { dst, list, idx } => {
                        let i = int!(idx);
                        let items = r!(list).as_list();
                        match usize::try_from(i).ok().and_then(|u| items.get(u)) {
                            Some(v) => {
                                let v = v.clone();
                                r!(dst) = v;
                            }
                            None => fail!(index_fault(i, items.len())),
                        }
                    }
                    Op::GetTag { dst, src } => {
                        let t = match &r!(src) {
                            Value::Enum(t, _) => *t,
                            other => type_confusion("an enum", other),
                        };
                        r!(dst) = Value::Int(t as i64);
                    }
                    Op::ListLen { dst, src } => {
                        let n = r!(src).as_list().len();
                        r!(dst) = Value::Int(n as i64);
                    }
                    Op::ReadPlace { dst, place } => {
                        let v = match read_place(
                            &self.regs,
                            base,
                            &proto.places[place as usize],
                            types,
                        ) {
                            Ok(v) => v,
                            Err(f) => fail!(f),
                        };
                        r!(dst) = v;
                    }
                    Op::SetField { obj, i, src, mv } => {
                        let v = if mv { take!(src) } else { r!(src).clone() };
                        match &mut r!(obj) {
                            Value::Record(rc) => Rc::make_mut(rc).0[i as usize] = v,
                            other => type_confusion("a struct or tuple", other),
                        }
                    }
                    Op::SetIndex { list, idx, src, mv } => {
                        let i = int!(idx);
                        let v = if mv { take!(src) } else { r!(src).clone() };
                        match &mut r!(list) {
                            Value::List(rc) => {
                                let len = rc.0.len();
                                match usize::try_from(i).ok().filter(|u| *u < len) {
                                    Some(u) => Rc::make_mut(rc).0[u] = v,
                                    None => fail!(index_fault(i, len)),
                                }
                            }
                            other => type_confusion("List", other),
                        }
                    }
                    Op::StorePlace { place, src, mv } => {
                        let v = if mv { take!(src) } else { r!(src).clone() };
                        match place_mut(
                            &mut self.regs,
                            base,
                            &proto.places[place as usize],
                            types,
                            true,
                        ) {
                            Ok(slot) => *slot = v,
                            Err(f) => fail!(f),
                        }
                    }
                    Op::ModifyPlace { place, src, op } => {
                        let rhs = r!(src).clone();
                        let slot = match place_mut(
                            &mut self.regs,
                            base,
                            &proto.places[place as usize],
                            types,
                            false,
                        ) {
                            Ok(slot) => slot,
                            Err(f) => fail!(f),
                        };
                        let old = std::mem::take(slot);
                        match eval_binop(op, old, rhs) {
                            Ok(v) => *slot = v,
                            Err(p) => fail!(Fault::from(p)),
                        }
                    }
                    Op::ListPush { list, src, mv } => {
                        let v = if mv { take!(src) } else { r!(src).clone() };
                        match &mut r!(list) {
                            Value::List(rc) => Rc::make_mut(rc).0.push(v),
                            other => type_confusion("List", other),
                        }
                    }
                    Op::Interp { dst, site } => {
                        let mut s = String::new();
                        for part in &proto.interp_sites[site as usize] {
                            match part {
                                CPart::Lit(t) => s.push_str(t),
                                CPart::Show(rg, ty) => {
                                    write_show(&mut s, types, &r!(*rg), *ty, true, usize::MAX);
                                    r!(*rg) = Value::Uninit;
                                }
                            }
                        }
                        r!(dst) = Value::str(s);
                    }
                    Op::Chain { dst, site } => {
                        let cs = &proto.chain_sites[site as usize];
                        let nat = crate::native::chain_from_site(&mut self.regs, base, cs);
                        self.frames[fi].pc = pc as u32;
                        let nbase = base + proto.call_area as usize;
                        if let Err(f) = self.push_native(
                            nat,
                            nbase,
                            Ret::Reg((base + dst as usize) as u32),
                            pid as u32,
                        ) {
                            fail!(f);
                        }
                        continue 'frame;
                    }
                    Op::Check { c, site } => {
                        if !boolean!(c) {
                            let fault =
                                self.check_fault(proto, base, &proto.check_sites[site as usize]);
                            fail!(fault);
                        }
                    }
                    Op::CheckInv { place } => {
                        let cp = &proto.places[place as usize];
                        if let Type::Struct(_) = types.get(cp.ty) {
                            let d = types.struct_def(cp.ty);
                            if !d.invariants.is_empty() {
                                let v = match read_place(&self.regs, base, cp, types) {
                                    Ok(v) => v,
                                    Err(f) => fail!(f),
                                };
                                let nat = crate::native::invariants(v, cp.ty, types);
                                self.frames[fi].pc = pc as u32;
                                let nbase = base + proto.call_area as usize;
                                if let Err(f) =
                                    self.push_native(nat, nbase, Ret::Discard, pid as u32)
                                {
                                    fail!(f);
                                }
                                continue 'frame;
                            }
                        }
                    }
                    Op::ScopeEnter { dst } => {
                        let s = self.sched.open_scope(false);
                        r!(dst) = Value::Scope(s);
                    }
                    Op::ScopeExit { scope, cancel } => {
                        let s = match &r!(scope) {
                            Value::Scope(s) => *s,
                            other => type_confusion("a scope", other),
                        };
                        match self.scope_exit(s, cancel) {
                            Ok(true) => {}
                            Ok(false) => {
                                // Blocked: run this instruction again when woken.
                                self.frames[fi].pc = (pc - 1) as u32;
                                return Exit::Switch;
                            }
                            Err(failure) => {
                                self.frames[fi].pc = pc as u32;
                                return Exit::Fail(self.wrap_child_failure(failure));
                            }
                        }
                    }
                    Op::Spawn { dst, scope, body } => {
                        let s = match &r!(scope) {
                            Value::Scope(s) => *s,
                            other => type_confusion("a scope", other),
                        };
                        let body = r!(body).clone();
                        let t = match self.spawn(s, body) {
                            Ok(t) => t,
                            Err(f) => fail!(f),
                        };
                        r!(dst) = Value::Task(t);
                        if self.sched.should_yield(self.atomic_depth) {
                            self.frames[fi].pc = pc as u32;
                            self.sched.yield_current();
                            return Exit::Switch;
                        }
                    }
                    Op::Join { dst, task } => {
                        let t = match &r!(task) {
                            Value::Task(t) => *t,
                            other => type_confusion("a task", other),
                        };
                        match self.join(t) {
                            Ok(Some(v)) => r!(dst) = v,
                            Ok(None) => {
                                self.frames[fi].pc = (pc - 1) as u32;
                                return Exit::Switch;
                            }
                            Err(failure) => {
                                self.frames[fi].pc = pc as u32;
                                return Exit::Fail(self.wrap_child_failure(failure));
                            }
                        }
                    }
                    Op::Dbg { dst, src, site } => {
                        let d = &proto.dbg_sites[site as usize];
                        let shown = crate::show::show_quoted(types, &r!(src), d.ty);
                        let loc = self.location_text(proto, pc - 1);
                        self.rt
                            .stdio
                            .eprint(&format!("{loc}: {} = {shown}", d.text));
                        let v = r!(src).clone();
                        r!(dst) = v;
                    }
                    Op::Panic { msg, todo } => {
                        let m = r!(msg).as_str().to_string();
                        if todo {
                            let text = if m.is_empty() {
                                "reached a todo() hole".to_string()
                            } else {
                                format!("todo: {m}")
                            };
                            fail!(Fault::new("R0007", text));
                        }
                        fail!(Fault::panic(m));
                    }
                    Op::Unreachable => {
                        if proto.missing {
                            fail!(Fault::panic(format!(
                                "internal error: function `{}` has no body",
                                proto.name
                            )));
                        }
                        fail!(Fault::panic(
                            "internal error: reached code marked unreachable"
                        ));
                    }
                }
            }
        }
    }

    pub(crate) fn take_range(&mut self, start: usize, n: usize) -> Vec<Value> {
        self.regs[start..start + n]
            .iter_mut()
            .map(std::mem::take)
            .collect()
    }

    /// `main.gls:3` for instruction `pc` of `proto`.
    fn location_text(&self, proto: &Proto, pc: usize) -> String {
        match proto.file {
            Some(f) => {
                let file = self.prog.module.file(f);
                let p = file.position(proto.spans.get(pc).copied().unwrap_or_default().start);
                format!("{}:{}", file.name, p.line)
            }
            None => proto.name.clone(),
        }
    }

    fn check_fault(&self, proto: &Proto, base: usize, site: &CheckSite) -> Fault {
        let types = &self.prog.module.types;
        match &site.kind {
            CheckKind::Requires { clause } => {
                let mut f = Fault::new(
                    "R0006",
                    format!("contract violated: `{}` requires `{clause}`", proto.name),
                );
                f.notes.push(format!(
                    "the caller of `{}` passed arguments that break its precondition",
                    proto.name
                ));
                f.blame = Blame::Caller;
                f
            }
            CheckKind::Ensures { clause } => Fault::new(
                "R0006",
                format!("contract violated: `{}` ensures `{clause}`", proto.name),
            )
            .note(format!(
                "`{}` returned a result that breaks its postcondition",
                proto.name
            )),
            CheckKind::Invariant { type_name, clause } => Fault::new(
                "R0006",
                format!("contract violated: invariant `{clause}` of `{type_name}`"),
            )
            .note("the value was built or changed here"),
            CheckKind::Assert(info) => {
                let mut f = Fault::new("R0011", format!("assertion failed: `{}`", info.text));
                for (part, (r, ty)) in info.parts.iter().zip(site.parts.iter()) {
                    let v = &self.regs[base + *r as usize];
                    let shown = if v.is_uninit() {
                        "not evaluated".to_string()
                    } else {
                        show_limited(types, v, *ty, 300)
                    };
                    f.notes.push(format!("`{}` = {shown}", part.text));
                }
                if let Some((l, r)) = info.eq_sides {
                    if let (Some((lr, lt)), Some((rr, rt))) = (site.parts.get(l), site.parts.get(r))
                    {
                        let (a, b) = (
                            &self.regs[base + *lr as usize],
                            &self.regs[base + *rr as usize],
                        );
                        if !a.is_uninit() && !b.is_uninit() {
                            f.notes.push(crate::native::eq_diff(types, a, *lt, b, *rt));
                        }
                    }
                }
                f
            }
        }
    }

    /// Adds the location and stack trace to a fault.
    pub(crate) fn failure(&self, fault: Fault) -> Failure {
        if let Blame::Exit(code) = fault.blame {
            return Failure::Exit(code);
        }
        let prog = &self.prog;
        let types = &prog.module.types;
        let mut report = PanicReport::new(fault.code, fault.message);
        report.notes = fault.notes;
        let mut located = false;
        let mut skip_first = fault.blame == Blame::Caller;
        // A deep stack (a runaway recursion) shows its inside and its outside, not a
        // million identical lines.
        let n = self.frames.len();
        if n > TRACE_HEAD + TRACE_TAIL {
            report.omitted = n - TRACE_HEAD - TRACE_TAIL;
        }
        for (depth, fr) in self.frames.iter().rev().enumerate() {
            if report.omitted > 0 && depth >= TRACE_HEAD && depth < n - TRACE_TAIL {
                continue;
            }
            let proto = &prog.protos[fr.proto as usize];
            if let Some(n) = &fr.native {
                report.trace.push(TraceFrame {
                    function: n.name().to_string(),
                    file: None,
                    span: Default::default(),
                    args: Vec::new(),
                });
                continue;
            }
            let pc = (fr.pc as usize).saturating_sub(1);
            let span = proto.spans.get(pc).copied().unwrap_or_default();
            let file = proto.file.map(|f| prog.module.file(f).clone());
            let mut args = Vec::new();
            if self.opts.trace_args {
                for (i, (name, ty)) in proto.params.iter().enumerate() {
                    let v = self
                        .regs
                        .get(fr.base as usize + i)
                        .cloned()
                        .unwrap_or_default();
                    let shown = if v.is_uninit() {
                        "<moved>".to_string()
                    } else {
                        show_limited(types, &v, *ty, 80)
                    };
                    args.push((name.clone(), shown));
                }
            }
            if !located {
                if skip_first {
                    skip_first = false;
                } else {
                    report.file = file.clone();
                    report.span = span;
                    located = true;
                }
            }
            report.trace.push(TraceFrame {
                function: proto.name.clone(),
                file,
                span,
                args,
            });
        }
        Failure::Panic(Box::new(report))
    }
}

pub(crate) fn index_fault(i: i64, len: usize) -> Fault {
    Fault::from(Panic::index(format!(
        "index {i} is out of range for a list of length {len}"
    )))
}

thread_local! {
    static CONCAT_COPIES: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

/// How many times, on this thread, `a + b` on a non-empty String or List had to copy its
/// left side because something else still held it. Appending in a loop to a value nothing
/// else holds (`xs = xs + [x]`, `xs += [x]`, `m.update(k, [], fn(g) => g + [x])`) must not
/// copy, or building it is quadratic; tests use this counter to check that.
pub fn concat_copies() -> u64 {
    CONCAT_COPIES.with(|c| c.get())
}

fn note_concat_copy() {
    CONCAT_COPIES.with(|c| c.set(c.get() + 1));
}

thread_local! {
    static LIST_COPIES: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

/// How many times, on this thread, an operation that consumes a List (`sorted`,
/// `sorted_by`, `reversed`, `unique`) had to copy it because something else still held it.
/// `xs = xs.sorted()` on a list nothing else holds must not copy; tests check this.
pub fn list_copies() -> u64 {
    LIST_COPIES.with(|c| c.get())
}

pub(crate) fn note_list_copy() {
    LIST_COPIES.with(|c| c.set(c.get() + 1));
}

/// `a + b` on String, List or Bytes. A unique left side grows in place.
pub(crate) fn concat(kind: ConcatKind, left: Value, right: &Value) -> Value {
    match (kind, left) {
        (ConcatKind::Str, Value::Str(mut rc)) => {
            let r = right.as_gstr();
            if rc.is_empty() {
                return Value::Str(Rc::new(r.clone()));
            }
            if Rc::strong_count(&rc) > 1 {
                note_concat_copy();
            }
            Rc::make_mut(&mut rc).push_str(r.as_str());
            Value::Str(rc)
        }
        (ConcatKind::List, Value::List(mut rc)) => {
            let r = right.as_list();
            match Rc::get_mut(&mut rc) {
                Some(obj) => {
                    obj.0.extend(r.iter().cloned());
                    Value::List(rc)
                }
                None => {
                    // Shared: copy both sides into one new buffer.
                    if !rc.0.is_empty() {
                        note_concat_copy();
                    }
                    let mut items = Vec::with_capacity(rc.0.len() + r.len());
                    items.extend(rc.0.iter().cloned());
                    items.extend(r.iter().cloned());
                    Value::list(items)
                }
            }
        }
        (ConcatKind::Bytes, Value::Bytes(b)) => Value::Bytes(b.concat(right.as_bytes().as_slice())),
        (_, other) => type_confusion("String, List or Bytes", &other),
    }
}

impl Vm {
    /// Whether the running test is over its time limit.
    pub(crate) fn past_deadline(&self) -> bool {
        self.deadline.is_some_and(|d| Instant::now() >= d)
    }

    /// How long the VM may block waiting for an event: `want`, cut short by the deadline.
    pub(crate) fn bounded_wait(&self, want: Option<Duration>) -> Option<Duration> {
        match (self.deadline, want) {
            (None, w) => w,
            (Some(d), w) => {
                let left = d.saturating_duration_since(Instant::now());
                Some(w.map_or(left, |w| w.min(left)))
            }
        }
    }

    /// The T0004 fault for a test over its limit, raised where the running task is.
    pub(crate) fn timeout_fault(&mut self) -> Fault {
        let ms = self.opts.test_timeout.map(|d| d.as_millis()).unwrap_or(0);
        let mut f = Fault::new("T0004", format!("the test ran longer than {ms} ms"));
        if self.io.has_sources() {
            f = f.note("`serve` runs until its scope is cancelled: leave the scope with `return` once the client is done, or test the handler function directly");
        }
        f.note("raise the limit with `glass test --timeout-ms N`")
    }

    /// [`Vm::timeout_fault`] as a report, for a deadline found while no task is running.
    pub(crate) fn timeout_report(&mut self) -> Box<PanicReport> {
        let f = self.timeout_fault();
        let mut r = PanicReport::new(f.code, f.message);
        r.notes = f.notes;
        Box::new(r)
    }
}
