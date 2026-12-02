// std has no JSON and this suite allows no crates, so this file carries a small typed reader
// (what serde_json's derive would generate: no intermediate tree) and writer.
use std::borrow::Cow;
use std::collections::HashMap;
use std::fmt::Write as _;
use std::io::{self, Read};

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

    fn optional<T>(&mut self, value: impl FnOnce(&mut Self) -> Result<T>) -> Result<Option<T>> {
        if self.peek() == b'n' {
            self.literal("null").map(|_| None)
        } else {
            value(self).map(Some)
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

#[derive(Default)]
struct Customer {
    id: i64,
    name: String,
    country: String,
    #[allow(dead_code)]
    vip: bool,
}

#[derive(Default)]
struct Item {
    #[allow(dead_code)]
    sku: String,
    qty: i64,
    unit_price: f64,
}

#[derive(Default)]
#[allow(dead_code)]
struct Order {
    id: i64,
    created_at: String,
    status: String,
    customer: Customer,
    items: Vec<Item>,
    tags: Vec<String>,
    note: Option<String>,
    coupon: Option<String>,
}

impl Customer {
    fn decode(p: &mut Parser) -> Result<Customer> {
        let mut c = Customer::default();
        p.object(|p, key| {
            match key {
                "id" => c.id = p.int()?,
                "name" => c.name = p.string()?,
                "country" => c.country = p.string()?,
                "vip" => c.vip = p.bool()?,
                _ => p.skip()?,
            }
            Ok(())
        })?;
        Ok(c)
    }
}

impl Item {
    fn decode(p: &mut Parser) -> Result<Item> {
        let mut item = Item::default();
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
        let mut o = Order::default();
        p.object(|p, key| {
            match key {
                "id" => o.id = p.int()?,
                "created_at" => o.created_at = p.string()?,
                "status" => o.status = p.string()?,
                "customer" => o.customer = Customer::decode(p)?,
                "items" => o.items = p.array(Item::decode)?,
                "tags" => o.tags = p.array(|p| p.string())?,
                "note" => o.note = p.optional(|p| p.string())?,
                "coupon" => o.coupon = p.optional(|p| p.string())?,
                _ => p.skip()?,
            }
            Ok(())
        })?;
        Ok(o)
    }

    fn cents(&self) -> i64 {
        self.items.iter().map(|i| i.qty * (i.unit_price * 100.0).round() as i64).sum()
    }
}

fn main() -> Result<()> {
    let mut text = String::new();
    io::stdin().read_to_string(&mut text).map_err(|e| e.to_string())?;
    let orders = Parser::new(&text).array(Order::decode)?;

    let mut items = 0;
    let mut with_coupon = 0;
    let mut with_note = 0;
    let mut by_status: HashMap<&str, i64> = HashMap::new();
    let mut countries: HashMap<&str, (i64, i64)> = HashMap::new();
    let mut customers: HashMap<i64, (&str, i64)> = HashMap::new();
    for o in &orders {
        items += o.items.iter().map(|i| i.qty).sum::<i64>();
        with_coupon += o.coupon.is_some() as i64;
        with_note += o.note.is_some() as i64;
        *by_status.entry(&o.status).or_insert(0) += 1;
        if o.status == "cancelled" || o.status == "refunded" {
            continue;
        }
        let cents = o.cents();
        let c = countries.entry(&o.customer.country).or_insert((0, 0));
        c.0 += 1;
        c.1 += cents;
        let t = customers.entry(o.customer.id).or_insert((&o.customer.name, 0));
        t.0 = &o.customer.name;
        t.1 += cents;
    }
    let mut by_status: Vec<_> = by_status.into_iter().collect();
    by_status.sort();
    let mut countries: Vec<_> = countries.into_iter().collect();
    countries.sort_by(|a, b| a.0.cmp(b.0));
    let mut top: Vec<_> = customers.into_iter().collect();
    top.sort_by(|a, b| b.1 .1.cmp(&a.1 .1).then(a.0.cmp(&b.0)));

    let mut out = String::new();
    let _ = write!(out, "{{\"orders\":{},\"items\":{items},\"with_coupon\":{with_coupon},\"with_note\":{with_note},\"by_status\":[", orders.len());
    for (i, (status, n)) in by_status.iter().enumerate() {
        out.push_str(if i > 0 { ",{\"status\":" } else { "{\"status\":" });
        write_str(&mut out, status);
        let _ = write!(out, ",\"orders\":{n}}}");
    }
    out.push_str("],\"countries\":[");
    for (i, (country, (n, cents))) in countries.iter().enumerate() {
        out.push_str(if i > 0 { ",{\"country\":" } else { "{\"country\":" });
        write_str(&mut out, country);
        let _ = write!(out, ",\"orders\":{n},\"revenue_cents\":{cents}}}");
    }
    out.push_str("],\"top_customers\":[");
    for (i, (id, (name, cents))) in top.iter().take(5).enumerate() {
        let _ = write!(out, "{}{{\"id\":{id},\"name\":", if i > 0 { "," } else { "" });
        write_str(&mut out, name);
        let _ = write!(out, ",\"revenue_cents\":{cents}}}");
    }
    out.push_str("]}");
    println!("{out}");
    Ok(())
}
