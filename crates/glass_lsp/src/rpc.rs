//! JSON-RPC 2.0 messages with LSP's `Content-Length` framing.

use serde_json::{json, Value};
use std::io::{self, BufRead, Write};

/// One incoming message.
#[derive(Debug, Clone)]
pub enum Message {
    Request { id: Value, method: String, params: Value },
    Notification { method: String, params: Value },
    /// A response to a request the server sent (refreshes); ignored.
    Response { id: Value },
}

impl Message {
    pub fn from_json(v: Value) -> Option<Message> {
        let method = v.get("method").and_then(|m| m.as_str()).map(str::to_string);
        let params = v.get("params").cloned().unwrap_or(Value::Null);
        match (method, v.get("id").cloned()) {
            (Some(method), Some(id)) => Some(Message::Request { id, method, params }),
            (Some(method), None) => Some(Message::Notification { method, params }),
            (None, Some(id)) => Some(Message::Response { id }),
            (None, None) => None,
        }
    }
}

/// Reads one framed message. `Ok(None)` at end of input.
pub fn read_message(r: &mut impl BufRead) -> io::Result<Option<Value>> {
    let mut len: Option<usize> = None;
    let mut line = String::new();
    loop {
        line.clear();
        if r.read_line(&mut line)? == 0 {
            return Ok(None);
        }
        let l = line.trim_end_matches(['\r', '\n']);
        if l.is_empty() {
            if len.is_some() {
                break;
            }
            // Tolerate stray blank lines between messages.
            continue;
        }
        if let Some((k, v)) = l.split_once(':') {
            if k.trim().eq_ignore_ascii_case("content-length") {
                len = v.trim().parse().ok();
            }
        }
    }
    let n = len.unwrap_or(0);
    let mut buf = vec![0u8; n];
    r.read_exact(&mut buf)?;
    match serde_json::from_slice(&buf) {
        Ok(v) => Ok(Some(v)),
        Err(e) => Err(io::Error::new(io::ErrorKind::InvalidData, e)),
    }
}

/// Writes one framed message.
pub fn write_message(w: &mut impl Write, v: &Value) -> io::Result<()> {
    let body = serde_json::to_vec(v)?;
    write!(w, "Content-Length: {}\r\n\r\n", body.len())?;
    w.write_all(&body)?;
    w.flush()
}

pub fn response(id: &Value, result: Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "result": result })
}

pub fn error_response(id: &Value, code: i64, message: &str) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } })
}

pub fn notification(method: &str, params: Value) -> Value {
    json!({ "jsonrpc": "2.0", "method": method, "params": params })
}

pub fn request(id: i64, method: &str, params: Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params })
}

/// JSON-RPC and LSP error codes.
pub mod codes {
    pub const PARSE_ERROR: i64 = -32700;
    pub const INVALID_REQUEST: i64 = -32600;
    pub const METHOD_NOT_FOUND: i64 = -32601;
    pub const INVALID_PARAMS: i64 = -32602;
    pub const INTERNAL_ERROR: i64 = -32603;
    pub const SERVER_NOT_INITIALIZED: i64 = -32002;
    pub const REQUEST_FAILED: i64 = -32803;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip() {
        let mut out = Vec::new();
        write_message(&mut out, &json!({"jsonrpc": "2.0", "method": "x", "params": {"a": "é"}})).unwrap();
        write_message(&mut out, &json!({"jsonrpc": "2.0", "id": 1, "result": null})).unwrap();
        let mut r = std::io::BufReader::new(&out[..]);
        let a = read_message(&mut r).unwrap().unwrap();
        assert_eq!(a["params"]["a"], "é");
        let b = Message::from_json(read_message(&mut r).unwrap().unwrap()).unwrap();
        assert!(matches!(b, Message::Response { .. }));
        assert!(read_message(&mut r).unwrap().is_none());
    }
}
