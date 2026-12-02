//! Phase 7 under the real clock: blocking calls on helper threads, cancellation of tasks
//! blocked in them, 10,000 sleeping tasks, `par_map` overlap, and servers that run a task
//! per request or connection.

mod common;
use common::*;
use glass_ir::*;
use glass_vm::{Failure, Value, VmOptions};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::time::{Duration, Instant};

fn fifo() -> VmOptions {
    VmOptions::default()
}

fn strings(b: &mut FnBuilder<'_>, items: &[&str]) -> Local {
    b.list(
        TypeId::STRING,
        items.iter().map(|s| Operand::str(*s)).collect(),
    )
}

/// `proc.run(program, args)`, result discarded unless printed.
fn proc_run(b: &mut FnBuilder<'_>, program: &str, args: &[&str]) -> Local {
    let a = strings(b, args);
    let ret = {
        let out = b.types().std(StdType::ProcOutput);
        let err = b.types().std(StdType::ProcError);
        b.types().result(out, err)
    };
    b.intrinsic_typed(
        Intrinsic::ProcRun,
        vec![Operand::str(program), a.into()],
        ret,
    )
}

/// A unique path under the system temp directory.
fn temp_path(name: &str) -> std::path::PathBuf {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    std::env::temp_dir().join(format!("glass-vm-{name}-{}-{nanos}", std::process::id()))
}

#[test]
fn blocking_calls_overlap_on_helper_threads() {
    // Four tasks each run `sleep 0.2`: on helper threads they overlap (~0.2 s, not 0.8 s).
    let mut m = Module::new();
    let task = lambda_fn(&mut m, "task", vec![], vec![], TypeId::UNIT, |b| {
        let r = proc_run(b, "sleep", &["0.2"]);
        let st = b.intrinsic(Intrinsic::ResultIsOk, vec![r.into()]);
        print(b, st);
        b.ret_unit();
    });
    let main = m.declare_fn("main", &[], TypeId::UNIT);
    {
        let mut b = m.build(main);
        let s = b.scope_enter();
        for _ in 0..4 {
            let c = b.closure(task, vec![]);
            b.spawn(s, c);
        }
        b.scope_exit(s, false);
        b.ret_unit();
        b.finish();
    }
    let mut v = vm_real(m, &["proc=sleep"], fifo());
    let t0 = Instant::now();
    v.call(main, vec![]).unwrap();
    let el = t0.elapsed();
    assert_eq!(stdout(&v), "true\ntrue\ntrue\ntrue\n");
    assert!(
        el < Duration::from_millis(600),
        "the calls should overlap: {el:?}"
    );
}

#[test]
fn file_calls_from_many_tasks() {
    // 20 tasks each write a file and read it back, on helper threads.
    let dir = temp_path("fs");
    std::fs::create_dir_all(&dir).unwrap();
    let d = dir.to_string_lossy().into_owned();
    let mut m = Module::new();
    let task = lambda_fn(
        &mut m,
        "task",
        vec![],
        vec![("i", TypeId::INT), ("dir", TypeId::STRING)],
        TypeId::STRING,
        |b| {
            let (i, dir) = (b.capture(0), b.capture(1));
            let path = b.interp(vec![sh(dir), lit("/f"), sh(i), lit(".txt")]);
            let text = b.interp(vec![lit("file "), sh(i)]);
            b.intrinsic_eval(Intrinsic::FsWriteText, vec![path.into(), text.into()]);
            let back = b.intrinsic(Intrinsic::FsReadText, vec![path.into()]);
            let s = b.show(back);
            b.ret(s);
        },
    );
    let main = m.declare_fn("main", &[], TypeId::STRING);
    {
        let mut b = m.build(main);
        let s = b.scope_enter();
        let task_ty = b.types().task(TypeId::STRING);
        let lt = b.types().list(task_ty);
        let tasks = b.local(lt, "tasks");
        b.assign(tasks, Rvalue::List(lt, vec![]));
        for_range(&mut b, 20, |b, i| {
            let c = b.closure(task, vec![i.into(), Operand::str(d.clone())]);
            let t = b.spawn(s, c);
            b.call_mut(
                Place::local(tasks),
                MutCallee::Intrinsic(Intrinsic::ListPush),
                vec![t.into()],
            );
        });
        // The last task's result.
        let n = b.intrinsic(Intrinsic::ListLen, vec![tasks.into()]);
        let last = b.binary(BinOp::SubInt, n, 1);
        let t = b.read(Place::local(tasks).index(last));
        let r = b.intrinsic(Intrinsic::TaskJoin, vec![t.into()]);
        b.scope_exit(s, false);
        b.ret(r);
        b.finish();
    }
    let flags = [format!("fs={d}:read"), format!("fs={d}:write")];
    let flags: Vec<&str> = flags.iter().map(String::as_str).collect();
    let mut v = vm_real(m, &flags, fifo());
    assert_eq!(
        v.call(main, vec![]).unwrap(),
        Value::str(r#"Ok("file 19")"#)
    );
    for i in 0..20 {
        assert_eq!(
            std::fs::read_to_string(dir.join(format!("f{i}.txt"))).unwrap(),
            format!("file {i}")
        );
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn capability_checks_happen_before_dispatch() {
    // A sibling keeps the scheduler busy, so the calls would go to helper threads; the
    // denial is raised at once in the calling task, which cancels the sleeper.
    for (name, call) in [("fs", 0), ("http", 1), ("proc", 2)] {
        let mut m = Module::new();
        let sleeper = lambda_fn(&mut m, "sleeper", vec![], vec![], TypeId::UNIT, |b| {
            sleep_ms(b, 2000);
            b.ret_unit();
        });
        let caller = lambda_fn(
            &mut m,
            "main.<lambda#1>",
            vec![],
            vec![],
            TypeId::UNIT,
            |b| {
                match call {
                    0 => {
                        b.intrinsic_eval(
                            Intrinsic::FsReadText,
                            vec![Operand::str("/etc/hostname")],
                        );
                    }
                    1 => {
                        let h = b.map(TypeId::STRING, TypeId::STRING, vec![]);
                        b.intrinsic_eval(
                            Intrinsic::HttpGet,
                            vec![Operand::str("http://127.0.0.1:9/"), h.into(), 1000.into()],
                        );
                    }
                    _ => {
                        proc_run(b, "sleep", &["1"]);
                    }
                }
                b.ret_unit();
            },
        );
        let main = m.declare_fn("main", &[], TypeId::UNIT);
        {
            let mut b = m.build(main);
            let s = b.scope_enter();
            let c1 = b.closure(sleeper, vec![]);
            let c2 = b.closure(caller, vec![]);
            b.spawn(s, c1);
            b.spawn(s, c2);
            b.scope_exit(s, false);
            b.ret_unit();
            b.finish();
        }
        let mut v = vm_real(m, &[], fifo());
        let t0 = Instant::now();
        match v.call(main, vec![]) {
            Err(Failure::Panic(p)) => {
                assert_eq!(p.code, "R0009", "{name}: {p}");
                assert_eq!(p.trace[0].function, "main.<lambda#1>", "{name}");
            }
            other => panic!("{name}: expected a denial, got {other:?}"),
        }
        assert!(
            t0.elapsed() < Duration::from_millis(500),
            "{name}: the sleeper was cancelled"
        );
    }
}

#[test]
fn leaving_a_scope_early_waits_for_calls_in_flight() {
    // scope { spawn { proc.run("sh", "sleep 0.3; echo done > marker"); print("a") };
    //         spawn { sleep(5000); print("b") }; sleep(50); return }
    // The scope cancels both; it can't interrupt the subprocess, so it waits for it: the
    // marker exists when the call returns, and neither task ran on.
    let marker = temp_path("marker");
    let script = format!("sleep 0.3; echo done > '{}'", marker.display());
    let mut m = Module::new();
    let a = lambda_fn(&mut m, "a", vec![], vec![], TypeId::UNIT, |b| {
        proc_run(b, "sh", &["-c", &script]);
        print(b, "a");
        b.ret_unit();
    });
    let bb = lambda_fn(&mut m, "b", vec![], vec![], TypeId::UNIT, |b| {
        sleep_ms(b, 5000);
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
        sleep_ms(&mut b, 50);
        b.scope_exit(s, true);
        b.ret(1);
        b.finish();
    }
    let mut v = vm_real(m, &["proc=sh"], fifo());
    let t0 = Instant::now();
    assert_eq!(v.call(main, vec![]).unwrap(), Value::Int(1));
    let el = t0.elapsed();
    assert!(
        marker.exists(),
        "the scope returned before the subprocess finished"
    );
    assert!(
        el >= Duration::from_millis(300) && el < Duration::from_secs(3),
        "{el:?}"
    );
    assert_eq!(stdout(&v), "");
    let _ = std::fs::remove_file(&marker);
}

#[test]
fn a_panicking_task_cancels_siblings_blocked_in_calls() {
    let mut m = Module::new();
    let failing = lambda_fn(
        &mut m,
        "main.<lambda#1>",
        vec![],
        vec![],
        TypeId::UNIT,
        |b| {
            sleep_ms(b, 20);
            b.panic(PanicKind::Explicit, "boom");
        },
    );
    let in_call = lambda_fn(&mut m, "in_call", vec![], vec![], TypeId::UNIT, |b| {
        proc_run(b, "sleep", &["0.3"]);
        print(b, "in_call ran on");
        b.ret_unit();
    });
    let sleeping = lambda_fn(&mut m, "sleeping", vec![], vec![], TypeId::UNIT, |b| {
        sleep_ms(b, 5000);
        print(b, "sleeping ran on");
        b.ret_unit();
    });
    let main = m.declare_fn("main", &[], TypeId::UNIT);
    {
        let mut b = m.build(main);
        let s = b.scope_enter();
        for f in [failing, in_call, sleeping] {
            let c = b.closure(f, vec![]);
            b.spawn(s, c);
        }
        b.scope_exit(s, false);
        print(&mut b, "after the scope");
        b.ret_unit();
        b.finish();
    }
    let mut v = vm_real(m, &["proc=sleep"], fifo());
    let t0 = Instant::now();
    match v.call(main, vec![]) {
        Err(Failure::Panic(p)) => {
            assert_eq!(p.message, "boom");
            assert!(
                p.notes.iter().any(|n| n.contains("in a task")),
                "{:?}",
                p.notes
            );
        }
        other => panic!("expected a panic, got {other:?}"),
    }
    let el = t0.elapsed();
    assert_eq!(stdout(&v), "");
    // The scope waited for the subprocess (0.3 s), not for the 5 s sleeper.
    assert!(
        el >= Duration::from_millis(280) && el < Duration::from_secs(3),
        "{el:?}"
    );
}

/// `n` tasks, task `i` sleeping `base + i % 30` ms (real clock) and then counting itself in
/// an Atom; returns the count.
fn sleepers(n: i64, base: i64) -> (Module, FuncId) {
    let mut m = Module::new();
    let atom_ty = m.types.atom(TypeId::INT);
    let inc = add_inc(&mut m);
    let task = lambda_fn(
        &mut m,
        "task",
        vec![],
        vec![("ms", TypeId::INT), ("hits", atom_ty)],
        TypeId::UNIT,
        |b| {
            let (ms, hits) = (b.capture(0), b.capture(1));
            sleep_ms(b, ms);
            let f = b.closure(inc, vec![]);
            b.intrinsic_eval(Intrinsic::AtomUpdate, vec![hits.into(), f.into()]);
            b.ret_unit();
        },
    );
    let main = m.declare_fn("main", &[], TypeId::INT);
    {
        let mut b = m.build(main);
        let hits = b.intrinsic(Intrinsic::AtomNew, vec![0.into()]);
        let s = b.scope_enter();
        for_range(&mut b, n, |b, i| {
            let r = b.binary(BinOp::RemInt, i, 30);
            let ms = b.binary(BinOp::AddInt, r, base);
            let c = b.closure(task, vec![ms.into(), hits.into()]);
            b.spawn(s, c);
        });
        b.scope_exit(s, false);
        let total = b.intrinsic(Intrinsic::AtomGet, vec![hits.into()]);
        b.ret(total);
        b.finish();
    }
    (m, main)
}

#[test]
fn ten_thousand_tasks_sleep_on_timers() {
    let (m, main) = sleepers(10_000, 50);
    let mut v = vm_real(m, &[], fifo());
    let t0 = Instant::now();
    assert_eq!(v.call(main, vec![]).unwrap(), Value::Int(10_000));
    let el = t0.elapsed();
    // The longest sleep is 79 ms; one thread sleeps for all of them.
    assert!(
        el >= Duration::from_millis(79) && el < Duration::from_secs(5),
        "{el:?}"
    );
}

/// Run alone for a clean number:
/// `cargo test --offline -p glass_vm --test io_concurrency -- --ignored --nocapture`
#[test]
#[ignore = "measures this process's peak memory; run it alone"]
fn ten_thousand_sleeping_tasks_fit_in_200_mb() {
    let before = peak_rss_mib();
    let (m, main) = sleepers(10_000, 200);
    let mut v = vm_real(m, &[], fifo());
    let t0 = Instant::now();
    assert_eq!(v.call(main, vec![]).unwrap(), Value::Int(10_000));
    let el = t0.elapsed();
    let peak = peak_rss_mib().expect("VmHWM from /proc/self/status");
    println!(
        "10,000 sleeping tasks: peak RSS {peak:.1} MiB (before the run: {:.1} MiB), {el:?}",
        before.unwrap_or(0.0)
    );
    assert!(peak < 200.0, "peak RSS {peak:.1} MiB");
}

/// `[1..6].par_map(fn(x) => { sleep(100); x * 2 }, max_tasks: max)` under the real clock.
fn par_map_real(max: i64) -> (Value, Duration) {
    let mut m = Module::new();
    let f = lambda_fn(
        &mut m,
        "f",
        vec![("x", TypeId::INT)],
        vec![],
        TypeId::INT,
        |b| {
            let x = b.param(0);
            sleep_ms(b, 100);
            let r = b.binary(BinOp::MulInt, x, 2);
            b.ret(r);
        },
    );
    let lt = m.types.list(TypeId::INT);
    let main = m.declare_fn("main", &[], lt);
    {
        let mut b = m.build(main);
        let xs = b.list(TypeId::INT, (1..=6).map(Operand::int).collect());
        let fv = b.closure(f, vec![]);
        let ys = b.intrinsic(
            Intrinsic::ListParMap,
            vec![xs.into(), fv.into(), max.into()],
        );
        b.ret(ys);
        b.finish();
    }
    let mut v = vm_real(m, &[], fifo());
    let t0 = Instant::now();
    let r = v.call(main, vec![]).unwrap();
    (r, t0.elapsed())
}

#[test]
fn par_map_overlaps_io_bound_work() {
    let expected = Value::list([2, 4, 6, 8, 10, 12].into_iter().map(Value::Int).collect());
    let (r, el) = par_map_real(2);
    println!("par_map over 6 items sleeping 100 ms, max_tasks: 2: {el:?}");
    assert_eq!(r, expected);
    assert!(
        el >= Duration::from_millis(290) && el < Duration::from_millis(550),
        "max_tasks: 2 took {el:?}"
    );
    let (r, el) = par_map_real(0);
    assert_eq!(r, expected);
    assert!(
        el >= Duration::from_millis(95) && el < Duration::from_millis(350),
        "max_tasks: 0 took {el:?}"
    );
}

// ---------------------------------------------------------------------------------------
// Servers

/// One HTTP/1.1 request on a fresh connection; returns (status, body).
fn http_get(port: u16, path: &str) -> std::io::Result<(u16, String)> {
    let mut s = TcpStream::connect(("127.0.0.1", port))?;
    s.set_read_timeout(Some(Duration::from_secs(10)))?;
    write!(
        s,
        "GET {path} HTTP/1.1\r\nhost: localhost\r\nconnection: close\r\n\r\n"
    )?;
    let mut text = String::new();
    s.read_to_string(&mut text)?;
    let status = text.get(9..12).and_then(|c| c.parse().ok()).unwrap_or(0);
    let body = text
        .split_once("\r\n\r\n")
        .map(|x| x.1.to_string())
        .unwrap_or_default();
    Ok((status, body))
}

/// `listen(port, "127.0.0.1").expect("bound").serve(h)`, as `Server.serve` (`http`) or
/// `Listener.serve`.
fn listen_and_serve(b: &mut FnBuilder<'_>, http: bool, port: u16, h: Local) -> Local {
    let (listen, serve) = if http {
        (Intrinsic::HttpListen, Intrinsic::ServerServe)
    } else {
        (Intrinsic::NetListen, Intrinsic::ListenerServe)
    };
    let r = b.intrinsic(listen, vec![(port as i64).into(), Operand::str("127.0.0.1")]);
    let bound = b.intrinsic(Intrinsic::ResultExpect, vec![r.into(), Operand::str("bound")]);
    b.intrinsic(serve, vec![bound.into(), h.into()])
}

fn wait_for_port(port: u16) {
    for _ in 0..500 {
        if TcpStream::connect(("127.0.0.1", port)).is_ok() {
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("the server never started on port {port}");
}

#[test]
fn http_serve_runs_each_request_in_its_own_task() {
    let port = free_port();
    let (m, main, _) = http_server_module(port);
    let grant = format!("net=listen:{port}");
    let mut v = vm_real(m, &[&grant], fifo());

    let client = std::thread::spawn(move || {
        wait_for_port(port);
        let t0 = Instant::now();
        let threads: Vec<_> = (0..20)
            .map(|i| std::thread::spawn(move || http_get(port, &format!("/r{i}"))))
            .collect();
        let results: Vec<(u16, String)> = threads
            .into_iter()
            .map(|t| t.join().unwrap().unwrap())
            .collect();
        let el = t0.elapsed();
        let stop = http_get(port, "/stop").unwrap();
        (results, el, stop)
    });
    let outcome = v.call(main, vec![]);
    let (results, el, stop) = client.join().unwrap();
    for (i, (status, body)) in results.iter().enumerate() {
        assert_eq!(
            (*status, body.as_str()),
            (200, format!("hello /r{i}").as_str())
        );
    }
    assert!(
        el < Duration::from_millis(1500),
        "20 requests sleeping 200 ms each must overlap: {el:?}"
    );
    assert_eq!(stop.0, 500, "a handler panic answers 500");
    match outcome {
        Err(Failure::Panic(p)) => {
            assert_eq!(p.message, "stop");
            assert_eq!(p.trace[0].function, "handler");
            assert!(
                p.notes.iter().any(|n| n.contains("in a task")),
                "{:?}",
                p.notes
            );
        }
        other => panic!("the server should stop with the handler's panic, got {other:?}"),
    }
    println!("20 concurrent requests (200 ms handler each): {el:?}");
}

#[test]
fn net_listen_runs_each_connection_in_its_own_task() {
    // handler(conn) { let n = hits.update_and_get(+1); if n > 10 { panic("enough") };
    //                 conn.read_line(); sleep(200); conn.write_text("hi\n") }
    let port = free_port();
    let mut m = Module::new();
    let atom_ty = m.types.atom(TypeId::INT);
    let conn_ty = m.types.handle(HandleKind::Conn);
    let inc = add_inc(&mut m);
    let handler = lambda_fn(
        &mut m,
        "handler",
        vec![("conn", conn_ty)],
        vec![("hits", atom_ty)],
        TypeId::UNIT,
        |b| {
            let (conn, hits) = (b.param(0), b.capture(0));
            let f = b.closure(inc, vec![]);
            let n = b.intrinsic(Intrinsic::AtomUpdateAndGet, vec![hits.into(), f.into()]);
            let over = b.binary(BinOp::GtInt, n, 10);
            panic_if(b, over, "enough");
            b.intrinsic_eval(Intrinsic::ConnReadLine, vec![conn.into()]);
            sleep_ms(b, 200);
            b.intrinsic_eval(
                Intrinsic::ConnWriteText,
                vec![conn.into(), Operand::str("hi\n")],
            );
            b.ret_unit();
        },
    );
    let ret = {
        let e = m.types.std(StdType::NetError);
        m.types.result(TypeId::UNIT, e)
    };
    let main = m.declare_fn("main", &[], ret);
    {
        let mut b = m.build(main);
        let hits = b.intrinsic(Intrinsic::AtomNew, vec![0.into()]);
        let h = b.closure(handler, vec![hits.into()]);
        let r = listen_and_serve(&mut b, false, port, h);
        b.ret(r);
        b.finish();
    }
    let grant = format!("net=listen:{port}");
    let mut v = vm_real(m, &[&grant], fifo());

    let client = std::thread::spawn(move || {
        wait_for_port(port);
        // The probe connection in wait_for_port counted as hit 1; 9 more fit.
        let t0 = Instant::now();
        let threads: Vec<_> = (0..9)
            .map(|_| {
                std::thread::spawn(move || {
                    let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
                    s.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
                    s.write_all(b"hello\n").unwrap();
                    let mut line = String::new();
                    BufReader::new(s).read_line(&mut line).unwrap();
                    line
                })
            })
            .collect();
        let lines: Vec<String> = threads.into_iter().map(|t| t.join().unwrap()).collect();
        let el = t0.elapsed();
        // Hit 11 panics: the server stops.
        let _ = TcpStream::connect(("127.0.0.1", port));
        (lines, el)
    });
    let outcome = v.call(main, vec![]);
    let (lines, el) = client.join().unwrap();
    assert!(lines.iter().all(|l| l == "hi\n"), "{lines:?}");
    assert!(
        el < Duration::from_millis(1200),
        "9 connections handled 200 ms each must overlap: {el:?}"
    );
    match outcome {
        Err(Failure::Panic(p)) => assert_eq!(p.message, "enough"),
        other => panic!("expected the handler's panic, got {other:?}"),
    }
}

/// `handler(req) { if req.path == "/stop" { panic("stop") }; sleep(200); Response(200, path) }`
/// and `main` serving it on `port`.
fn http_server_module(port: u16) -> (Module, FuncId, FuncId) {
    let mut m = Module::new();
    let req_ty = m.types.std(StdType::HttpRequest);
    let resp_ty = m.types.std(StdType::HttpResponse);
    let handler = lambda_fn(
        &mut m,
        "handler",
        vec![("req", req_ty)],
        vec![],
        resp_ty,
        |b| {
            let req = b.param(0);
            let path = b.field(req, 1);
            let stop = b.binary(BinOp::Eq, path, Operand::str("/stop"));
            panic_if(b, stop, "stop");
            sleep_ms(b, 200);
            let headers = b.map(TypeId::STRING, TypeId::STRING, vec![]);
            let body = b.interp(vec![lit("hello "), sh(path)]);
            let r = b.make_struct(resp_ty, vec![200.into(), headers.into(), body.into()]);
            b.ret(r);
        },
    );
    let ret = {
        let e = m.types.std(StdType::HttpError);
        m.types.result(TypeId::UNIT, e)
    };
    let main = m.declare_fn("main", &[], ret);
    {
        let mut b = m.build(main);
        let h = b.closure(handler, vec![]);
        let r = listen_and_serve(&mut b, true, port, h);
        b.ret(r);
        b.finish();
    }
    (m, main, handler)
}

#[test]
fn http_serve_under_the_test_scheduler() {
    // Seeded scheduler, virtual clock: the handler's sleep takes no time, and requests are
    // taken only when no task can run.
    let port = free_port();
    let (m, main, _) = http_server_module(port);
    let prog = std::rc::Rc::new(glass_vm::Program::new(m).unwrap());
    let grant = format!("net=listen:{port}");
    let rt = glass_runtime::Runtime::for_test(&[grant.as_str()], 7)
        .unwrap()
        .with_stdio(glass_runtime::io::Stdio::captured(""));
    let mut v = glass_vm::Vm::new(
        prog,
        rt,
        VmOptions {
            sched_seed: Some(11),
            ..VmOptions::default()
        },
    );
    let client = std::thread::spawn(move || {
        wait_for_port(port);
        let t0 = Instant::now();
        let threads: Vec<_> = (0..10)
            .map(|i| std::thread::spawn(move || http_get(port, &format!("/t{i}"))))
            .collect();
        let results: Vec<(u16, String)> = threads
            .into_iter()
            .map(|t| t.join().unwrap().unwrap())
            .collect();
        let el = t0.elapsed();
        let stop = http_get(port, "/stop").unwrap();
        (results, el, stop)
    });
    let start = v.runtime().clock.unix_ms();
    let outcome = v.call(main, vec![]);
    let (results, el, stop) = client.join().unwrap();
    for (i, (status, body)) in results.iter().enumerate() {
        assert_eq!(
            (*status, body.as_str()),
            (200, format!("hello /t{i}").as_str())
        );
    }
    assert!(
        el < Duration::from_millis(1000),
        "virtual sleeps are instant: {el:?}"
    );
    assert_eq!(stop.0, 500);
    assert!(
        matches!(outcome, Err(Failure::Panic(ref p)) if p.message == "stop"),
        "{outcome:?}"
    );
    // Each request's 200 ms passed on the virtual clock, at most all of them in a row.
    let moved = v.runtime().clock.unix_ms() - start;
    assert!(
        (200..=2000).contains(&moved),
        "virtual time moved {moved} ms"
    );
}

#[test]
fn client_tasks_call_a_server_in_the_same_program() {
    // scope { spawn http.listen(port).expect("bound").serve(handler);
    //         let ts = 20 × spawn http.get("/rI").expect("get").status
    //         print(sum of joins); http.get("/stop") }
    // The handler sleeps 200 ms: the 20 gets (on helper threads) overlap with each other and
    // with the handler tasks. "/stop" makes the server task panic, which ends the scope.
    let port = free_port();
    let (mut m, _, handler) = http_server_module(port);
    let resp_ty = m.types.std(StdType::HttpResponse);
    let http_ret = {
        let e = m.types.std(StdType::HttpError);
        m.types.result(resp_ty, e)
    };
    let serve_ret = {
        let e = m.types.std(StdType::HttpError);
        m.types.result(TypeId::UNIT, e)
    };
    let server = lambda_fn(&mut m, "server", vec![], vec![], serve_ret, |b| {
        let h = b.closure(handler, vec![]);
        let r = listen_and_serve(b, true, port, h);
        b.ret(r);
    });
    let get = lambda_fn(
        &mut m,
        "get",
        vec![],
        vec![("path", TypeId::STRING)],
        TypeId::INT,
        |b| {
            let path = b.capture(0);
            let url = b.interp(vec![lit(&format!("http://127.0.0.1:{port}")), sh(path)]);
            let headers = b.map(TypeId::STRING, TypeId::STRING, vec![]);
            let r = b.intrinsic_typed(
                Intrinsic::HttpGet,
                vec![url.into(), headers.into(), 5000.into()],
                http_ret,
            );
            let resp = b.intrinsic(Intrinsic::ResultExpect, vec![r.into(), Operand::str("get")]);
            let status = b.field(resp, 0);
            b.ret(status);
        },
    );
    let main2 = m.declare_fn("main2", &[], TypeId::UNIT);
    {
        let mut b = m.build(main2);
        let s = b.scope_enter();
        let sv = b.closure(server, vec![]);
        b.spawn(s, sv);
        let task_ty = b.types().task(TypeId::INT);
        let lt = b.types().list(task_ty);
        let tasks = b.local(lt, "tasks");
        b.assign(tasks, Rvalue::List(lt, vec![]));
        for_range(&mut b, 20, |b, i| {
            let path = b.interp(vec![lit("/r"), sh(i)]);
            let c = b.closure(get, vec![path.into()]);
            let t = b.spawn(s, c);
            b.call_mut(
                Place::local(tasks),
                MutCallee::Intrinsic(Intrinsic::ListPush),
                vec![t.into()],
            );
        });
        let total = b.local(TypeId::INT, "total");
        b.copy(total, 0);
        for_range(&mut b, 20, |b, i| {
            let t = b.read(Place::local(tasks).index(i));
            let st = b.intrinsic(Intrinsic::TaskJoin, vec![t.into()]);
            b.assign(
                total,
                Rvalue::Binary(BinOp::AddInt, Operand::Copy(total), Operand::Copy(st)),
            );
        });
        print(&mut b, total);
        let stop = b.interp(vec![lit("/stop")]);
        let c = b.closure(get, vec![stop.into()]);
        let t = b.spawn(s, c);
        let st = b.intrinsic(Intrinsic::TaskJoin, vec![t.into()]);
        print(&mut b, st);
        b.scope_exit(s, false);
        b.ret_unit();
        b.finish();
    }
    let flags = [
        format!("net=listen:{port}"),
        format!("net=127.0.0.1:{port}"),
    ];
    let flags: Vec<&str> = flags.iter().map(String::as_str).collect();
    let mut v = vm_real(m, &flags, fifo());
    let t0 = Instant::now();
    let outcome = v.call(main2, vec![]);
    let el = t0.elapsed();
    let out = stdout(&v);
    assert!(out.starts_with("4000\n"), "{out:?}");
    match outcome {
        Err(Failure::Panic(p)) => assert_eq!(p.message, "stop"),
        other => panic!("expected the server's panic, got {other:?}"),
    }
    assert!(
        el < Duration::from_millis(1500),
        "the 20 requests should overlap: {el:?}"
    );
}
