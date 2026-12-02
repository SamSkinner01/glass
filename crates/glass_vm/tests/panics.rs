//! Panics: codes, locations, stack traces with arguments, contracts with blame, holes,
//! `expect`, power-assert, invariants, and deep recursion without a Rust stack overflow.

mod common;
use common::*;
use glass_ir::*;
use glass_vm::{Failure, PanicReport, Value, VmOptions};

fn panic_of(r: Result<Value, Failure>) -> Box<PanicReport> {
    match r {
        Err(Failure::Panic(p)) => p,
        other => panic!("expected a panic, got {other:?}"),
    }
}

const SRC: &str = "fn add(a: Int, b: Int) -> Int { a + b }\nfn main() -> Int { add(Int.MAX, 1) }\n";

#[test]
fn overflow_reports_location_and_trace_with_args() {
    let mut m = Module::new();
    let file = file(&mut m, SRC);
    let add = m.declare(
        FnSig::new(
            "add",
            vec![("a".into(), TypeId::INT), ("b".into(), TypeId::INT)],
            TypeId::INT,
        )
        .at(file, span_of(SRC, "fn add")),
    );
    {
        let mut b = m.build(add);
        let (x, y) = (b.param(0), b.param(1));
        b.at(span_of(SRC, "a + b"));
        let s = b.binary(BinOp::AddInt, x, y);
        b.ret(s);
        b.finish();
    }
    let main = m.declare(FnSig::new("main", vec![], TypeId::INT).at(file, span_of(SRC, "fn main")));
    {
        let mut b = m.build(main);
        b.at(span_of(SRC, "add(Int.MAX, 1)"));
        let r = b.call(add, vec![i64::MAX.into(), 1.into()]);
        b.ret(r);
        b.finish();
    }
    let mut vm = vm(m);
    let p = panic_of(vm.call(main, vec![]));
    assert_eq!(p.code, "R0002");
    assert!(
        p.message.contains("9223372036854775807 + 1"),
        "{}",
        p.message
    );
    assert_eq!(p.location().as_deref(), Some("main.gls:1:33"));
    assert_eq!(p.trace.len(), 2);
    assert_eq!(p.trace[0].function, "add");
    assert_eq!(
        p.trace[0].args,
        vec![
            ("a".to_string(), "9223372036854775807".to_string()),
            ("b".to_string(), "1".to_string())
        ]
    );
    assert_eq!(p.trace[1].function, "main");
    assert_eq!(p.trace[1].location().as_deref(), Some("main.gls:2:20"));
    let text = p.render();
    assert!(
        text.contains("R0002") && text.contains("add(a: 9223372036854775807, b: 1)"),
        "{text}"
    );
    let d = p.to_diagnostic();
    assert_eq!(d.code, "R0002");
}

#[test]
fn index_out_of_bounds_and_missing_key() {
    let mut m = Module::new();
    let mt = m.types.map(TypeId::STRING, TypeId::INT);
    let get = m.declare_fn("get", &[("i", TypeId::INT)], TypeId::INT);
    {
        let mut b = m.build(get);
        let i = b.param(0);
        let xs = b.list(TypeId::INT, vec![1.into(), 2.into(), 3.into()]);
        let v = b.read(Place::local(xs).index(i));
        b.ret(v);
        b.finish();
    }
    let key = m.declare_fn("key", &[("m", mt)], TypeId::INT);
    {
        let mut b = m.build(key);
        let mm = b.param(0);
        let v = b.read(Place::local(mm).key("nope"));
        b.ret(v);
        b.finish();
    }
    let mut vm = vm(m);
    assert_eq!(vm.call(get, vec![Value::Int(2)]).unwrap(), Value::Int(3));
    let p = panic_of(vm.call(get, vec![Value::Int(5)]));
    assert_eq!(p.code, "R0003");
    assert_eq!(p.message, "index 5 is out of range for a list of length 3");
    let p = panic_of(vm.call(get, vec![Value::Int(-1)]));
    assert_eq!(p.code, "R0003");
    let p = panic_of(vm.call(key, vec![Value::map(Default::default())]));
    assert_eq!(p.code, "R0004");
    assert!(p.message.contains("\"nope\""), "{}", p.message);
}

/// `fn depth(n: Int) -> Int { if n == 0 { 0 } else { depth(n - 1) + 1 } }`
fn add_depth(m: &mut Module) -> FuncId {
    let f = m.declare_fn("depth", &[("n", TypeId::INT)], TypeId::INT);
    let mut b = m.build(f);
    let n = b.param(0);
    let z = b.binary(BinOp::EqInt, n, 0);
    let (base, rec) = (b.new_block(), b.new_block());
    b.branch(Operand::mv(z), base, rec);
    b.switch_to(base);
    b.ret(0);
    b.switch_to(rec);
    let n1 = b.binary(BinOp::SubInt, n, 1);
    let d = b.call(f, vec![Operand::mv(n1)]);
    let r = b.binary(BinOp::AddInt, Operand::mv(d), 1);
    b.ret(r);
    b.finish();
    f
}

#[test]
fn deep_recursion_uses_no_rust_stack() {
    // Run on a small Rust stack to prove Glass calls don't recurse in Rust.
    let r = std::thread::Builder::new()
        .stack_size(256 * 1024)
        .spawn(move || {
            let mut m = Module::new();
            let depth = add_depth(&mut m);
            let mut vm = vm(m);
            vm.call(depth, vec![Value::Int(100_000)])
                .map(|v| v.as_int())
                .map_err(|e| e.to_string())
        })
        .unwrap()
        .join()
        .unwrap();
    assert_eq!(r, Ok(100_000));
}

#[test]
fn runaway_recursion_is_a_stack_overflow_panic() {
    let mut m = Module::new();
    let depth = add_depth(&mut m);
    let mut vm = vm_with(
        m,
        VmOptions {
            max_frames: 10_000,
            ..VmOptions::default()
        },
    );
    let p = panic_of(vm.call(depth, vec![Value::Int(-1)]));
    assert_eq!(p.code, "R0012");
    // The report keeps the innermost 20 and outermost 10 frames, not all 10,000.
    assert_eq!(p.trace.len(), 30);
    assert_eq!(p.omitted, 10_000 - 30);
    let text = p.trace_text();
    assert!(
        text.contains("  19: ")
            && text.contains("... 9970 frames omitted ...")
            && text.contains("  9990: "),
        "{text}"
    );
    assert!(!text.contains("  20: "), "{text}");
}

const CONTRACT_SRC: &str =
    "fn isqrt(n: Int) -> Int requires n >= 0 { n }\nfn main() -> Int { isqrt(-4) }\n";

#[test]
fn requires_blames_the_caller() {
    let mut m = Module::new();
    let file = file(&mut m, CONTRACT_SRC);
    let isqrt = m.declare(
        FnSig::new("isqrt", vec![("n".into(), TypeId::INT)], TypeId::INT)
            .at(file, span_of(CONTRACT_SRC, "fn isqrt")),
    );
    {
        let mut b = m.build(isqrt);
        let n = b.param(0);
        b.at(span_of(CONTRACT_SRC, "n >= 0"));
        let ok = b.binary(BinOp::GeInt, n, 0);
        b.check(
            Operand::mv(ok),
            CheckKind::Requires {
                clause: "n >= 0".into(),
            },
        );
        b.ret(n);
        b.finish();
    }
    let main = m.declare(
        FnSig::new("main", vec![], TypeId::INT).at(file, span_of(CONTRACT_SRC, "fn main")),
    );
    {
        let mut b = m.build(main);
        b.at(span_of(CONTRACT_SRC, "isqrt(-4)"));
        let r = b.call(isqrt, vec![(-4).into()]);
        b.ret(r);
        b.finish();
    }
    let mut vm = vm(m);
    let p = panic_of(vm.call(main, vec![]));
    assert_eq!(p.code, "R0006");
    assert!(p.message.contains("requires `n >= 0`"), "{}", p.message);
    // Blamed on the call site in main, not on the clause.
    assert_eq!(p.location().as_deref(), Some("main.gls:2:20"));
    assert_eq!(p.trace[0].function, "isqrt");
    assert_eq!(p.trace[0].args[0].1, "-4");
}

#[test]
fn holes_expect_and_explicit_panics() {
    let mut m = Module::new();
    let hole = m.declare_fn("hole", &[], TypeId::INT);
    {
        let mut b = m.build(hole);
        b.panic(PanicKind::Todo, "parse the header");
        b.finish();
    }
    let exp = m.declare_fn("exp", &[], TypeId::INT);
    {
        let mut b = m.build(exp);
        let none = b.none(TypeId::INT);
        let v = b.intrinsic(
            Intrinsic::OptionExpect,
            vec![none.into(), "config must exist".into()],
        );
        b.ret(v);
        b.finish();
    }
    let boom = m.declare_fn("boom", &[], TypeId::INT);
    {
        let mut b = m.build(boom);
        b.panic(PanicKind::Explicit, "boom");
        b.finish();
    }
    let mut vm = vm(m);
    let p = panic_of(vm.call(hole, vec![]));
    assert_eq!(
        (p.code, p.message.as_str()),
        ("R0007", "todo: parse the header")
    );
    let p = panic_of(vm.call(exp, vec![]));
    assert_eq!(
        (p.code, p.message.as_str()),
        ("R0008", "expect failed: config must exist")
    );
    let p = panic_of(vm.call(boom, vec![]));
    assert_eq!((p.code, p.message.as_str()), ("R0001", "boom"));
}

#[test]
fn power_assert_shows_subexpressions_and_a_diff() {
    // let xs = [1, 2, 3]; let ys = [1, 5, 3]; assert(xs == ys && flag)
    let mut m = Module::new();
    let f = m.declare_fn("t", &[], TypeId::UNIT);
    {
        let mut b = m.build(f);
        let xs = b.list(TypeId::INT, vec![1.into(), 2.into(), 3.into()]);
        let ys = b.list(TypeId::INT, vec![1.into(), 5.into(), 3.into()]);
        let eq = b.binary(BinOp::Eq, xs, ys);
        let flag = b.temp(TypeId::BOOL); // never assigned: short-circuited
        let info = AssertInfo {
            text: "xs == ys && flag".into(),
            parts: vec![
                AssertPart {
                    text: "xs".into(),
                    span: Span::default(),
                    value: xs,
                },
                AssertPart {
                    text: "ys".into(),
                    span: Span::default(),
                    value: ys,
                },
                AssertPart {
                    text: "flag".into(),
                    span: Span::default(),
                    value: flag,
                },
            ],
            eq_sides: Some((0, 1)),
        };
        b.assert(eq, info);
        b.ret_unit();
        b.finish();
    }
    let mut vm = vm(m);
    let p = panic_of(vm.call(f, vec![]));
    assert_eq!(p.code, "R0011");
    assert_eq!(p.message, "assertion failed: `xs == ys && flag`");
    assert_eq!(p.notes[0], "`xs` = [1, 2, 3]");
    assert_eq!(p.notes[1], "`ys` = [1, 5, 3]");
    assert_eq!(p.notes[2], "`flag` = not evaluated");
    assert!(
        p.notes[3].contains("first difference at index 1: 2 vs 5"),
        "{}",
        p.notes[3]
    );
}

#[test]
fn struct_invariants_are_checked_on_construction() {
    // struct Range { lo: Int, hi: Int } requires lo <= hi
    let mut m = Module::new();
    let range = m.types.new_struct(
        "Range",
        vec![
            FieldDef::new("lo", TypeId::INT),
            FieldDef::new("hi", TypeId::INT),
        ],
    );
    let inv = m.declare(
        FnSig::new(
            "Range.invariant#0",
            vec![("self".into(), range)],
            TypeId::BOOL,
        )
        .kind(FuncKind::Contract),
    );
    {
        let mut b = m.build(inv);
        let s = b.param(0);
        let lo = b.field(s, 0);
        let hi = b.field(s, 1);
        let ok = b.binary(BinOp::LeInt, lo, hi);
        b.ret(ok);
        b.finish();
    }
    m.types.add_invariant(range, "lo <= hi", inv);
    let mk = m.declare_fn("mk", &[("lo", TypeId::INT), ("hi", TypeId::INT)], range);
    {
        let mut b = m.build(mk);
        let (lo, hi) = (b.param(0), b.param(1));
        let r = b.make_struct(range, vec![lo.into(), hi.into()]);
        b.check_invariant(Place::local(r));
        b.ret(r);
        b.finish();
    }
    let mut vm = vm(m);
    assert!(vm.call(mk, vec![Value::Int(1), Value::Int(2)]).is_ok());
    let p = panic_of(vm.call(mk, vec![Value::Int(3), Value::Int(2)]));
    assert_eq!(p.code, "R0006");
    assert_eq!(
        p.message,
        "contract violated: invariant `lo <= hi` of `Range`"
    );
    assert_eq!(p.trace.last().unwrap().function, "mk");
}

#[test]
fn panic_inside_a_map_callback_has_a_full_trace() {
    // [1, 0].map(fn(x) => 10 / x)
    let mut m = Module::new();
    let lam = m.declare(
        FnSig::new(
            "main.<lambda#1>",
            vec![("x".into(), TypeId::INT)],
            TypeId::INT,
        )
        .captures(vec![]),
    );
    {
        let mut b = m.build(lam);
        let x = b.param(0);
        let r = b.binary(BinOp::DivInt, 10, x);
        b.ret(r);
        b.finish();
    }
    let li = m.types.list(TypeId::INT);
    let main = m.declare_fn("main", &[], li);
    {
        let mut b = m.build(main);
        let xs = b.list(TypeId::INT, vec![1.into(), 0.into()]);
        let f = b.closure(lam, vec![]);
        let r = b.intrinsic(Intrinsic::ListMap, vec![xs.into(), f.into()]);
        b.ret(r);
        b.finish();
    }
    let mut vm = vm(m);
    let p = panic_of(vm.call(main, vec![]));
    assert_eq!(p.code, "R0005");
    let names: Vec<&str> = p.trace.iter().map(|t| t.function.as_str()).collect();
    assert_eq!(names, vec!["main.<lambda#1>", "List.map", "main"]);
}
