//! The message loop and the server state.
//!
//! A reader thread parses framed messages from the input and sends them over
//! a channel. The main thread handles them in order:
//!
//! - `didChange` only stores the new text and (re)arms the 150 ms
//!   diagnostics timer;
//! - a request first brings its project up to date with the editor
//!   ([`crate::analysis::Project::update`]: the fast path when signatures
//!   are unchanged), then answers from the fresh state;
//! - when the timer fires, dirty projects are brought up to date, settled
//!   with a full check if their last one was cheap, and the diagnostics that
//!   changed are published. A project that is still stale (fast re-checks
//!   skip the package-level passes) is settled when the user pauses.
//!
//! A panic while handling a message is caught: the request gets an
//! internal error and the projects are rebuilt from the editor's text.

use crate::analysis::{Project, ProjectKind};
use crate::features::{self, completion, diagnostics, inlay, Doc};
use crate::rpc::{self, codes, Message};
use crate::text::{path_to_uri, read_pos, uri_to_path};
use glass_diag::Span;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::io::{BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::{Duration, Instant};

/// Diagnostics are published this long after the last edit.
pub const DEBOUNCE: Duration = Duration::from_millis(150);
/// After a fast re-check, the package-level passes are re-run right away
/// when the last full check took less than this; otherwise after [`SETTLE_DELAY`].
pub const SETTLE_INLINE: Duration = Duration::from_millis(40);
pub const SETTLE_DELAY: Duration = Duration::from_millis(300);

struct OpenDoc {
    text: String,
    /// The URI exactly as the client wrote it.
    client_uri: String,
}

#[derive(Clone, Copy)]
struct Settings {
    inlay: inlay::Settings,
    code_lens: bool,
}

#[derive(Clone, Copy, Default)]
struct ClientCaps {
    snippets: bool,
    refresh_inlay: bool,
    refresh_lens: bool,
}

pub struct Server<W: Write> {
    out: W,
    docs: HashMap<String, OpenDoc>,
    projects: Vec<Project>,
    /// Files whose text changed since their project last saw it.
    dirty: HashSet<String>,
    publish_at: Option<Instant>,
    settle_at: Option<Instant>,
    /// URI to a hash of the diagnostics last published for it.
    published: HashMap<String, u64>,
    /// Package roots that failed to load, with the reason.
    load_errors: HashMap<PathBuf, Vec<glass_diag::Diagnostic>>,
    settings: Settings,
    caps: ClientCaps,
    root: Option<PathBuf>,
    initialized: bool,
    shutdown: bool,
    next_id: i64,
    write_failed: bool,
}

/// Serves LSP on `input`/`output` until `exit` or end of input. Returns
/// the exit code (0 after `shutdown` + `exit`).
pub fn serve<R: Read + Send + 'static, W: Write>(input: R, output: W) -> i32 {
    let (tx, rx) = mpsc::channel::<Option<Value>>();
    std::thread::spawn(move || {
        let mut r = BufReader::new(input);
        loop {
            match rpc::read_message(&mut r) {
                Ok(Some(v)) => {
                    if tx.send(Some(v)).is_err() {
                        return;
                    }
                }
                Err(e) if e.kind() == std::io::ErrorKind::InvalidData => continue,
                Ok(None) | Err(_) => {
                    let _ = tx.send(None);
                    return;
                }
            }
        }
    });
    let mut s = Server::new(output);
    loop {
        let msg = match s.next_deadline() {
            Some(d) => rx.recv_timeout(d.saturating_duration_since(Instant::now())),
            None => rx.recv().map_err(|_| mpsc::RecvTimeoutError::Disconnected),
        };
        match msg {
            Ok(Some(v)) => {
                if let Some(code) = s.handle(v) {
                    return code;
                }
            }
            Ok(None) | Err(mpsc::RecvTimeoutError::Disconnected) => return 1,
            Err(mpsc::RecvTimeoutError::Timeout) => {}
        }
        s.tick();
        if s.write_failed {
            return 1;
        }
    }
}

/// The key a document is stored under: the canonical file URI (or the
/// client's URI for non-file documents).
fn norm_uri(uri: &str) -> String {
    match uri_to_path(uri) {
        Some(p) => path_to_uri(&std::fs::canonicalize(&p).unwrap_or(p)),
        None => uri.to_string(),
    }
}

fn hash_value(v: &Value) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    v.to_string().hash(&mut h);
    h.finish()
}

impl<W: Write> Server<W> {
    pub fn new(out: W) -> Server<W> {
        Server {
            out,
            docs: HashMap::new(),
            projects: Vec::new(),
            dirty: HashSet::new(),
            publish_at: None,
            settle_at: None,
            published: HashMap::new(),
            load_errors: HashMap::new(),
            settings: Settings { inlay: inlay::Settings::default(), code_lens: true },
            caps: ClientCaps::default(),
            root: None,
            initialized: false,
            shutdown: false,
            next_id: 1,
            write_failed: false,
        }
    }

    fn next_deadline(&self) -> Option<Instant> {
        match (self.publish_at, self.settle_at) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        }
    }

    // -----------------------------------------------------------------------
    // Output
    // -----------------------------------------------------------------------

    /// Rewrites our canonical URIs to the ones the client used.
    fn client_uris(&self, v: &mut Value) {
        match v {
            Value::Object(map) => {
                if let Some(Value::String(u)) = map.get_mut("uri") {
                    if let Some(d) = self.docs.get(u.as_str()) {
                        *u = d.client_uri.clone();
                    }
                }
                if let Some(Value::Object(ch)) = map.get_mut("changes") {
                    let old = std::mem::take(ch);
                    for (k, e) in old {
                        let k = self.docs.get(&k).map(|d| d.client_uri.clone()).unwrap_or(k);
                        ch.insert(k, e);
                    }
                }
                if let Some(Value::Array(args)) = map.get_mut("arguments") {
                    for a in args.iter_mut() {
                        if let Value::String(u) = a {
                            if let Some(d) = self.docs.get(u.as_str()) {
                                *u = d.client_uri.clone();
                            }
                        }
                    }
                }
                for (_, x) in map.iter_mut() {
                    self.client_uris(x);
                }
            }
            Value::Array(xs) => xs.iter_mut().for_each(|x| self.client_uris(x)),
            _ => {}
        }
    }

    fn send(&mut self, mut v: Value) {
        self.client_uris(&mut v);
        if rpc::write_message(&mut self.out, &v).is_err() {
            self.write_failed = true;
        }
    }

    fn request_client(&mut self, method: &str, params: Value) {
        let id = self.next_id;
        self.next_id += 1;
        self.send(rpc::request(id, method, params));
    }

    // -----------------------------------------------------------------------
    // Dispatch
    // -----------------------------------------------------------------------

    /// Handles one message; returns the exit code on `exit`.
    pub fn handle(&mut self, v: Value) -> Option<i32> {
        let msg = Message::from_json(v)?;
        match msg {
            Message::Request { id, method, params } => {
                let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| self.request(&method, params)));
                let reply = match result {
                    Ok(Ok(r)) => rpc::response(&id, r),
                    Ok(Err((code, m))) => rpc::error_response(&id, code, &m),
                    Err(_) => {
                        self.recover();
                        rpc::error_response(&id, codes::INTERNAL_ERROR, &format!("internal error while handling {method}"))
                    }
                };
                self.send(reply);
                None
            }
            Message::Notification { method, params } => {
                if method == "exit" {
                    return Some(if self.shutdown { 0 } else { 1 });
                }
                if std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| self.notification(&method, params))).is_err() {
                    self.recover();
                }
                None
            }
            Message::Response { .. } => None,
        }
    }

    /// After a panic: rebuild every project from the editor's text.
    fn recover(&mut self) {
        self.projects.clear();
        self.dirty.clear();
        let uris: Vec<String> = self.docs.keys().cloned().collect();
        for u in uris {
            let _ = self.project_for(&u);
        }
        self.publish_at = Some(Instant::now());
    }

    fn request(&mut self, method: &str, params: Value) -> Result<Value, (i64, String)> {
        if method == "initialize" {
            return Ok(self.initialize(&params));
        }
        if !self.initialized {
            return Err((codes::SERVER_NOT_INITIALIZED, "the server isn't initialized".into()));
        }
        if self.shutdown {
            return Err((codes::INVALID_REQUEST, "the server is shutting down".into()));
        }
        match method {
            "shutdown" => {
                self.shutdown = true;
                Ok(Value::Null)
            }
            "workspace/symbol" => {
                let q = params["query"].as_str().unwrap_or("").to_string();
                for i in 0..self.projects.len() {
                    self.ensure_fresh(i);
                }
                let ps: Vec<&Project> = self.projects.iter().collect();
                Ok(features::symbols::workspace_symbols(&ps, &q))
            }
            "glass/status" => Ok(self.status(&params)),
            "workspace/executeCommand" => Err((codes::INVALID_PARAMS, "no server commands".into())),
            m if m.starts_with("textDocument/") => self.doc_request(m, &params),
            _ => Err((codes::METHOD_NOT_FOUND, format!("unknown method {method}"))),
        }
    }

    fn doc_request(&mut self, method: &str, params: &Value) -> Result<Value, (i64, String)> {
        let uri = params["textDocument"]["uri"].as_str().unwrap_or("").to_string();
        let Some((pi, fi)) = self.locate(&uri) else {
            return Ok(Value::Null);
        };
        let p = &self.projects[pi];
        let d = Doc::new(p, fi);
        let pos = |d: &Doc| -> Option<u32> { d.offset(&params["position"]) };
        let range = |d: &Doc| -> Span {
            let s = d.offset(&params["range"]["start"]).unwrap_or(0);
            let e = d.offset(&params["range"]["end"]).unwrap_or(d.text.len() as u32);
            Span { start: s, end: e.max(s) }
        };
        let fail = |m: String| (codes::REQUEST_FAILED, m);
        Ok(match method {
            "textDocument/hover" => pos(&d).and_then(|o| features::hover::hover(&d, o)).unwrap_or(Value::Null),
            "textDocument/completion" => match pos(&d) {
                Some(o) => completion::completion(&d, o, completion::Options { snippets: self.caps.snippets }),
                None => Value::Null,
            },
            "textDocument/signatureHelp" => pos(&d).and_then(|o| features::signature::signature_help(&d, o)).unwrap_or(Value::Null),
            "textDocument/definition" => pos(&d).map(|o| features::navigation::definition(&d, o)).unwrap_or(Value::Null),
            "textDocument/references" => {
                let incl = params["context"]["includeDeclaration"].as_bool().unwrap_or(true);
                pos(&d).map(|o| features::navigation::references(&d, o, incl)).unwrap_or(Value::Null)
            }
            "textDocument/documentHighlight" => pos(&d).map(|o| features::navigation::highlight(&d, o)).unwrap_or(Value::Null),
            "textDocument/documentSymbol" => features::symbols::document_symbols(&d),
            "textDocument/prepareRename" => match pos(&d) {
                Some(o) => features::rename::prepare(&d, o).map_err(fail)?,
                None => Value::Null,
            },
            "textDocument/rename" => {
                let new = params["newName"].as_str().unwrap_or("");
                match pos(&d) {
                    Some(o) => features::rename::rename(&d, o, new).map_err(fail)?,
                    None => Value::Null,
                }
            }
            "textDocument/formatting" => features::format::format(&d),
            "textDocument/codeAction" => {
                let only: Vec<String> =
                    params["context"]["only"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default();
                features::actions::code_actions(&d, range(&d), &only)
            }
            "textDocument/codeLens" => {
                if self.settings.code_lens {
                    features::lens::code_lenses(&d)
                } else {
                    json!([])
                }
            }
            "textDocument/inlayHint" => features::inlay::inlay_hints(&d, range(&d), self.settings.inlay),
            "textDocument/semanticTokens/full" => features::semantic::semantic_tokens(&d),
            _ => return Err((codes::METHOD_NOT_FOUND, format!("unknown method {method}"))),
        })
    }

    fn notification(&mut self, method: &str, params: Value) {
        match method {
            "initialized" => self.load_root(),
            "textDocument/didOpen" => {
                let td = &params["textDocument"];
                let uri = td["uri"].as_str().unwrap_or("").to_string();
                let text = td["text"].as_str().unwrap_or("").to_string();
                self.open(&uri, text);
            }
            "textDocument/didChange" => {
                let uri = params["textDocument"]["uri"].as_str().unwrap_or("");
                let key = norm_uri(uri);
                let Some(doc) = self.docs.get_mut(&key) else { return };
                for ch in params["contentChanges"].as_array().into_iter().flatten() {
                    apply_change(&mut doc.text, ch);
                }
                self.dirty.insert(key);
                self.publish_at = Some(Instant::now() + DEBOUNCE);
                self.settle_at = None;
            }
            "textDocument/didClose" => {
                let uri = params["textDocument"]["uri"].as_str().unwrap_or("");
                self.close(uri);
            }
            "textDocument/didSave" => {}
            "workspace/didChangeConfiguration" => {
                let s = &params["settings"];
                let s = if s.get("glass").is_some() { &s["glass"] } else { s };
                self.apply_settings(s);
                if self.caps.refresh_inlay {
                    self.request_client("workspace/inlayHint/refresh", Value::Null);
                }
                if self.caps.refresh_lens {
                    self.request_client("workspace/codeLens/refresh", Value::Null);
                }
            }
            "workspace/didChangeWatchedFiles" => {
                for ch in params["changes"].as_array().into_iter().flatten() {
                    let uri = ch["uri"].as_str().unwrap_or("");
                    self.watched_change(uri, ch["type"].as_u64().unwrap_or(2));
                }
                self.publish_at = Some(Instant::now());
            }
            _ => {}
        }
    }

    // -----------------------------------------------------------------------
    // Lifecycle
    // -----------------------------------------------------------------------

    fn initialize(&mut self, params: &Value) -> Value {
        let caps = &params["capabilities"];
        self.caps.snippets = caps["textDocument"]["completion"]["completionItem"]["snippetSupport"].as_bool().unwrap_or(false);
        self.caps.refresh_inlay = caps["workspace"]["inlayHint"]["refreshSupport"].as_bool().unwrap_or(false);
        self.caps.refresh_lens = caps["workspace"]["codeLens"]["refreshSupport"].as_bool().unwrap_or(false);
        if let Some(o) = params.get("initializationOptions") {
            self.apply_settings(o);
        }
        let root_uri = params["rootUri"].as_str().or_else(|| params["workspaceFolders"][0]["uri"].as_str());
        self.root = root_uri.and_then(uri_to_path).or_else(|| params["rootPath"].as_str().map(PathBuf::from));
        self.initialized = true;
        json!({
            "capabilities": {
                "positionEncoding": "utf-16",
                "textDocumentSync": { "openClose": true, "change": 1, "save": { "includeText": false } },
                "completionProvider": { "triggerCharacters": ["."], "resolveProvider": false },
                "hoverProvider": true,
                "signatureHelpProvider": { "triggerCharacters": ["(", ","], "retriggerCharacters": [","] },
                "definitionProvider": true,
                "referencesProvider": true,
                "documentHighlightProvider": true,
                "documentSymbolProvider": true,
                "workspaceSymbolProvider": true,
                "renameProvider": { "prepareProvider": true },
                "documentFormattingProvider": true,
                "codeActionProvider": { "codeActionKinds": ["quickfix", "refactor.rewrite"] },
                "codeLensProvider": { "resolveProvider": false },
                "inlayHintProvider": true,
                "semanticTokensProvider": { "legend": features::semantic::legend(), "full": true, "range": false },
            },
            "serverInfo": { "name": "glass", "version": env!("CARGO_PKG_VERSION") },
        })
    }

    fn apply_settings(&mut self, s: &Value) {
        if let Some(b) = s["inlayHints"]["types"].as_bool() {
            self.settings.inlay.types = b;
        }
        if let Some(b) = s["inlayHints"]["lambdaParameterTypes"].as_bool() {
            self.settings.inlay.lambda_params = b;
        }
        if let Some(b) = s["codeLens"]["runTest"].as_bool() {
            self.settings.code_lens = b;
        }
    }

    /// Loads the workspace's package at startup, so workspace symbols work
    /// before any file is opened.
    fn load_root(&mut self) {
        let Some(root) = self.root.clone() else { return };
        let Some(pkg) = glass_pkg::find_package_root(&root) else { return };
        let pkg = std::fs::canonicalize(&pkg).unwrap_or(pkg);
        self.package_project(&pkg);
        self.publish_at = Some(Instant::now());
    }

    fn status(&mut self, params: &Value) -> Value {
        let uri = params["textDocument"]["uri"].as_str();
        let list: Vec<Value> = self
            .projects
            .iter()
            .filter(|p| uri.is_none_or(|u| p.file_index(&norm_uri(u)).is_some()))
            .map(|p| {
                json!({
                    "kind": match &p.kind { ProjectKind::Package { .. } => "package", ProjectKind::Single { .. } => "file" },
                    "root": p.root().map(|r| r.display().to_string()),
                    "files": p.files.len(),
                    "fullChecks": p.stats.full_checks,
                    "fastRechecks": p.stats.fast_rechecks,
                    "itemsRechecked": p.stats.items_rechecked,
                    "lastFullMs": p.stats.last_full.as_secs_f64() * 1000.0,
                    "lastFastMs": p.stats.last_fast.as_secs_f64() * 1000.0,
                    "globalsStale": p.globals_stale,
                })
            })
            .collect();
        json!({ "projects": list })
    }

    // -----------------------------------------------------------------------
    // Documents and projects
    // -----------------------------------------------------------------------

    /// Loads (or reloads) the package at `root`; returns its index.
    fn package_project(&mut self, root: &Path) -> Option<usize> {
        let existing = self.projects.iter().position(|p| p.root() == Some(root));
        let docs = &self.docs;
        let text_of = |p: &Path| docs.get(&path_to_uri(p)).map(|d| d.text.clone());
        match Project::package(root, &text_of) {
            Ok(p) => {
                self.load_errors.remove(root);
                for f in &p.files {
                    self.dirty.remove(&f.meta.uri);
                }
                match existing {
                    Some(i) => {
                        self.projects[i] = p;
                        Some(i)
                    }
                    None => {
                        self.projects.push(p);
                        Some(self.projects.len() - 1)
                    }
                }
            }
            Err(diags) => {
                self.load_errors.insert(root.to_path_buf(), diags);
                if let Some(i) = existing {
                    self.projects.remove(i);
                }
                None
            }
        }
    }

    /// The project a document belongs to, loading it if needed.
    fn project_for(&mut self, key: &str) -> Option<usize> {
        if let Some(i) = self.projects.iter().position(|p| p.file_index(key).is_some()) {
            return Some(i);
        }
        if let Some(path) = uri_to_path(key) {
            if let Some(root) = path.parent().and_then(glass_pkg::find_package_root) {
                let root = std::fs::canonicalize(&root).unwrap_or(root);
                let src = root.join("src");
                if path.starts_with(&src) && !self.load_errors.contains_key(&root) {
                    if let Some(i) = self.package_project(&root) {
                        if self.projects[i].file_index(key).is_some() {
                            return Some(i);
                        }
                    }
                }
            }
        }
        let doc = self.docs.get(key)?;
        let p = Project::single(key, uri_to_path(key), doc.text.clone());
        self.dirty.remove(key);
        self.projects.push(p);
        Some(self.projects.len() - 1)
    }

    /// The (project, file) of a request's document, up to date.
    fn locate(&mut self, uri: &str) -> Option<(usize, usize)> {
        let key = norm_uri(uri);
        let pi = self.project_for(&key)?;
        self.ensure_fresh(pi);
        let pi = self.projects.iter().position(|p| p.file_index(&key).is_some())?;
        Some((pi, self.projects[pi].file_index(&key)?))
    }

    /// Applies pending edits to project `pi`.
    fn ensure_fresh(&mut self, pi: usize) {
        let p = &self.projects[pi];
        let mut changes = Vec::new();
        let mut done = Vec::new();
        for key in &self.dirty {
            let Some(fi) = p.file_index(key) else { continue };
            let text = match self.docs.get(key) {
                Some(d) => d.text.clone(),
                None => p.files[fi].meta.path.as_ref().and_then(|x| std::fs::read_to_string(x).ok()).unwrap_or_default(),
            };
            changes.push((fi, text));
            done.push(key.clone());
        }
        for k in done {
            self.dirty.remove(&k);
        }
        if !changes.is_empty() {
            self.projects[pi].update(changes);
        }
    }

    fn open(&mut self, uri: &str, text: String) {
        let key = norm_uri(uri);
        self.docs.insert(key.clone(), OpenDoc { text, client_uri: uri.to_string() });
        match self.projects.iter().position(|p| p.file_index(&key).is_some()) {
            Some(_) => {
                self.dirty.insert(key);
            }
            None => {
                // A new file of a loaded package: the module list changed.
                let root = uri_to_path(&key)
                    .and_then(|p| p.parent().and_then(glass_pkg::find_package_root))
                    .map(|r| std::fs::canonicalize(&r).unwrap_or(r));
                if let Some(r) = root.filter(|r| self.projects.iter().any(|p| p.root() == Some(r.as_path()))) {
                    self.load_errors.remove(&r);
                    self.package_project(&r);
                }
                self.project_for(&key);
            }
        }
        self.publish_at = Some(Instant::now());
    }

    fn close(&mut self, uri: &str) {
        let key = norm_uri(uri);
        let client_uri = self.docs.remove(&key).map(|d| d.client_uri).unwrap_or_else(|| uri.to_string());
        if let Some(i) = self.projects.iter().position(|p| p.file_index(&key).is_some()) {
            match self.projects[i].kind {
                ProjectKind::Single { .. } => {
                    self.projects.remove(i);
                    self.dirty.remove(&key);
                    if self.published.remove(&key).is_some() {
                        self.send(rpc::notification("textDocument/publishDiagnostics", json!({ "uri": client_uri, "diagnostics": [] })));
                    }
                }
                ProjectKind::Package { .. } => {
                    // Back to the text on disk.
                    self.dirty.insert(key);
                    self.publish_at = Some(Instant::now() + DEBOUNCE);
                }
            }
        }
    }

    fn watched_change(&mut self, uri: &str, kind: u64) {
        let Some(path) = uri_to_path(uri) else { return };
        let is_manifest = path.file_name().is_some_and(|n| n == glass_pkg::MANIFEST || n == "glass.lock");
        let root = path.parent().and_then(glass_pkg::find_package_root).map(|r| std::fs::canonicalize(&r).unwrap_or(r));
        let Some(root) = root else { return };
        self.load_errors.remove(&root);
        let key = norm_uri(uri);
        let loaded = self.projects.iter().any(|p| p.root() == Some(root.as_path()));
        if is_manifest || kind != 2 {
            // Created or deleted files change the module list.
            if loaded || self.docs.keys().any(|k| uri_to_path(k).is_some_and(|p| p.starts_with(&root))) {
                self.package_project(&root);
            }
            let open: Vec<String> = self.docs.keys().cloned().collect();
            for k in open {
                self.project_for(&k);
            }
        } else if !self.docs.contains_key(&key) {
            self.dirty.insert(key);
        }
    }

    // -----------------------------------------------------------------------
    // Diagnostics
    // -----------------------------------------------------------------------

    /// Timers: publish diagnostics after the debounce; settle stale projects.
    pub fn tick(&mut self) {
        let now = Instant::now();
        if self.publish_at.is_some_and(|t| t <= now) {
            self.publish_at = None;
            for i in 0..self.projects.len() {
                self.ensure_fresh(i);
                let p = &mut self.projects[i];
                if p.globals_stale && p.stats.last_full < SETTLE_INLINE {
                    p.settle();
                }
            }
            self.publish();
            if self.projects.iter().any(|p| p.globals_stale) {
                self.settle_at = Some(Instant::now() + SETTLE_DELAY);
            }
        } else if self.settle_at.is_some_and(|t| t <= now) {
            self.settle_at = None;
            for i in 0..self.projects.len() {
                self.ensure_fresh(i);
                if self.projects[i].globals_stale {
                    self.projects[i].settle();
                }
            }
            self.publish();
        }
    }

    fn publish(&mut self) {
        let mut batch: Vec<(String, Value)> = Vec::new();
        let mut live: HashSet<String> = HashSet::new();
        for p in &self.projects {
            for (fi, f) in p.files.iter().enumerate() {
                if !f.meta.report {
                    continue;
                }
                let text = &p.source(fi).text;
                let diags: Vec<Value> = p.diagnostics(fi).into_iter().map(|d| diagnostics::to_lsp(d, text, &f.lines, &f.meta.uri)).collect();
                live.insert(f.meta.uri.clone());
                batch.push((f.meta.uri.clone(), Value::Array(diags)));
            }
            for (uri, file, ds) in &p.extra {
                let lines = crate::text::LineIndex::new(&file.text);
                let diags: Vec<Value> = ds.iter().map(|d| diagnostics::to_lsp(d, &file.text, &lines, uri)).collect();
                live.insert(uri.clone());
                batch.push((uri.clone(), Value::Array(diags)));
            }
        }
        for (root, ds) in &self.load_errors {
            let mut by_uri: HashMap<String, Vec<Value>> = HashMap::new();
            for d in ds {
                let (uri, v) = match &d.file {
                    Some(f) => {
                        let p = Path::new(&f.name);
                        let path = if p.is_absolute() { p.to_path_buf() } else { root.join(p) };
                        let lines = crate::text::LineIndex::new(&f.text);
                        let uri = path_to_uri(&std::fs::canonicalize(&path).unwrap_or(path));
                        let v = diagnostics::to_lsp(d, &f.text, &lines, &uri);
                        (uri, v)
                    }
                    None => {
                        let uri = path_to_uri(&root.join(glass_pkg::MANIFEST));
                        let lines = crate::text::LineIndex::new("");
                        (uri.clone(), diagnostics::to_lsp(d, "", &lines, &uri))
                    }
                };
                by_uri.entry(uri).or_default().push(v);
            }
            for (u, vs) in by_uri {
                live.insert(u.clone());
                batch.push((u, Value::Array(vs)));
            }
        }
        // Files that no longer have a project.
        let gone: Vec<String> = self.published.keys().filter(|u| !live.contains(*u)).cloned().collect();
        for u in gone {
            batch.push((u, json!([])));
        }
        for (uri, diags) in batch {
            let h = hash_value(&diags);
            let empty = diags.as_array().is_some_and(|a| a.is_empty());
            match self.published.get(&uri) {
                Some(old) if *old == h => continue,
                None if empty && !self.docs.contains_key(&uri) => continue,
                _ => {}
            }
            if empty && !live.contains(&uri) {
                self.published.remove(&uri);
            } else {
                self.published.insert(uri.clone(), h);
            }
            self.send(rpc::notification("textDocument/publishDiagnostics", json!({ "uri": uri, "diagnostics": diags })));
        }
    }
}

/// Applies one `contentChanges` entry (full text, or a range edit).
fn apply_change(text: &mut String, ch: &Value) {
    let new = ch["text"].as_str().unwrap_or("");
    match ch.get("range") {
        Some(r) if !r.is_null() => {
            let lines = crate::text::LineIndex::new(text);
            let (Some((sl, sc)), Some((el, ec))) = (read_pos(&r["start"]), read_pos(&r["end"])) else { return };
            let s = lines.offset(text, sl, sc);
            let e = lines.offset(text, el, ec).max(s);
            text.replace_range(s..e, new);
        }
        _ => *text = new.to_string(),
    }
}
