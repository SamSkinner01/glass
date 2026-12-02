//! Structured concurrency on the M:1 scheduler: spawn/join, cancellation on panic, timers
//! on the virtual test clock, joins inside stdlib callbacks, and seeded schedules.

mod common;
use common::*;
use glass_ir::*;
use glass_vm::{Failure, Value, VmOptions};

/// A zero-argument lambda `name` returning `ret`, built by `body`.
fn lambda(
    m: &mut Module,
    name: &str,
    caps: Vec<(&str, TypeId)>,
    ret: TypeId,
    body: impl FnOnce(&mut FnBuilder<'_>),
) -> FuncId {
    let f = m.declare(
        FnSig::new(name, vec![], ret)
            .captures(caps.into_iter().map(|(n, t)| (n.to_string(), t)).collect()),
    );
    let mut b = m.build(f);
    body(&mut b);
    b.finish();
    f
}

fn sleep(b: &mut FnBuilder<'_>, ms: i64) {
    b.intrinsic_eval(Intrinsic::TimeSleep, vec![ms.into()]);
}

#[test]
fn spawn_and_join() {
    let mut m = Module::new();
    let fib = add_fib(&mut m);
    let l1 = lambda(&mut m, "main.<lambda#1>", vec![], TypeId::INT, |b| {
        let r = b.call(fib, vec![15.into()]);
        b.ret(r);
    });
    let l2 = lambda(&mut m, "main.<lambda#2>", vec![], TypeId::INT, |b| {
        let r = b.call(fib, vec![10.into()]);
        b.ret(r);
    });
    let main = m.declare_fn("main", &[], TypeId::INT);
    {
        let mut b = m.build(main);
        let s = b.scope_enter();
        let c1 = b.closure(l1, vec![]);
        let c2 = b.closure(l2, vec![]);
        let t1 = b.spawn(s, c1);
        let t2 = b.spawn(s, c2);
        let r1 = b.intrinsic(Intrinsic::TaskJoin, vec![t1.into()]);
        let r2 = b.intrinsic(Intrinsic::TaskJoin, vec![t2.into()]);
        b.scope_exit(s, false);
        let r = b.binary(BinOp::AddInt, r1, r2);
        b.ret(r);
        b.finish();
    }
    let mut v = vm(m);
    assert_eq!(v.call(main, vec![]).unwrap(), Value::Int(610 + 55));
}

#[test]
fn a_panicking_task_cancels_its_siblings() {
    let mut m = Module::new();
    let failing = lambda(&mut m, "main.<lambda#1>", vec![], TypeId::UNIT, |b| {
        sleep(b, 10);
        b.panic(PanicKind::Explicit, "task failed");
    });
    let slow = lambda(&mut m, "main.<lambda#2>", vec![], TypeId::UNIT, |b| {
        sleep(b, 1000);
        print(b, "slow task finished");
        b.ret_unit();
    });
    let main = m.declare_fn("main", &[], TypeId::UNIT);
    {
        let mut b = m.build(main);
        let s = b.scope_enter();
        let c1 = b.closure(failing, vec![]);
        let c2 = b.closure(slow, vec![]);
        b.spawn(s, c1);
        b.spawn(s, c2);
        b.scope_exit(s, false);
        print(&mut b, "after the scope");
        b.ret_unit();
        b.finish();
    }
    let mut v = vm(m);
    let start = v.runtime().clock.unix_ms();
    match v.call(main, vec![]) {
        Err(Failure::Panic(p)) => {
            assert_eq!(p.message, "task failed");
            assert_eq!(p.trace[0].function, "main.<lambda#1>");
            assert!(
                p.notes.iter().any(|n| n.contains("in a task")),
                "{:?}",
                p.notes
            );
        }
        other => panic!("expected a panic, got {other:?}"),
    }
    assert_eq!(stdout(&v), "");
    // The virtual clock only moved to the failing task's wake-up time.
    assert_eq!(v.runtime().clock.unix_ms() - start, 10);
}

#[test]
fn sleeping_tasks_wake_in_deadline_order() {
    let mut m = Module::new();
    let a = lambda(&mut m, "a", vec![], TypeId::UNIT, |b| {
        sleep(b, 30);
        print(b, "a");
        b.ret_unit();
    });
    let bb = lambda(&mut m, "b", vec![], TypeId::UNIT, |b| {
        sleep(b, 10);
        print(b, "b");
        sleep(b, 30);
        print(b, "b again");
        b.ret_unit();
    });
    let main = m.declare_fn("main", &[], TypeId::UNIT);
    {
        let mut b = m.build(main);
        let s = b.scope_enter();
        let ca = b.closure(a, vec![]);
        let cb = b.closure(bb, vec![]);
        b.spawn(s, ca);
        b.spawn(s, cb);
        b.scope_exit(s, false);
        b.ret_unit();
        b.finish();
    }
    let mut v = vm(m);
    v.call(main, vec![]).unwrap();
    assert_eq!(stdout(&v), "b\na\nb again\n");
}

#[test]
fn join_inside_a_map_callback_suspends_the_native_frame() {
    // let tasks = [spawn f(1), spawn f(2), spawn f(3)]; tasks.map(fn(t) => t.join()).sum()
    // where f(k) sleeps 10 * (4 - k) ms first, so the tasks finish in reverse order.
    let mut m = Module::new();
    let worker = lambda(
        &mut m,
        "worker",
        vec![("k", TypeId::INT)],
        TypeId::INT,
        |b| {
            let k = b.capture(0);
            let d = b.binary(BinOp::SubInt, 4, k);
            let ms = b.binary(BinOp::MulInt, d, 10);
            b.intrinsic_eval(Intrinsic::TimeSleep, vec![ms.into()]);
            let r = b.binary(BinOp::MulInt, k, 100);
            b.ret(r);
        },
    );
    let task_ty = m.types.task(TypeId::INT);
    let lt = m.types.list(task_ty);
    let join = m.declare(
        FnSig::new("main.<lambda#1>", vec![("t".into(), task_ty)], TypeId::INT).captures(vec![]),
    );
    {
        let mut b = m.build(join);
        let t = b.param(0);
        let r = b.intrinsic(Intrinsic::TaskJoin, vec![t.into()]);
        b.ret(r);
        b.finish();
    }
    let main = m.declare_fn("main", &[], TypeId::INT);
    {
        let mut b = m.build(main);
        let s = b.scope_enter();
        let tasks = b.local(lt, "tasks");
        b.assign(tasks, Rvalue::List(lt, vec![]));
        for k in 1..=3 {
            let c = b.closure(worker, vec![k.into()]);
            let t = b.spawn(s, c);
            b.call_mut(
                Place::local(tasks),
                MutCallee::Intrinsic(Intrinsic::ListPush),
                vec![t.into()],
            );
        }
        let j = b.closure(join, vec![]);
        let results = b.intrinsic(Intrinsic::ListMap, vec![tasks.into(), j.into()]);
        let total = b.intrinsic(Intrinsic::ListSum, vec![results.into()]);
        b.scope_exit(s, false);
        b.ret(total);
        b.finish();
    }
    let mut v = vm(m);
    assert_eq!(v.call(main, vec![]).unwrap(), Value::Int(600));
}

/// Four tasks, each printing three lines: under the seeded scheduler every print is a
/// switch point.
fn interleaving_module() -> (Module, FuncId) {
    let mut m = Module::new();
    let p = lambda(
        &mut m,
        "printer",
        vec![("id", TypeId::INT)],
        TypeId::UNIT,
        |b| {
            let id = b.capture(0);
            for_range(b, 3, |b, i| {
                let line = b.interp(vec![sh(id), lit(":"), sh(i)]);
                print(b, line);
            });
            b.ret_unit();
        },
    );
    let main = m.declare_fn("main", &[], TypeId::UNIT);
    {
        let mut b = m.build(main);
        let s = b.scope_enter();
        for id in 0..4 {
            let c = b.closure(p, vec![id.into()]);
            b.spawn(s, c);
        }
        b.scope_exit(s, false);
        b.ret_unit();
        b.finish();
    }
    (m, main)
}

fn run_with_seed(seed: Option<u64>) -> String {
    let (m, main) = interleaving_module();
    let mut v = vm_with(
        m,
        VmOptions {
            sched_seed: seed,
            ..VmOptions::default()
        },
    );
    v.call(main, vec![]).unwrap();
    stdout(&v)
}

#[test]
fn seeded_schedules_reproduce() {
    let fifo = run_with_seed(None);
    assert_eq!(fifo.lines().next(), Some("0:0"));
    assert_eq!(fifo.lines().count(), 12);
    let mut distinct = std::collections::HashSet::new();
    for seed in 1..=8 {
        let a = run_with_seed(Some(seed));
        let b = run_with_seed(Some(seed));
        assert_eq!(a, b, "seed {seed} must reproduce");
        let mut lines: Vec<&str> = a.lines().collect();
        lines.sort();
        assert_eq!(lines.len(), 12);
        distinct.insert(a);
    }
    assert!(
        distinct.len() > 1,
        "different seeds should interleave differently"
    );
}

// ---------------------------------------------------------------------------------------
// Phase 7: replay, Atom, par_map, early exit (virtual clock)

/// Four tasks that print, update an Atom, sleep (virtual time) and append to files (inline
/// under the test scheduler), next to a `par_map` that prints: every effect is a switch
/// point under the seeded scheduler.
fn busy_module() -> (Module, FuncId) {
    let mut m = Module::new();
    let atom_ty = m.types.atom(TypeId::INT);
    let inc = add_inc(&mut m);
    let worker = lambda_fn(
        &mut m,
        "worker",
        vec![],
        vec![("id", TypeId::INT), ("hits", atom_ty)],
        TypeId::UNIT,
        |b| {
            let (id, hits) = (b.capture(0), b.capture(1));
            for_range(b, 3, |b, i| {
                let line = b.interp(vec![lit("t"), sh(id), lit(":"), sh(i)]);
                print(b, line);
                let f = b.closure(inc, vec![]);
                b.intrinsic_eval(Intrinsic::AtomUpdate, vec![hits.into(), f.into()]);
                let sum = b.binary(BinOp::AddInt, id, i);
                let r = b.binary(BinOp::RemInt, sum, 3);
                let ms = b.binary(BinOp::MulInt, r, 10);
                sleep_ms(b, ms);
                let path = b.interp(vec![lit("f"), sh(id), lit(".txt")]);
                let text = b.interp(vec![sh(line), lit("\n")]);
                b.intrinsic_eval(Intrinsic::FsAppendText, vec![path.into(), text.into()]);
            });
            b.ret_unit();
        },
    );
    let pf = lambda_fn(
        &mut m,
        "pf",
        vec![("x", TypeId::INT)],
        vec![],
        TypeId::INT,
        |b| {
            let x = b.param(0);
            let line = b.interp(vec![lit("p"), sh(x)]);
            print(b, line);
            let r = b.binary(BinOp::MulInt, x, 10);
            b.ret(r);
        },
    );
    let main = m.declare_fn("main", &[], TypeId::UNIT);
    {
        let mut b = m.build(main);
        let hits = b.intrinsic(Intrinsic::AtomNew, vec![0.into()]);
        let s = b.scope_enter();
        for id in 0..4 {
            let c = b.closure(worker, vec![id.into(), hits.into()]);
            b.spawn(s, c);
        }
        let xs = b.list(TypeId::INT, vec![1.into(), 2.into(), 3.into()]);
        let f = b.closure(pf, vec![]);
        let ys = b.intrinsic(Intrinsic::ListParMap, vec![xs.into(), f.into(), 2.into()]);
        b.scope_exit(s, false);
        let total = b.intrinsic(Intrinsic::AtomGet, vec![hits.into()]);
        print(&mut b, total);
        print(&mut b, ys);
        let text = b.intrinsic(Intrinsic::FsReadText, vec![Operand::str("f0.txt")]);
        print(&mut b, text);
        b.ret_unit();
        b.finish();
    }
    (m, main)
}

fn run_busy(seed: u64) -> String {
    let (m, main) = busy_module();
    let mut v = vm_with(
        m,
        VmOptions {
            sched_seed: Some(seed),
            ..VmOptions::default()
        },
    );
    v.call(main, vec![]).unwrap();
    stdout(&v)
}

#[test]
fn a_concurrent_test_replays_exactly_from_its_seed() {
    let first = run_busy(42);
    for _ in 1..20 {
        assert_eq!(
            run_busy(42),
            first,
            "the same seed must give the same interleaving and output"
        );
    }
    let tail: Vec<&str> = first.lines().rev().take(3).collect();
    assert_eq!(
        tail,
        vec![r#"Ok("t0:0\nt0:1\nt0:2\n")"#, "[10, 20, 30]", "12"]
    );
    let mut sorted: Vec<&str> = first.lines().collect();
    sorted.sort();
    let mut outputs = std::collections::HashSet::new();
    for seed in 1..=10 {
        let out = run_busy(seed);
        let mut lines: Vec<&str> = out.lines().collect();
        lines.sort();
        assert_eq!(lines, sorted, "seed {seed}: the same lines in some order");
        outputs.insert(out);
    }
    assert!(
        outputs.len() > 1,
        "different seeds should interleave differently"
    );
}

/// `tasks` tasks, each updating one Atom `per_task` times with `f`; returns the total.
fn atom_counter(tasks: i64, per_task: i64, kind: &str, seed: Option<u64>) -> Value {
    let mut m = Module::new();
    let atom_ty = m.types.atom(TypeId::INT);
    let inc = add_inc(&mut m);
    // `fn(n) => scope { let t = spawn n + 1; t.join() }`: an update function that blocks.
    let add_one = lambda_fn(
        &mut m,
        "add_one",
        vec![],
        vec![("n", TypeId::INT)],
        TypeId::INT,
        |b| {
            let n = b.capture(0);
            let r = b.binary(BinOp::AddInt, n, 1);
            b.ret(r);
        },
    );
    let bump = lambda_fn(
        &mut m,
        "bump",
        vec![("n", TypeId::INT)],
        vec![],
        TypeId::INT,
        |b| {
            let n = b.param(0);
            let s = b.scope_enter();
            let c = b.closure(add_one, vec![n.into()]);
            let t = b.spawn(s, c);
            let r = b.intrinsic(Intrinsic::TaskJoin, vec![t.into()]);
            b.scope_exit(s, false);
            b.ret(r);
        },
    );
    let worker = lambda_fn(
        &mut m,
        "worker",
        vec![],
        vec![("hits", atom_ty)],
        TypeId::UNIT,
        |b| {
            let hits = b.capture(0);
            for_range(b, per_task, |b, _| match kind {
                "update" | "nested" => {
                    let f = b.closure(if kind == "update" { inc } else { bump }, vec![]);
                    b.intrinsic_eval(Intrinsic::AtomUpdate, vec![hits.into(), f.into()]);
                }
                _ => {
                    // Not atomic: read, then write.
                    let v = b.intrinsic(Intrinsic::AtomGet, vec![hits.into()]);
                    let n = b.binary(BinOp::AddInt, v, 1);
                    b.intrinsic_eval(Intrinsic::AtomSet, vec![hits.into(), n.into()]);
                }
            });
            b.ret_unit();
        },
    );
    let main = m.declare_fn("main", &[], TypeId::INT);
    {
        let mut b = m.build(main);
        let hits = b.intrinsic(Intrinsic::AtomNew, vec![0.into()]);
        let s = b.scope_enter();
        for_range(&mut b, tasks, |b, _| {
            let c = b.closure(worker, vec![hits.into()]);
            b.spawn(s, c);
        });
        b.scope_exit(s, false);
        let total = b.intrinsic(Intrinsic::AtomGet, vec![hits.into()]);
        b.ret(total);
        b.finish();
    }
    let mut v = vm_with(
        m,
        VmOptions {
            sched_seed: seed,
            ..VmOptions::default()
        },
    );
    v.call(main, vec![]).unwrap()
}

#[test]
fn fifty_tasks_times_a_thousand_atom_increments_total_fifty_thousand() {
    // The seeded scheduler switches tasks at every effect, so the updates interleave.
    assert_eq!(
        atom_counter(50, 1000, "update", Some(7)),
        Value::Int(50_000)
    );
    assert_eq!(atom_counter(50, 1000, "update", None), Value::Int(50_000));
    // An update function with its own scope blocks on a join, yet stays atomic.
    assert_eq!(atom_counter(20, 50, "nested", Some(3)), Value::Int(1_000));
    // The control: get-then-set loses updates under the same schedules.
    match atom_counter(50, 100, "get_set", Some(7)) {
        Value::Int(n) => assert!(n < 5_000, "get then set should lose updates, got {n}"),
        other => panic!("{other:?}"),
    }
}

/// `[1, ..., 6].par_map(f, max_tasks: max)` where `f` sleeps 100 ms (virtual): returns
/// `(results, elapsed_ms, peak_concurrency)`.
fn par_map_timing(max: i64, seed: Option<u64>) -> Value {
    let mut m = Module::new();
    let atom_ty = m.types.atom(TypeId::INT);
    let inc = add_inc(&mut m);
    let dec = lambda_fn(
        &mut m,
        "dec",
        vec![("n", TypeId::INT)],
        vec![],
        TypeId::INT,
        |b| {
            let n = b.param(0);
            let r = b.binary(BinOp::SubInt, n, 1);
            b.ret(r);
        },
    );
    let max_with = lambda_fn(
        &mut m,
        "max_with",
        vec![("p", TypeId::INT)],
        vec![("now", TypeId::INT)],
        TypeId::INT,
        |b| {
            let (p, now) = (b.param(0), b.capture(0));
            let r = b.intrinsic(Intrinsic::IntMax, vec![p.into(), now.into()]);
            b.ret(r);
        },
    );
    let f = lambda_fn(
        &mut m,
        "f",
        vec![("x", TypeId::INT)],
        vec![("running", atom_ty), ("peak", atom_ty)],
        TypeId::INT,
        |b| {
            let (x, running, peak) = (b.param(0), b.capture(0), b.capture(1));
            let i = b.closure(inc, vec![]);
            let now = b.intrinsic(Intrinsic::AtomUpdateAndGet, vec![running.into(), i.into()]);
            let mw = b.closure(max_with, vec![now.into()]);
            b.intrinsic_eval(Intrinsic::AtomUpdate, vec![peak.into(), mw.into()]);
            sleep_ms(b, 100);
            let d = b.closure(dec, vec![]);
            b.intrinsic_eval(Intrinsic::AtomUpdate, vec![running.into(), d.into()]);
            let r = b.binary(BinOp::MulInt, x, 2);
            b.ret(r);
        },
    );
    let main = m.declare_fn("main", &[], TypeId::UNIT);
    let ret_ty = {
        let l = m.types.list(TypeId::INT);
        m.types.tuple(vec![l, TypeId::INT, TypeId::INT])
    };
    m.functions[main.index()].ret = ret_ty;
    {
        let mut b = m.build(main);
        let running = b.intrinsic(Intrinsic::AtomNew, vec![0.into()]);
        let peak = b.intrinsic(Intrinsic::AtomNew, vec![0.into()]);
        let xs = b.list(TypeId::INT, (1..=6).map(Operand::int).collect());
        let fv = b.closure(f, vec![running.into(), peak.into()]);
        let t0 = b.intrinsic(Intrinsic::TimeUnixMs, vec![]);
        let ys = b.intrinsic(
            Intrinsic::ListParMap,
            vec![xs.into(), fv.into(), max.into()],
        );
        let t1 = b.intrinsic(Intrinsic::TimeUnixMs, vec![]);
        let elapsed = b.binary(BinOp::SubInt, t1, t0);
        let p = b.intrinsic(Intrinsic::AtomGet, vec![peak.into()]);
        let r = b.tuple(vec![ys.into(), elapsed.into(), p.into()]);
        b.ret(r);
        b.finish();
    }
    let mut v = vm_with(
        m,
        VmOptions {
            sched_seed: seed,
            ..VmOptions::default()
        },
    );
    v.call(main, vec![]).unwrap()
}

fn timing(results: &[i64], elapsed: i64, peak: i64) -> Value {
    Value::record(vec![
        Value::list(results.iter().map(|&x| Value::Int(x)).collect()),
        Value::Int(elapsed),
        Value::Int(peak),
    ])
}

#[test]
fn par_map_bounds_its_tasks_and_keeps_input_order() {
    let doubled = [2, 4, 6, 8, 10, 12];
    for seed in [None, Some(1), Some(99)] {
        assert_eq!(
            par_map_timing(2, seed),
            timing(&doubled, 300, 2),
            "max_tasks: 2, seed {seed:?}"
        );
        assert_eq!(
            par_map_timing(1, seed),
            timing(&doubled, 600, 1),
            "max_tasks: 1, seed {seed:?}"
        );
        // 0 means the default (8 on the VM): all six at once.
        assert_eq!(
            par_map_timing(0, seed),
            timing(&doubled, 100, 6),
            "max_tasks: 0, seed {seed:?}"
        );
    }
}

#[test]
fn a_panic_in_par_map_cancels_the_other_workers() {
    // f(x) sleeps 10 * x ms, panics on 3, else prints x. With 2 workers: 1 and 2 finish, the
    // worker that takes 3 panics at t = 40 while the other is sleeping on 4 until t = 60.
    let mut m = Module::new();
    let f = lambda_fn(
        &mut m,
        "main.<lambda#1>",
        vec![("x", TypeId::INT)],
        vec![],
        TypeId::INT,
        |b| {
            let x = b.param(0);
            let ms = b.binary(BinOp::MulInt, x, 10);
            sleep_ms(b, ms);
            let bad = b.binary(BinOp::EqInt, x, 3);
            panic_if(b, bad, "bad item");
            print(b, x);
            b.ret(x);
        },
    );
    let lt = m.types.list(TypeId::INT);
    let main = m.declare_fn("main", &[], lt);
    {
        let mut b = m.build(main);
        let xs = b.list(TypeId::INT, (1..=6).map(Operand::int).collect());
        let fv = b.closure(f, vec![]);
        let ys = b.intrinsic(Intrinsic::ListParMap, vec![xs.into(), fv.into(), 2.into()]);
        b.ret(ys);
        b.finish();
    }
    let mut v = vm(m);
    let start = v.runtime().clock.unix_ms();
    match v.call(main, vec![]) {
        Err(Failure::Panic(p)) => {
            assert_eq!(p.message, "bad item");
            assert_eq!(p.trace[0].function, "main.<lambda#1>");
            assert_eq!(p.trace[1].function, "List.par_map");
            assert!(
                p.notes.iter().any(|n| n.contains("in a task")),
                "{:?}",
                p.notes
            );
        }
        other => panic!("expected a panic, got {other:?}"),
    }
    assert_eq!(stdout(&v), "1\n2\n");
    assert_eq!(v.runtime().clock.unix_ms() - start, 40);
}

#[test]
fn leaving_a_scope_early_cancels_its_tasks() {
    // scope { spawn { sleep(1000); print("a") }; spawn { sleep(50); print("b") }; sleep(10);
    //         return 7 }  -- `return` leaves the scope with ScopeExit { cancel: true }.
    let mut m = Module::new();
    let a = lambda(&mut m, "a", vec![], TypeId::UNIT, |b| {
        sleep(b, 1000);
        print(b, "a");
        b.ret_unit();
    });
    let bb = lambda(&mut m, "b", vec![], TypeId::UNIT, |b| {
        sleep(b, 50);
        print(b, "b");
        b.ret_unit();
    });
    let main = m.declare_fn("main", &[], TypeId::INT);
    {
        let mut b = m.build(main);
        let s = b.scope_enter();
        let ca = b.closure(a, vec![]);
        let cb = b.closure(bb, vec![]);
        b.spawn(s, ca);
        b.spawn(s, cb);
        sleep(&mut b, 10);
        b.scope_exit(s, true);
        b.ret(7);
        b.finish();
    }
    for seed in [None, Some(5)] {
        let mut v = vm_with(
            m.clone(),
            VmOptions {
                sched_seed: seed,
                ..VmOptions::default()
            },
        );
        let start = v.runtime().clock.unix_ms();
        assert_eq!(v.call(main, vec![]).unwrap(), Value::Int(7));
        assert_eq!(stdout(&v), "", "cancelled tasks never ran on");
        assert_eq!(v.runtime().clock.unix_ms() - start, 10);
    }
}

#[test]
fn joining_an_outside_task_inside_atom_update_panics() {
    // let t = spawn sleep(10); atom.update(fn(n) => n + t.join())
    let mut m = Module::new();
    let task_ty = m.types.task(TypeId::INT);
    let atom_ty = m.types.atom(TypeId::INT);
    let work = lambda(&mut m, "work", vec![], TypeId::INT, |b| {
        sleep(b, 10);
        b.ret(1);
    });
    let f = lambda_fn(
        &mut m,
        "f",
        vec![("n", TypeId::INT)],
        vec![("t", task_ty)],
        TypeId::INT,
        |b| {
            let (n, t) = (b.param(0), b.capture(0));
            let r = b.intrinsic(Intrinsic::TaskJoin, vec![t.into()]);
            let s = b.binary(BinOp::AddInt, n, r);
            b.ret(s);
        },
    );
    let _ = atom_ty;
    let main = m.declare_fn("main", &[], TypeId::UNIT);
    {
        let mut b = m.build(main);
        let atom = b.intrinsic(Intrinsic::AtomNew, vec![0.into()]);
        let s = b.scope_enter();
        let c = b.closure(work, vec![]);
        let t = b.spawn(s, c);
        let fv = b.closure(f, vec![t.into()]);
        b.intrinsic_eval(Intrinsic::AtomUpdate, vec![atom.into(), fv.into()]);
        b.scope_exit(s, false);
        b.ret_unit();
        b.finish();
    }
    let mut v = vm(m);
    let err = v.call(main, vec![]).unwrap_err();
    assert!(
        err.to_string().contains("can't wait inside Atom.update"),
        "{err}"
    );
}
