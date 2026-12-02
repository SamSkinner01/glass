//! `Server.serve` and `Listener.serve` in native code: every request (or connection) runs
//! in its own task, as on the VM (`glass_vm::servers`, ADR-205/212).
//!
//! `http.listen`/`net.listen` bound the port, behind the capability check (ADR-252). A
//! thread accepts:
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
use glass_ir::TypeId;
use glass_runtime::{http, net, Panic};
use glass_vm::host;
use glass_vm::value::{Handle, Value};
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::{mpsc, Arc, Mutex};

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

/// `server.serve(handler)` or `listener.serve(handler)`: `handle` is the bound `Server` or
/// `Listener` (ADR-252). `handler` is the function value `(code, env)`, called through
/// `thunk`; `arg`/`ret` are its parameter and result types, `out_t` the type of the call's
/// result. `kind` is 0 for HTTP and 1 for TCP, which the handle also says.
#[no_mangle]
pub unsafe extern "C" fn glass_rt_serve(
    kind: u32,
    handle: *const crate::reflect::HandleObj,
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
    let r = reflect();
    fn rt<T>(x: Result<T, Panic>, site: *const Site) -> T {
        match x {
            Ok(v) => v,
            Err(p) => panic_with(p.code, p.message, Vec::new(), site),
        }
    }
    // One `serve` at a time per socket (R0013), checked before anything is set up.
    match (kind, &*(*handle).h) {
        (0, Handle::Server(server)) => rt(server.serving.begin("server"), site),
        (1, Handle::Listener(listener)) => rt(listener.serving.begin("listener"), site),
        _ => crate::panic::internal("`serve` on a handle that isn't a server"),
    }
    let (source, tx) = Source::<Item>::new();
    let mut ending: Option<Ending> = None;
    let stopper: net::Stopper = match (kind, &*(*handle).h) {
        (0, Handle::Server(server)) => {
            let server = server.clone();
            let stopper = server.serving.stopper();
            let owner = server.clone();
            let tx2 = tx.clone();
            let spawned = std::thread::Builder::new().name("glass-http".into()).spawn(move || {
                let req_tx = tx2.clone();
                let res = server.run(move |req| {
                    let (rtx, rrx) = mpsc::channel();
                    req_tx.push(Item::Request(req, rtx));
                    rrx.recv().unwrap_or_else(|_| Err(Panic::generic("the request handler panicked")))
                });
                server.serving.end();
                tx2.push(Item::HttpStopped(res.err()));
            });
            if let Err(e) = spawned {
                owner.serving.end();
                ending = Some(Ending::Fault(Panic::generic(format!("couldn't start the server thread: {e}"))));
            }
            stopper
        }
        (1, Handle::Listener(listener)) => {
            let listener = listener.clone();
            let stopper = listener.serving.stopper();
            let owner = listener.clone();
            let tx2 = tx.clone();
            let spawned = std::thread::Builder::new().name("glass-listen".into()).spawn(move || {
                let failed = listener.accept_loop(|c| {
                    tx2.push(Item::Conn(c));
                    true
                });
                listener.serving.end();
                if let Some(e) = failed {
                    tx2.push(Item::AcceptFailed(e));
                }
            });
            if let Err(e) = spawned {
                owner.serving.end();
                ending = Some(Ending::Fault(Panic::generic(format!("couldn't start the accept thread: {e}"))));
            }
            stopper
        }
        _ => unreachable!("checked above"),
    };
    drop(tx);
    let (arg_t, ret_t) = (TypeId(arg), TypeId(ret));
    let ret_size = r.size(ret_t);
    let ret_ti = r.info(ret_t);
    let sc = sched::glass_rt_scope_enter();
    let live: Arc<Mutex<Live>> = Arc::default();
    // Stops accepting, fails the requests still waiting (their clients get a 500) and closes
    // the handlers' connections. Also the serving task's `on_cancel`: a task cancelled while
    // it waits never runs again, so this is its cleanup.
    let shutdown = {
        let (live, queue) = (live.clone(), source.queue());
        move || {
            let mut l = live.lock().unwrap_or_else(|e| e.into_inner());
            l.replies.clear();
            for (_, c) in l.conns.drain() {
                c.close();
            }
            for item in queue.lock().unwrap_or_else(|e| e.into_inner()).drain(..) {
                if let Item::Conn(c) = item {
                    c.close();
                }
            }
            stopper.stop();
        }
    };
    while ending.is_none() {
        for t in sched::take_finished(sc) {
            let key = t as usize;
            let reply = {
                let mut l = live.lock().unwrap_or_else(|e| e.into_inner());
                l.conns.remove(&key);
                l.replies.remove(&key)
            };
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
                    live.lock().unwrap_or_else(|e| e.into_inner()).replies.insert(t as usize, reply);
                    continue;
                }
                Item::Conn(c) => {
                    let v = Value::Handle(Rc::new(Handle::Conn(c.clone())));
                    let t = start(sc, thunk, code, env, v, arg_t, ret_size, ret_ti);
                    live.lock().unwrap_or_else(|e| e.into_inner()).conns.insert(t as usize, c);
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
            source.wait(Box::new(shutdown.clone()));
        }
    }
    shutdown();
    drop(source);
    // Waits for (cancelled) handlers; re-raises a handler's panic.
    sched::glass_rt_scope_exit(sc, true);
    match ending {
        Some(Ending::Fault(p)) => panic_with(p.code, p.message, Vec::new(), site),
        Some(Ending::Value(v)) => r.write_value(&v, TypeId(out_t), out),
        _ => crate::panic::internal("a server stopped without a reason"),
    }
}

/// The handler tasks still running: their reply channels (HTTP) or connections (TCP).
#[derive(Default)]
struct Live {
    replies: HashMap<usize, mpsc::Sender<Result<http::Response, Panic>>>,
    conns: HashMap<usize, net::Conn>,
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
