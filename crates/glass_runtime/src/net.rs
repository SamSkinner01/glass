//! `std.net` (STDLIB.md): blocking TCP behind the `net` capability.
//!
//! A [`Conn`] is a handle: clones refer to the same socket (it is `Send + Sync`, so a clone
//! can move into another task), and the socket closes when the last clone is dropped or on
//! [`Conn::close`]. Reads and writes have separate locks, so one task can read while another
//! writes. There are no read or write timeouts in v1; `connect` has one.
//!
//! The VM runs these calls on helper threads, so they park only the calling task
//! ([`connect_op`] splits the capability check from the dial for that; ADR-211).

use crate::caps::Capabilities;
use crate::panic::{Panic, RtResult};
use crate::show;
use std::fmt;
use std::io::{self, BufRead, BufReader, ErrorKind, Read, Write};
use std::net::{Shutdown, SocketAddr, TcpListener, TcpStream, ToSocketAddrs};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

/// Longest line [`Conn::read_line`] accepts, so a peer can't exhaust memory.
pub const MAX_LINE_BYTES: usize = 1 << 20;

/// Mirrors Glass `net.NetError`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NetError {
    Refused,
    Timeout,
    Closed,
    Dns { host: String },
    Io { detail: String },
}

impl fmt::Display for NetError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        use show::Field::Str;
        match self {
            NetError::Refused => show::fmt_variant(f, "NetError", "Refused", &[]),
            NetError::Timeout => show::fmt_variant(f, "NetError", "Timeout", &[]),
            NetError::Closed => show::fmt_variant(f, "NetError", "Closed", &[]),
            NetError::Dns { host } => show::fmt_variant(f, "NetError", "Dns", &[("host", Str(host))]),
            NetError::Io { detail } => show::fmt_variant(f, "NetError", "Io", &[("detail", Str(detail))]),
        }
    }
}

impl std::error::Error for NetError {}

/// Maps an OS error to a [`NetError`].
pub fn map_io_error(e: &io::Error) -> NetError {
    match e.kind() {
        ErrorKind::ConnectionRefused => NetError::Refused,
        ErrorKind::TimedOut | ErrorKind::WouldBlock => NetError::Timeout,
        ErrorKind::BrokenPipe
        | ErrorKind::ConnectionReset
        | ErrorKind::ConnectionAborted
        | ErrorKind::NotConnected
        | ErrorKind::UnexpectedEof => NetError::Closed,
        _ => NetError::Io { detail: crate::fs::describe_io(e) },
    }
}

/// Checks that a Glass `Int` is a port number. Panics (R0013) otherwise.
pub fn port_arg(port: i64) -> RtResult<u16> {
    u16::try_from(port).map_err(|_| Panic::invalid_arg(format!("port {port} is outside 0..=65535")))
}

/// A `timeout_ms` argument as a duration; zero or negative means no timeout.
pub(crate) fn timeout_arg(timeout_ms: i64) -> Option<Duration> {
    (timeout_ms > 0).then(|| Duration::from_millis(timeout_ms as u64))
}

/// Resolves `host:port` and connects to the first address that accepts, within `timeout`
/// overall. Doesn't check capabilities.
pub(crate) fn dial(host: &str, port: u16, timeout: Option<Duration>) -> Result<TcpStream, NetError> {
    let bare = host.strip_prefix('[').and_then(|h| h.strip_suffix(']')).unwrap_or(host);
    let addrs: Vec<SocketAddr> = match (bare, port).to_socket_addrs() {
        Ok(a) => a.collect(),
        Err(_) => return Err(NetError::Dns { host: host.to_owned() }),
    };
    if addrs.is_empty() {
        return Err(NetError::Dns { host: host.to_owned() });
    }
    let deadline = timeout.map(|t| Instant::now() + t);
    let mut last = NetError::Refused;
    for addr in addrs {
        let r = match deadline {
            None => TcpStream::connect(addr),
            Some(d) => {
                let left = d.saturating_duration_since(Instant::now());
                if left.is_zero() {
                    return Err(NetError::Timeout);
                }
                TcpStream::connect_timeout(&addr, left)
            }
        };
        match r {
            Ok(s) => {
                let _ = s.set_nodelay(true);
                return Ok(s);
            }
            Err(e) => last = map_io_error(&e),
        }
    }
    Err(last)
}

struct ConnInner {
    reader: Mutex<BufReader<TcpStream>>,
    writer: Mutex<TcpStream>,
    closed: AtomicBool,
}

/// An open TCP connection (`net.Conn`).
#[derive(Clone)]
pub struct Conn {
    inner: Arc<ConnInner>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl fmt::Debug for Conn {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Conn({:?})", self.peer_addr())
    }
}

impl Conn {
    /// Wraps a connected stream.
    pub fn from_stream(stream: TcpStream) -> Result<Conn, NetError> {
        let writer = stream.try_clone().map_err(|e| map_io_error(&e))?;
        Ok(Conn {
            inner: Arc::new(ConnInner {
                reader: Mutex::new(BufReader::new(stream)),
                writer: Mutex::new(writer),
                closed: AtomicBool::new(false),
            }),
        })
    }

    fn check_open(&self) -> Result<(), NetError> {
        if self.inner.closed.load(Ordering::SeqCst) {
            Err(NetError::Closed)
        } else {
            Ok(())
        }
    }

    /// The peer's address, as `ip:port`.
    pub fn peer_addr(&self) -> Option<String> {
        lock(&self.inner.writer).peer_addr().ok().map(|a| a.to_string())
    }

    /// `conn.read(max)`: up to `max` bytes, blocking until at least one arrives. An empty
    /// result means the peer closed its side. Panics (R0013) when `max < 1`.
    pub fn read(&self, max: i64) -> RtResult<Result<Vec<u8>, NetError>> {
        if max < 1 {
            return Err(Panic::invalid_arg(format!("read(max: {max}): max must be at least 1")));
        }
        if let Err(e) = self.check_open() {
            return Ok(Err(e));
        }
        let mut r = lock(&self.inner.reader);
        Ok(match r.fill_buf() {
            Ok(buf) => {
                let n = buf.len().min(usize::try_from(max).unwrap_or(usize::MAX));
                let out = buf[..n].to_vec();
                r.consume(n);
                Ok(out)
            }
            Err(e) => Err(self.closed_or(&e)),
        })
    }

    /// `conn.read_line()`: the next line without `\n` or `\r\n`; `None` once the peer has
    /// closed and nothing is left. A last line without a newline is still returned. Invalid
    /// UTF-8 is decoded lossily; a line over [`MAX_LINE_BYTES`] is an `Io` error.
    pub fn read_line(&self) -> Result<Option<String>, NetError> {
        self.check_open()?;
        let mut r = lock(&self.inner.reader);
        let mut buf = Vec::new();
        let n = (&mut *r).take(MAX_LINE_BYTES as u64 + 1).read_until(b'\n', &mut buf).map_err(|e| self.closed_or(&e))?;
        if n == 0 {
            return Ok(None);
        }
        if buf.last() == Some(&b'\n') {
            buf.pop();
            if buf.last() == Some(&b'\r') {
                buf.pop();
            }
        } else if buf.len() > MAX_LINE_BYTES {
            return Err(NetError::Io { detail: format!("line longer than {MAX_LINE_BYTES} bytes") });
        }
        Ok(Some(String::from_utf8_lossy(&buf).into_owned()))
    }

    /// `conn.write(data)`: all of it.
    pub fn write(&self, data: &[u8]) -> Result<(), NetError> {
        self.check_open()?;
        let mut w = lock(&self.inner.writer);
        w.write_all(data).and_then(|_| w.flush()).map_err(|e| self.closed_or(&e))
    }

    /// `conn.write_text(text)`: UTF-8.
    pub fn write_text(&self, text: &str) -> Result<(), NetError> {
        self.write(text.as_bytes())
    }

    /// `conn.close()`: shuts the socket down for every clone. Idempotent.
    pub fn close(&self) {
        if !self.inner.closed.swap(true, Ordering::SeqCst) {
            let _ = lock(&self.inner.writer).shutdown(Shutdown::Both);
        }
    }

    /// After `close()`, errors from operations already blocked are `Closed`.
    fn closed_or(&self, e: &io::Error) -> NetError {
        if self.inner.closed.load(Ordering::SeqCst) {
            NetError::Closed
        } else {
            map_io_error(e)
        }
    }
}

/// `net.connect(host, port, timeout_ms)`. `timeout_ms <= 0` waits as long as the OS does.
/// Panics (R0009) without a matching `net` grant, (R0013) on a port outside 0..=65535.
pub fn connect(caps: &Capabilities, host: &str, port: i64, timeout_ms: i64) -> RtResult<Result<Conn, NetError>> {
    Ok(connect_op(caps, host, port, timeout_ms)?())
}

/// [`connect`], split for a scheduler: the argument and capability checks run now, on the
/// caller's thread; the returned `Send` closure resolves and dials, on any thread.
pub fn connect_op(
    caps: &Capabilities,
    host: &str,
    port: i64,
    timeout_ms: i64,
) -> RtResult<impl FnOnce() -> Result<Conn, NetError> + Send + 'static> {
    let port = port_arg(port)?;
    caps.check_connect(host, port)?;
    let host = host.to_owned();
    let timeout = timeout_arg(timeout_ms);
    Ok(move || dial(&host, port, timeout).and_then(Conn::from_stream))
}

/// Binds `host:port` for `http.listen`/`net.listen`, behind the `net=listen:PORT` check.
/// The port grant covers any host. Port 0 lets the OS choose.
pub fn bind_listener(caps: &Capabilities, port: i64, host: &str) -> RtResult<Result<TcpListener, NetError>> {
    let port = port_arg(port)?;
    caps.check_listen(port)?;
    let bare = host.strip_prefix('[').and_then(|h| h.strip_suffix(']')).unwrap_or(host);
    let addrs: Vec<SocketAddr> = match (bare, port).to_socket_addrs() {
        Ok(a) => a.collect(),
        Err(_) => return Ok(Err(NetError::Dns { host: host.to_string() })),
    };
    if addrs.is_empty() {
        return Ok(Err(NetError::Dns { host: host.to_string() }));
    }
    Ok(TcpListener::bind(&addrs[..]).map_err(|e| match e.kind() {
        ErrorKind::AddrInUse => NetError::Io { detail: format!("port {port} is already in use") },
        _ => map_io_error(&e),
    }))
}

/// Where to connect to wake a thread blocked in `accept` on `l`.
fn wake_addr(l: &TcpListener) -> Option<SocketAddr> {
    let mut a = l.local_addr().ok()?;
    if a.ip().is_unspecified() {
        a.set_ip(match a {
            SocketAddr::V4(_) => std::net::Ipv4Addr::LOCALHOST.into(),
            SocketAddr::V6(_) => std::net::Ipv6Addr::LOCALHOST.into(),
        });
    }
    Some(a)
}

/// Stops an accept loop from any thread: sets the flag and connects once to wake `accept`.
#[derive(Debug, Clone)]
pub struct Stopper {
    stop: Arc<AtomicBool>,
    wake: Option<SocketAddr>,
}

impl Stopper {
    pub fn stopping(&self) -> bool {
        self.stop.load(Ordering::SeqCst)
    }

    /// Makes the accept loop return after the connection it is waiting for.
    pub fn stop(&self) {
        if !self.stop.swap(true, Ordering::SeqCst) {
            if let Some(a) = self.wake {
                let _ = TcpStream::connect_timeout(&a, Duration::from_secs(1));
            }
        }
    }
}

/// How many `Listener`s and `Server`s are open in this process.
static BOUND: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// How many sockets `http.listen` and `net.listen` bound are still open in this process.
/// A native test runs alone in its process, so this tells whether its tasks may be a
/// server's clients (ADR-252).
pub fn bound_sockets() -> usize {
    BOUND.load(Ordering::SeqCst)
}

/// The serving state of a listening socket's handle: one `serve` at a time.
#[derive(Debug)]
pub struct Serving {
    stopper: Stopper,
    busy: AtomicBool,
}

impl Serving {
    pub(crate) fn new(l: &TcpListener) -> Serving {
        BOUND.fetch_add(1, Ordering::SeqCst);
        Serving { stopper: Stopper { stop: Arc::new(AtomicBool::new(false)), wake: wake_addr(l) }, busy: AtomicBool::new(false) }
    }

    /// Starts a `serve`: panics (R0013) if one is already running on this socket. A `serve`
    /// whose scope just ended may still be winding down on its accept thread; that one is
    /// waited for, briefly.
    pub fn begin(&self, what: &str) -> RtResult<()> {
        let deadline = std::time::Instant::now() + Duration::from_secs(2);
        while self.busy.swap(true, Ordering::SeqCst) {
            if !self.stopping() || std::time::Instant::now() >= deadline {
                return Err(Panic::invalid_arg(format!(
                    "this {what} is already serving: one `serve` at a time, and it runs until its scope is cancelled"
                )));
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        self.stopper.stop.store(false, Ordering::SeqCst);
        Ok(())
    }

    /// Ends a `serve` once its accept thread has stopped.
    pub fn end(&self) {
        self.busy.store(false, Ordering::SeqCst);
    }

    pub fn stopping(&self) -> bool {
        self.stopper.stopping()
    }

    pub fn stop(&self) {
        self.stopper.stop()
    }

    pub fn stopper(&self) -> Stopper {
        self.stopper.clone()
    }
}

impl Drop for Serving {
    fn drop(&mut self) {
        BOUND.fetch_sub(1, Ordering::SeqCst);
    }
}

/// `net.Listener`: a bound socket. The VM and the native runtime accept on it and run each
/// connection's handler as a task.
#[derive(Debug)]
pub struct Listener {
    inner: TcpListener,
    pub serving: Serving,
}

impl Listener {
    /// `net.listen(port, host)`. Panics (R0009) without `--allow net=listen:PORT`.
    pub fn bind(caps: &Capabilities, port: i64, host: &str) -> RtResult<Result<Listener, NetError>> {
        Ok(bind_listener(caps, port, host)?.map(|inner| Listener { serving: Serving::new(&inner), inner }))
    }

    /// The bound port (the OS's choice when bound with port 0).
    pub fn port(&self) -> u16 {
        self.inner.local_addr().map(|a| a.port()).unwrap_or(0)
    }

    /// Waits for the next connection.
    pub fn accept(&self) -> Result<Conn, NetError> {
        let (stream, _) = self.inner.accept().map_err(|e| map_io_error(&e))?;
        let _ = stream.set_nodelay(true);
        Conn::from_stream(stream)
    }

    /// The accept loop of `Listener.serve`, for a helper thread: hands each connection to
    /// `deliver` until stopped (`None`) or until accepting fails for good. `deliver` returns
    /// false when nobody is listening any more.
    pub fn accept_loop(&self, mut deliver: impl FnMut(Conn) -> bool) -> Option<NetError> {
        loop {
            match self.accept() {
                Ok(c) => {
                    if self.serving.stopping() {
                        c.close();
                        return None;
                    }
                    if !deliver(c) {
                        return None;
                    }
                }
                Err(NetError::Io { .. } | NetError::Closed) => {
                    if self.serving.stopping() {
                        return None;
                    }
                    // Out of file descriptors, or a connection reset before accept: retry.
                    std::thread::sleep(Duration::from_millis(5));
                }
                Err(e) => return Some(e),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn local(flags: &[&str]) -> Capabilities {
        Capabilities::from_flags(flags).unwrap()
    }

    /// A listener on an OS-chosen port, through the capability check.
    fn listener() -> Listener {
        Listener::bind(&local(&["net=listen:0"]), 0, "127.0.0.1").unwrap().unwrap()
    }

    #[test]
    fn denied_without_grants() {
        let none = local(&[]);
        assert_eq!(connect(&none, "127.0.0.1", 80, 100).unwrap_err().code, "R0009");
        assert_eq!(Listener::bind(&none, 0, "127.0.0.1").unwrap_err().code, "R0009");
        assert_eq!(connect(&none, "127.0.0.1", 70000, 100).unwrap_err().code, "R0013");
    }

    #[test]
    fn echo_round_trip_with_scoped_grant() {
        let l = listener();
        let port = l.port();
        let server = std::thread::spawn(move || {
            let c = l.accept().unwrap();
            while let Some(line) = c.read_line().unwrap() {
                c.write_text(&format!("echo {line}\n")).unwrap();
            }
        });
        // Granted for exactly this host and port.
        let caps = local(&[&format!("net=127.0.0.1:{port}")]);
        assert_eq!(connect(&caps, "127.0.0.1", (port as i64) + 1, 1000).unwrap_err().code, "R0009");
        assert_eq!(connect(&caps, "localhost", port as i64, 1000).unwrap_err().code, "R0009");
        let c = connect(&caps, "127.0.0.1", port as i64, 1000).unwrap().unwrap();
        let c2 = c.clone();
        c.write_text("hello\r\n").unwrap();
        assert_eq!(c2.read_line().unwrap().as_deref(), Some("echo hello"));
        c.write(b"x\n").unwrap();
        let mut got = Vec::new();
        while got.len() < 7 {
            let chunk = c.read(3).unwrap().unwrap();
            assert!(!chunk.is_empty() && chunk.len() <= 3);
            got.extend(chunk);
        }
        assert_eq!(got, b"echo x\n");
        c.close();
        assert_eq!(c2.write_text("after"), Err(NetError::Closed));
        assert_eq!(c2.read_line(), Err(NetError::Closed));
        assert_eq!(c.read(0).unwrap_err().code, "R0013");
        server.join().unwrap();
    }

    #[test]
    fn peer_close_is_empty_read_and_none_line() {
        let l = listener();
        let port = l.port();
        let server = std::thread::spawn(move || {
            let c = l.accept().unwrap();
            c.write_text("last line without newline").unwrap();
            c.close();
        });
        let c = connect(&local(&["net=127.0.0.1"]), "127.0.0.1", port as i64, 1000).unwrap().unwrap();
        server.join().unwrap();
        assert_eq!(c.read_line().unwrap().as_deref(), Some("last line without newline"));
        assert_eq!(c.read_line().unwrap(), None);
        assert_eq!(c.read(10).unwrap().unwrap(), Vec::<u8>::new());
    }

    #[test]
    fn refused_and_dns_errors() {
        let port = {
            let l = listener();
            l.port()
        };
        let caps = local(&["net"]);
        assert_eq!(connect(&caps, "127.0.0.1", port as i64, 1000).unwrap().unwrap_err(), NetError::Refused);
        let bad = connect(&caps, "no-such-host.invalid", 80, 1000).unwrap().unwrap_err();
        assert_eq!(bad, NetError::Dns { host: "no-such-host.invalid".into() });
        assert_eq!(NetError::Dns { host: "x".into() }.to_string(), r#"NetError.Dns(host: "x")"#);
        assert_eq!(NetError::Timeout.to_string(), "NetError.Timeout");
    }

    #[test]
    fn serve_accepts_until_stopped_and_serves_one_at_a_time() {
        let l = std::sync::Arc::new(listener());
        let port = l.port();
        l.serving.begin("Listener").unwrap();
        assert_eq!(l.serving.begin("Listener").unwrap_err().code, "R0013");
        let l2 = l.clone();
        let t = std::thread::spawn(move || {
            l2.accept_loop(|c| {
                if let Ok(Some(name)) = c.read_line() {
                    let _ = c.write_text(&format!("hi {name}\n"));
                }
                true
            })
        });
        let client = local(&["net=127.0.0.1"]);
        for name in ["a", "b"] {
            let c = connect(&client, "127.0.0.1", port as i64, 1000).unwrap().unwrap();
            c.write_text(&format!("{name}\n")).unwrap();
            assert_eq!(c.read_line().unwrap(), Some(format!("hi {name}")));
        }
        l.serving.stop();
        assert!(t.join().unwrap().is_none());
        l.serving.end();
        l.serving.begin("Listener").unwrap();
    }

    #[test]
    fn listen_binds_the_host_and_names_bad_hosts() {
        let caps = local(&["net=listen:0"]);
        let any = Listener::bind(&caps, 0, "0.0.0.0").unwrap().unwrap();
        assert!(any.port() > 0);
        let bad = Listener::bind(&caps, 0, "no-such-host.invalid").unwrap().unwrap_err();
        assert_eq!(bad, NetError::Dns { host: "no-such-host.invalid".into() });
    }
}
