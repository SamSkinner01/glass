```glass path=src/solution.gls
const HEX_DIGITS: String = "0123456789ABCDEF"

/// Why a query string couldn't be parsed.
pub enum QueryError {
    BadEscape(position: Int),
    BadUtf8(position: Int),
}

fn hex_val(c: Char) -> Option[Int] {
    let k = c.code()
    if k >= 48 && k <= 57 {
        Some(k - 48)
    } else if k >= 65 && k <= 70 {
        Some(k - 55)
    } else if k >= 97 && k <= 102 {
        Some(k - 87)
    } else {
        None
    }
}

fn decode_component(s: String, base: Int) -> Result[String, QueryError] {
    let cs = s.chars()
    let n = cs.len()
    var out: List[Int] = []
    var i = 0
    while i < n {
        let c = cs[i]
        if c == '+' {
            out.push(32)
        } else if c == '%' {
            if i + 2 >= n {
                return Err(QueryError.BadEscape(position: base + i))
            }
            match (hex_val(cs[i + 1]), hex_val(cs[i + 2])) {
                (Some(h), Some(l)) => {
                    out.push(h * 16 + l)
                },
                _ => return Err(QueryError.BadEscape(position: base + i)),
            }
            i += 2
        } else {
            out = out + "${c}".bytes().to_list()
        }
        i += 1
    }
    match Bytes.from(out).decode_utf8() {
        Some(text) => Ok(text),
        None => Err(QueryError.BadUtf8(position: base)),
    }
}

/// Parses `text` into (key, value) pairs, in the order they appear.
pub fn parse_query(text: String) -> Result[List[(String, String)], QueryError] {
    var pairs: List[(String, String)] = []
    var offset = 0
    for seg in text.split("&") {
        if !seg.is_empty() {
            let (raw_key, raw_value, value_start) = match seg.index_of("=") {
                Some(i) => (seg.slice(start: 0, end: i), seg.slice(start: i + 1, end: seg.len()), offset + i + 1),
                None => (seg, "", offset + seg.len()),
            }
            let key = decode_component(raw_key, base: offset)?
            let value = decode_component(raw_value, base: value_start)?
            pairs.push((key, value))
        }
        offset += seg.len() + 1
    }
    Ok(pairs)
}

fn is_unreserved(c: Char) -> Bool {
    let k = c.code()
    (k >= 48 && k <= 57) || (k >= 65 && k <= 90) || (k >= 97 && k <= 122)
        || c == '-' || c == '.' || c == '_' || c == '~'
}

fn hex_byte(b: Int) -> String {
    let hi = b / 16
    let lo = b % 16
    "%" + HEX_DIGITS.slice(start: hi, end: hi + 1) + HEX_DIGITS.slice(start: lo, end: lo + 1)
}

fn encode_component(s: String) -> String {
    var out = ""
    for c in s.chars() {
        if is_unreserved(c) {
            out = out + "${c}"
        } else if c == ' ' {
            out = out + "+"
        } else {
            for b in "${c}".bytes().to_list() {
                out = out + hex_byte(b)
            }
        }
    }
    out
}

/// Encodes pairs as `key=value`, joined by `&`.
pub fn encode_query(pairs: List[(String, String)]) -> String {
    pairs.map(fn(p) => "${encode_component(p.0)}=${encode_component(p.1)}").join("&")
}
```
