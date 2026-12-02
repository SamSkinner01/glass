```glass path=src/solution.gls
/// Why a query string couldn't be parsed.
pub enum QueryError {
    BadEscape(position: Int),
    BadUtf8(position: Int),
}

/// The value of a hexadecimal digit, or None.
fn hex_value(c: Char) -> Option[Int] {
    if c >= '0' && c <= '9' {
        return Some(c.code() - 48)
    }
    if c >= 'a' && c <= 'f' {
        return Some(c.code() - 87)
    }
    if c >= 'A' && c <= 'F' {
        return Some(c.code() - 55)
    }
    None
}

/// Decodes the characters in [start, stop) of a key or value.
fn decode_part(cs: List[Char], start: Int, stop: Int) -> Result[String, QueryError] {
    var out_bytes: List[Int] = []
    var i = start
    while i < stop {
        let c = cs[i]
        if c == '+' {
            out_bytes.push(32)
            i += 1
        } else if c == '%' {
            if i + 2 >= stop {
                return Err(QueryError.BadEscape(position: i))
            }
            match (hex_value(cs[i + 1]), hex_value(cs[i + 2])) {
                (Some(hi), Some(lo)) => out_bytes.push(hi * 16 + lo),
                _ => return Err(QueryError.BadEscape(position: i)),
            }
            i += 3
        } else {
            for b in "${c}".bytes().to_list() {
                out_bytes.push(b)
            }
            i += 1
        }
    }
    match Bytes.from(list: out_bytes).decode_utf8() {
        Some(text) => Ok(text),
        None => Err(QueryError.BadUtf8(position: start)),
    }
}

/// Parses one non-empty segment in [start, stop) into a (key, value) pair.
fn parse_segment(cs: List[Char], start: Int, stop: Int) -> Result[(String, String), QueryError] {
    var eq = stop
    var i = start
    while i < stop {
        if cs[i] == '=' {
            eq = i
            break
        }
        i += 1
    }
    let key = decode_part(cs: cs, start: start, stop: eq)?
    if eq == stop {
        return Ok((key, ""))
    }
    let value = decode_part(cs: cs, start: eq + 1, stop: stop)?
    Ok((key, value))
}

/// Parses `text` into (key, value) pairs, in the order they appear.
pub fn parse_query(text: String) -> Result[List[(String, String)], QueryError] {
    let cs = text.chars()
    var pairs: List[(String, String)] = []
    var start = 0
    var i = 0
    while i <= cs.len() {
        if i == cs.len() || cs[i] == '&' {
            if i > start {
                pairs.push(parse_segment(cs: cs, start: start, stop: i)?)
            }
            start = i + 1
        }
        i += 1
    }
    Ok(pairs)
}

/// Bytes that are written as they are: ASCII letters, digits, and - . _ ~
fn is_plain(b: Int) -> Bool {
    (b >= 48 && b <= 57) || (b >= 65 && b <= 90) || (b >= 97 && b <= 122) || b == 45 || b == 46 || b == 95 || b == 126
}

/// Encodes one key or value.
fn encode_part(text: String) -> String {
    let hex = "0123456789ABCDEF"
    var out = ""
    for b in text.bytes().to_list() {
        if is_plain(b) {
            let c = Char.from_code(code: b).expect("plain bytes are ASCII")
            out = out + "${c}"
        } else if b == 32 {
            out = out + "+"
        } else {
            out = out + "%" + hex.slice(start: b / 16, end: b / 16 + 1) + hex.slice(start: b % 16, end: b % 16 + 1)
        }
    }
    out
}

/// Encodes pairs as `key=value`, joined by `&`.
pub fn encode_query(pairs: List[(String, String)]) -> String {
    let parts = pairs.map(fn(p) => encode_part(text: p.0) + "=" + encode_part(text: p.1))
    parts.join("&")
}
```
