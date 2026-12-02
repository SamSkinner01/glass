//! Core execution: calls, loops, closures, structs and enums, interpolation, collections,
//! places and copy-on-write.

mod common;
use common::*;
use glass_ir::*;
use glass_vm::Value;

#[test]
fn fib_recursion() {
    let mut m = Module::new();
    let fib = add_fib(&mut m);
    let mut vm = vm(m);
    assert_eq!(
        vm.call(fib, vec![Value::Int(20)]).unwrap(),
        Value::Int(6765)
    );
    assert_eq!(vm.call(fib, vec![Value::Int(1)]).unwrap(), Value::Int(1));
}

#[test]
fn while_loop_sums() {
    // fn sum_to(n: Int) -> Int { var s = 0; for i in 0..n { s += i }; s }
    let mut m = Module::new();
    let f = m.declare_fn("sum_to", &[("n", TypeId::INT)], TypeId::INT);
    let mut b = m.build(f);
    let n = b.param(0);
    let s = b.local(TypeId::INT, "s");
    b.copy(s, 0);
    for_range(&mut b, n, |b, i| {
        b.assign(s, Rvalue::Binary(BinOp::AddInt, s.into(), i.into()));
    });
    b.ret(s);
    b.finish();
    let mut vm = vm(m);
    assert_eq!(
        vm.call(f, vec![Value::Int(1000)]).unwrap(),
        Value::Int(499500)
    );
}

#[test]
fn closures_capture_values() {
    // fn make_adder(k: Int) -> fn(Int) -> Int { fn(x) => x + k }
    // fn main() -> Int { let add = make_adder(10); let xs = [1, 2, 3].map(add); add(5) + xs.sum() }
    let mut m = Module::new();
    let lam = m.declare(
        FnSig::new(
            "make_adder.<lambda#1>",
            vec![("x".into(), TypeId::INT)],
            TypeId::INT,
        )
        .captures(vec![("k".into(), TypeId::INT)]),
    );
    let fty = m.types.func(vec![TypeId::INT], TypeId::INT);
    let make = m.declare_fn("make_adder", &[("k", TypeId::INT)], fty);
    let main = m.declare_fn("main", &[], TypeId::INT);
    {
        let mut b = m.build(lam);
        let (x, k) = (b.param(0), b.capture(0));
        let r = b.binary(BinOp::AddInt, x, k);
        b.ret(Operand::mv(r));
        b.finish();
    }
    {
        let mut b = m.build(make);
        let k = b.param(0);
        let c = b.closure(lam, vec![k.into()]);
        b.ret(Operand::mv(c));
        b.finish();
    }
    {
        let mut b = m.build(main);
        let add = b.call(make, vec![10.into()]);
        let xs = b.list(TypeId::INT, vec![1.into(), 2.into(), 3.into()]);
        let mapped = b.intrinsic(Intrinsic::ListMap, vec![Operand::mv(xs), add.into()]);
        let total = b.intrinsic(Intrinsic::ListSum, vec![Operand::mv(mapped)]);
        let five = b.call_closure(add, vec![5.into()]);
        let r = b.binary(BinOp::AddInt, five, total);
        b.ret(r);
        b.finish();
    }
    let mut vm = vm(m);
    assert_eq!(vm.call(main, vec![]).unwrap(), Value::Int(15 + 36));
}

fn shapes(m: &mut Module) -> (TypeId, TypeId) {
    let point = m.types.new_struct(
        "Point",
        vec![
            FieldDef::new("x", TypeId::FLOAT),
            FieldDef::new("y", TypeId::FLOAT),
        ],
    );
    let shape = m.types.new_enum(
        "Shape",
        vec![
            VariantDef::new(
                "Circle",
                vec![
                    FieldDef::new("center", point),
                    FieldDef::new("radius", TypeId::FLOAT),
                ],
            ),
            VariantDef::new(
                "Rect",
                vec![
                    FieldDef::new("w", TypeId::FLOAT),
                    FieldDef::new("h", TypeId::FLOAT),
                ],
            ),
            VariantDef::new("Empty", vec![]),
        ],
    );
    (point, shape)
}

#[test]
fn structs_enums_and_switch() {
    let mut m = Module::new();
    let (point, shape) = shapes(&mut m);
    // fn area(s: Shape) -> Float { match s { Circle(_, r) => 3.0 * r * r, Rect(w, h) => w * h, Empty => 0.0 } }
    let area = m.declare_fn("area", &[("s", shape)], TypeId::FLOAT);
    {
        let mut b = m.build(area);
        let s = b.param(0);
        let (c, r, e) = (b.new_block(), b.new_block(), b.new_block());
        b.switch(s, vec![(0, c), (1, r), (2, e)], None);
        b.switch_to(c);
        let rad = b.variant_field(s, 0, 1);
        let r2 = b.binary(BinOp::MulFloat, rad, rad);
        let a = b.binary(BinOp::MulFloat, 3.0, r2);
        b.ret(a);
        b.switch_to(r);
        let w = b.variant_field(s, 1, 0);
        let h = b.variant_field(s, 1, 1);
        let a = b.binary(BinOp::MulFloat, w, h);
        b.ret(a);
        b.switch_to(e);
        b.ret(0.0);
        b.finish();
    }
    // fn main() -> String: total area and a printed shape.
    let main = m.declare_fn("main", &[], TypeId::STRING);
    {
        let mut b = m.build(main);
        let p = b.make_struct(point, vec![1.0.into(), 2.0.into()]);
        let circle = b.make_variant(shape, 0, vec![p.into(), 2.0.into()]);
        let rect = b.make_variant(shape, 1, vec![3.0.into(), 4.0.into()]);
        let empty = b.make_variant(shape, 2, vec![]);
        let a1 = b.call(area, vec![circle.into()]);
        let a2 = b.call(area, vec![rect.into()]);
        let a3 = b.call(area, vec![empty.into()]);
        let t = b.binary(BinOp::AddFloat, a1, a2);
        let t = b.binary(BinOp::AddFloat, t, a3);
        let s = b.interp(vec![
            lit("total="),
            sh(t),
            lit(" "),
            sh(circle),
            lit(" "),
            sh(empty),
            lit(" "),
            sh(p),
        ]);
        b.ret(s);
        b.finish();
    }
    let mut vm = vm(m);
    let out = vm.call(main, vec![]).unwrap();
    assert_eq!(
        out.as_str(),
        "total=24.0 Shape.Circle(center: Point { x: 1.0, y: 2.0 }, radius: 2.0) Shape.Empty Point { x: 1.0, y: 2.0 }"
    );
}

#[test]
fn interpolation_of_strings_options_and_collections() {
    let mut m = Module::new();
    let main = m.declare_fn("main", &[], TypeId::STRING);
    {
        let mut b = m.build(main);
        let name = b.value(TypeId::STRING, Rvalue::Use("Ada".into()));
        let n = b.value(TypeId::INT, Rvalue::Use(36.into()));
        let some = b.some(Operand::str("x"));
        let xs = b.list(TypeId::STRING, vec!["a".into(), "b".into()]);
        let mp = b.map(TypeId::STRING, TypeId::INT, vec![("k".into(), 1.into())]);
        let tup = b.tuple(vec![1.into(), 'c'.into_op()]);
        let s = b.interp(vec![
            lit("name="),
            sh(name),
            lit(" n="),
            sh(n),
            lit(" "),
            sh(some),
            lit(" "),
            sh(xs),
            lit(" "),
            sh(mp),
            lit(" "),
            sh(tup),
        ]);
        b.ret(s);
        b.finish();
    }
    let mut vm = vm(m);
    let out = vm.call(main, vec![]).unwrap();
    assert_eq!(
        out.as_str(),
        "name=Ada n=36 Some(\"x\") [\"a\", \"b\"] [\"k\": 1] (1, 'c')"
    );
}

trait IntoOp {
    fn into_op(self) -> Operand;
}

impl IntoOp for char {
    fn into_op(self) -> Operand {
        Operand::char(self)
    }
}

#[test]
fn collections_and_in_place_places() {
    // var groups: Map[String, List[Int]] = [:]
    // groups["even"] = []; groups["odd"] = []
    // for i in 0..10 { groups[if even "even" else "odd"].push(i) }
    // var counts: Map[String, Int] = [:]; counts.update(key: "a", default: 0, fn(n) => n + 1) twice
    // counts["a"] += 10
    // var seen = Set.new(); seen.insert(3); seen.insert(3)
    let mut m = Module::new();
    let li = m.types.list(TypeId::INT);
    let groups_ty = m.types.map(TypeId::STRING, li);
    let counts_ty = m.types.map(TypeId::STRING, TypeId::INT);
    let set_ty = m.types.set(TypeId::INT);
    let inc = m.declare(
        FnSig::new(
            "main.<lambda#1>",
            vec![("n".into(), TypeId::INT)],
            TypeId::INT,
        )
        .captures(vec![]),
    );
    {
        let mut b = m.build(inc);
        let n = b.param(0);
        let r = b.binary(BinOp::AddInt, n, 1);
        b.ret(r);
        b.finish();
    }
    let main = m.declare_fn("main", &[], TypeId::STRING);
    {
        let mut b = m.build(main);
        let groups = b.local(groups_ty, "groups");
        b.assign(groups, Rvalue::Use(Operand::Const(Const::EmptyMap)));
        b.store(Place::local(groups).key("even"), Const::EmptyList);
        b.store(Place::local(groups).key("odd"), Const::EmptyList);
        for_range(&mut b, 10, |b, i| {
            let r = b.binary(BinOp::RemInt, i, 2);
            let is_even = b.binary(BinOp::EqInt, r, 0);
            let k = b.local(TypeId::STRING, "k");
            let (t, e, j) = (b.new_block(), b.new_block(), b.new_block());
            b.branch(is_even, t, e);
            b.switch_to(t);
            b.copy(k, "even");
            b.goto(j);
            b.switch_to(e);
            b.copy(k, "odd");
            b.goto(j);
            b.switch_to(j);
            b.call_mut(
                Place::local(groups).key(k),
                MutCallee::Intrinsic(Intrinsic::ListPush),
                vec![i.into()],
            );
        });
        let counts = b.local(counts_ty, "counts");
        b.assign(counts, Rvalue::Use(Operand::Const(Const::EmptyMap)));
        let f = b.closure(inc, vec![]);
        for _ in 0..2 {
            b.call_mut(
                Place::local(counts),
                MutCallee::Intrinsic(Intrinsic::MapUpdate),
                vec!["a".into(), 0.into(), f.into()],
            );
        }
        b.modify(Place::local(counts).key("a"), BinOp::AddInt, 10);
        let seen = b.local(set_ty, "seen");
        b.assign(seen, Rvalue::Use(Operand::Const(Const::EmptySet)));
        b.call_mut(
            Place::local(seen),
            MutCallee::Intrinsic(Intrinsic::SetInsert),
            vec![3.into()],
        );
        b.call_mut(
            Place::local(seen),
            MutCallee::Intrinsic(Intrinsic::SetInsert),
            vec![3.into()],
        );
        let popped = b
            .call_mut(
                Place::local(groups).key("odd"),
                MutCallee::Intrinsic(Intrinsic::ListPop),
                vec![],
            )
            .unwrap();
        let s = b.interp(vec![
            sh(groups),
            lit(" "),
            sh(counts),
            lit(" "),
            sh(seen),
            lit(" "),
            sh(popped),
        ]);
        b.ret(s);
        b.finish();
    }
    let mut vm = vm(m);
    let out = vm.call(main, vec![]).unwrap();
    assert_eq!(
        out.as_str(),
        "[\"even\": [0, 2, 4, 6, 8], \"odd\": [1, 3, 5, 7]] [\"a\": 12] Set.from([3]) Some(9)"
    );
}

#[test]
fn copy_on_write_keeps_value_semantics() {
    // let a = [1, 2]; var b = a; b.push(3)
    // let m = ["k": [1]]; var m2 = m; m2["k"].push(2)
    // var p = Line { from: Point { x: 0.0, y: 0.0 } }; let q = p; p.from.x = 5.0
    let mut m = Module::new();
    let li = m.types.list(TypeId::INT);
    let mt = m.types.map(TypeId::STRING, li);
    let point = m.types.new_struct(
        "Point",
        vec![
            FieldDef::new("x", TypeId::FLOAT),
            FieldDef::new("y", TypeId::FLOAT),
        ],
    );
    let line = m
        .types
        .new_struct("Line", vec![FieldDef::new("from", point)]);
    let main = m.declare_fn("main", &[], TypeId::STRING);
    {
        let mut b = m.build(main);
        let a = b.list(TypeId::INT, vec![1.into(), 2.into()]);
        let bl = b.local(li, "b");
        b.copy(bl, a);
        b.call_mut(
            Place::local(bl),
            MutCallee::Intrinsic(Intrinsic::ListPush),
            vec![3.into()],
        );
        let one = b.list(TypeId::INT, vec![1.into()]);
        let mm = b.map(TypeId::STRING, li, vec![("k".into(), Operand::mv(one))]);
        let m2 = b.local(mt, "m2");
        b.copy(m2, mm);
        b.call_mut(
            Place::local(m2).key("k"),
            MutCallee::Intrinsic(Intrinsic::ListPush),
            vec![2.into()],
        );
        let pt = b.make_struct(point, vec![0.0.into(), 0.0.into()]);
        let p = b.local(line, "p");
        b.assign(p, Rvalue::Struct(line, vec![Operand::mv(pt)]));
        let q = b.local(line, "q");
        b.copy(q, p);
        b.store(Place::local(p).field(0).field(0), 5.0);
        let s = b.interp(vec![
            sh(a),
            lit(" "),
            sh(bl),
            lit(" "),
            sh(mm),
            lit(" "),
            sh(m2),
            lit(" "),
            sh(p),
            lit(" "),
            sh(q),
        ]);
        b.ret(s);
        b.finish();
    }
    let mut vm = vm(m);
    let out = vm.call(main, vec![]).unwrap();
    assert_eq!(
        out.as_str(),
        "[1, 2] [1, 2, 3] [\"k\": [1]] [\"k\": [1, 2]] \
         Line { from: Point { x: 5.0, y: 0.0 } } Line { from: Point { x: 0.0, y: 0.0 } }"
    );
}

#[test]
fn unique_places_update_in_place() {
    // var m: Map[String, List[Int]] = ["k": []]; for i in 0..N { m["k"].push(i) }; m["k"].len()
    // Copying the list on every push would be quadratic (minutes); in place it's instant.
    const N: i64 = 200_000;
    let mut m = Module::new();
    let li = m.types.list(TypeId::INT);
    let mt = m.types.map(TypeId::STRING, li);
    let main = m.declare_fn("main", &[], TypeId::INT);
    {
        let mut b = m.build(main);
        let mm = b.local(mt, "m");
        b.assign(mm, Rvalue::Use(Operand::Const(Const::EmptyMap)));
        b.store(Place::local(mm).key("k"), Const::EmptyList);
        for_range(&mut b, N, |b, i| {
            b.call_mut(
                Place::local(mm).key("k"),
                MutCallee::Intrinsic(Intrinsic::ListPush),
                vec![i.into()],
            );
        });
        let l = b.read(Place::local(mm).key("k"));
        let n = b.intrinsic(Intrinsic::ListLen, vec![Operand::mv(l)]);
        b.ret(n);
        b.finish();
    }
    let mut vm = vm(m);
    let t = std::time::Instant::now();
    assert_eq!(vm.call(main, vec![]).unwrap(), Value::Int(N));
    assert!(
        t.elapsed().as_secs_f64() < 5.0,
        "in-place push took {:?}",
        t.elapsed()
    );
}

#[test]
fn string_append_in_place_and_stdlib_calls() {
    // var s = ""; for i in 0..5 { s = s + "${i}," }; print(s); print(s.split(",").len())
    let mut m = Module::new();
    let main = m.declare_fn("main", &[], TypeId::UNIT);
    {
        let mut b = m.build(main);
        let s = b.local(TypeId::STRING, "s");
        b.copy(s, "");
        for_range(&mut b, 5, |b, i| {
            let piece = b.interp(vec![sh(i), lit(",")]);
            b.modify(Place::local(s), BinOp::ConcatStr, Operand::mv(piece));
        });
        print(&mut b, s);
        let parts = b.intrinsic(Intrinsic::StrSplit, vec![s.into(), ",".into()]);
        let n = b.intrinsic(Intrinsic::ListLen, vec![parts.into()]);
        print(&mut b, n);
        let up = b.intrinsic(Intrinsic::StrToUpper, vec!["héllo".into()]);
        print(&mut b, up);
        let sorted = b.intrinsic(Intrinsic::ListSorted, vec![parts.into()]);
        let joined = b.intrinsic(Intrinsic::ListJoin, vec![sorted.into(), "|".into()]);
        print(&mut b, joined);
        b.ret_unit();
        b.finish();
    }
    let mut vm = vm(m);
    vm.call(main, vec![]).unwrap();
    assert_eq!(stdout(&vm), "0,1,2,3,4,\n6\nHÉLLO\n|0|1|2|3|4\n");
}

#[test]
fn chains_run_element_by_element() {
    // [1, 2, 3, 4, 5].map(fn(x) { print(x); x * 10 }).filter(fn(y) => y > 15).take(2).to_list()
    // prints 1 2 3 only: take(2) is satisfied after the third element.
    let mut m = Module::new();
    let li = m.types.list(TypeId::INT);
    let f = m.declare(
        FnSig::new(
            "main.<lambda#1>",
            vec![("x".into(), TypeId::INT)],
            TypeId::INT,
        )
        .captures(vec![]),
    );
    {
        let mut b = m.build(f);
        let x = b.param(0);
        print(&mut b, x);
        let r = b.binary(BinOp::MulInt, x, 10);
        b.ret(r);
        b.finish();
    }
    let g = m.declare(
        FnSig::new(
            "main.<lambda#2>",
            vec![("y".into(), TypeId::INT)],
            TypeId::BOOL,
        )
        .captures(vec![]),
    );
    {
        let mut b = m.build(g);
        let y = b.param(0);
        let r = b.binary(BinOp::GtInt, y, 15);
        b.ret(r);
        b.finish();
    }
    let main = m.declare_fn("main", &[], li);
    {
        let mut b = m.build(main);
        let xs = b.list(TypeId::INT, (1..=5).map(Operand::int).collect());
        let fv = b.closure(f, vec![]);
        let gv = b.closure(g, vec![]);
        let chain = Chain {
            source: ChainSource::List(Operand::mv(xs)),
            stages: vec![
                ChainStage::Map(fv.into()),
                ChainStage::Filter(gv.into()),
                ChainStage::Take(Operand::int(2)),
            ],
            sink: ChainSink::ToList,
        };
        let r = b.chain(chain, li);
        b.ret(r);
        b.finish();
    }
    let mut vm = vm(m);
    let out = vm.call(main, vec![]).unwrap();
    assert_eq!(out, Value::list(vec![Value::Int(20), Value::Int(30)]));
    assert_eq!(stdout(&vm), "1\n2\n3\n");
}

#[test]
fn range_chain_sum_and_zip() {
    // (0..=100).sum() and (0..10).zip(["a", "b"]).len() via chains
    let mut m = Module::new();
    let main = m.declare_fn("main", &[], TypeId::INT);
    {
        let mut b = m.build(main);
        let s = b.chain(
            Chain {
                source: ChainSource::Range {
                    start: 0.into(),
                    end: 100.into(),
                    inclusive: true,
                },
                stages: vec![],
                sink: ChainSink::Sum,
            },
            TypeId::INT,
        );
        let other = b.list(TypeId::STRING, vec!["a".into(), "b".into()]);
        let n = b.chain(
            Chain {
                source: ChainSource::Range {
                    start: 0.into(),
                    end: 10.into(),
                    inclusive: false,
                },
                stages: vec![ChainStage::Zip(Operand::mv(other))],
                sink: ChainSink::Len,
            },
            TypeId::INT,
        );
        let r = b.binary(BinOp::AddInt, s, n);
        b.ret(r);
        b.finish();
    }
    let mut vm = vm(m);
    assert_eq!(vm.call(main, vec![]).unwrap(), Value::Int(5050 + 2));
}

#[test]
fn var_self_methods_write_back() {
    // struct Counter { n: Int }
    // fn Counter.bump(var self, by: Int) -> Int { self.n += by; self.n }
    // var cs = [Counter { n: 0 }]; cs[0].bump(by: 5); let r = cs[0].bump(by: 2)  → r = 7, cs[0].n = 7
    let mut m = Module::new();
    let counter = m
        .types
        .new_struct("Counter", vec![FieldDef::new("n", TypeId::INT)]);
    let lc = m.types.list(counter);
    let bump = m.declare(
        FnSig::new(
            "Counter.bump",
            vec![("self".into(), counter), ("by".into(), TypeId::INT)],
            TypeId::INT,
        )
        .var_self(),
    );
    {
        let mut b = m.build(bump);
        let (me, by) = (b.param(0), b.param(1));
        b.modify(Place::local(me).field(0), BinOp::AddInt, by);
        let n = b.field(me, 0);
        b.ret(n);
        b.finish();
    }
    let main = m.declare_fn("main", &[], TypeId::STRING);
    {
        let mut b = m.build(main);
        let c0 = b.make_struct(counter, vec![0.into()]);
        let cs = b.local(lc, "cs");
        b.assign(cs, Rvalue::List(lc, vec![Operand::mv(c0)]));
        b.call_mut(
            Place::local(cs).index(0),
            MutCallee::Func(bump),
            vec![5.into()],
        );
        let r = b
            .call_mut(
                Place::local(cs).index(0),
                MutCallee::Func(bump),
                vec![2.into()],
            )
            .unwrap();
        let s = b.interp(vec![sh(r), lit(" "), sh(cs)]);
        b.ret(s);
        b.finish();
    }
    let mut vm = vm(m);
    assert_eq!(
        vm.call(main, vec![]).unwrap().as_str(),
        "7 [Counter { n: 7 }]"
    );
}

#[test]
fn higher_order_methods() {
    // ["bb", "a", "ccc"].sorted_by(fn(s) => s.len()), .group_by(len), .min_by, Option.map
    let mut m = Module::new();
    let key = m.declare(
        FnSig::new(
            "main.<lambda#1>",
            vec![("s".into(), TypeId::STRING)],
            TypeId::INT,
        )
        .captures(vec![]),
    );
    {
        let mut b = m.build(key);
        let s = b.param(0);
        let n = b.intrinsic(Intrinsic::StrLen, vec![s.into()]);
        b.ret(n);
        b.finish();
    }
    let main = m.declare_fn("main", &[], TypeId::STRING);
    {
        let mut b = m.build(main);
        let xs = b.list(
            TypeId::STRING,
            vec!["bb".into(), "a".into(), "ccc".into(), "dd".into()],
        );
        let k = b.closure(key, vec![]);
        let sorted = b.intrinsic(Intrinsic::ListSortedBy, vec![xs.into(), k.into()]);
        let groups = b.intrinsic(Intrinsic::ListGroupBy, vec![xs.into(), k.into()]);
        let longest = b.intrinsic(Intrinsic::ListMaxBy, vec![xs.into(), k.into()]);
        let len = b.intrinsic(Intrinsic::OptionMap, vec![longest.into(), k.into()]);
        let s = b.interp(vec![
            sh(sorted),
            lit(" "),
            sh(groups),
            lit(" "),
            sh(longest),
            lit(" "),
            sh(len),
        ]);
        b.ret(s);
        b.finish();
    }
    let mut vm = vm(m);
    assert_eq!(
        vm.call(main, vec![]).unwrap().as_str(),
        "[\"a\", \"bb\", \"dd\", \"ccc\"] [2: [\"bb\", \"dd\"], 1: [\"a\"], 3: [\"ccc\"]] Some(\"ccc\") Some(3)"
    );
}

#[test]
fn main_err_exits_with_status_1() {
    // fn main() -> Result[(), String] { Err("boom") }
    let mut m = Module::new();
    let rt = m.types.result(TypeId::UNIT, TypeId::STRING);
    let main = m.declare_fn("main", &[], rt);
    {
        let mut b = m.build(main);
        let e = b.err("boom", TypeId::UNIT);
        b.ret(e);
        b.finish();
    }
    m.main = Some(main);
    let mut vm = vm(m);
    let out = vm.run_main(&[]);
    assert_eq!(out.exit_code, 1);
    assert_eq!(stderr(&vm), "error: boom\n");
}
