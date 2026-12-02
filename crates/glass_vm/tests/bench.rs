//! Micro-benchmarks. Run with:
//! `cargo test --offline --release -p glass_vm --test bench -- --ignored --nocapture`

mod common;
use common::*;
use glass_ir::*;
use glass_vm::Value;
use std::time::Instant;

fn best_of<T>(n: usize, mut f: impl FnMut() -> T) -> (T, f64) {
    let mut best = f64::MAX;
    let mut out = None;
    for _ in 0..n {
        let t = Instant::now();
        let r = f();
        best = best.min(t.elapsed().as_secs_f64());
        out = Some(r);
    }
    (out.expect("ran"), best)
}

#[test]
#[ignore]
fn bench_fib_30() {
    let mut m = Module::new();
    let fib = add_fib(&mut m);
    let mut vm = vm(m);
    let (r, secs) = best_of(3, || vm.call(fib, vec![Value::Int(30)]).unwrap());
    assert_eq!(r, Value::Int(832_040));
    println!("fib(30): {:.1} ms", secs * 1000.0);
}

#[test]
#[ignore]
fn bench_list_sum_1m() {
    // fn build(n) -> List[Int] { var xs = []; for i in 0..n { xs.push(i) }; xs }
    // fn sum(xs: List[Int]) -> Int { var s = 0; var i = 0; while i < xs.len() { s += xs[i]; i += 1 }; s }
    let mut m = Module::new();
    let li = m.types.list(TypeId::INT);
    let build = m.declare_fn("build", &[("n", TypeId::INT)], li);
    {
        let mut b = m.build(build);
        let n = b.param(0);
        let xs = b.local(li, "xs");
        b.assign(xs, Rvalue::List(li, vec![]));
        for_range(&mut b, n, |b, i| {
            b.call_mut(
                Place::local(xs),
                MutCallee::Intrinsic(Intrinsic::ListPush),
                vec![i.into()],
            );
        });
        b.ret(Operand::mv(xs));
        b.finish();
    }
    let sum = m.declare_fn("sum", &[("xs", li)], TypeId::INT);
    {
        let mut b = m.build(sum);
        let xs = b.param(0);
        let s = b.local(TypeId::INT, "s");
        b.copy(s, 0);
        let len = b.intrinsic(Intrinsic::ListLen, vec![xs.into()]);
        for_range(&mut b, len, |b, i| {
            let x = b.read(Place::local(xs).index(i));
            b.assign(s, Rvalue::Binary(BinOp::AddInt, s.into(), Operand::mv(x)));
        });
        b.ret(s);
        b.finish();
    }
    let chain_sum = m.declare_fn("chain_sum", &[("xs", li)], TypeId::INT);
    {
        let mut b = m.build(chain_sum);
        let xs = b.param(0);
        let r = b.chain(
            Chain {
                source: ChainSource::List(xs.into()),
                stages: vec![],
                sink: ChainSink::Sum,
            },
            TypeId::INT,
        );
        b.ret(r);
        b.finish();
    }
    let mut vm = vm(m);
    let n = 1_000_000;
    let (list, build_secs) = best_of(3, || vm.call(build, vec![Value::Int(n)]).unwrap());
    let (total, sum_secs) = best_of(3, || vm.call(sum, vec![list.clone()]).unwrap());
    let (total2, chain_secs) = best_of(3, || vm.call(chain_sum, vec![list.clone()]).unwrap());
    assert_eq!(total, Value::Int(n * (n - 1) / 2));
    assert_eq!(total2, total);
    println!("build 1M list with push: {:.1} ms", build_secs * 1000.0);
    println!("sum 1M list (index loop): {:.1} ms", sum_secs * 1000.0);
    println!("sum 1M list (chain .sum()): {:.1} ms", chain_secs * 1000.0);
}
