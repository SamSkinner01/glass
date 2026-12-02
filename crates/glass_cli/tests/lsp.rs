//! `glass lsp` end to end: the real binary over stdio.

use glass_lsp::rpc::{notification, read_message, request, write_message};
use serde_json::{json, Value};
use std::io::BufReader;
use std::process::{Command, Stdio};

#[test]
fn glass_lsp_serves_over_stdio() {
    let dir = tempfile_dir();
    let path = dir.join("hello.gls");
    let text = "/// Says hello.\nfn greet(name: String) -> String {\n    \"hello ${name}\"\n}\n\nfn main() uses io {\n    print(greet(\"glass\"))\n}\n";
    std::fs::write(&path, text).unwrap();
    let uri = glass_lsp::text::path_to_uri(&std::fs::canonicalize(&path).unwrap());

    let mut child = Command::new(env!("CARGO_BIN_EXE_glass"))
        .args(["lsp", "--stdio"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .spawn()
        .unwrap();
    let mut input = child.stdin.take().unwrap();
    let mut output = BufReader::new(child.stdout.take().unwrap());
    let mut next = |want_id: Option<i64>| -> Value {
        loop {
            let m = read_message(&mut output).unwrap().expect("the server closed its output");
            match want_id {
                Some(id) if m["id"] == id && m.get("method").is_none() => return m,
                None if m["method"] == "textDocument/publishDiagnostics" => return m,
                _ => {}
            }
        }
    };

    write_message(&mut input, &request(1, "initialize", json!({ "processId": null, "rootUri": null, "capabilities": {} }))).unwrap();
    let init = next(Some(1));
    assert_eq!(init["result"]["serverInfo"]["name"], "glass");
    write_message(&mut input, &notification("initialized", json!({}))).unwrap();
    write_message(&mut input, &notification("textDocument/didOpen", json!({ "textDocument": { "uri": uri, "languageId": "glass", "version": 1, "text": text } }))).unwrap();
    let diags = next(None);
    assert_eq!(diags["params"]["diagnostics"], json!([]), "{diags}");

    let hover = json!({ "textDocument": { "uri": uri }, "position": { "line": 6, "character": 12 } });
    write_message(&mut input, &request(2, "textDocument/hover", hover)).unwrap();
    let h = next(Some(2));
    let md = h["result"]["contents"]["value"].as_str().unwrap();
    assert!(md.contains("fn greet(name: String) -> String") && md.contains("Says hello."), "{md}");

    write_message(&mut input, &request(3, "shutdown", Value::Null)).unwrap();
    assert!(next(Some(3)).get("error").is_none());
    write_message(&mut input, &notification("exit", Value::Null)).unwrap();
    assert_eq!(child.wait().unwrap().code(), Some(0));
    let _ = std::fs::remove_dir_all(&dir);
}

fn tempfile_dir() -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("glass-lsp-cli-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    d
}
