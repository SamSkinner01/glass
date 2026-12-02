//! The LSP integration suite (Phase 6): a scripted session per §5.2
//! feature against the real server loop, over pipes.

mod common;

use common::*;
use serde_json::{json, Value};
use std::time::Duration;

const SHAPES: &str = r#"use std.math

/// A shape to draw.
pub enum Shape {
    Circle(radius: Float),
    Rect(width: Float, height: Float),
    Empty,
}

/// A point in 2D.
pub struct Point {
    x: Float,
    y: Float,
}

impl Point {
    /// The straight-line distance to `other`.
    pub fn distance(self, other: Point) -> Float {
        let dx = self.x - other.x
        let dy = self.y - other.y
        (dx * dx + dy * dy).sqrt()
    }
}

/// The area of a shape.
pub fn area(shape: Shape) -> Float {
    match shape {
        Shape.Circle(radius) => math.PI * radius * radius,
        Shape.Rect(width: w, height: h) => w * h,
        Shape.Empty => 0.0,
    }
}

/// Scales a box.
pub fn scale(size: Int, width: Int, height: Int) -> Int
    requires size >= 0
    ensures result >= 0
{
    size * width * height
}
"#;

const MAIN: &str = r#"use shapes.{Shape, Point, area}

fn main() uses io {
    let s = Shape.Circle(radius: 1.0)
    let a = area(s)
    let p = Point { x: 1.0, y: 2.0 }
    let xs = [1, 2, 3].map(fn(n) => n * 2)
    print("${a} ${p.distance(p)} ${xs}")
}

test "area of empty" {
    assert(area(Shape.Empty) == 0.0)
}
"#;

struct Pkg {
    _dir: tempfile::TempDir,
    c: Client,
    shapes: String,
    main: String,
}

/// A two-module package with both files open.
fn pkg() -> Pkg {
    let dir = tempfile::tempdir().unwrap();
    package(dir.path(), &[("shapes.gls", SHAPES), ("main.gls", MAIN)]);
    let mut c = Client::initialized(Some(dir.path()), json!({}));
    let shapes = file_uri(dir.path(), "src/shapes.gls");
    let main = file_uri(dir.path(), "src/main.gls");
    c.open(&shapes, SHAPES);
    c.open(&main, MAIN);
    Pkg { _dir: dir, c, shapes, main }
}

fn lone(text: &str) -> (tempfile::TempDir, Client, String) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("lone.gls");
    std::fs::write(&path, text).unwrap();
    let mut c = Client::initialized(None, json!({}));
    let uri = file_uri(dir.path(), "lone.gls");
    c.open(&uri, text);
    (dir, c, uri)
}

fn hover_text(c: &mut Client, uri: &str, text: &str, needle: &str, delta: isize) -> String {
    let r = c.call("textDocument/hover", at(uri, text, needle, delta));
    r["contents"]["value"].as_str().unwrap_or("").to_string()
}

// ---------------------------------------------------------------------------
// Protocol
// ---------------------------------------------------------------------------

#[test]
fn lifecycle_and_capabilities() {
    let mut c = Client::start();
    let early = c.request("textDocument/hover", json!({}));
    assert_eq!(early["error"]["code"], -32002, "requests before initialize fail");
    let r = c.call("initialize", json!({ "capabilities": {} }));
    let caps = &r["capabilities"];
    for k in [
        "completionProvider",
        "hoverProvider",
        "signatureHelpProvider",
        "definitionProvider",
        "referencesProvider",
        "documentSymbolProvider",
        "workspaceSymbolProvider",
        "renameProvider",
        "documentFormattingProvider",
        "codeActionProvider",
        "codeLensProvider",
        "inlayHintProvider",
        "semanticTokensProvider",
    ] {
        assert!(!caps[k].is_null(), "missing {k}");
    }
    assert_eq!(caps["textDocumentSync"]["change"], 1, "full sync");
    assert!(caps["semanticTokensProvider"]["legend"]["tokenModifiers"].as_array().unwrap().contains(&json!("effectful")));
    c.notify("initialized", json!({}));
    let unknown = c.request("textDocument/doesNotExist", json!({ "textDocument": { "uri": "file:///nope.gls" } }));
    assert!(unknown["error"].is_object() || unknown["result"].is_null());
    assert_eq!(c.stop(), 0);
}

#[test]
fn exit_without_shutdown_is_an_error() {
    let mut c = Client::start();
    c.call("initialize", json!({ "capabilities": {} }));
    assert_eq!(c.exit(), 1);
}

#[test]
fn a_panic_becomes_an_error_response_not_a_crash() {
    // Malformed params must not take the server down.
    let (_d, mut c, uri) = lone("fn main() {}\n");
    let r = c.request("textDocument/hover", json!({ "textDocument": td(&uri), "position": { "line": "x" } }));
    assert!(r.get("error").is_none() || r["error"]["code"].is_number(), "{r}");
    let r = c.request("textDocument/hover", json!({ "textDocument": td(&uri), "position": { "line": 0, "character": 3 } }));
    assert!(r["result"]["contents"]["value"].as_str().unwrap().contains("fn main()"), "{r}");
    assert_eq!(c.stop(), 0);
}

// ---------------------------------------------------------------------------
// Diagnostics
// ---------------------------------------------------------------------------

#[test]
fn diagnostics_as_you_type() {
    let (_d, mut c, uri) = lone("fn main() uses io {\n    print(\"hi\")\n}\n");
    let (ds, _) = c.diagnostics(&uri);
    assert!(ds.is_empty(), "{ds:?}");
    // Three quick edits: one publication after the last.
    let bad = "fn main() uses io {\n    let n: Int = \"x\"\n    print(\"${n}\")\n}\n";
    c.change(&uri, 2, "fn main() uses io {\n    let n: Int = \n}\n");
    c.change(&uri, 3, "fn main() uses io {\n    let n: Int = \"\n}\n");
    c.change(&uri, 4, bad);
    let ds = c.settled_diagnostics(&uri, Duration::from_millis(600));
    assert_eq!(ds.len(), 1, "{ds:?}");
    let d = &ds[0];
    assert_eq!(d["code"], "E0301");
    assert_eq!(d["severity"], 1);
    assert_eq!(d["source"], "glass");
    assert_eq!(d["range"]["start"]["line"], 1);
    // The code links to its `glass explain` text.
    let href = d["codeDescription"]["href"].as_str().unwrap();
    let path = glass_lsp::text::uri_to_path(href).unwrap();
    let explain = std::fs::read_to_string(path).unwrap();
    assert!(explain.contains("E0301"), "{explain}");
    assert_eq!(d["data"]["explain"], "glass explain E0301");
    // Fixing it clears the diagnostics.
    c.change(&uri, 5, "fn main() uses io {\n    let n: Int = 3\n    print(\"${n}\")\n}\n");
    let ds = c.settled_diagnostics(&uri, Duration::from_millis(600));
    assert!(ds.is_empty(), "{ds:?}");
}

#[test]
fn diagnostics_across_files_of_a_package() {
    let mut p = pkg();
    let (ds, _) = p.c.diagnostics(&p.main);
    assert!(ds.is_empty(), "{ds:?}");
    // Changing a signature in shapes.gls breaks main.gls.
    let shapes2 = SHAPES.replace("pub fn area(shape: Shape) -> Float", "pub fn area(shape: Shape, factor: Float) -> Float");
    p.c.change(&p.shapes, 2, &shapes2);
    let ds = p.c.settled_diagnostics(&p.main, Duration::from_millis(600));
    assert!(ds.iter().any(|d| d["code"] == "E0206"), "{ds:?}");
}

#[test]
fn quick_fixes_from_certain_fixes() {
    let text = "/// A light.\npub enum Light {\n    Red,\n    Green,\n    Yellow,\n}\n\nfn name(l: Light) -> String {\n    match l {\n        Light.Red => \"red\",\n    }\n}\n\nfn noisy() {\n    print(\"x\")\n}\n\nfn area(w: Int, h: Int) -> Int {\n    w * h\n}\n\nfn main() uses io {\n    print(name(Light.Red))\n    noisy()\n    print(area(2, 3))\n}\n";
    let (_d, mut c, uri) = lone(text);
    let (ds, _) = c.diagnostics(&uri);
    let codes: Vec<&str> = ds.iter().map(|d| d["code"].as_str().unwrap()).collect();
    assert!(codes.contains(&"E0410") && codes.contains(&"E0601") && codes.contains(&"E0207"), "{codes:?}");
    let all = json!({ "start": { "line": 0, "character": 0 }, "end": { "line": 40, "character": 0 } });
    let actions = c.call("textDocument/codeAction", json!({ "textDocument": td(&uri), "range": all, "context": { "diagnostics": [] } }));
    let actions = actions.as_array().unwrap();
    let find = |t: &str| actions.iter().find(|a| a["title"].as_str().unwrap().contains(t)).unwrap_or_else(|| panic!("no action `{t}` in {actions:?}")).clone();
    let arms = find("add the missing arms");
    let uses = find("add `uses io`");
    let named = find("name the arguments");
    for a in [&arms, &uses, &named] {
        assert_eq!(a["kind"], "quickfix");
        assert_eq!(a["isPreferred"], true);
    }
    // Each action's edits are against the original text: apply them at once.
    let mut edits: Vec<Value> = Vec::new();
    for a in [&arms, &uses, &named] {
        edits.extend(a["edit"]["changes"][&uri].as_array().unwrap().iter().cloned());
    }
    let fixed = apply_edits(text, &edits);
    assert!(fixed.contains("Light.Green => todo()"), "{fixed}");
    assert!(fixed.contains("fn noisy() uses io"), "{fixed}");
    assert!(fixed.contains("area(w: 2, h: 3)"), "{fixed}");
    c.change(&uri, 2, &fixed);
    let ds = c.settled_diagnostics(&uri, Duration::from_millis(600));
    assert!(ds.iter().all(|d| d["severity"] == 2), "only hole warnings remain: {ds:?}");
}

// ---------------------------------------------------------------------------
// Completion
// ---------------------------------------------------------------------------

#[test]
fn completion_after_dot() {
    let mut p = pkg();
    let main = MAIN.replace("    print(\"${a}", "    p.\n    print(\"${a}");
    p.c.change(&p.main, 2, &main);
    let r = p.c.call("textDocument/completion", at(&p.main, &main, "    p.\n", 6));
    let l = labels(&r);
    for want in ["x", "y", "distance"] {
        assert!(l.contains(&want.to_string()), "{want} missing from {l:?}");
    }
    // A partly typed method name.
    let main = MAIN.replace("    print(\"${a}", "    let q = p.dis\n    print(\"${a}");
    p.c.change(&p.main, 3, &main);
    let r = p.c.call("textDocument/completion", at(&p.main, &main, "p.dis", 5));
    assert!(labels(&r).contains(&"distance".to_string()));
    // Methods of built-in types, on an inferred type.
    let main = MAIN.replace("    print(\"${a}", "    xs.\n    print(\"${a}");
    p.c.change(&p.main, 4, &main);
    let r = p.c.call("textDocument/completion", at(&p.main, &main, "    xs.\n", 7));
    let l = labels(&r);
    assert!(l.contains(&"len".to_string()) && l.contains(&"map".to_string()), "{l:?}");
}

#[test]
fn completion_of_modules_types_and_variants() {
    let mut p = pkg();
    let main = MAIN.replace("    print(\"${a}", "    let t = Shape.\n    let u = math.\n    print(\"${a}");
    let main = main.replace("use shapes.{Shape, Point, area}", "use std.math\nuse shapes.{Shape, Point, area}");
    p.c.change(&p.main, 2, &main);
    let r = p.c.call("textDocument/completion", at(&p.main, &main, "Shape.\n", 6));
    let l = labels(&r);
    assert!(l.contains(&"Circle".to_string()) && l.contains(&"Empty".to_string()), "{l:?}");
    let circle = r["items"].as_array().unwrap().iter().find(|i| i["label"] == "Circle").unwrap();
    assert_eq!(circle["insertText"], "Circle(radius: ${1})");
    let r = p.c.call("textDocument/completion", at(&p.main, &main, "math.\n", 5));
    let l = labels(&r);
    assert!(l.contains(&"PI".to_string()) && l.contains(&"sqrt".to_string()) || l.contains(&"PI".to_string()), "{l:?}");
    // No "is a module, not a value" cascade for the dangling dot.
    let ds = p.c.settled_diagnostics(&p.main, Duration::from_millis(500));
    assert!(ds.iter().all(|d| d["code"] == "E0005" || d["code"] == "E0504" || d["code"] == "E0115"), "{ds:?}");
}

#[test]
fn completion_in_use_paths() {
    let mut p = pkg();
    let main = format!("use std.\n{MAIN}");
    p.c.change(&p.main, 2, &main);
    let r = p.c.call("textDocument/completion", at(&p.main, &main, "use std.", 8));
    let l = labels(&r);
    assert!(l.contains(&"json".to_string()) && l.contains(&"http".to_string()), "{l:?}");
    let main = format!("use sh\n{MAIN}");
    p.c.change(&p.main, 3, &main);
    let r = p.c.call("textDocument/completion", at(&p.main, &main, "use sh", 6));
    let l = labels(&r);
    assert!(l.contains(&"shapes".to_string()) && l.contains(&"std".to_string()), "{l:?}");
    let main = MAIN.replace("use shapes.{Shape, Point, area}", "use shapes.{Shape, Point, area, }");
    p.c.change(&p.main, 4, &main);
    let r = p.c.call("textDocument/completion", at(&p.main, &main, "area, }", 6));
    assert!(labels(&r).contains(&"scale".to_string()));
}

#[test]
fn completion_of_argument_names_and_struct_fields() {
    let mut p = pkg();
    let main = MAIN.replace("use shapes.{Shape, Point, area}", "use shapes.{Shape, Point, area, scale}").replace(
        "    print(\"${a}",
        "    let k = scale(1, )\n    let q = Point { x: 1.0, }\n    print(\"${k} ${q.x} ${a}",
    );
    p.c.change(&p.main, 2, &main);
    let r = p.c.call("textDocument/completion", at(&p.main, &main, "scale(1, )", 9));
    let l = labels(&r);
    assert!(l.contains(&"width:".to_string()) && l.contains(&"height:".to_string()), "{l:?}");
    assert!(!l.contains(&"size:".to_string()), "size is filled positionally: {l:?}");
    let w = r["items"].as_array().unwrap().iter().find(|i| i["label"] == "width:").unwrap();
    assert!(w["detail"].as_str().unwrap().contains("must be named"), "{w}");
    let r = p.c.call("textDocument/completion", at(&p.main, &main, "x: 1.0, }", 8));
    let l = labels(&r);
    assert!(l.contains(&"y:".to_string()) && !l.contains(&"x:".to_string()), "{l:?}");
}

#[test]
fn completion_of_missing_match_arms() {
    let mut p = pkg();
    let shapes = SHAPES.replace("        Shape.Rect(width: w, height: h) => w * h,\n        Shape.Empty => 0.0,\n", "        \n");
    p.c.change(&p.shapes, 2, &shapes);
    let r = p.c.call("textDocument/completion", at(&p.shapes, &shapes, "radius,\n        \n", 16));
    let l = labels(&r);
    assert!(l.contains(&"Shape.Rect(width, height)".to_string()) && l.contains(&"Shape.Empty".to_string()), "{l:?}");
    assert!(!l.iter().any(|x| x.starts_with("Shape.Circle")), "Circle is handled: {l:?}");
    let item = r["items"].as_array().unwrap().iter().find(|i| i["label"] == "Shape.Empty").unwrap();
    assert_eq!(item["textEdit"]["newText"], "Shape.Empty => ${0:todo()},");
    assert!(l.contains(&"all missing arms".to_string()));
}

#[test]
fn completion_of_names_in_scope_and_keywords() {
    let mut p = pkg();
    let main = MAIN.replace("    print(\"${a}", "    let total = a + \n    print(\"${a}");
    p.c.change(&p.main, 2, &main);
    let r = p.c.call("textDocument/completion", at(&p.main, &main, "a + \n", 4));
    let l = labels(&r);
    for want in ["a", "s", "p", "area", "Shape", "print", "Some", "match", "let", "json"] {
        assert!(l.contains(&want.to_string()), "{want} missing from {l:?}");
    }
    assert!(!l.contains(&"total".to_string()), "a binding isn't in scope in its own initializer");
    // A std module that isn't imported adds its `use` line.
    let json_item = r["items"].as_array().unwrap().iter().find(|i| i["label"] == "json").unwrap();
    assert_eq!(json_item["additionalTextEdits"][0]["newText"], "use std.json\n");
    // Nothing inside comments.
    let main = MAIN.replace("fn main() uses io {", "// a comment\nfn main() uses io {");
    p.c.change(&p.main, 3, &main);
    let r = p.c.call("textDocument/completion", at(&p.main, &main, "a comment", 3));
    assert!(labels(&r).is_empty());
}

// ---------------------------------------------------------------------------
// Hover
// ---------------------------------------------------------------------------

#[test]
fn hover_shows_outline_docs_effects_and_types() {
    let mut p = pkg();
    let h = hover_text(&mut p.c, &p.main.clone(), MAIN, "area(s)", 1);
    assert!(h.contains("fn area(shape: Shape) -> Float"), "{h}");
    assert!(h.contains("The area of a shape."), "{h}");
    let h = hover_text(&mut p.c, &p.shapes.clone(), SHAPES, "fn scale", 4);
    assert!(h.contains("requires size >= 0") && h.contains("ensures result >= 0"), "contracts: {h}");
    let h = hover_text(&mut p.c, &p.main.clone(), MAIN, "print(", 1);
    assert!(h.contains("uses io"), "effects: {h}");
    // The inferred type of a local and of any expression.
    let h = hover_text(&mut p.c, &p.main.clone(), MAIN, "let xs", 5);
    assert!(h.contains("let xs: List[Int]"), "{h}");
    let h = hover_text(&mut p.c, &p.main.clone(), MAIN, "[1, 2, 3]", 0);
    assert!(h.contains("List[Int]"), "{h}");
    let h = hover_text(&mut p.c, &p.main.clone(), MAIN, "fn(n)", 3);
    assert!(h.contains("n: Int"), "lambda parameter: {h}");
    let h = hover_text(&mut p.c, &p.main.clone(), MAIN, "radius: 1.0", 1);
    assert!(h.contains("radius: Float"), "{h}");
    let h = hover_text(&mut p.c, &p.shapes.clone(), SHAPES, "self.x", 6);
    assert!(h.contains("Point.x: Float"), "field: {h}");
}

#[test]
fn hover_on_std_items_shows_their_docs() {
    let mut p = pkg();
    let h = hover_text(&mut p.c, &p.main.clone(), MAIN, ".map(", 2);
    assert!(h.contains("fn map[U]"), "{h}");
    assert!(h.contains("A new list with `f` applied to each element"), "{h}");
    assert!(h.contains("assert([1, 2, 3].map(fn(x) => x * 2) == [2, 4, 6])"), "{h}");
    let h = hover_text(&mut p.c, &p.main.clone(), MAIN, "print(", 1);
    assert!(h.contains("Writes `value` to stdout"), "{h}");
}

#[test]
fn hover_on_a_hole() {
    let text = "fn twice(n: Int) -> Int {\n    n * 2\n}\n\nfn f(k: Int) -> Int {\n    todo()\n}\n\nfn main() uses io {\n    print(f(1) + twice(2))\n}\n";
    let (_d, mut c, uri) = lone(text);
    let _ = c.diagnostics(&uri);
    let h = hover_text(&mut c, &uri, text, "todo()", 1);
    assert!(h.contains("Int"), "{h}");
    assert!(h.contains("k: Int"), "bindings in scope: {h}");
    assert!(h.contains("fn twice(n: Int) -> Int"), "candidates: {h}");
}

#[test]
fn positions_count_utf16_units() {
    let text = "fn main() uses io {\n    let s = \"😀😀\"; let n = s.len()\n    print(\"${s}${n}\")\n}\n";
    let (_d, mut c, uri) = lone(text);
    let _ = c.diagnostics(&uri);
    // The position of `n` after two astral characters (4 UTF-16 units).
    let h = hover_text(&mut c, &uri, text, "let n", 4);
    assert!(h.contains("let n: Int"), "{h}");
    let r = c.call("textDocument/hover", at(&uri, text, "let n", 4));
    let line = text.lines().nth(1).unwrap();
    let col16 = line[..line.find("let n").unwrap() + 4].encode_utf16().count();
    assert_eq!(r["range"]["start"]["character"], col16);
}

// ---------------------------------------------------------------------------
// Signature help, inlay hints
// ---------------------------------------------------------------------------

#[test]
fn signature_help_marks_named_arguments() {
    let mut p = pkg();
    let main = MAIN.replace("use shapes.{Shape, Point, area}", "use shapes.{Shape, Point, area, scale}").replace("    print(\"${a}", "    let k = scale(1, width: 2, )\n    print(\"${k} ${a}");
    p.c.change(&p.main, 2, &main);
    let r = p.c.call("textDocument/signatureHelp", at(&p.main, &main, "width: 2, )", 10));
    let sig = &r["signatures"][0];
    assert_eq!(sig["label"], "fn scale(size: Int, width: Int, height: Int) -> Int");
    assert_eq!(r["activeParameter"], 2, "{r}");
    let params = sig["parameters"].as_array().unwrap();
    let label = sig["label"].as_str().unwrap();
    let range = params[1]["label"].as_array().unwrap();
    assert_eq!(&label[range[0].as_u64().unwrap() as usize..range[1].as_u64().unwrap() as usize], "width: Int");
    assert!(params[2]["documentation"]["value"].as_str().unwrap().contains("must be named"));
    assert!(sig["documentation"]["value"].as_str().unwrap().contains("Must be named"));
    let r = p.c.call("textDocument/signatureHelp", at(&p.main, &main, "scale(1", 6));
    assert_eq!(r["activeParameter"], 0);
}

#[test]
fn inlay_hints_respect_settings() {
    let mut p = pkg();
    let whole = json!({ "textDocument": td(&p.main), "range": { "start": { "line": 0, "character": 0 }, "end": { "line": 99, "character": 0 } } });
    let hints = p.c.call("textDocument/inlayHint", whole.clone());
    let labels: Vec<String> = hints.as_array().unwrap().iter().map(|h| h["label"].as_str().unwrap().to_string()).collect();
    assert!(labels.contains(&": Shape".to_string()) && labels.contains(&": List[Int]".to_string()) && labels.contains(&": Int".to_string()), "{labels:?}");
    let s_hint = hints.as_array().unwrap().iter().find(|h| h["label"] == ": Shape").unwrap();
    assert_eq!(s_hint["position"], pos(MAIN, "let s", 5));
    // Lambda parameter hint position: right after `n` in `fn(n)`.
    assert!(hints.as_array().unwrap().iter().any(|h| h["position"] == pos(MAIN, "fn(n)", 4)));
    p.c.notify("workspace/didChangeConfiguration", json!({ "settings": { "glass": { "inlayHints": { "types": false, "lambdaParameterTypes": true } } } }));
    let hints = p.c.call("textDocument/inlayHint", whole.clone());
    assert_eq!(hints.as_array().unwrap().len(), 1, "only the lambda parameter: {hints}");
    // The server asked the client to refresh.
    assert!(p.c.inbox.iter().any(|(_, m)| m["method"] == "workspace/inlayHint/refresh"));
}

// ---------------------------------------------------------------------------
// Navigation, rename
// ---------------------------------------------------------------------------

#[test]
fn definition_references_and_symbols() {
    let mut p = pkg();
    let def = p.c.call("textDocument/definition", at(&p.main, MAIN, "area(s)", 1));
    assert_eq!(def["uri"], p.shapes);
    assert_eq!(def["range"]["start"], pos(SHAPES, "area(shape", 0));
    // A type name in a signature.
    let def = p.c.call("textDocument/definition", at(&p.shapes, SHAPES, "other: Point", 8));
    assert_eq!(def["range"]["start"], pos(SHAPES, "Point {", 0));
    // A local.
    let def = p.c.call("textDocument/definition", at(&p.main, MAIN, "area(s)", 5));
    assert_eq!(def["range"]["start"], pos(MAIN, "let s", 4));
    let refs = p.c.call(
        "textDocument/references",
        json!({ "textDocument": td(&p.shapes), "position": pos(SHAPES, "fn area", 4), "context": { "includeDeclaration": true } }),
    );
    let refs = refs.as_array().unwrap();
    let in_main = refs.iter().filter(|r| r["uri"] == p.main).count();
    assert_eq!(in_main, 3, "import + two calls: {refs:?}");
    assert_eq!(refs.iter().filter(|r| r["uri"] == p.shapes).count(), 1);
    // Document symbols: hierarchical.
    let syms = p.c.call("textDocument/documentSymbol", json!({ "textDocument": td(&p.shapes) }));
    let names: Vec<&str> = syms.as_array().unwrap().iter().map(|s| s["name"].as_str().unwrap()).collect();
    assert_eq!(names, ["Shape", "Point", "impl Point", "area", "scale"]);
    let shape = &syms[0];
    assert_eq!(shape["children"].as_array().unwrap().len(), 3);
    assert_eq!(syms[2]["children"][0]["name"], "distance");
    // Workspace symbols, fuzzy.
    let ws = p.c.call("workspace/symbol", json!({ "query": "dist" }));
    assert!(ws.as_array().unwrap().iter().any(|s| s["name"] == "distance" && s["containerName"] == "Point"), "{ws}");
    // Highlights in one file.
    let hl = p.c.call("textDocument/documentHighlight", at(&p.shapes, SHAPES, "let dx", 4));
    assert_eq!(hl.as_array().unwrap().len(), 3, "{hl}");
}

#[test]
fn rename_across_files() {
    let mut p = pkg();
    let prep = p.c.call("textDocument/prepareRename", at(&p.shapes, SHAPES, "fn area", 4));
    assert_eq!(prep["placeholder"], "area");
    let edit = p.c.call("textDocument/rename", json!({ "textDocument": td(&p.shapes), "position": pos(SHAPES, "fn area", 4), "newName": "surface" }));
    let shapes = apply_edits(SHAPES, edit["changes"][&p.shapes].as_array().unwrap());
    let main = apply_edits(MAIN, edit["changes"][&p.main].as_array().unwrap());
    assert!(shapes.contains("pub fn surface(shape: Shape)"));
    assert!(main.contains("use shapes.{Shape, Point, surface}") && main.contains("let a = surface(s)") && main.contains("assert(surface(Shape.Empty)"), "{main}");
    p.c.change(&p.shapes, 2, &shapes);
    p.c.change(&p.main, 2, &main);
    let ds = p.c.settled_diagnostics(&p.main, Duration::from_millis(600));
    assert!(ds.is_empty(), "{ds:?}");
    // A field with a shorthand use is expanded.
    let main2 = main.replace("    let p = Point { x: 1.0, y: 2.0 }", "    let x = 1.0\n    let p = Point { x, y: 2.0 }");
    p.c.change(&p.main, 3, &main2);
    let edit = p.c.call("textDocument/rename", json!({ "textDocument": td(&p.shapes), "position": pos(&shapes, "    x: Float", 4), "newName": "left" }));
    let main3 = apply_edits(&main2, edit["changes"][&p.main].as_array().unwrap());
    assert!(main3.contains("Point { left: x, y: 2.0 }"), "{main3}");
    let shapes3 = apply_edits(&shapes, edit["changes"][&p.shapes].as_array().unwrap());
    assert!(shapes3.contains("self.left - other.left"), "{shapes3}");
    // Invalid names and std items are refused.
    let bad = p.c.request("textDocument/rename", json!({ "textDocument": td(&p.shapes), "position": pos(&shapes, "fn surface", 4), "newName": "Surface" }));
    assert!(bad["error"]["message"].as_str().unwrap().contains("snake_case"), "{bad}");
    let std = p.c.request("textDocument/prepareRename", at(&p.main, &main2, "print(", 1));
    assert!(std["error"].is_object(), "{std}");
}

// ---------------------------------------------------------------------------
// Formatting, code actions, code lens, semantic tokens
// ---------------------------------------------------------------------------

#[test]
fn formatting_the_document() {
    let text = "fn main()   uses io {\n  let x=1\n        print(\"${x}\")\n}\n";
    let (_d, mut c, uri) = lone(text);
    let edits = c.call("textDocument/formatting", json!({ "textDocument": td(&uri), "options": { "tabSize": 4, "insertSpaces": true } }));
    let out = apply_edits(text, edits.as_array().unwrap());
    assert_eq!(out, "fn main() uses io {\n    let x = 1\n    print(\"${x}\")\n}\n");
    c.change(&uri, 2, &out);
    let edits = c.call("textDocument/formatting", json!({ "textDocument": td(&uri), "options": {} }));
    assert_eq!(edits, json!([]), "already formatted");
}

#[test]
fn refactors_add_annotation_and_name_arguments() {
    let mut p = pkg();
    let r = json!({ "start": pos(MAIN, "let xs", 5), "end": pos(MAIN, "let xs", 5) });
    let acts = p.c.call("textDocument/codeAction", json!({ "textDocument": td(&p.main), "range": r, "context": { "diagnostics": [] } }));
    let ann = acts.as_array().unwrap().iter().find(|a| a["title"].as_str().unwrap().starts_with("Add type annotation")).expect("annotation action");
    let out = apply_edits(MAIN, ann["edit"]["changes"][&p.main].as_array().unwrap());
    assert!(out.contains("let xs: List[Int] = [1, 2, 3]"), "{out}");
    let main = MAIN.replace("    let a = area(s)", "    let a = area(s)\n    let d = Point { x: 0.0, y: 0.0 }.distance(p)");
    p.c.change(&p.main, 2, &main);
    let r = json!({ "start": pos(&main, "distance(p)", 9), "end": pos(&main, "distance(p)", 9) });
    let acts = p.c.call("textDocument/codeAction", json!({ "textDocument": td(&p.main), "range": r, "context": { "diagnostics": [], "only": ["refactor"] } }));
    let name = acts.as_array().unwrap().iter().find(|a| a["title"] == "Name all arguments").expect("name arguments");
    let out = apply_edits(&main, name["edit"]["changes"][&p.main].as_array().unwrap());
    assert!(out.contains(".distance(other: p)"), "{out}");
    assert!(acts.as_array().unwrap().iter().all(|a| a["kind"] != "quickfix"), "`only` filters kinds");
}

#[test]
fn run_test_code_lens() {
    let mut p = pkg();
    let lenses = p.c.call("textDocument/codeLens", json!({ "textDocument": td(&p.main) }));
    let lenses = lenses.as_array().unwrap();
    assert_eq!(lenses.len(), 1);
    let l = &lenses[0];
    assert_eq!(l["command"]["command"], "glass.runTest");
    assert_eq!(l["command"]["arguments"], json!([p.main, "area of empty"]));
    assert_eq!(l["range"]["start"], pos(MAIN, "test \"area", 0));
    assert!(l["command"]["title"].as_str().unwrap().contains("Run test"));
    p.c.notify("workspace/didChangeConfiguration", json!({ "settings": { "glass": { "codeLens": { "runTest": false } } } }));
    let lenses = p.c.call("textDocument/codeLens", json!({ "textDocument": td(&p.main) }));
    assert_eq!(lenses, json!([]));
}

/// Decodes semantic tokens into (line, col, len, type, modifiers).
fn decode(data: &Value, legend: &Value) -> Vec<(u32, u32, u32, String, Vec<String>)> {
    let d: Vec<u32> = data.as_array().unwrap().iter().map(|x| x.as_u64().unwrap() as u32).collect();
    let types: Vec<String> = legend["tokenTypes"].as_array().unwrap().iter().map(|x| x.as_str().unwrap().to_string()).collect();
    let mods: Vec<String> = legend["tokenModifiers"].as_array().unwrap().iter().map(|x| x.as_str().unwrap().to_string()).collect();
    let (mut line, mut col) = (0, 0);
    let mut out = Vec::new();
    for t in d.chunks(5) {
        if t[0] > 0 {
            line += t[0];
            col = t[1];
        } else {
            col += t[1];
        }
        let ms = (0..mods.len()).filter(|i| t[4] & (1 << i) != 0).map(|i| mods[i].clone()).collect();
        out.push((line, col, t[2], types[t[3] as usize].clone(), ms));
    }
    out
}

#[test]
fn semantic_tokens_mark_effectful_calls() {
    let mut c = Client::start();
    let init = c.call("initialize", json!({ "capabilities": {} }));
    c.notify("initialized", json!({}));
    let legend = init["capabilities"]["semanticTokensProvider"]["legend"].clone();
    let dir = tempfile::tempdir().unwrap();
    let text = "use std.fs\n\nfn twice(n: Int) -> Int {\n    n * 2\n}\n\nfn main() uses io, fs {\n    let t = fs.read_text(\"a\")\n    print(twice(2))\n}\n";
    std::fs::write(dir.path().join("e.gls"), text).unwrap();
    let uri = file_uri(dir.path(), "e.gls");
    c.open(&uri, text);
    let r = c.call("textDocument/semanticTokens/full", json!({ "textDocument": td(&uri) }));
    let toks = decode(&r["data"], &legend);
    let tok = |line: u32, col: u32| toks.iter().find(|t| t.0 == line && t.1 == col).unwrap_or_else(|| panic!("no token at {line}:{col} in {toks:?}")).clone();
    let print = tok(8, 4);
    assert_eq!(print.3, "function");
    assert!(print.4.contains(&"effectful".to_string()) && print.4.contains(&"defaultLibrary".to_string()), "{print:?}");
    let twice = tok(8, 10);
    assert!(!twice.4.contains(&"effectful".to_string()), "pure call: {twice:?}");
    let read = tok(7, 15);
    assert!(read.4.contains(&"effectful".to_string()), "{read:?}");
    assert_eq!(tok(7, 12).3, "namespace");
    assert_eq!(tok(2, 3).3, "function");
    assert!(tok(2, 3).4.contains(&"declaration".to_string()));
    assert_eq!(tok(2, 9).3, "parameter");
}

// ---------------------------------------------------------------------------
// Architecture
// ---------------------------------------------------------------------------

fn status(c: &mut Client, uri: &str) -> Value {
    c.call("glass/status", json!({ "textDocument": td(uri) }))["projects"][0].clone()
}

#[test]
fn body_edits_are_incremental() {
    let mut p = pkg();
    let _ = p.c.diagnostics(&p.main);
    let s0 = status(&mut p.c, &p.main);
    assert_eq!(s0["kind"], "package");
    assert_eq!(s0["files"], 2);
    let full0 = s0["fullChecks"].as_u64().unwrap();
    // A body edit: the signature fingerprint is unchanged.
    let main = MAIN.replace("let a = area(s)", "let a = area(s) * 2.0");
    p.c.change(&p.main, 2, &main);
    let h = hover_text(&mut p.c, &p.main.clone(), &main, "let a", 4);
    assert!(h.contains("let a: Float"), "{h}");
    let s1 = status(&mut p.c, &p.main);
    assert_eq!(s1["fullChecks"].as_u64().unwrap(), full0, "no full check: {s1}");
    assert_eq!(s1["fastRechecks"], 1);
    // A signature edit re-checks the package.
    let shapes = SHAPES.replace("pub fn scale(size: Int", "pub fn scale(size: Float");
    p.c.change(&p.shapes, 2, &shapes);
    let _ = p.c.call("textDocument/hover", at(&p.shapes, &shapes, "fn scale", 4));
    let s2 = status(&mut p.c, &p.main);
    assert!(s2["fullChecks"].as_u64().unwrap() > full0, "{s2}");
}

#[test]
fn closing_a_lone_file_clears_its_diagnostics() {
    let (_d, mut c, uri) = lone("fn main() {\n    let x = 1\n}\n");
    let (ds, _) = c.diagnostics(&uri);
    assert!(!ds.is_empty());
    c.notify("textDocument/didClose", json!({ "textDocument": td(&uri) }));
    let (ds, _) = c.diagnostics(&uri);
    assert!(ds.is_empty());
}

#[test]
fn every_example_opens_cleanly() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples");
    let mut c = Client::initialized(None, json!({}));
    for e in std::fs::read_dir(&root).unwrap().flatten() {
        let path = e.path();
        if path.extension().is_none_or(|x| x != "gls") {
            continue;
        }
        let text = std::fs::read_to_string(&path).unwrap();
        let uri = glass_lsp::text::path_to_uri(&std::fs::canonicalize(&path).unwrap());
        c.open(&uri, &text);
        let (ds, _) = c.diagnostics(&uri);
        assert!(ds.iter().all(|d| d["severity"] != 1), "{}: {ds:?}", path.display());
        // Hover and completion on every line start don't fail.
        for (i, _) in text.lines().enumerate().step_by(3) {
            let p = json!({ "line": i, "character": 4 });
            let r = c.request("textDocument/hover", json!({ "textDocument": td(&uri), "position": p }));
            assert!(r.get("error").is_none(), "{r}");
            let r = c.request("textDocument/completion", json!({ "textDocument": td(&uri), "position": p }));
            assert!(r.get("error").is_none(), "{r}");
        }
        for m in ["textDocument/documentSymbol", "textDocument/semanticTokens/full", "textDocument/codeLens", "textDocument/formatting"] {
            let r = c.request(m, json!({ "textDocument": td(&uri), "options": {} }));
            assert!(r.get("error").is_none(), "{m}: {r}");
        }
    }
    assert_eq!(c.stop(), 0);
}

#[test]
fn untitled_documents_work_in_single_file_mode() {
    let mut c = Client::initialized(None, json!({}));
    let uri = "untitled:Untitled-1";
    let text = "fn main() uses io {\n    let n = 40 + 2\n    print(\"${n}\")\n}\n";
    c.open(uri, text);
    let (ds, _) = c.diagnostics(uri);
    assert!(ds.is_empty(), "{ds:?}");
    let h = c.call("textDocument/hover", at(uri, text, "let n", 4));
    assert!(h["contents"]["value"].as_str().unwrap().contains("let n: Int"), "{h}");
    assert_eq!(status(&mut c, uri)["kind"], "file");
    assert_eq!(c.stop(), 0);
}

#[test]
fn a_new_file_in_the_package_is_picked_up() {
    let mut p = pkg();
    let _ = p.c.diagnostics(&p.main);
    let extra = "pub fn helper() -> Int {\n    7\n}\n";
    std::fs::write(p._dir.path().join("src/extra.gls"), extra).unwrap();
    let extra_uri = file_uri(p._dir.path(), "src/extra.gls");
    p.c.notify("workspace/didChangeWatchedFiles", json!({ "changes": [{ "uri": extra_uri, "type": 1 }] }));
    let main = MAIN.replace("use shapes.{Shape, Point, area}", "use shapes.{Shape, Point, area}\nuse extra.{helper}").replace("let a = area(s)", "let a = area(s) + helper().to_float()");
    p.c.change(&p.main, 2, &main);
    let def = p.c.call("textDocument/definition", at(&p.main, &main, "helper()", 0));
    assert_eq!(def["uri"], extra_uri);
    let s = status(&mut p.c, &p.main);
    assert_eq!(s["files"], 3, "{s}");
}
