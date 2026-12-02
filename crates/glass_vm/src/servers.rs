//! `http.serve` and `net.listen`: every request (or connection) runs in its own task
//! (§4.12, guide 11).
//!
//! The port is bound on the VM thread, behind the capability check. A helper thread then
//! accepts: for HTTP, the runtime's [`http::Server`] reads each request on a connection
//! thread and sends it to the VM with a reply channel; for `net.listen`, the accept loop
//! sends each connection. The serving task is a native frame that owns an internal scope:
//! it starts a task per request, replies when that task returns, frees the task's slot, and
//! otherwise sleeps until the next request or the next finished task.
//!
//! A handler panic follows ADR-205/212: its client gets a 500, the other handler tasks are
//! cancelled (their clients get 500s; `net.listen` closes their connections, so a handler
//! blocked in a read stops), the server stops accepting, and once every handler task has
//! stopped, `serve`/`listen` re-raises the panic in the serving task.

use crate::intrinsics::{net_err, request_value, response_from};
use crate::native::{Native, Step};
use crate::reactor::{Event, Reply, SourceItem, SourceQueue};
use crate::report::Fault;
use crate::sched::{TState, Wait};
use crate::value::{Handle, Value};
use crate::vm::Vm;
use glass_runtime::{http, net, Panic};
use rustc_hash::FxHashMap;
use std::cell::RefCell;
use std::collections::VecDeque;
use std::net::{SocketAddr, TcpStream};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc};
use std::time::Duration;

/// Why a server is shutting down.
enum Ending {
    /// A handler panicked: re-raise it.
    Panic,
    /// The runtime stopped the server with a panic (a handler returned an invalid response).
    Fault(Fault),
    /// Return this value.
    Value(Value),
}

/// Shared shutdown logic: settle the scope (cancelling what is left), then finish.
fn settle(vm: &mut Vm, scope: &mut Option<u32>, ending: &mut Option<Ending>) -> Step {
    let Some(s) = *scope else {
        return Step::Fail(Fault::panic("internal error: a server without a scope"));
    };
    match vm.scope_exit(s, true) {
        Ok(false) => Step::Switch,
        r => {
            *scope = None;
            match (r, ending.take()) {
                (Err(f), _) => Step::Raise(vm.wrap_child_failure(f)),
                (Ok(_), Some(Ending::Fault(f))) => Step::Fail(f),
                (Ok(_), Some(Ending::Value(v))) => Step::Done(v),
                (Ok(_), _) => Step::Fail(Fault::panic(
                    "internal error: a server stopped without a reason",
                )),
            }
        }
    }
}

fn open_scope(vm: &mut Vm, scope: &mut Option<u32>) -> u32 {
    *scope.get_or_insert_with(|| vm.sched.open_scope(true))
}

// ---------------------------------------------------------------------------------------
// http.serve

pub(crate) struct HttpServe {
    handler: Value,
    queue: SourceQueue,
    scope: Option<u32>,
    /// The reply channel of each running request task.
    replies: FxHashMap<u32, Reply>,
    stop: net::Stopper,
    /// The accept loop has ended (or was told to).
    stopped: bool,
    ending: Option<Ending>,
}

impl HttpServe {
    pub(crate) fn start(vm: &mut Vm, server: http::Server, handler: Value) -> Box<Native> {
        let queue: SourceQueue = Rc::new(RefCell::new(VecDeque::new()));
        let src = vm.io.add_source(vm.sched.cur, &queue);
        let stop = server.serving.stopper();
        let tx = vm.io.sender();
        let spawned = std::thread::Builder::new()
            .name("glass-http".into())
            .spawn(move || {
                let req_tx = tx.clone();
                let r = server.run(move |req| {
                    let (rtx, rrx) = mpsc::channel();
                    if req_tx
                        .send(Event::Source {
                            src,
                            item: SourceItem::Request(req, rtx),
                        })
                        .is_err()
                    {
                        return Err(Panic::generic("the server stopped"));
                    }
                    rrx.recv()
                        .unwrap_or_else(|_| Err(Panic::generic("the request handler panicked")))
                });
                let _ = tx.send(Event::Source {
                    src,
                    item: SourceItem::HttpStopped(r.err()),
                });
            });
        let ending = match spawned {
            Ok(_) => None,
            Err(e) => Some(Ending::Fault(Fault::panic(format!(
                "couldn't start the server thread: {e}"
            )))),
        };
        Box::new(Native::HttpServe(Box::new(HttpServe {
            handler,
            queue,
            scope: None,
            replies: FxHashMap::default(),
            stop,
            stopped: ending.is_some(),
            ending,
        })))
    }

    pub(crate) fn resume(&mut self, vm: &mut Vm) -> Step {
        let s = open_scope(vm, &mut self.scope);
        if self.ending.is_none() {
            for t in vm.sched.take_finished(s) {
                let reply = self.replies.remove(&t);
                if let TState::Done(v) = vm.sched.state(t) {
                    if let Some(r) = reply {
                        let _ = r.send(Ok(response_from(v)));
                    }
                    vm.sched.release_child(s, t);
                } else if let Some(r) = reply {
                    let _ = r.send(Err(Panic::generic("the request handler panicked")));
                }
            }
            if vm.sched.scope_failed(s) {
                self.ending = Some(Ending::Panic);
            } else {
                loop {
                    let item = self.queue.borrow_mut().pop_front();
                    match item {
                        None => break,
                        Some(SourceItem::Request(req, reply)) => {
                            let t = vm.spawn_call(s, &self.handler, vec![request_value(req)]);
                            self.replies.insert(t, reply);
                        }
                        Some(SourceItem::HttpStopped(p)) => {
                            self.stopped = true;
                            self.ending = Some(match p {
                                Some(p) => Ending::Fault(p.into()),
                                None => Ending::Value(Value::ok(Value::Unit)),
                            });
                            break;
                        }
                        Some(SourceItem::Conn(_) | SourceItem::AcceptFailed(_)) => {}
                    }
                }
            }
            if self.ending.is_none() {
                vm.sched.block(Wait::Native(s));
                return Step::Switch;
            }
            self.shutdown();
        }
        settle(vm, &mut self.scope, &mut self.ending)
    }

    /// Stops accepting. Requests still waiting for a reply get a 500 when their reply
    /// channel is dropped.
    fn shutdown(&mut self) {
        self.replies.clear();
        self.queue.borrow_mut().clear();
        if !self.stopped {
            self.stopped = true;
            self.stop.stop();
        }
    }
}

impl Drop for HttpServe {
    /// The serving task was cancelled (or the run ended): stop the server.
    fn drop(&mut self) {
        self.shutdown();
    }
}

// ---------------------------------------------------------------------------------------
// net.listen

pub(crate) struct NetListen {
    handler: Value,
    queue: SourceQueue,
    scope: Option<u32>,
    /// The connection of each running handler task, to close on shutdown.
    conns: FxHashMap<u32, net::Conn>,
    stop: Arc<AtomicBool>,
    port: u16,
    stopped: bool,
    ending: Option<Ending>,
}

impl NetListen {
    pub(crate) fn start(vm: &mut Vm, listener: net::Listener, handler: Value) -> Box<Native> {
        let queue: SourceQueue = Rc::new(RefCell::new(VecDeque::new()));
        let src = vm.io.add_source(vm.sched.cur, &queue);
        let stop = Arc::new(AtomicBool::new(false));
        let port = listener.port();
        let tx = vm.io.sender();
        let flag = stop.clone();
        let spawned = std::thread::Builder::new()
            .name("glass-listen".into())
            .spawn(move || loop {
                match listener.accept() {
                    Ok(c) => {
                        if flag.load(Ordering::SeqCst) {
                            c.close();
                            break;
                        }
                        if tx
                            .send(Event::Source {
                                src,
                                item: SourceItem::Conn(c),
                            })
                            .is_err()
                        {
                            break;
                        }
                    }
                    Err(net::NetError::Io { .. } | net::NetError::Closed) => {
                        if flag.load(Ordering::SeqCst) {
                            break;
                        }
                        // Out of file descriptors, or a connection reset before accept: retry.
                        std::thread::sleep(Duration::from_millis(5));
                    }
                    Err(e) => {
                        let _ = tx.send(Event::Source {
                            src,
                            item: SourceItem::AcceptFailed(e),
                        });
                        break;
                    }
                }
            });
        let ending = match spawned {
            Ok(_) => None,
            Err(e) => Some(Ending::Fault(Fault::panic(format!(
                "couldn't start the accept thread: {e}"
            )))),
        };
        Box::new(Native::NetListen(Box::new(NetListen {
            handler,
            queue,
            scope: None,
            conns: FxHashMap::default(),
            stop,
            port,
            stopped: ending.is_some(),
            ending,
        })))
    }

    pub(crate) fn resume(&mut self, vm: &mut Vm) -> Step {
        let s = open_scope(vm, &mut self.scope);
        if self.ending.is_none() {
            for t in vm.sched.take_finished(s) {
                self.conns.remove(&t);
                if let TState::Done(_) = vm.sched.state(t) {
                    vm.sched.release_child(s, t);
                }
            }
            if vm.sched.scope_failed(s) {
                self.ending = Some(Ending::Panic);
            } else {
                loop {
                    let item = self.queue.borrow_mut().pop_front();
                    match item {
                        None => break,
                        Some(SourceItem::Conn(c)) => {
                            let v = Value::Handle(Rc::new(Handle::Conn(c.clone())));
                            let t = vm.spawn_call(s, &self.handler, vec![v]);
                            self.conns.insert(t, c);
                        }
                        Some(SourceItem::AcceptFailed(e)) => {
                            self.stopped = true;
                            self.ending = Some(Ending::Value(Value::err(net_err(e))));
                            break;
                        }
                        Some(SourceItem::Request(..) | SourceItem::HttpStopped(_)) => {}
                    }
                }
            }
            if self.ending.is_none() {
                vm.sched.block(Wait::Native(s));
                return Step::Switch;
            }
            self.shutdown();
        }
        settle(vm, &mut self.scope, &mut self.ending)
    }

    /// Stops accepting and closes the handlers' connections, so a handler blocked in a read
    /// or write on a helper thread returns at once.
    fn shutdown(&mut self) {
        for (_, c) in self.conns.drain() {
            c.close();
        }
        for item in self.queue.borrow_mut().drain(..) {
            if let SourceItem::Conn(c) = item {
                c.close();
            }
        }
        if !self.stopped {
            self.stopped = true;
            self.stop.store(true, Ordering::SeqCst);
            // Wake the accept loop.
            let _ = TcpStream::connect_timeout(
                &SocketAddr::from(([127, 0, 0, 1], self.port)),
                Duration::from_secs(1),
            );
        }
    }
}

impl Drop for NetListen {
    fn drop(&mut self) {
        self.shutdown();
    }
}
