//! The test runner: example tests, property tests, shrinking and seeds.

mod common;
use common::*;
use glass_ir::*;

fn assert_info(text: &str) -> AssertInfo {
    AssertInfo {
        text: text.into(),
        parts: vec![],
        eq_sides: None,
    }
}

/// test "x is small" for x: Int { assert(x < 1000) }
/// test "short lists" for xs: List[Int] { assert(xs.len() < 3) }
/// test "ranges hold" for a: Int in 0..100, b: Int in 0..=100 { assert(a + b <= 199) }
/// test "picky" for x: Int requires x == 12345 { }
/// test "example" { assert(1 + 1 == 2) }
fn module() -> Module {
    let mut m = Module::new();
    let li = m.types.list(TypeId::INT);

    let small = m.declare_fn("x is small", &[("x", TypeId::INT)], TypeId::UNIT);
    {
        let mut b = m.build(small);
        let x = b.param(0);
        let ok = b.binary(BinOp::LtInt, x, 1000);
        b.assert(ok, assert_info("x < 1000"));
        b.ret_unit();
        b.finish();
    }
    m.add_property_test(
        "x is small",
        small,
        vec![PropInput {
            name: "x".into(),
            ty: TypeId::INT,
            range: None,
        }],
        None,
    );

    let short = m.declare_fn("short lists", &[("xs", li)], TypeId::UNIT);
    {
        let mut b = m.build(short);
        let xs = b.param(0);
        let n = b.intrinsic(Intrinsic::ListLen, vec![xs.into()]);
        let ok = b.binary(BinOp::LtInt, n, 3);
        b.assert(ok, assert_info("xs.len() < 3"));
        b.ret_unit();
        b.finish();
    }
    m.add_property_test(
        "short lists",
        short,
        vec![PropInput {
            name: "xs".into(),
            ty: li,
            range: None,
        }],
        None,
    );

    let ranges = m.declare_fn(
        "ranges hold",
        &[("a", TypeId::INT), ("b", TypeId::INT)],
        TypeId::UNIT,
    );
    {
        let mut b = m.build(ranges);
        let (x, y) = (b.param(0), b.param(1));
        let s = b.binary(BinOp::AddInt, x, y);
        let ok = b.binary(BinOp::LeInt, s, 199);
        b.assert(ok, assert_info("a + b <= 199"));
        let lo = b.binary(BinOp::GeInt, x, 0);
        b.assert(lo, assert_info("a >= 0"));
        b.ret_unit();
        b.finish();
    }
    m.add_property_test(
        "ranges hold",
        ranges,
        vec![
            PropInput {
                name: "a".into(),
                ty: TypeId::INT,
                range: Some(PropRange::Int {
                    lo: 0,
                    hi: 100,
                    inclusive: false,
                }),
            },
            PropInput {
                name: "b".into(),
                ty: TypeId::INT,
                range: Some(PropRange::Int {
                    lo: 0,
                    hi: 100,
                    inclusive: true,
                }),
            },
        ],
        None,
    );

    let picky = m.declare_fn("picky", &[("x", TypeId::INT)], TypeId::UNIT);
    {
        let mut b = m.build(picky);
        b.ret_unit();
        b.finish();
    }
    let picky_req = m.declare(
        FnSig::new(
            "picky.requires",
            vec![("x".into(), TypeId::INT)],
            TypeId::BOOL,
        )
        .kind(FuncKind::Contract),
    );
    {
        let mut b = m.build(picky_req);
        let x = b.param(0);
        let ok = b.binary(BinOp::EqInt, x, 12345);
        b.ret(ok);
        b.finish();
    }
    m.add_property_test(
        "picky",
        picky,
        vec![PropInput {
            name: "x".into(),
            ty: TypeId::INT,
            range: None,
        }],
        Some(picky_req),
    );

    let example = m.declare_fn("example", &[], TypeId::UNIT);
    {
        let mut b = m.build(example);
        let s = b.binary(BinOp::AddInt, 1, 1);
        let ok = b.binary(BinOp::EqInt, s, 2);
        b.assert(ok, assert_info("1 + 1 == 2"));
        b.ret_unit();
        b.finish();
    }
    m.add_test("example", example);
    m
}

#[test]
fn properties_fail_shrink_and_reproduce() {
    let mut vm = vm(module());
    let reports = vm.run_tests(42, None);
    let by_name = |n: &str| reports.iter().find(|r| r.name == n).unwrap();

    let small = by_name("x is small");
    assert!(!small.passed);
    assert_eq!(small.failure.as_ref().unwrap().code, "T0002");
    assert_eq!(
        small.counterexample.as_deref(),
        Some(&["x = 1000".to_string()][..])
    );

    let short = by_name("short lists");
    assert!(!short.passed);
    assert_eq!(
        short.counterexample.as_deref(),
        Some(&["xs = [0, 0, 0]".to_string()][..])
    );
    let notes = &short.failure.as_ref().unwrap().notes;
    assert!(notes.iter().any(|n| n.contains("--seed 42")), "{notes:?}");

    let ranges = by_name("ranges hold");
    assert!(ranges.passed, "{:?}", ranges.failure);
    assert_eq!(ranges.cases, glass_vm::proptest::CASES);

    let picky = by_name("picky");
    assert!(!picky.passed);
    assert_eq!(picky.failure.as_ref().unwrap().code, "T0003");

    assert!(by_name("example").passed);

    // The same seed gives the same report; the shrunk counterexample doesn't depend on it.
    let again = vm.run_tests(42, Some("short"));
    assert_eq!(again.len(), 1);
    assert_eq!(again[0].counterexample, short.counterexample);
    assert_eq!(again[0].cases, short.cases);
    assert_eq!(
        again[0].failure.as_ref().unwrap().notes,
        short.failure.as_ref().unwrap().notes,
    );
    let other = vm.run_tests(7, Some("x is small"));
    assert_eq!(
        other[0].counterexample.as_deref(),
        Some(&["x = 1000".to_string()][..])
    );
}

#[test]
fn failing_example_test_is_t0001() {
    let mut m = Module::new();
    let f = m.declare_fn("fails", &[], TypeId::UNIT);
    {
        let mut b = m.build(f);
        let ok = b.binary(BinOp::EqInt, 1, 2);
        b.assert(ok, assert_info("1 == 2"));
        b.ret_unit();
        b.finish();
    }
    m.add_test("fails", f);
    let mut vm = vm(m);
    let r = vm.run_test(0, 1);
    assert!(!r.passed);
    let d = r.failure.unwrap();
    assert_eq!(d.code, "T0001");
    assert!(
        d.message.contains("assertion failed: `1 == 2`"),
        "{}",
        d.message
    );
    assert_eq!(r.panic.unwrap().code, "R0011");
}

#[test]
fn generated_structs_satisfy_invariants() {
    // struct Pair { lo: Int, hi: Int } requires lo <= hi
    // test "ordered" for p: Pair { assert(p.lo <= p.hi) }
    let mut m = Module::new();
    let pair = m.types.new_struct(
        "Pair",
        vec![
            FieldDef::new("lo", TypeId::INT),
            FieldDef::new("hi", TypeId::INT),
        ],
    );
    let inv = m.declare(
        FnSig::new(
            "Pair.invariant#0",
            vec![("self".into(), pair)],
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
    m.types.add_invariant(pair, "lo <= hi", inv);
    let t = m.declare_fn("ordered", &[("p", pair)], TypeId::UNIT);
    {
        let mut b = m.build(t);
        let p = b.param(0);
        let lo = b.field(p, 0);
        let hi = b.field(p, 1);
        let ok = b.binary(BinOp::LeInt, lo, hi);
        b.assert(ok, assert_info("p.lo <= p.hi"));
        b.ret_unit();
        b.finish();
    }
    m.add_property_test(
        "ordered",
        t,
        vec![PropInput {
            name: "p".into(),
            ty: pair,
            range: None,
        }],
        None,
    );
    let mut vm = vm(m);
    let r = vm.run_test(0, 3);
    assert!(r.passed, "{:?}", r.failure);
}
