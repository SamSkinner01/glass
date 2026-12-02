//! `std.http` (STDLIB.md): a blocking HTTP/1.1 client (with HTTPS through rustls) and a
//! threaded HTTP/1.1 server, behind the `net` capability.
//!
//! # Client ([`send`], [`get`], [`post`])
//!
//! * `http://` and `https://` URLs. Characters that can't appear in a request target
//!   (spaces, quotes, non-ASCII, control characters) are percent-encoded, as browsers do; an
//!   existing `%XX` is kept. A fragment is dropped. User info (`user@host`) and non-ASCII
//!   host names are `InvalidUrl`.
//! * Any status is `Ok`. Response header names are lowercase; repeated headers are joined
//!   with `", "`. The body is decoded as UTF-8, lossily.
//! * Redirects (301, 302, 303, 307, 308 with a `Location`) are followed, up to 10. A 303,
//!   or a 301/302 answering a `POST`, becomes a body-less `GET`. **Every hop is
//!   capability-checked**: a redirect to a host that isn't granted panics (R0009). Moving to
//!   another host drops `authorization` and `cookie`.
//! * `timeout_ms` bounds the whole call, redirects included; `<= 0` means no limit.
//! * Each request uses a fresh connection (`connection: close`). Defaults sent:
//!   `host`, `user-agent: glass/0.1`, `accept: */*`, `accept-encoding: identity`, and
//!   `content-length` when there is a body (or the method is POST, PUT or PATCH). User
//!   headers replace the defaults (case-insensitively); `content-length`,
//!   `transfer-encoding` and `connection` are always the client's own.
//! * HTTPS verifies certificates against the system roots (`SSL_CERT_FILE` and
//!   `SSL_CERT_DIR` are honored), falling back to the bundled Mozilla roots when the system
//!   has none. Without the `tls` cargo feature, `https://` returns `HttpError::Tls`.
//!
//! # Server ([`serve`], [`Server`])
//!
//! * Binds `0.0.0.0:PORT`; each connection is served on its own thread and supports
//!   keep-alive. Idle connections close after [`IDLE_TIMEOUT`]. A thread whose connection
//!   ends waits for the next one, so a new connection starts a thread only when every
//!   thread is busy (see [`ConnThreads`]).
//! * [`Request::path`] excludes the query string and is percent-decoded; [`Request::query`]
//!   is decoded (`+` is a space) and keeps the first value of a repeated key. Header names
//!   are lowercase. Bodies may use `content-length` or chunked encoding, up to
//!   [`MAX_SERVER_BODY`]; `expect: 100-continue` is honored.
//! * Responses get `content-length` (and `content-type: text/plain; charset=utf-8` when
//!   there is a body and the handler set none). `HEAD` responses carry no body.
//! * A handler that panics, or returns an invalid status or header (a handler bug, R0013),
//!   gets a 500 sent to its client, and then the server stops and returns the panic: a
//!   panic in a task propagates (§4.12).

use crate::caps::Capabilities;
use crate::net::{self, NetError};
use crate::panic::{Panic, RtResult};
use crate::show;
use std::fmt;
use std::io::{self, BufRead, BufReader, ErrorKind, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Most redirects one call follows.
pub const MAX_REDIRECTS: usize = 10;
/// Longest request or response head (start line plus headers).
pub const MAX_HEAD_BYTES: usize = 64 * 1024;
/// Largest request body the server accepts (413 above it).
pub const MAX_SERVER_BODY: usize = 64 * 1024 * 1024;
/// A keep-alive connection with no new request for this long is closed.
pub const IDLE_TIMEOUT: Duration = Duration::from_secs(60);
const MAX_HEADERS: usize = 128;

/// Mirrors Glass `http.HttpError`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HttpError {
    InvalidUrl { url: String },
    Connect { detail: String },
    Timeout,
    Tls { detail: String },
    Protocol { detail: String },
}

impl fmt::Display for HttpError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        use show::Field::Str;
        match self {
            HttpError::InvalidUrl { url } => show::fmt_variant(f, "HttpError", "InvalidUrl", &[("url", Str(url))]),
            HttpError::Connect { detail } => show::fmt_variant(f, "HttpError", "Connect", &[("detail", Str(detail))]),
            HttpError::Timeout => show::fmt_variant(f, "HttpError", "Timeout", &[]),
            HttpError::Tls { detail } => show::fmt_variant(f, "HttpError", "Tls", &[("detail", Str(detail))]),
            HttpError::Protocol { detail } => show::fmt_variant(f, "HttpError", "Protocol", &[("detail", Str(detail))]),
        }
    }
}

impl std::error::Error for HttpError {}

fn protocol(detail: impl Into<String>) -> HttpError {
    HttpError::Protocol { detail: detail.into() }
}

/// Mirrors Glass `http.Request` (what a server handler receives). Maps are insertion-ordered
/// pairs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Request {
    pub method: String,
    /// Percent-decoded, without the query string.
    pub path: String,
    pub query: Vec<(String, String)>,
    /// Lowercase names.
    pub headers: Vec<(String, String)>,
    pub body: String,
}

/// Mirrors Glass `http.Response`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Response {
    pub status: i64,
    pub headers: Vec<(String, String)>,
    pub body: String,
}

fn find_header<'a>(headers: &'a [(String, String)], name: &str) -> Option<&'a str> {
    headers.iter().find(|(k, _)| k.eq_ignore_ascii_case(name)).map(|(_, v)| v.as_str())
}

impl Request {
    /// A header's value (case-insensitive name).
    pub fn header(&self, name: &str) -> Option<&str> {
        find_header(&self.headers, name)
    }

    /// A query parameter's value.
    pub fn query_param(&self, name: &str) -> Option<&str> {
        self.query.iter().find(|(k, _)| k == name).map(|(_, v)| v.as_str())
    }
}

impl Response {
    /// A response with no extra headers.
    pub fn new(status: i64, body: impl Into<String>) -> Response {
        Response { status, headers: Vec::new(), body: body.into() }
    }

    /// A header's value (case-insensitive name).
    pub fn header(&self, name: &str) -> Option<&str> {
        find_header(&self.headers, name)
    }
}

/// Adds `name: value` to lowercase-named headers, joining a repeat with `", "`.
fn merge_header(headers: &mut Vec<(String, String)>, name: &str, value: &str) {
    let name = name.to_ascii_lowercase();
    match headers.iter_mut().find(|(k, _)| *k == name) {
        Some((_, v)) => {
            v.push_str(", ");
            v.push_str(value);
        }
        None => headers.push((name, value.to_owned())),
    }
}

fn is_token(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|c| c.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&c))
}

fn valid_header_value(v: &str) -> bool {
    !v.bytes().any(|c| c == b'\r' || c == b'\n' || c == 0)
}

/// The standard reason phrase for a status, or `""`.
pub fn reason_phrase(status: i64) -> &'static str {
    match status {
        100 => "Continue",
        101 => "Switching Protocols",
        200 => "OK",
        201 => "Created",
        202 => "Accepted",
        204 => "No Content",
        206 => "Partial Content",
        301 => "Moved Permanently",
        302 => "Found",
        303 => "See Other",
        304 => "Not Modified",
        307 => "Temporary Redirect",
        308 => "Permanent Redirect",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        406 => "Not Acceptable",
        408 => "Request Timeout",
        409 => "Conflict",
        410 => "Gone",
        411 => "Length Required",
        413 => "Content Too Large",
        414 => "URI Too Long",
        415 => "Unsupported Media Type",
        418 => "I'm a teapot",
        422 => "Unprocessable Content",
        429 => "Too Many Requests",
        431 => "Request Header Fields Too Large",
        500 => "Internal Server Error",
        501 => "Not Implemented",
        502 => "Bad Gateway",
        503 => "Service Unavailable",
        504 => "Gateway Timeout",
        _ => "",
    }
}

// ---------------------------------------------------------------------------------------
// URLs

/// A parsed `http://` or `https://` URL.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Url {
    pub https: bool,
    /// The host, without IPv6 brackets.
    pub host: String,
    pub port: u16,
    /// Path and query, percent-encoded, starting with `/`.
    pub target: String,
}

fn strip_prefix_ci<'a>(s: &'a str, prefix: &str) -> Option<&'a str> {
    (s.len() >= prefix.len() && s[..prefix.len()].eq_ignore_ascii_case(prefix)).then(|| &s[prefix.len()..])
}

fn is_url_char(c: u8) -> bool {
    c.is_ascii_alphanumeric() || b"-._~!$&'()*+,;=:@/?".contains(&c)
}

/// Percent-encodes bytes that can't appear in a request target, keeping valid `%XX`.
fn encode_target(t: &str) -> String {
    let b = t.as_bytes();
    let mut out = String::with_capacity(t.len());
    for (i, &c) in b.iter().enumerate() {
        let valid_pct = c == b'%' && b.len() > i + 2 && b[i + 1].is_ascii_hexdigit() && b[i + 2].is_ascii_hexdigit();
        if is_url_char(c) || valid_pct {
            out.push(c as char);
        } else {
            out.push_str(&format!("%{c:02X}"));
        }
    }
    out
}

impl Url {
    /// Parses an absolute `http` or `https` URL; `None` if it isn't one.
    pub fn parse(s: &str) -> Option<Url> {
        let (https, rest) = if let Some(r) = strip_prefix_ci(s, "http://") {
            (false, r)
        } else {
            (true, strip_prefix_ci(s, "https://")?)
        };
        let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
        let authority = &rest[..end];
        let target = rest[end..].split('#').next().unwrap_or("");
        if authority.is_empty() || authority.contains('@') {
            return None;
        }
        let (host, port) = if let Some(r) = authority.strip_prefix('[') {
            let (h, after) = r.split_once(']')?;
            h.parse::<std::net::Ipv6Addr>().ok()?;
            let port = match after {
                "" | ":" => None,
                p => Some(p.strip_prefix(':')?.parse::<u16>().ok()?),
            };
            (h.to_owned(), port)
        } else {
            let (h, port) = match authority.rsplit_once(':') {
                Some((h, "")) => (h, None),
                Some((h, p)) => (h, Some(p.parse::<u16>().ok()?)),
                None => (authority, None),
            };
            let ok = !h.is_empty() && h.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'.' || c == b'-' || c == b'_');
            if !ok {
                return None;
            }
            (h.to_ascii_lowercase(), port)
        };
        let target = match target.as_bytes().first() {
            None => "/".to_owned(),
            Some(b'?') => format!("/{}", encode_target(target)),
            Some(_) => encode_target(target),
        };
        Some(Url { https, host, port: port.unwrap_or(if https { 443 } else { 80 }), target })
    }

    fn default_port(&self) -> u16 {
        if self.https {
            443
        } else {
            80
        }
    }

    /// The `host` header value.
    pub fn host_header(&self) -> String {
        let h = if self.host.contains(':') { format!("[{}]", self.host) } else { self.host.clone() };
        if self.port == self.default_port() {
            h
        } else {
            format!("{h}:{}", self.port)
        }
    }

    /// The URL as text.
    pub fn to_url_string(&self) -> String {
        format!("{}://{}{}", if self.https { "https" } else { "http" }, self.host_header(), self.target)
    }

    /// Resolves a `Location` header against this URL.
    pub fn join(&self, location: &str) -> Option<Url> {
        let loc = location.trim();
        if strip_prefix_ci(loc, "http://").is_some() || strip_prefix_ci(loc, "https://").is_some() {
            return Url::parse(loc);
        }
        if let Some(rest) = loc.strip_prefix("//") {
            return Url::parse(&format!("{}://{rest}", if self.https { "https" } else { "http" }));
        }
        let loc = loc.split('#').next().unwrap_or("");
        let target = if loc.starts_with('/') {
            loc.to_owned()
        } else if loc.starts_with('?') || loc.is_empty() {
            let path = self.target.split('?').next().unwrap_or("/");
            format!("{path}{loc}")
        } else {
            let path = self.target.split('?').next().unwrap_or("/");
            let dir = &path[..path.rfind('/').map_or(0, |i| i + 1)];
            format!("{dir}{loc}")
        };
        Some(Url { target: encode_target(&target), ..self.clone() })
    }

    fn same_origin(&self, other: &Url) -> bool {
        self.https == other.https && self.host == other.host && self.port == other.port
    }
}

// ---------------------------------------------------------------------------------------
// Streams with a deadline

enum Stream {
    Plain(TcpStream),
    #[cfg(feature = "tls")]
    Tls(Box<rustls::StreamOwned<rustls::ClientConnection, TcpStream>>),
}

impl Stream {
    fn tcp(&self) -> &TcpStream {
        match self {
            Stream::Plain(s) => s,
            #[cfg(feature = "tls")]
            Stream::Tls(s) => s.get_ref(),
        }
    }

    fn is_tls(&self) -> bool {
        !matches!(self, Stream::Plain(_))
    }
}

/// How long a client waits, after a complete response, for the server to close.
const CLOSE_WAIT: Duration = Duration::from_millis(20);

/// Whether a response's `connection` header says the server will close the connection.
fn closes(headers: &[(String, String)]) -> bool {
    find_header(headers, "connection").is_some_and(|v| v.split(',').any(|t| t.trim().eq_ignore_ascii_case("close")))
}

/// Waits briefly for the server to close the connection, after a response that ended by its
/// framing (`content-length`, chunked, or no body). The client asked for
/// `connection: close`, so the server closes right after the response, and its FIN is
/// normally already here. Closing second keeps the connection's TIME_WAIT on the server,
/// not here: a client making many requests would otherwise tie up its ephemeral ports, and
/// each new `connect` then has to search past them (about 28,000 on Linux by default).
/// Gives up after [`CLOSE_WAIT`] or the call's deadline, whichever comes first.
fn await_close(t: &mut Timed) {
    let mut wait = CLOSE_WAIT;
    if let Some(d) = t.deadline {
        wait = wait.min(d.saturating_duration_since(Instant::now()));
    }
    if wait.is_zero() || t.s.tcp().set_read_timeout(Some(wait)).is_err() {
        return;
    }
    let mut b = [0u8; 1];
    let _ = match &mut t.s {
        Stream::Plain(s) => s.read(&mut b),
        #[cfg(feature = "tls")]
        Stream::Tls(s) => s.read(&mut b),
    };
}

/// A stream whose every read and write is bounded by an overall deadline.
struct Timed {
    s: Stream,
    deadline: Option<Instant>,
}

fn arm(tcp: &TcpStream, deadline: Option<Instant>) -> io::Result<()> {
    if let Some(d) = deadline {
        let left = d.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(io::Error::new(ErrorKind::TimedOut, "deadline passed"));
        }
        tcp.set_read_timeout(Some(left))?;
        tcp.set_write_timeout(Some(left))?;
    }
    Ok(())
}

impl Read for Timed {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        arm(self.s.tcp(), self.deadline)?;
        match &mut self.s {
            Stream::Plain(s) => s.read(buf),
            #[cfg(feature = "tls")]
            Stream::Tls(s) => s.read(buf),
        }
    }
}

impl Write for Timed {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        arm(self.s.tcp(), self.deadline)?;
        match &mut self.s {
            Stream::Plain(s) => s.write(buf),
            #[cfg(feature = "tls")]
            Stream::Tls(s) => s.write(buf),
        }
    }

    fn flush(&mut self) -> io::Result<()> {
        match &mut self.s {
            Stream::Plain(s) => s.flush(),
            #[cfg(feature = "tls")]
            Stream::Tls(s) => s.flush(),
        }
    }
}

fn client_io_error(e: &io::Error, tls: bool) -> HttpError {
    match e.kind() {
        ErrorKind::TimedOut | ErrorKind::WouldBlock => HttpError::Timeout,
        ErrorKind::InvalidData if tls => HttpError::Tls { detail: e.to_string() },
        ErrorKind::UnexpectedEof => protocol("the connection closed before the response was complete"),
        _ => HttpError::Connect { detail: crate::fs::describe_io(e) },
    }
}

#[cfg(feature = "tls")]
fn tls_config() -> Result<Arc<rustls::ClientConfig>, String> {
    use std::sync::OnceLock;
    static CONFIG: OnceLock<Result<Arc<rustls::ClientConfig>, String>> = OnceLock::new();
    CONFIG
        .get_or_init(|| {
            let mut roots = rustls::RootCertStore::empty();
            let native = rustls_native_certs::load_native_certs();
            let (added, _) = roots.add_parsable_certificates(native.certs);
            if added == 0 {
                roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
            }
            let provider = Arc::new(rustls::crypto::ring::default_provider());
            rustls::ClientConfig::builder_with_provider(provider)
                .with_safe_default_protocol_versions()
                .map(|b| Arc::new(b.with_root_certificates(roots).with_no_client_auth()))
                .map_err(|e| e.to_string())
        })
        .clone()
}

fn open(url: &Url, deadline: Option<Instant>) -> Result<Timed, HttpError> {
    let timeout = match deadline {
        Some(d) => {
            let left = d.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Err(HttpError::Timeout);
            }
            Some(left)
        }
        None => None,
    };
    let tcp = net::dial(&url.host, url.port, timeout).map_err(|e| match e {
        NetError::Timeout => HttpError::Timeout,
        NetError::Dns { host } => HttpError::Connect { detail: format!("could not resolve host {host}") },
        NetError::Refused => HttpError::Connect { detail: format!("connection refused by {}", url.host_header()) },
        NetError::Closed => HttpError::Connect { detail: "connection closed".into() },
        NetError::Io { detail } => HttpError::Connect { detail },
    })?;
    if !url.https {
        return Ok(Timed { s: Stream::Plain(tcp), deadline });
    }
    #[cfg(feature = "tls")]
    {
        let config = tls_config().map_err(|detail| HttpError::Tls { detail })?;
        let name = rustls::pki_types::ServerName::try_from(url.host.clone())
            .map_err(|_| HttpError::Tls { detail: format!("`{}` is not a valid TLS server name", url.host) })?;
        let mut conn =
            rustls::ClientConnection::new(config, name).map_err(|e| HttpError::Tls { detail: e.to_string() })?;
        let mut tcp = tcp;
        while conn.is_handshaking() {
            arm(&tcp, deadline).map_err(|_| HttpError::Timeout)?;
            if let Err(e) = conn.complete_io(&mut tcp) {
                return Err(match e.kind() {
                    ErrorKind::TimedOut | ErrorKind::WouldBlock => HttpError::Timeout,
                    _ => HttpError::Tls { detail: e.to_string() },
                });
            }
        }
        Ok(Timed { s: Stream::Tls(Box::new(rustls::StreamOwned::new(conn, tcp))), deadline })
    }
    #[cfg(not(feature = "tls"))]
    {
        drop(tcp);
        Err(HttpError::Tls { detail: "this build of Glass has no TLS support (built without the `tls` feature)".into() })
    }
}

// ---------------------------------------------------------------------------------------
// Message framing (shared by client and server)

enum BodyError {
    Io(io::Error),
    Malformed(String),
    TooLarge,
}

impl From<io::Error> for BodyError {
    fn from(e: io::Error) -> Self {
        BodyError::Io(e)
    }
}

/// One line, including its `\n`, of at most `limit` bytes. `Ok(empty)` at end of input.
fn read_line_limited<R: BufRead>(r: &mut R, limit: usize) -> Result<Vec<u8>, BodyError> {
    let mut line = Vec::new();
    r.take(limit as u64 + 1).read_until(b'\n', &mut line)?;
    if line.len() > limit {
        return Err(BodyError::TooLarge);
    }
    Ok(line)
}

/// A message head: lines up to and including the blank line. `None` at a clean end of input
/// before any byte. Leading blank lines are skipped.
fn read_head<R: BufRead>(r: &mut R) -> Result<Option<Vec<u8>>, BodyError> {
    let mut head = Vec::new();
    loop {
        let line = read_line_limited(r, MAX_HEAD_BYTES)?;
        if line.is_empty() {
            return if head.is_empty() {
                Ok(None)
            } else {
                Err(BodyError::Io(io::Error::from(ErrorKind::UnexpectedEof)))
            };
        }
        let blank = line == b"\r\n" || line == b"\n";
        if blank && head.is_empty() {
            continue;
        }
        head.extend_from_slice(&line);
        if head.len() > MAX_HEAD_BYTES {
            return Err(BodyError::TooLarge);
        }
        if blank {
            return Ok(Some(head));
        }
    }
}

fn read_chunked<R: BufRead>(r: &mut R, limit: usize) -> Result<Vec<u8>, BodyError> {
    let mut body = Vec::new();
    loop {
        let line = read_line_limited(r, 4096)?;
        if line.is_empty() {
            return Err(BodyError::Io(io::Error::from(ErrorKind::UnexpectedEof)));
        }
        let text = String::from_utf8_lossy(&line);
        let size_text = text.split(';').next().unwrap_or("").trim();
        let size = usize::from_str_radix(size_text, 16)
            .map_err(|_| BodyError::Malformed(format!("invalid chunk size `{size_text}`")))?;
        if size == 0 {
            loop {
                let trailer = read_line_limited(r, MAX_HEAD_BYTES)?;
                if trailer.is_empty() || trailer == b"\r\n" || trailer == b"\n" {
                    return Ok(body);
                }
            }
        }
        if body.len().saturating_add(size) > limit {
            return Err(BodyError::TooLarge);
        }
        let start = body.len();
        body.resize(start + size, 0);
        r.read_exact(&mut body[start..])?;
        let end = read_line_limited(r, 2)?;
        if end != b"\r\n" && end != b"\n" {
            return Err(BodyError::Malformed("chunk not followed by CRLF".into()));
        }
    }
}

/// Reads to end of input, treating a TLS close without `close_notify` as the end.
fn read_to_end_lenient<R: Read>(r: &mut R, limit: usize) -> Result<Vec<u8>, BodyError> {
    let mut body = Vec::new();
    let mut buf = [0u8; 16 * 1024];
    loop {
        match r.read(&mut buf) {
            Ok(0) => return Ok(body),
            Ok(n) => {
                if body.len() + n > limit {
                    return Err(BodyError::TooLarge);
                }
                body.extend_from_slice(&buf[..n]);
            }
            Err(e) if e.kind() == ErrorKind::Interrupted => {}
            Err(e) if e.kind() == ErrorKind::UnexpectedEof => return Ok(body),
            Err(e) => return Err(e.into()),
        }
    }
}

/// The `content-length` value; several equal values are fine (RFC 9110).
fn content_length(headers: &[(String, String)]) -> Result<Option<usize>, String> {
    let Some(v) = find_header(headers, "content-length") else { return Ok(None) };
    let mut value = None;
    for part in v.split(',') {
        let n: usize = part.trim().parse().map_err(|_| format!("invalid content-length `{v}`"))?;
        if value.is_some_and(|prev| prev != n) {
            return Err(format!("conflicting content-length `{v}`"));
        }
        value = Some(n);
    }
    Ok(value)
}

/// Whether the last transfer coding is `chunked`; `None` without `transfer-encoding`.
fn chunked(headers: &[(String, String)]) -> Option<bool> {
    find_header(headers, "transfer-encoding")
        .map(|te| te.rsplit(',').next().is_some_and(|last| last.trim().eq_ignore_ascii_case("chunked")))
}

fn parsed_headers(raw: &[httparse::Header]) -> Vec<(String, String)> {
    let mut headers = Vec::new();
    for h in raw {
        merge_header(&mut headers, h.name, &String::from_utf8_lossy(h.value));
    }
    headers
}

// ---------------------------------------------------------------------------------------
// Client

fn exchange(
    url: &Url,
    method: &str,
    body: &str,
    headers: &[(String, String)],
    deadline: Option<Instant>,
) -> Result<Response, HttpError> {
    let mut stream = open(url, deadline)?;
    let tls = stream.s.is_tls();
    let io_err = |e: &io::Error| client_io_error(e, tls);

    let mut head = format!("{method} {} HTTP/1.1\r\n", url.target);
    let defaults = [
        ("host", url.host_header()),
        ("user-agent", "glass/0.1".to_owned()),
        ("accept", "*/*".to_owned()),
        ("accept-encoding", "identity".to_owned()),
    ];
    for (k, v) in &defaults {
        if find_header(headers, k).is_none() {
            head.push_str(&format!("{k}: {v}\r\n"));
        }
    }
    for (k, v) in headers {
        let lower = k.to_ascii_lowercase();
        if matches!(lower.as_str(), "content-length" | "transfer-encoding" | "connection") {
            continue;
        }
        head.push_str(&format!("{k}: {v}\r\n"));
    }
    if !body.is_empty() || matches!(method, "POST" | "PUT" | "PATCH") {
        head.push_str(&format!("content-length: {}\r\n", body.len()));
    }
    head.push_str("connection: close\r\n\r\n");
    let mut out = head.into_bytes();
    out.extend_from_slice(body.as_bytes());
    stream.write_all(&out).and_then(|_| stream.flush()).map_err(|e| io_err(&e))?;

    let mut r = BufReader::new(stream);
    let body_err = |e: BodyError| match e {
        BodyError::Io(e) => client_io_error(&e, tls),
        BodyError::Malformed(d) => protocol(d),
        BodyError::TooLarge => protocol("the response head is too large"),
    };
    loop {
        let head = read_head(&mut r).map_err(body_err)?.ok_or_else(|| protocol("the server closed the connection without a response"))?;
        let mut raw = [httparse::EMPTY_HEADER; MAX_HEADERS];
        let mut parsed = httparse::Response::new(&mut raw);
        match parsed.parse(&head) {
            Ok(httparse::Status::Complete(_)) => {}
            Ok(httparse::Status::Partial) => return Err(protocol("incomplete response head")),
            Err(e) => return Err(protocol(format!("invalid response: {e}"))),
        }
        let status = parsed.code.unwrap_or(0) as i64;
        let headers = parsed_headers(parsed.headers);
        if status == 101 {
            return Err(protocol("unexpected 101 Switching Protocols"));
        }
        if (100..200).contains(&status) {
            continue;
        }
        let no_body = method == "HEAD" || status == 204 || status == 304;
        // Whether the body ended by its framing, before the server closed the connection.
        let mut framed = true;
        let bytes = if no_body {
            Vec::new()
        } else if let Some(is_chunked) = chunked(&headers) {
            if is_chunked {
                read_chunked(&mut r, usize::MAX).map_err(body_err)?
            } else {
                framed = false;
                read_to_end_lenient(&mut r, usize::MAX).map_err(body_err)?
            }
        } else if let Some(n) = content_length(&headers).map_err(protocol)? {
            let mut b = vec![0u8; n];
            r.read_exact(&mut b).map_err(|e| io_err(&e))?;
            b
        } else {
            framed = false;
            read_to_end_lenient(&mut r, usize::MAX).map_err(body_err)?
        };
        if framed && closes(&headers) && r.buffer().is_empty() {
            await_close(r.get_mut());
        }
        return Ok(Response { status, headers, body: String::from_utf8_lossy(&bytes).into_owned() });
    }
}

/// `http.send(method, url, body:, headers:, timeout_ms:)`. See the module docs for defaults,
/// redirects and errors. Panics (R0009) when the URL's host (or a redirect's) isn't granted.
pub fn send(
    caps: &Capabilities,
    method: &str,
    url: &str,
    body: &str,
    headers: &[(String, String)],
    timeout_ms: i64,
) -> RtResult<Result<Response, HttpError>> {
    let Some(mut current) = Url::parse(url) else {
        return Ok(Err(HttpError::InvalidUrl { url: url.to_owned() }));
    };
    if !is_token(method) {
        return Ok(Err(protocol(format!("invalid method `{method}`"))));
    }
    for (k, v) in headers {
        if !is_token(k) || !valid_header_value(v) {
            return Ok(Err(protocol(format!("invalid request header `{k}`"))));
        }
    }
    let deadline = net::timeout_arg(timeout_ms).map(|t| Instant::now() + t);
    let mut method = method.to_owned();
    let mut body = body.to_owned();
    let mut headers = headers.to_vec();
    for hop in 0..=MAX_REDIRECTS {
        caps.check_connect(&current.host, current.port)?;
        let resp = match exchange(&current, &method, &body, &headers, deadline) {
            Ok(r) => r,
            Err(e) => return Ok(Err(e)),
        };
        let redirect = matches!(resp.status, 301 | 302 | 303 | 307 | 308);
        let next = if redirect { resp.header("location").and_then(|l| current.join(l)) } else { None };
        let Some(next) = next else { return Ok(Ok(resp)) };
        if hop == MAX_REDIRECTS {
            return Ok(Err(protocol(format!("too many redirects (more than {MAX_REDIRECTS})"))));
        }
        if resp.status == 303 || (matches!(resp.status, 301 | 302) && method == "POST") {
            if method != "HEAD" {
                method = "GET".into();
            }
            body.clear();
            headers.retain(|(k, _)| !k.eq_ignore_ascii_case("content-type"));
        }
        if !current.same_origin(&next) {
            headers.retain(|(k, _)| !k.eq_ignore_ascii_case("authorization") && !k.eq_ignore_ascii_case("cookie"));
        }
        current = next;
    }
    unreachable!("the loop returns on its last hop")
}

/// [`send`], split for a scheduler: the first hop's capability check runs now, on the
/// caller's thread (a denial is the usual R0009 panic); the returned `Send` closure makes the
/// request on any thread, checking every redirect hop against `caps` as [`send`] does.
pub fn send_op(
    caps: Arc<Capabilities>,
    method: &str,
    url: &str,
    body: &str,
    headers: &[(String, String)],
    timeout_ms: i64,
) -> RtResult<impl FnOnce() -> RtResult<Result<Response, HttpError>> + Send + 'static> {
    if let Some(u) = Url::parse(url) {
        caps.check_connect(&u.host, u.port)?;
    }
    let (method, url, body, headers) = (method.to_owned(), url.to_owned(), body.to_owned(), headers.to_vec());
    Ok(move || send(&caps, &method, &url, &body, &headers, timeout_ms))
}

/// `http.get(url, headers:, timeout_ms:)`.
pub fn get(caps: &Capabilities, url: &str, headers: &[(String, String)], timeout_ms: i64) -> RtResult<Result<Response, HttpError>> {
    send(caps, "GET", url, "", headers, timeout_ms)
}

/// `http.post(url, body, headers:, timeout_ms:)`.
pub fn post(
    caps: &Capabilities,
    url: &str,
    body: &str,
    headers: &[(String, String)],
    timeout_ms: i64,
) -> RtResult<Result<Response, HttpError>> {
    send(caps, "POST", url, body, headers, timeout_ms)
}

// ---------------------------------------------------------------------------------------
// Server

fn percent_decode(s: &str, plus_is_space: bool) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'%' if i + 2 < b.len() && b[i + 1].is_ascii_hexdigit() && b[i + 2].is_ascii_hexdigit() => {
                let hex = std::str::from_utf8(&b[i + 1..i + 3]).expect("hex digits are ASCII");
                out.push(u8::from_str_radix(hex, 16).expect("two hex digits"));
                i += 3;
            }
            b'+' if plus_is_space => {
                out.push(b' ');
                i += 1;
            }
            c => {
                out.push(c);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Parses a query string (`a=1&b=two+words`): decoded, first value of a repeated key wins,
/// a key without `=` has the value `""`.
pub fn parse_query(q: &str) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    for part in q.split('&').filter(|p| !p.is_empty()) {
        let (k, v) = part.split_once('=').unwrap_or((part, ""));
        let k = percent_decode(k, true);
        if !out.iter().any(|(existing, _)| *existing == k) {
            out.push((k, percent_decode(v, true)));
        }
    }
    out
}

struct Incoming {
    request: Request,
    keep_alive: bool,
}

/// Reads one request. `Ok(None)` when the client closed between requests; `Err(status)` for
/// a request the server must refuse.
fn read_request<R: BufRead>(r: &mut R, w: &mut TcpStream) -> Result<Option<Incoming>, i64> {
    let head = match read_head(r) {
        Ok(Some(h)) => h,
        Ok(None) => return Ok(None),
        Err(BodyError::TooLarge) => return Err(431),
        Err(_) => return Ok(None),
    };
    let mut raw = [httparse::EMPTY_HEADER; MAX_HEADERS];
    let mut parsed = httparse::Request::new(&mut raw);
    match parsed.parse(&head) {
        Ok(httparse::Status::Complete(_)) => {}
        Err(httparse::Error::TooManyHeaders) => return Err(431),
        _ => return Err(400),
    }
    let method = parsed.method.unwrap_or("GET").to_owned();
    let target = parsed.path.unwrap_or("/");
    let http11 = parsed.version == Some(1);
    let headers = parsed_headers(parsed.headers);
    let connection = find_header(&headers, "connection").unwrap_or("").to_ascii_lowercase();
    let keep_alive = if http11 { !connection.contains("close") } else { connection.contains("keep-alive") };

    // Absolute-form targets (`GET http://host/path`) keep only the path.
    let origin_form = match strip_prefix_ci(target, "http://").or_else(|| strip_prefix_ci(target, "https://")) {
        Some(rest) => rest.find('/').map_or("/", |i| &rest[i..]),
        None => target,
    };
    let (raw_path, raw_query) = origin_form.split_once('?').unwrap_or((origin_form, ""));

    let te = chunked(&headers);
    let length = match content_length(&headers) {
        Ok(n) => n,
        Err(_) => return Err(400),
    };
    let has_body = te.is_some() || length.is_some_and(|n| n > 0);
    if has_body && http11 && find_header(&headers, "expect").is_some_and(|e| e.eq_ignore_ascii_case("100-continue")) {
        let _ = w.write_all(b"HTTP/1.1 100 Continue\r\n\r\n");
    }
    let body = match (te, length) {
        (Some(true), _) => match read_chunked(r, MAX_SERVER_BODY) {
            Ok(b) => b,
            Err(BodyError::TooLarge) => return Err(413),
            Err(_) => return Err(400),
        },
        (Some(false), _) => return Err(501),
        (None, Some(n)) if n > MAX_SERVER_BODY => return Err(413),
        (None, Some(n)) => {
            let mut b = vec![0u8; n];
            if r.read_exact(&mut b).is_err() {
                return Ok(None);
            }
            b
        }
        (None, None) => Vec::new(),
    };
    Ok(Some(Incoming {
        request: Request {
            method,
            path: percent_decode(raw_path, false),
            query: parse_query(raw_query),
            headers,
            body: String::from_utf8_lossy(&body).into_owned(),
        },
        keep_alive,
    }))
}

fn simple_response(status: i64, keep_alive: bool) -> Vec<u8> {
    let reason = reason_phrase(status);
    let body = reason.to_ascii_lowercase();
    let mut s = format!(
        "HTTP/1.1 {status} {reason}\r\ncontent-type: text/plain; charset=utf-8\r\ncontent-length: {}\r\n",
        body.len()
    );
    if !keep_alive {
        s.push_str("connection: close\r\n");
    }
    s.push_str("\r\n");
    s.push_str(&body);
    s.into_bytes()
}

/// Serializes a handler's response. `Err` is a handler bug (R0013).
fn encode_response(resp: &Response, keep_alive: bool, head_only: bool) -> RtResult<Vec<u8>> {
    if !(100..=599).contains(&resp.status) {
        return Err(Panic::invalid_arg(format!("invalid HTTP status {} in a handler's response", resp.status)));
    }
    let no_body = resp.status < 200 || resp.status == 204 || resp.status == 304;
    let mut s = format!("HTTP/1.1 {} {}\r\n", resp.status, reason_phrase(resp.status));
    let mut has_type = false;
    for (k, v) in &resp.headers {
        if !is_token(k) || !valid_header_value(v) {
            let mut shown = String::new();
            show::write_quoted_str(&mut shown, k);
            return Err(Panic::invalid_arg(format!(
                "invalid response header {shown}: names are tokens and values can't contain CR, LF or NUL"
            )));
        }
        let lower = k.to_ascii_lowercase();
        if matches!(lower.as_str(), "content-length" | "transfer-encoding" | "connection") {
            continue;
        }
        has_type |= lower == "content-type";
        s.push_str(&format!("{lower}: {v}\r\n"));
    }
    if !no_body {
        if !has_type && !resp.body.is_empty() {
            s.push_str("content-type: text/plain; charset=utf-8\r\n");
        }
        s.push_str(&format!("content-length: {}\r\n", resp.body.len()));
    }
    if !keep_alive {
        s.push_str("connection: close\r\n");
    }
    s.push_str("\r\n");
    let mut out = s.into_bytes();
    if !no_body && !head_only {
        out.extend_from_slice(resp.body.as_bytes());
    }
    Ok(out)
}

fn serve_connection<H>(stream: TcpStream, handler: &H, on_panic: &dyn Fn(Panic))
where
    H: Fn(Request) -> RtResult<Response>,
{
    let _ = stream.set_read_timeout(Some(IDLE_TIMEOUT));
    let _ = stream.set_nodelay(true);
    let Ok(read_half) = stream.try_clone() else { return };
    let mut r = BufReader::new(read_half);
    let mut w = stream;
    loop {
        let incoming = match read_request(&mut r, &mut w) {
            Ok(Some(i)) => i,
            Ok(None) => return,
            Err(status) => {
                let _ = w.write_all(&simple_response(status, false));
                return;
            }
        };
        let head_only = incoming.request.method == "HEAD";
        let keep_alive = incoming.keep_alive;
        let bytes = handler(incoming.request).and_then(|resp| encode_response(&resp, keep_alive, head_only));
        match bytes {
            Ok(b) => {
                if w.write_all(&b).is_err() {
                    return;
                }
            }
            Err(p) => {
                let _ = w.write_all(&simple_response(500, false));
                on_panic(p);
                return;
            }
        }
        if !keep_alive {
            return;
        }
    }
}

/// The threads of one [`Server::run`] that are waiting for a connection. Starting a thread
/// for every connection costs more than serving a small request, so a thread whose
/// connection ends offers itself here. A new connection goes to a waiting thread, and starts
/// a thread only when none is waiting, so a slow or keep-alive connection never holds up
/// another. At most [`ConnThreads::MAX_WAITING`] wait; after a burst of connections, the
/// rest end. When the server stops, the waiting threads end.
#[derive(Default)]
pub(crate) struct ConnThreads {
    /// One slot per waiting thread, and whether the server has stopped.
    waiting: Mutex<(Vec<std::sync::mpsc::SyncSender<TcpStream>>, bool)>,
}

impl ConnThreads {
    /// The most threads kept waiting for a connection.
    const MAX_WAITING: usize = 64;

    /// Gives `stream` to a waiting thread. Returns it when none is waiting, for the caller to
    /// start a thread with.
    pub(crate) fn hand_over(&self, mut stream: TcpStream) -> Option<TcpStream> {
        loop {
            let slot = self.waiting.lock().unwrap_or_else(|e| e.into_inner()).0.pop();
            match slot {
                None => return Some(stream),
                Some(tx) => match tx.send(stream) {
                    Ok(()) => return None,
                    // That thread has gone; try the next.
                    Err(std::sync::mpsc::SendError(s)) => stream = s,
                },
            }
        }
    }

    /// Called by a thread whose connection ended: waits for the next connection, or returns
    /// `None` when the server has stopped.
    pub(crate) fn wait_for_next(&self) -> Option<TcpStream> {
        let (tx, rx) = std::sync::mpsc::sync_channel(1);
        {
            let mut w = self.waiting.lock().unwrap_or_else(|e| e.into_inner());
            if w.1 || w.0.len() >= Self::MAX_WAITING {
                return None;
            }
            w.0.push(tx);
        }
        rx.recv().ok()
    }

    /// The server stopped: wakes every waiting thread to end, and makes busy ones end when
    /// their connection does.
    pub(crate) fn close(&self) {
        let mut w = self.waiting.lock().unwrap_or_else(|e| e.into_inner());
        w.1 = true;
        w.0.clear();
    }
}

/// `http.Server`: a bound socket. [`Server::run`] serves it on the calling thread, a thread
/// per connection; the VM and the native runtime run each request's handler as a task.
#[derive(Debug)]
pub struct Server {
    listener: TcpListener,
    pub serving: net::Serving,
}

impl Server {
    /// `http.listen(port, host)`. Panics (R0009) without `--allow net=listen:PORT`.
    pub fn bind(caps: &Capabilities, port: i64, host: &str) -> RtResult<Result<Server, HttpError>> {
        Ok(match net::bind_listener(caps, port, host)? {
            Ok(listener) => Ok(Server { serving: net::Serving::new(&listener), listener }),
            Err(NetError::Dns { host }) => Err(HttpError::Connect { detail: format!("can't resolve host {host:?}") }),
            Err(NetError::Io { detail }) => Err(HttpError::Connect { detail }),
            Err(e) => Err(HttpError::Connect { detail: e.to_string() }),
        })
    }

    /// The bound port (the OS's choice when bound with port 0).
    pub fn port(&self) -> u16 {
        self.listener.local_addr().map(|a| a.port()).unwrap_or(0)
    }

    /// Serves until stopped (`Ok`) or until a handler panics (`Err` with that panic). Call
    /// [`net::Serving::begin`] first; [`net::Serving::stop`] stops it.
    pub fn run<H>(&self, handler: H) -> RtResult<()>
    where
        H: Fn(Request) -> RtResult<Response> + Send + Sync + 'static,
    {
        let handler = Arc::new(handler);
        let failure: Arc<Mutex<Option<Panic>>> = Arc::new(Mutex::new(None));
        let threads = Arc::new(ConnThreads::default());
        for stream in self.listener.incoming() {
            if self.serving.stopping() {
                break;
            }
            let Ok(stream) = stream else { continue };
            let Some(stream) = threads.hand_over(stream) else { continue };
            let (h, f, pool) = (handler.clone(), failure.clone(), threads.clone());
            let stopper = self.serving.stopper();
            std::thread::spawn(move || {
                let on_panic = |p: Panic| {
                    f.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert(p);
                    stopper.stop();
                };
                let mut next = Some(stream);
                while let Some(stream) = next {
                    serve_connection(stream, &*h, &on_panic);
                    next = pool.wait_for_next();
                }
            });
        }
        threads.close();
        let panicked = failure.lock().unwrap_or_else(|e| e.into_inner()).take();
        match panicked {
            Some(p) => Err(p),
            None => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    fn caps(flags: &[&str]) -> Capabilities {
        Capabilities::from_flags(flags).unwrap()
    }

    /// Starts a server with `handler`; returns its port and a handle to stop it.
    fn start<H>(handler: H) -> (u16, net::Stopper, std::thread::JoinHandle<RtResult<()>>)
    where
        H: Fn(Request) -> RtResult<Response> + Send + Sync + 'static,
    {
        let server = Server::bind(&caps(&["net=listen:0"]), 0, "127.0.0.1").unwrap().unwrap();
        let port = server.port();
        server.serving.begin("Server").unwrap();
        let stop = server.serving.stopper();
        let t = std::thread::spawn(move || server.run(handler));
        (port, stop, t)
    }

    /// A raw TCP server that answers one connection with `reply` (after reading the head).
    fn raw_server(reply: &'static [u8]) -> u16 {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        std::thread::spawn(move || {
            if let Ok((s, _)) = l.accept() {
                let mut r = BufReader::new(s.try_clone().unwrap());
                let _ = read_head(&mut r);
                let mut w = s;
                let _ = w.write_all(reply);
            }
        });
        port
    }

    fn local_caps() -> Capabilities {
        caps(&["net=127.0.0.1"])
    }

    fn url(port: u16, path: &str) -> String {
        format!("http://127.0.0.1:{port}{path}")
    }

    fn echo(req: Request) -> RtResult<Response> {
        let mut body = format!("{} {}", req.method, req.path);
        for (k, v) in &req.query {
            body.push_str(&format!(" {k}={v}"));
        }
        if let Some(h) = req.header("x-test") {
            body.push_str(&format!(" x-test={h}"));
        }
        if !req.body.is_empty() {
            body.push_str(&format!(" body={}", req.body));
        }
        Ok(Response { status: 200, headers: vec![("X-Echo".into(), "yes".into())], body })
    }

    #[test]
    fn url_parsing() {
        let u = Url::parse("http://Example.com/a b?q=é#frag").unwrap();
        assert_eq!((u.https, u.host.as_str(), u.port), (false, "example.com", 80));
        assert_eq!(u.target, "/a%20b?q=%C3%A9");
        let s = Url::parse("HTTPS://api.example.com:8443").unwrap();
        assert_eq!((s.https, s.port, s.target.as_str()), (true, 8443, "/"));
        assert_eq!(s.host_header(), "api.example.com:8443");
        let v6 = Url::parse("http://[::1]:8080/x?y").unwrap();
        assert_eq!((v6.host.as_str(), v6.port, v6.target.as_str()), ("::1", 8080, "/x?y"));
        assert_eq!(v6.host_header(), "[::1]:8080");
        assert_eq!(Url::parse("http://h?x=1").unwrap().target, "/?x=1");
        assert_eq!(Url::parse("http://h/%41%zz").unwrap().target, "/%41%25zz");
        assert_eq!(Url::parse("http://h/a\r\nInjected: 1").unwrap().target, "/a%0D%0AInjected:%201");
        for bad in ["ftp://x", "example.com", "http://", "http://user@h/", "http://h:99999/", "http://bad host/", "http://[::1/", "http://héllo.com/"] {
            assert_eq!(Url::parse(bad), None, "{bad}");
        }
        let base = Url::parse("http://h/dir/page?x=1").unwrap();
        assert_eq!(base.join("/abs").unwrap().target, "/abs");
        assert_eq!(base.join("rel").unwrap().target, "/dir/rel");
        assert_eq!(base.join("?y=2").unwrap().target, "/dir/page?y=2");
        assert_eq!(base.join("//other:81/p").unwrap().to_url_string(), "http://other:81/p");
        assert_eq!(base.join("https://x/y").unwrap().to_url_string(), "https://x/y");
    }

    #[test]
    fn query_parsing() {
        assert_eq!(
            parse_query("a=1&b=two+words&a=2&flag&c=%C3%A9%2B&&"),
            vec![
                ("a".to_owned(), "1".to_owned()),
                ("b".to_owned(), "two words".to_owned()),
                ("flag".to_owned(), "".to_owned()),
                ("c".to_owned(), "é+".to_owned()),
            ]
        );
        assert_eq!(percent_decode("/a%20b+c%2", false), "/a b+c%2");
    }

    #[test]
    fn denied_without_grants() {
        let none = caps(&[]);
        assert_eq!(get(&none, "http://127.0.0.1:1/", &[], 1000).unwrap_err().code, "R0009");
        assert_eq!(Server::bind(&none, 0, "127.0.0.1").unwrap_err().code, "R0009");
        let other = caps(&["net=example.com"]);
        let m = get(&other, "http://127.0.0.1:1/", &[], 1000).unwrap_err().message;
        assert!(m.contains("--allow net=127.0.0.1"), "{m}");
        assert_eq!(
            get(&none, "not a url", &[], 1000).unwrap(),
            Err(HttpError::InvalidUrl { url: "not a url".into() })
        );
    }

    #[test]
    fn client_and_server_round_trip() {
        let (port, stop, t) = start(echo);
        let c = local_caps();
        let r = get(&c, &url(port, "/hello%20there?name=Ada&x=1&x=2"), &[("X-Test".into(), "1".into())], 5000).unwrap().unwrap();
        assert_eq!(r.status, 200);
        assert_eq!(r.body, "GET /hello there name=Ada x=1 x-test=1");
        assert_eq!(r.header("x-echo"), Some("yes"));
        assert_eq!(r.header("content-type"), Some("text/plain; charset=utf-8"));
        assert!(r.headers.iter().all(|(k, _)| k.chars().all(|c| !c.is_ascii_uppercase())));
        let p = post(&c, &url(port, "/submit"), "{\"a\":1}", &[], 5000).unwrap().unwrap();
        assert_eq!(p.body, "POST /submit body={\"a\":1}");
        let h = send(&c, "HEAD", &url(port, "/"), "", &[], 5000).unwrap().unwrap();
        assert_eq!((h.status, h.body.as_str()), (200, ""));
        let d = send(&c, "DELETE", &url(port, "/item/7"), "", &[], 5000).unwrap().unwrap();
        assert_eq!(d.body, "DELETE /item/7");
        assert!(matches!(send(&c, "BAD METHOD", &url(port, "/"), "", &[], 5000).unwrap(), Err(HttpError::Protocol { .. })));
        assert!(matches!(
            get(&c, &url(port, "/"), &[("x".into(), "a\r\nb".into())], 5000).unwrap(),
            Err(HttpError::Protocol { .. })
        ));
        stop.stop();
        assert_eq!(t.join().unwrap(), Ok(()));
    }

    #[test]
    fn server_keep_alive_chunked_and_continue() {
        let (port, stop, t) = start(echo);
        let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
        s.write_all(b"GET /one HTTP/1.1\r\nHost: x\r\n\r\nPOST /two HTTP/1.1\r\nHost: x\r\nTransfer-Encoding: chunked\r\n\r\n3\r\nabc\r\n2;ext=1\r\nde\r\n0\r\nTrailer: t\r\n\r\n").unwrap();
        s.write_all(b"POST /three HTTP/1.1\r\nHost: x\r\nExpect: 100-continue\r\nContent-Length: 2\r\nConnection: close\r\n\r\nhi").unwrap();
        let mut all = String::new();
        s.read_to_string(&mut all).unwrap();
        assert!(all.contains("GET /one"), "{all}");
        assert!(all.contains("POST /two body=abcde"), "{all}");
        assert!(all.contains("HTTP/1.1 100 Continue\r\n\r\n"), "{all}");
        assert!(all.contains("POST /three body=hi"), "{all}");
        assert!(all.ends_with("POST /three body=hi"), "the server closed after `connection: close`");
        // Malformed and oversized requests.
        let mut bad = TcpStream::connect(("127.0.0.1", port)).unwrap();
        bad.write_all(b"NOT HTTP\r\n\r\n").unwrap();
        let mut resp = String::new();
        bad.read_to_string(&mut resp).unwrap();
        assert!(resp.starts_with("HTTP/1.1 400 Bad Request"), "{resp}");
        let mut big = TcpStream::connect(("127.0.0.1", port)).unwrap();
        big.write_all(format!("POST / HTTP/1.1\r\nContent-Length: {}\r\n\r\n", MAX_SERVER_BODY + 1).as_bytes()).unwrap();
        let mut resp = String::new();
        big.read_to_string(&mut resp).unwrap();
        assert!(resp.starts_with("HTTP/1.1 413"), "{resp}");
        stop.stop();
        t.join().unwrap().unwrap();
    }

    #[test]
    fn client_reads_chunked_and_eof_framed_bodies() {
        let c = local_caps();
        let p = raw_server(b"HTTP/1.1 100 Continue\r\n\r\nHTTP/1.1 201 Created\r\nTransfer-Encoding: chunked\r\nSet-Cookie: a=1\r\nSet-Cookie: b=2\r\n\r\n5\r\nhello\r\n6\r\n world\r\n0\r\n\r\n");
        let r = get(&c, &url(p, "/"), &[], 5000).unwrap().unwrap();
        assert_eq!((r.status, r.body.as_str()), (201, "hello world"));
        assert_eq!(r.header("set-cookie"), Some("a=1, b=2"));
        let p = raw_server(b"HTTP/1.0 200 OK\r\n\r\nuntil close \xff");
        let r = get(&c, &url(p, "/"), &[], 5000).unwrap().unwrap();
        assert_eq!(r.body, "until close \u{FFFD}");
        let p = raw_server(b"HTTP/1.1 200 OK\r\nContent-Length: 10\r\n\r\nshort");
        assert!(matches!(get(&c, &url(p, "/"), &[], 5000).unwrap(), Err(HttpError::Protocol { .. })));
        let p = raw_server(b"garbage\r\n\r\n");
        assert!(matches!(get(&c, &url(p, "/"), &[], 5000).unwrap(), Err(HttpError::Protocol { .. })));
        let p = raw_server(b"HTTP/1.1 204 No Content\r\nContent-Length: 0\r\n\r\n");
        assert_eq!(get(&c, &url(p, "/"), &[], 5000).unwrap().unwrap().status, 204);
    }

    #[test]
    fn redirects_are_followed_and_checked() {
        let (port, stop, t) = start(move |req: Request| {
            Ok(match req.path.as_str() {
                "/start" => Response { status: 302, headers: vec![("location".into(), "/final?from=start".into())], body: "".into() },
                "/post" => Response { status: 303, headers: vec![("location".into(), "final".into())], body: "".into() },
                "/loop" => Response { status: 307, headers: vec![("location".into(), "/loop".into())], body: "".into() },
                "/away" => Response {
                    status: 301,
                    headers: vec![("location".into(), "http://evil.example/steal".into())],
                    body: "".into(),
                },
                _ => echo(req)?,
            })
        });
        let c = local_caps();
        let r = get(&c, &url(port, "/start"), &[], 5000).unwrap().unwrap();
        assert_eq!(r.body, "GET /final from=start");
        let r = post(&c, &url(port, "/post"), "data", &[], 5000).unwrap().unwrap();
        assert_eq!(r.body, "GET /final");
        assert!(matches!(
            get(&c, &url(port, "/loop"), &[], 5000).unwrap(),
            Err(HttpError::Protocol { detail }) if detail.contains("too many redirects")
        ));
        let denied = get(&c, &url(port, "/away"), &[], 5000).unwrap_err();
        assert_eq!(denied.code, "R0009");
        assert!(denied.message.contains("--allow net=evil.example"), "{}", denied.message);
        stop.stop();
        t.join().unwrap().unwrap();
    }

    #[test]
    fn timeouts_and_connect_errors() {
        // A server that accepts and never answers.
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        let hold = std::thread::spawn(move || {
            let conn = l.accept();
            std::thread::sleep(Duration::from_millis(600));
            drop(conn);
        });
        let started = Instant::now();
        let r = get(&local_caps(), &url(port, "/"), &[], 200).unwrap();
        assert_eq!(r, Err(HttpError::Timeout));
        assert!(started.elapsed() < Duration::from_millis(550));
        hold.join().unwrap();
        let closed = { TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port() };
        assert!(matches!(get(&local_caps(), &url(closed, "/"), &[], 1000).unwrap(), Err(HttpError::Connect { .. })));
        assert!(matches!(
            get(&caps(&["net"]), "http://no-such-host.invalid/", &[], 1000).unwrap(),
            Err(HttpError::Connect { detail }) if detail.contains("resolve")
        ));
    }

    #[test]
    fn connection_threads_are_reused() {
        let seen = Arc::new(Mutex::new(std::collections::HashSet::new()));
        let s2 = seen.clone();
        let (port, stop, t) = start(move |req: Request| {
            s2.lock().unwrap().insert(std::thread::current().id());
            echo(req)
        });
        let c = local_caps();
        for _ in 0..30 {
            assert_eq!(get(&c, &url(port, "/"), &[], 5000).unwrap().unwrap().status, 200);
        }
        // One request at a time: a thread whose connection ended takes the next one (unless
        // the next arrives before it is ready, which is rare).
        let threads = seen.lock().unwrap().len();
        assert!(threads <= 15, "30 sequential connections used {threads} threads");
        stop.stop();
        t.join().unwrap().unwrap();
    }

    #[test]
    fn the_client_waits_only_briefly_for_the_server_to_close() {
        // Says `connection: close` but holds the connection open: the client still returns
        // soon after the complete response.
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        let hold = std::thread::spawn(move || {
            if let Ok((s, _)) = l.accept() {
                let mut r = BufReader::new(s.try_clone().unwrap());
                let _ = read_head(&mut r);
                let mut w = s;
                let _ = w.write_all(b"HTTP/1.1 200 OK\r\nconnection: close\r\ncontent-length: 2\r\n\r\nhi");
                std::thread::sleep(Duration::from_millis(1000));
            }
        });
        let started = Instant::now();
        let r = get(&local_caps(), &url(port, "/"), &[], 5000).unwrap().unwrap();
        assert_eq!(r.body, "hi");
        assert!(started.elapsed() < Duration::from_millis(500), "took {:?}", started.elapsed());
        hold.join().unwrap();
    }

    #[test]
    fn https_to_a_plain_server_is_a_tls_error() {
        // A plain-HTTP server that answers at once, without waiting for a request head.
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let p = l.local_addr().unwrap().port();
        std::thread::spawn(move || {
            if let Ok((mut s, _)) = l.accept() {
                let _ = s.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n");
                std::thread::sleep(Duration::from_millis(200));
            }
        });
        let r = get(&local_caps(), &format!("https://127.0.0.1:{p}/"), &[], 5000).unwrap();
        assert!(matches!(r, Err(HttpError::Tls { .. })), "{r:?}");
    }

    #[test]
    fn handler_panics_stop_the_server() {
        let (port, _stop, t) = start(|req: Request| match req.path.as_str() {
            "/boom" => Err(Panic::generic("boom")),
            _ => echo(req),
        });
        let c = local_caps();
        assert_eq!(get(&c, &url(port, "/ok"), &[], 5000).unwrap().unwrap().status, 200);
        let r = get(&c, &url(port, "/boom"), &[], 5000).unwrap().unwrap();
        assert_eq!(r.status, 500);
        assert_eq!(t.join().unwrap(), Err(Panic::generic("boom")));
    }

    #[test]
    fn invalid_handler_responses_are_panics() {
        let (port, _stop, t) = start(|_req: Request| {
            Ok(Response { status: 200, headers: vec![("x-bad".into(), "a\nb".into())], body: "".into() })
        });
        let r = get(&local_caps(), &url(port, "/"), &[], 5000).unwrap().unwrap();
        assert_eq!(r.status, 500);
        assert_eq!(t.join().unwrap().unwrap_err().code, "R0013");
        let bad_status = encode_response(&Response::new(42, ""), true, false).unwrap_err();
        assert_eq!(bad_status.code, "R0013");
    }

    #[test]
    fn errors_show_as_glass_values() {
        assert_eq!(HttpError::Timeout.to_string(), "HttpError.Timeout");
        assert_eq!(
            HttpError::InvalidUrl { url: "x".into() }.to_string(),
            r#"HttpError.InvalidUrl(url: "x")"#
        );
    }
}
