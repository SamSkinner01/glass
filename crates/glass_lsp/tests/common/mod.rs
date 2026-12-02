//! A scripted LSP client: runs `glass_lsp::serve` in-process over OS pipes,
//! exactly as `glass lsp` runs it over stdio.

#![allow(dead_code)]

use glass_lsp::rpc;
use glass_lsp::text::{path_to_uri, LineIndex};
use serde_json::{json, Value};
use std::io::{BufReader, PipeWriter};
use std::path::Path;
use std::sync::mpsc;
use std::time::{Duration, Instant};

pub struct Client {
    to_server: Option<PipeWriter>,
    from_server: mpsc::Receiver<(Instant, Value)>,
    /// Notifications and server requests received while waiting for responses.
    pub inbox: Vec<(Instant, Value)>,
    next_id: i64,
    server: Option<std::thread::JoinHandle<i32>>,
}

impl Client {
    pub fn start() -> Client {
        let (in_r, in_w) = std::io::pipe().unwrap();
        let (out_r, out_w) = std::io::pipe().unwrap();
        let server = std::thread::spawn(move || glass_lsp::serve(in_r, out_w));
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let mut r = BufReader::new(out_r);
            while let Ok(Some(v)) = rpc::read_message(&mut r) {
                if tx.send((Instant::now(), v)).is_err() {
                    break;
                }
            }
        });
        Client { to_server: Some(in_w), from_server: rx, inbox: Vec::new(), next_id: 1, server: Some(server) }
    }

    /// Starts and initializes (snippets on, refresh support on).
    pub fn initialized(root: Option<&Path>, options: Value) -> Client {
        let mut c = Client::start();
        let caps = json!({
            "textDocument": { "completion": { "completionItem": { "snippetSupport": true } } },
            "workspace": { "inlayHint": { "refreshSupport": true }, "codeLens": { "refreshSupport": true } },
        });
        let root_uri = root.map(path_to_uri);
        let r = c.request("initialize", json!({ "processId": null, "rootUri": root_uri, "capabilities": caps, "initializationOptions": options }));
        assert!(r["result"]["capabilities"].is_object(), "{r}");
        c.notify("initialized", json!({}));
        c
    }

    pub fn send(&mut self, v: &Value) {
        rpc::write_message(self.to_server.as_mut().unwrap(), v).unwrap();
    }

    pub fn notify(&mut self, method: &str, params: Value) {
        self.send(&rpc::notification(method, params));
    }

    /// Sends a request and waits for its response (the whole message).
    pub fn request(&mut self, method: &str, params: Value) -> Value {
        self.request_timed(method, params).0
    }

    pub fn request_timed(&mut self, method: &str, params: Value) -> (Value, Duration) {
        let id = self.next_id;
        self.next_id += 1;
        let t0 = Instant::now();
        self.send(&rpc::request(id, method, params));
        loop {
            let (t, m) = self.from_server.recv_timeout(Duration::from_secs(60)).expect("no response from the server");
            if m.get("id") == Some(&json!(id)) && m.get("method").is_none() {
                return (m, t - t0);
            }
            self.inbox.push((t, m));
        }
    }

    /// The result of a request (panics on an error response).
    pub fn call(&mut self, method: &str, params: Value) -> Value {
        let r = self.request(method, params);
        assert!(r.get("error").is_none(), "{method} failed: {r}");
        r["result"].clone()
    }

    /// Waits for the next `publishDiagnostics` for `uri`.
    pub fn diagnostics(&mut self, uri: &str) -> (Vec<Value>, Instant) {
        let deadline = Instant::now() + Duration::from_secs(30);
        loop {
            if let Some(i) = self.inbox.iter().position(|(_, m)| m["method"] == "textDocument/publishDiagnostics" && m["params"]["uri"] == uri) {
                let (t, m) = self.inbox.remove(i);
                return (m["params"]["diagnostics"].as_array().unwrap().clone(), t);
            }
            let left = deadline.saturating_duration_since(Instant::now());
            let item = self.from_server.recv_timeout(left).unwrap_or_else(|_| panic!("no diagnostics for {uri}"));
            self.inbox.push(item);
        }
    }

    /// Drops queued diagnostics for `uri` and returns the latest, waiting
    /// until no newer ones arrive for `quiet`.
    pub fn settled_diagnostics(&mut self, uri: &str, quiet: Duration) -> Vec<Value> {
        let mut last = self.diagnostics(uri).0;
        loop {
            match self.from_server.recv_timeout(quiet) {
                Ok(item) => {
                    if item.1["method"] == "textDocument/publishDiagnostics" && item.1["params"]["uri"] == uri {
                        last = item.1["params"]["diagnostics"].as_array().unwrap().clone();
                    } else {
                        self.inbox.push(item);
                    }
                }
                Err(_) => return last,
            }
        }
    }

    /// Collects whatever arrives until nothing has for `quiet`.
    pub fn drain(&mut self, quiet: Duration) {
        while let Ok(item) = self.from_server.recv_timeout(quiet) {
            self.inbox.push(item);
        }
    }

    pub fn open(&mut self, uri: &str, text: &str) {
        self.notify("textDocument/didOpen", json!({ "textDocument": { "uri": uri, "languageId": "glass", "version": 1, "text": text } }));
    }

    pub fn change(&mut self, uri: &str, version: i64, text: &str) {
        self.notify("textDocument/didChange", json!({ "textDocument": { "uri": uri, "version": version }, "contentChanges": [{ "text": text }] }));
    }

    /// `exit` without `shutdown`; returns the server's exit code.
    pub fn exit(mut self) -> i32 {
        self.notify("exit", Value::Null);
        self.to_server.take();
        self.server.take().unwrap().join().unwrap()
    }

    /// `shutdown` + `exit`; returns the server's exit code.
    pub fn stop(mut self) -> i32 {
        let r = self.request("shutdown", Value::Null);
        assert!(r.get("error").is_none());
        self.notify("exit", Value::Null);
        self.to_server.take();
        self.server.take().unwrap().join().unwrap()
    }
}

/// The LSP position of the `nth` occurrence of `needle` in `text`, plus `delta` bytes.
pub fn pos(text: &str, needle: &str, delta: isize) -> Value {
    pos_nth(text, needle, 0, delta)
}

pub fn pos_nth(text: &str, needle: &str, nth: usize, delta: isize) -> Value {
    let mut from = 0;
    let mut at = 0;
    for _ in 0..=nth {
        at = from + text[from..].find(needle).unwrap_or_else(|| panic!("`{needle}` not in text"));
        from = at + 1;
    }
    let off = (at as isize + delta) as usize;
    LineIndex::new(text).pos_json(text, off)
}

pub fn td(uri: &str) -> Value {
    json!({ "uri": uri })
}

pub fn at(uri: &str, text: &str, needle: &str, delta: isize) -> Value {
    json!({ "textDocument": td(uri), "position": pos(text, needle, delta) })
}

/// Applies LSP text edits to a text.
pub fn apply_edits(text: &str, edits: &[Value]) -> String {
    let li = LineIndex::new(text);
    let mut es: Vec<(usize, usize, String)> = edits
        .iter()
        .map(|e| {
            let s = &e["range"]["start"];
            let en = &e["range"]["end"];
            let so = li.offset(text, s["line"].as_u64().unwrap() as u32, s["character"].as_u64().unwrap() as u32);
            let eo = li.offset(text, en["line"].as_u64().unwrap() as u32, en["character"].as_u64().unwrap() as u32);
            (so, eo, e["newText"].as_str().unwrap().to_string())
        })
        .collect();
    es.sort_by_key(|e| std::cmp::Reverse((e.0, e.1)));
    let mut out = text.to_string();
    for (s, e, t) in es {
        out.replace_range(s..e, &t);
    }
    out
}

/// Writes a package: `glass.toml` and `src/<name>.gls` files.
pub fn package(dir: &Path, files: &[(&str, &str)]) {
    std::fs::write(dir.join("glass.toml"), "[package]\nname = \"demo\"\nlanguage = \"0.1\"\n\n[dependencies]\n").unwrap();
    for (name, text) in files {
        let p = dir.join("src").join(name);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, text).unwrap();
    }
}

pub fn file_uri(dir: &Path, rel: &str) -> String {
    let p = dir.join(rel);
    path_to_uri(&std::fs::canonicalize(&p).unwrap_or(p))
}

/// Labels of a completion result.
pub fn labels(r: &Value) -> Vec<String> {
    r["items"].as_array().unwrap().iter().map(|i| i["label"].as_str().unwrap().to_string()).collect()
}
