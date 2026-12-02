// std has no HTTP or JSON and this suite allows no crates, so this file carries a minimal
// HTTP/1.1 server and client over std::net (a thread per connection, as Glass's server uses)
// and the typed JSON reader and writer of json/main.rs.
use std::borrow::Cow;
use std::fmt::Write as _;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::thread;

const ADDR: &str = "127.0.0.1:18431";
const CLIENTS: usize = 8;

type Result<T> = std::result::Result<T, String>;

struct Parser<'a> {
    text: &'a str,
    pos: usize,
}

impl<'a> Parser<'a> {
    fn new(text: &'a str) -> Self {
        Parser { text, pos: 0 }
    }

    fn error<T>(&self, what: &str) -> Result<T> {
        Err(format!("{what} at byte {}", self.pos))
    }

    fn peek(&mut self) -> u8 {
        let s = self.text.as_bytes();
        while self.pos < s.len() && matches!(s[self.pos], b' ' | b'\t' | b'\n' | b'\r') {
            self.pos += 1;
        }
        s.get(self.pos).copied().unwrap_or(0)
    }

    fn expect(&mut self, c: u8) -> Result<()> {
        if self.peek() != c {
            return self.error(&format!("expected '{}'", c as char));
        }
        self.pos += 1;
        Ok(())
    }

    fn literal(&mut self, word: &str) -> Result<()> {
        self.peek();
        if !self.text[self.pos..].starts_with(word) {
            return self.error(&format!("expected {word}"));
        }
        self.pos += word.len();
        Ok(())
    }

    /// A string, borrowed from the input when it has no escapes.
    fn str(&mut self) -> Result<Cow<'a, str>> {
        self.expect(b'"')?;
        let s = self.text.as_bytes();
        let start = self.pos;
        while self.pos < s.len() && s[self.pos] != b'"' && s[self.pos] != b'\\' {
            self.pos += 1;
        }
        if s.get(self.pos) == Some(&b'"') {
            self.pos += 1;
            return Ok(Cow::Borrowed(&self.text[start..self.pos - 1]));
        }
        let mut out = self.text[start..self.pos].to_string();
        loop {
            match s.get(self.pos) {
                Some(b'"') => {
                    self.pos += 1;
                    return Ok(Cow::Owned(out));
                }
                Some(b'\\') => {
                    let c = s.get(self.pos + 1).copied().unwrap_or(0);
                    self.pos += 2;
                    match c {
                        b'"' => out.push('"'),
                        b'\\' => out.push('\\'),
                        b'/' => out.push('/'),
                        b'b' => out.push('\u{8}'),
                        b'f' => out.push('\u{c}'),
                        b'n' => out.push('\n'),
                        b'r' => out.push('\r'),
                        b't' => out.push('\t'),
                        b'u' => {
                            let c = self.unicode_escape()?;
                            out.push(c);
                        }
                        _ => return self.error("invalid escape"),
                    }
                }
                Some(_) => {
                    let start = self.pos;
                    while self.pos < s.len() && s[self.pos] != b'"' && s[self.pos] != b'\\' {
                        self.pos += 1;
                    }
                    out.push_str(&self.text[start..self.pos]);
                }
                None => return self.error("unterminated string"),
            }
        }
    }

    fn string(&mut self) -> Result<String> {
        self.str().map(Cow::into_owned)
    }

    fn hex4(&mut self) -> Result<u32> {
        let digits = self.text.get(self.pos..self.pos + 4).ok_or("short \\u escape")?;
        self.pos += 4;
        u32::from_str_radix(digits, 16).map_err(|_| format!("invalid \\u escape {digits}"))
    }

    fn unicode_escape(&mut self) -> Result<char> {
        let mut code = self.hex4()?;
        if (0xD800..0xDC00).contains(&code) && self.text[self.pos..].starts_with("\\u") {
            self.pos += 2;
            let low = self.hex4()?;
            if !(0xDC00..0xE000).contains(&low) {
                return self.error("invalid surrogate pair");
            }
            code = 0x10000 + ((code - 0xD800) << 10) + (low - 0xDC00);
        }
        char::from_u32(code).ok_or_else(|| "invalid \\u escape".to_string())
    }

    fn number(&mut self) -> Result<&'a str> {
        self.peek();
        let s = self.text.as_bytes();
        let start = self.pos;
        while self.pos < s.len() && matches!(s[self.pos], b'0'..=b'9' | b'-' | b'+' | b'.' | b'e' | b'E') {
            self.pos += 1;
        }
        if start == self.pos {
            return self.error("expected a value");
        }
        Ok(&self.text[start..self.pos])
    }

    fn int(&mut self) -> Result<i64> {
        let t = self.number()?;
        t.parse().map_err(|_| format!("expected an integer, found {t}"))
    }

    fn float(&mut self) -> Result<f64> {
        let t = self.number()?;
        t.parse().map_err(|_| format!("expected a number, found {t}"))
    }

    fn bool(&mut self) -> Result<bool> {
        if self.peek() == b't' {
            self.literal("true").map(|_| true)
        } else {
            self.literal("false").map(|_| false)
        }
    }

    /// Calls `field` with each key of an object; `field` reads the value.
    fn object(&mut self, mut field: impl FnMut(&mut Self, &str) -> Result<()>) -> Result<()> {
        self.expect(b'{')?;
        if self.peek() == b'}' {
            self.pos += 1;
            return Ok(());
        }
        loop {
            let key = self.str()?;
            self.expect(b':')?;
            field(self, &key)?;
            match self.peek() {
                b',' => self.pos += 1,
                b'}' => {
                    self.pos += 1;
                    return Ok(());
                }
                _ => return self.error("expected ',' or '}'"),
            }
        }
    }

    fn array<T>(&mut self, mut item: impl FnMut(&mut Self) -> Result<T>) -> Result<Vec<T>> {
        self.expect(b'[')?;
        let mut out = Vec::new();
        if self.peek() == b']' {
            self.pos += 1;
            return Ok(out);
        }
        loop {
            out.push(item(self)?);
            match self.peek() {
                b',' => self.pos += 1,
                b']' => {
                    self.pos += 1;
                    return Ok(out);
                }
                _ => return self.error("expected ',' or ']'"),
            }
        }
    }

    fn skip(&mut self) -> Result<()> {
        match self.peek() {
            b'{' => self.object(|p, _| p.skip()),
            b'[' => self.array(|p| p.skip()).map(|_| ()),
            b'"' => self.str().map(|_| ()),
            b't' | b'f' => self.bool().map(|_| ()),
            b'n' => self.literal("null"),
            _ => self.number().map(|_| ()),
        }
    }
}

fn write_str(out: &mut String, s: &str) {
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

struct Item {
    sku: String,
    qty: i64,
    unit_price: f64,
}

struct Order {
    id: i64,
    customer_id: i64,
    items: Vec<Item>,
}

struct Summary {
    id: i64,
    items: i64,
    total_cents: i64,
}

impl Item {
    fn decode(p: &mut Parser) -> Result<Item> {
        let mut item = Item { sku: String::new(), qty: 0, unit_price: 0.0 };
        p.object(|p, key| {
            match key {
                "sku" => item.sku = p.string()?,
                "qty" => item.qty = p.int()?,
                "unit_price" => item.unit_price = p.float()?,
                _ => p.skip()?,
            }
            Ok(())
        })?;
        Ok(item)
    }
}

impl Order {
    fn decode(p: &mut Parser) -> Result<Order> {
        let mut order = Order { id: 0, customer_id: 0, items: Vec::new() };
        p.object(|p, key| {
            match key {
                "id" => order.id = p.int()?,
                "customer_id" => order.customer_id = p.int()?,
                "items" => order.items = p.array(Item::decode)?,
                _ => p.skip()?,
            }
            Ok(())
        })?;
        Ok(order)
    }

    fn encode(&self) -> String {
        let mut out = format!("{{\"id\":{},\"customer_id\":{},\"items\":[", self.id, self.customer_id);
        for (i, item) in self.items.iter().enumerate() {
            out.push_str(if i > 0 { ",{\"sku\":" } else { "{\"sku\":" });
            write_str(&mut out, &item.sku);
            let _ = write!(out, ",\"qty\":{},\"unit_price\":{}}}", item.qty, item.unit_price);
        }
        out.push_str("]}");
        out
    }

    /// The order a client sends as request number i.
    fn make(i: i64) -> Order {
        let items = (0..1 + i % 4)
            .map(|j| Item {
                sku: format!("SKU-{}", (i * 7 + j) % 500),
                qty: 1 + (i + j) % 5,
                unit_price: ((i * 13 + j * 7) % 10000 + 99) as f64 / 100.0,
            })
            .collect();
        Order { id: i, customer_id: i % 1000, items }
    }
}

impl Summary {
    fn decode(p: &mut Parser) -> Result<Summary> {
        let mut s = Summary { id: 0, items: 0, total_cents: 0 };
        p.object(|p, key| {
            match key {
                "id" => s.id = p.int()?,
                "items" => s.items = p.int()?,
                "total_cents" => s.total_cents = p.int()?,
                _ => p.skip()?,
            }
            Ok(())
        })?;
        Ok(s)
    }

    fn encode(&self) -> String {
        format!("{{\"id\":{},\"items\":{},\"total_cents\":{}}}", self.id, self.items, self.total_cents)
    }
}

fn invalid(what: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, what.to_string())
}

struct Request {
    method: String,
    path: String,
    body: Vec<u8>,
    keep_alive: bool,
}

/// Reads one request; None when the client closed the connection between requests.
fn read_request(r: &mut BufReader<TcpStream>) -> io::Result<Option<Request>> {
    let mut line = String::new();
    if r.read_line(&mut line)? == 0 {
        return Ok(None);
    }
    let mut parts = line.split_whitespace();
    let method = parts.next().ok_or_else(|| invalid("empty request line"))?.to_string();
    let path = parts.next().ok_or_else(|| invalid("no request target"))?.to_string();
    let mut length = 0;
    let mut keep_alive = true;
    loop {
        let mut header = String::new();
        if r.read_line(&mut header)? == 0 {
            return Err(invalid("the connection closed inside the headers"));
        }
        let header = header.trim_end();
        if header.is_empty() {
            break;
        }
        if let Some((name, value)) = header.split_once(':') {
            let value = value.trim();
            if name.eq_ignore_ascii_case("content-length") {
                length = value.parse().map_err(|_| invalid("bad content-length"))?;
            } else if name.eq_ignore_ascii_case("connection") {
                keep_alive = !value.eq_ignore_ascii_case("close");
            }
        }
    }
    let mut body = vec![0; length];
    r.read_exact(&mut body)?;
    Ok(Some(Request { method, path, body, keep_alive }))
}

/// The handler: (status line, content type, body).
fn handle(req: &Request) -> (&'static str, &'static str, String) {
    if req.method != "POST" || req.path != "/orders" {
        return ("404 Not Found", "text/plain", "not found".to_string());
    }
    let decoded = std::str::from_utf8(&req.body)
        .map_err(|e| e.to_string())
        .and_then(|text| Order::decode(&mut Parser::new(text)));
    match decoded {
        Ok(order) => {
            let summary = Summary {
                id: order.id,
                items: order.items.iter().map(|i| i.qty).sum(),
                total_cents: order.items.iter().map(|i| i.qty * (i.unit_price * 100.0).round() as i64).sum(),
            };
            ("200 OK", "application/json", summary.encode())
        }
        Err(e) => ("400 Bad Request", "text/plain", e),
    }
}

fn serve(stream: TcpStream) -> io::Result<()> {
    let mut reader = BufReader::new(stream.try_clone()?);
    let mut writer = stream;
    while let Some(req) = read_request(&mut reader)? {
        let (status, content_type, body) = handle(&req);
        let close = if req.keep_alive { "" } else { "connection: close\r\n" };
        let response = format!(
            "HTTP/1.1 {status}\r\ncontent-type: {content_type}\r\ncontent-length: {}\r\n{close}\r\n{body}",
            body.len()
        );
        writer.write_all(response.as_bytes())?;
        if !req.keep_alive {
            break;
        }
    }
    Ok(())
}

/// POSTs `body` on a fresh connection, as the Glass client does; returns (status, body).
fn post(path: &str, body: &str) -> io::Result<(u16, String)> {
    let mut stream = TcpStream::connect(ADDR)?;
    let request = format!(
        "POST {path} HTTP/1.1\r\nhost: {ADDR}\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
        body.len()
    );
    stream.write_all(request.as_bytes())?;
    let mut response = String::new();
    stream.read_to_string(&mut response)?;
    let (head, body) = response.split_once("\r\n\r\n").ok_or_else(|| invalid("no end of headers"))?;
    let status = head.split_whitespace().nth(1).and_then(|s| s.parse().ok()).ok_or_else(|| invalid("bad status line"))?;
    Ok((status, body.to_string()))
}

/// Sends requests worker, worker + CLIENTS, ... below n; returns (items, total_cents).
fn client(worker: usize, n: usize) -> Result<(i64, i64)> {
    let (mut items, mut cents) = (0, 0);
    for i in (worker..n).step_by(CLIENTS) {
        let (status, body) = post("/orders", &Order::make(i as i64).encode()).map_err(|e| e.to_string())?;
        if status != 200 {
            return Err(format!("request {i}: status {status}: {body}"));
        }
        let summary = Summary::decode(&mut Parser::new(&body))?;
        if summary.id != i as i64 {
            return Err(format!("request {i}: answer for {}", summary.id));
        }
        items += summary.items;
        cents += summary.total_cents;
    }
    Ok((items, cents))
}

fn main() -> Result<()> {
    let n: usize = std::env::args().nth(1).and_then(|a| a.parse().ok()).unwrap_or(50000);
    let listener = TcpListener::bind(ADDR).map_err(|e| e.to_string())?;
    thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            thread::spawn(move || {
                let _ = serve(stream);
            });
        }
    });
    let results: Vec<Result<(i64, i64)>> = thread::scope(|s| {
        let handles: Vec<_> = (0..CLIENTS).map(|w| s.spawn(move || client(w, n))).collect();
        handles.into_iter().map(|h| h.join().expect("client panicked")).collect()
    });
    let (mut items, mut cents) = (0, 0);
    for r in results {
        let (i, c) = r?;
        items += i;
        cents += c;
    }
    println!("{n} requests, {items} items, {cents} cents");
    Ok(())
}
