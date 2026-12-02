//! `http.serve` and `net.listen` in native code: every request (or connection) runs in its
//! own task, as on the VM (`glass_vm::servers`, ADR-205/212).
//!
//! The port is bound on the Glass thread, behind the capability check. A thread accepts:
//! for HTTP, the runtime's `http::Server` reads each request on a connection thread and
//! hands it to the serving task with a reply channel; for `net.listen`, the accept loop
//! hands over each connection. The serving task owns a scope: it starts a task per request,
//! replies when that task returns, and frees it. A handler panic gives its client a 500,
//! cancels the other handlers, stops the server, and is re-raised by `serve`/`listen` once
//! every handler has stopped.

use crate::atom::ClosureThunk;
use crate::panic::{panic_with, Site};
use crate::reflect::{reflect, Slot};
use crate::sched::{self, Outcome, Source};
use crate::state::state;
use glass_ir::TypeId;
use glass_runtime::{http, net, Panic};
use glass_vm::host;
use glass_vm::value::{Handle, Value};
use std::collections::HashMap;
use std::net::{SocketAddr, TcpStream};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc};
use std::time::Duration;

enum Item {
    Request(http::Request, mpsc::Sender<Result<http::Response, Panic>>),
    HttpStopped(Option<Panic>),
    Conn(net::Conn),
    AcceptFailed(net::NetError),
}

enum Ending {
    /// A handler panicked: the scope re-raises it.
    Panic,
    Fault(Panic),
    Value(Value),
}

/// `http.serve(port, handler)` (`kind` 0) or `net.listen(port, handler)` (`kind` 1).
/// `handler` is the function value `(code, env)`, called through `thunk`; `arg`/`ret` are
/// its parameter and result types, `out_t` the type of the call's result.
#[no_mangle]
pub unsafe extern "C" fn glass_rt_serve(
    kind: u32,
    port: i64,
    thunk: ClosureThunk,
    code: *const u8,
    env: *mut u8,
    arg: u32,
    ret: u32,
    out_t: u32,
    out: *mut u8,
    site: *const Site,
) {
    sched::checkpoint();
    let st = state();
    let r = reflect();
    fn rt<T>(x: Result<T, Panic>, site: *const Site) -> T {
        match x {
            Ok(v) => v,
            Err(p) => panic_with(p.code, p.message, Vec::new(), site),
        }
    }
    let (source, tx) = Source::<Item>::new();
    let stop_http: Option<net::Stopper>;
    let mut listen_stop: Option<(Arc<AtomicBool>, u16)> = None;
    let mut ending: Option<Ending> = None;
    if kind == 0 {
        let server = match rt(http::Server::bind(&st.caps, port, "0.0.0.0"), site) {
            Ok(s) => s,
            Err(e) => {
                r.write_value(&Value::err(host::http_err(e)), TypeId(out_t), out);
                return;
            }
        };
        stop_http = Some(server.serving.stopper());
        let tx2 = tx.clone();
        let spawned = std::thread::Builder::new().name("glass-http".into()).spawn(move || {
            let req_tx = tx2.clone();
            let res = server.run(move |req| {
                let (rtx, rrx) = mpsc::channel();
                req_tx.push(Item::Request(req, rtx));
                rrx.recv().unwrap_or_else(|_| Err(Panic::generic("the request handler panicked")))
            });
            tx2.push(Item::HttpStopped(res.err()));
        });
        if let Err(e) = spawned {
            ending = Some(Ending::Fault(Panic::generic(format!("couldn't start the server thread: {e}"))));
        }
    } else {
        stop_http = None;
        let listener = match rt(net::Listener::bind(&st.caps, port, "0.0.0.0"), site) {
            Ok(l) => l,
            Err(e) => {
                r.write_value(&Value::err(host::net_err(e)), TypeId(out_t), out);
                return;
            }
        };
        let flag = Arc::new(AtomicBool::new(false));
        listen_stop = Some((flag.clone(), listener.port()));
        let tx2 = tx.clone();
        let spawned = std::thread::Builder::new().name("glass-listen".into()).spawn(move || loop {
            match listener.accept() {
                Ok(c) => {
                    if flag.load(Ordering::SeqCst) {
                        c.close();
                        break;
                    }
                    tx2.push(Item::Conn(c));
                }
                Err(net::NetError::Io { .. } | net::NetError::Closed) => {
                    if flag.load(Ordering::SeqCst) {
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(5));
                }
                Err(e) => {
                    tx2.push(Item::AcceptFailed(e));
                    break;
                }
            }
        });
        if let Err(e) = spawned {
            ending = Some(Ending::Fault(Panic::generic(format!("couldn't start the accept thread: {e}"))));
        }
    }
    drop(tx);
    let (arg_t, ret_t) = (TypeId(arg), TypeId(ret));
    let ret_size = r.size(ret_t);
    let ret_ti = r.info(ret_t);
    let sc = sched::glass_rt_scope_enter();
    let mut replies: HashMap<usize, mpsc::Sender<Result<http::Response, Panic>>> = HashMap::new();
    let mut conns: HashMap<usize, net::Conn> = HashMap::new();
    // Stops accepting (also when the serving task is cancelled).
    let stop = {
        let stop_http = stop_http.clone();
        let listen_stop = listen_stop.clone();
        move || {
            if let Some(h) = &stop_http {
                h.stop();
            }
            if let Some((flag, port)) = &listen_stop {
                if !flag.swap(true, Ordering::SeqCst) {
                    let _ = TcpStream::connect_timeout(&SocketAddr::from(([127, 0, 0, 1], *port)), Duration::from_secs(1));
                }
            }
        }
    };
    while ending.is_none() {
        for t in sched::take_finished(sc) {
            let key = t as usize;
            conns.remove(&key);
            let reply = replies.remove(&key);
            if let Outcome::Done(p) = sched::outcome(t) {
                if let Some(rp) = reply {
                    let v = r.to_value(p, ret_t);
                    let _ = rp.send(Ok(host::response_from(&v)));
                }
            }
            // A failed handler's reply channel is dropped: its client gets a 500.
            sched::free_task(t);
        }
        if sched::scope_failed(sc) {
            ending = Some(Ending::Panic);
            break;
        }
        for item in source.drain() {
            let v = match item {
                Item::Request(req, reply) => {
                    let v = host::request_value(req);
                    let t = start(sc, thunk, code, env, v, arg_t, ret_size, ret_ti);
                    replies.insert(t as usize, reply);
                    continue;
                }
                Item::Conn(c) => {
                    let v = Value::Handle(Rc::new(Handle::Conn(c.clone())));
                    let t = start(sc, thunk, code, env, v, arg_t, ret_size, ret_ti);
                    conns.insert(t as usize, c);
                    continue;
                }
                Item::HttpStopped(p) => match p {
                    Some(p) => Ending::Fault(p),
                    None => Ending::Value(Value::ok(Value::Unit)),
                },
                Item::AcceptFailed(e) => Ending::Value(Value::err(host::net_err(e))),
            };
            ending = Some(v);
            break;
        }
        if ending.is_none() {
            let stop = stop.clone();
            source.wait(Box::new(stop));
        }
    }
    // Shut down: stop accepting, fail waiting requests, close handlers' connections.
    replies.clear();
    for (_, c) in conns.drain() {
        c.close();
    }
    for item in source.drain() {
        if let Item::Conn(c) = item {
            c.close();
        }
    }
    stop();
    drop(source);
    // Waits for (cancelled) handlers; re-raises a handler's panic.
    sched::glass_rt_scope_exit(sc, true);
    match ending {
        Some(Ending::Fault(p)) => panic_with(p.code, p.message, Vec::new(), site),
        Some(Ending::Value(v)) => r.write_value(&v, TypeId(out_t), out),
        _ => crate::panic::internal("a server stopped without a reason"),
    }
}

/// Starts a handler task for `arg_v`.
#[allow(clippy::too_many_arguments)]
unsafe fn start(
    sc: *mut sched::Scope,
    thunk: ClosureThunk,
    code: *const u8,
    env: *mut u8,
    arg_v: Value,
    arg_t: TypeId,
    ret_size: usize,
    ret_ti: *const crate::TypeInfo,
) -> *mut sched::Task {
    let body = Box::new(move |t: *mut sched::Task| {
        let r = reflect();
        let mut slot = Slot::new(r.size(arg_t));
        r.write_value(&arg_v, arg_t, slot.ptr());
        let ap: *const u8 = slot.ptr();
        thunk(code, env, &ap, sched::result_ptr(t));
        sched::set_result(t);
        r.drop_at(slot.ptr(), arg_t);
    });
    sched::spawn_fn(sc, body, ret_size, ret_ti)
}
