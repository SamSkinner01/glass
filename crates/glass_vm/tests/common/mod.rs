//! Helpers shared by the VM's integration tests.
#![allow(dead_code)]

use glass_ir::*;
use glass_runtime::io::Stdio;
use glass_runtime::Runtime;
use glass_vm::{Program, Vm, VmOptions};
use std::rc::Rc;

/// A VM with captured stdio and a frozen clock (the `glass test` runtime).
pub fn vm_with(m: Module, opts: VmOptions) -> Vm {
    let prog = Rc::new(Program::new(m).unwrap_or_else(|e| panic!("{e}")));
    let rt = Runtime::for_test(&[] as &[&str], 7)
        .expect("runtime")
        .with_stdio(Stdio::captured(""));
    Vm::new(prog, rt, opts)
}

pub fn vm(m: Module) -> Vm {
    vm_with(m, VmOptions::default())
}

pub fn stdout(vm: &Vm) -> String {
    vm.runtime().stdio.take_stdout()
}

pub fn stderr(vm: &Vm) -> String {
    vm.runtime().stdio.take_stderr()
}

/// `fn fib(n: Int) -> Int`, recursive.
pub fn add_fib(m: &mut Module) -> FuncId {
    let fib = m.declare_fn("fib", &[("n", TypeId::INT)], TypeId::INT);
    let mut b = m.build(fib);
    let n = b.param(0);
    let small = b.binary(BinOp::LtInt, n, 2);
    let (base, rec) = (b.new_block(), b.new_block());
    b.branch(Operand::mv(small), base, rec);
    b.switch_to(base);
    b.ret(n);
    b.switch_to(rec);
    let n1 = b.binary(BinOp::SubInt, n, 1);
    let a = b.call(fib, vec![Operand::mv(n1)]);
    let n2 = b.binary(BinOp::SubInt, n, 2);
    let c = b.call(fib, vec![Operand::mv(n2)]);
    let sum = b.binary(BinOp::AddInt, Operand::mv(a), Operand::mv(c));
    b.ret(Operand::mv(sum));
    b.finish();
    fib
}

/// A `while cond { body }` loop: `cond` builds the condition in the header block, `body`
/// fills the body. Leaves the builder in the exit block.
pub fn while_loop(
    b: &mut FnBuilder<'_>,
    cond: impl FnOnce(&mut FnBuilder<'_>) -> Local,
    body: impl FnOnce(&mut FnBuilder<'_>),
) {
    let (head, body_bb, exit) = (b.new_block(), b.new_block(), b.new_block());
    b.goto(head);
    b.switch_to(head);
    let c = cond(b);
    b.branch(Operand::mv(c), body_bb, exit);
    b.switch_to(body_bb);
    body(b);
    b.goto(head);
    b.switch_to(exit);
}

/// `for i in 0..n { body(i) }` with a fresh counter local.
pub fn for_range(
    b: &mut FnBuilder<'_>,
    n: impl Into<Operand>,
    body: impl FnOnce(&mut FnBuilder<'_>, Local),
) {
    let n = n.into();
    let i = b.local(TypeId::INT, "i");
    b.copy(i, 0);
    while_loop(
        b,
        |b| b.binary(BinOp::LtInt, i, n),
        |b| {
            body(b, i);
            b.assign(
                i,
                Rvalue::Binary(BinOp::AddInt, Operand::Copy(i), Operand::int(1)),
            );
        },
    );
}

pub fn lit(s: &str) -> InterpPart {
    InterpPart::Lit(s.to_string())
}

pub fn sh(l: Local) -> InterpPart {
    InterpPart::Show(Operand::Copy(l))
}

/// `print(value)`.
pub fn print(b: &mut FnBuilder<'_>, v: impl Into<Operand>) {
    b.intrinsic_eval(Intrinsic::Print, vec![v.into()]);
}

/// A file and a function signature located in it.
pub fn file(m: &mut Module, text: &str) -> FileId {
    m.add_file(SourceFile::new("main.gls", text))
}

/// The span of the first occurrence of `needle` in `text`.
pub fn span_of(text: &str, needle: &str) -> Span {
    let i = text
        .find(needle)
        .unwrap_or_else(|| panic!("{needle:?} not in source"));
    Span::new(i, i + needle.len())
}

/// A VM with the `glass run` runtime (real clock, the given `--allow` grants) and captured
/// stdio.
pub fn vm_real(m: Module, flags: &[&str], opts: VmOptions) -> Vm {
    let prog = Rc::new(Program::new(m).unwrap_or_else(|e| panic!("{e}")));
    let rt = Runtime::for_run(flags)
        .expect("runtime")
        .with_stdio(Stdio::captured(""));
    Vm::new(prog, rt, opts)
}

/// Declares and builds a lambda `name(params) -> ret` with captures.
pub fn lambda_fn(
    m: &mut Module,
    name: &str,
    params: Vec<(&str, TypeId)>,
    caps: Vec<(&str, TypeId)>,
    ret: TypeId,
    body: impl FnOnce(&mut FnBuilder<'_>),
) -> FuncId {
    let sig = FnSig::new(
        name,
        params
            .into_iter()
            .map(|(n, t)| (n.to_string(), t))
            .collect(),
        ret,
    )
    .captures(caps.into_iter().map(|(n, t)| (n.to_string(), t)).collect());
    let f = m.declare(sig);
    let mut b = m.build(f);
    body(&mut b);
    b.finish();
    f
}

/// `time.sleep(ms)`.
pub fn sleep_ms(b: &mut FnBuilder<'_>, ms: impl Into<Operand>) {
    b.intrinsic_eval(Intrinsic::TimeSleep, vec![ms.into()]);
}

/// `fn(n: Int) -> Int { n + 1 }`, for `Atom.update`.
pub fn add_inc(m: &mut Module) -> FuncId {
    lambda_fn(
        m,
        "inc",
        vec![("n", TypeId::INT)],
        vec![],
        TypeId::INT,
        |b| {
            let n = b.param(0);
            let r = b.binary(BinOp::AddInt, n, 1);
            b.ret(r);
        },
    )
}

/// `if cond { panic(message) }`, leaving the builder after the `if`.
pub fn panic_if(b: &mut FnBuilder<'_>, cond: Local, message: &str) {
    let (yes, no) = (b.new_block(), b.new_block());
    b.branch(Operand::mv(cond), yes, no);
    b.switch_to(yes);
    b.panic(PanicKind::Explicit, message);
    b.switch_to(no);
}

/// A TCP port that was free a moment ago.
pub fn free_port() -> u16 {
    let l = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
    l.local_addr().expect("addr").port()
}

/// Peak resident set size of this process, in MiB (Linux; `None` elsewhere).
pub fn peak_rss_mib() -> Option<f64> {
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    let line = status.lines().find(|l| l.starts_with("VmHWM:"))?;
    let kb: f64 = line.split_whitespace().nth(1)?.parse().ok()?;
    Some(kb / 1024.0)
}
