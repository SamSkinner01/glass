//! The typed-output contract for IR lowering (see the crate docs): for a
//! program without errors, every expression and pattern of every body has a
//! type without inference variables or errors, every name has a resolution,
//! every call a `CallInfo`, every lambda a `LambdaInfo`, and every
//! assignment a place.

use glass_check::{check_source, Callee, CheckOptions, Checked, ItemKind, Res, Ty};
use glass_syntax::ast::{self, Expr, ExprKind, StmtKind};
use glass_syntax::visit::{self, Visitor};
use std::path::Path;

struct Audit<'a> {
    c: &'a Checked,
    body: &'a glass_check::Body,
    problems: Vec<String>,
    file: &'a glass_diag::SourceFile,
}

impl Audit<'_> {
    fn at(&self, span: glass_diag::Span) -> String {
        let p = self.file.position(span.start);
        format!("{}:{}:{} `{}`", self.file.name, p.line, p.col, self.file.slice(span).lines().next().unwrap_or(""))
    }
}

impl Visitor for Audit<'_> {
    fn visit_expr(&mut self, e: &Expr) {
        let t = self.body.expr_ty(e.id);
        if t.has_error() || t.has_var() {
            self.problems.push(format!("{}: type {:?}", self.at(e.span), t));
        }
        match &e.kind {
            ExprKind::Name(_) | ExprKind::SelfValue => {
                if !self.body.res.contains_key(&e.id) {
                    self.problems.push(format!("{}: no resolution", self.at(e.span)));
                }
            }
            ExprKind::Call { .. } | ExprKind::MethodCall { .. } => match self.body.calls.get(&e.id) {
                None => self.problems.push(format!("{}: no CallInfo", self.at(e.span))),
                Some(ci) => {
                    if ci.type_args.iter().any(|t| t.has_var() || t.has_error()) {
                        self.problems.push(format!("{}: unresolved instantiation {:?}", self.at(e.span), ci.type_args));
                    }
                    if let Callee::Fn(id) = ci.callee {
                        let sig = self.c.program.fn_sig(id).unwrap();
                        if ci.args.len() != sig.params.len() || ci.type_args.len() != sig.generics.len() {
                            self.problems.push(format!("{}: CallInfo shape doesn't match the signature", self.at(e.span)));
                        }
                    }
                }
            },
            ExprKind::Lambda { .. } => {
                if !self.body.lambdas.contains_key(&e.id) {
                    self.problems.push(format!("{}: no LambdaInfo", self.at(e.span)));
                }
            }
            ExprKind::Field { .. } => {
                if !self.body.res.contains_key(&e.id) {
                    self.problems.push(format!("{}: field access without resolution", self.at(e.span)));
                }
            }
            _ => {}
        }
        visit::walk_expr(self, e);
    }

    fn visit_stmt(&mut self, s: &ast::Stmt) {
        if let StmtKind::Assign { target, .. } = &s.kind {
            if !self.body.places.contains_key(&target.id) {
                self.problems.push(format!("{}: assignment without a place", self.at(target.span)));
            }
        }
        visit::walk_stmt(self, s);
    }

    fn visit_pat(&mut self, p: &ast::Pat) {
        let t = self.body.pat_ty(p.id);
        if t.has_error() || t.has_var() {
            self.problems.push(format!("{}: pattern type {:?}", self.at(p.span), t));
        }
        visit::walk_pat(self, p);
    }
}

fn audit(name: &str, text: &str) -> Vec<String> {
    let c = check_source(name, text, CheckOptions::default());
    let errs: Vec<_> = c.diagnostics.iter().filter(|d| d.is_error()).map(|d| format!("{} {}", d.code, d.message)).collect();
    assert!(errs.is_empty(), "{name} has errors: {errs:#?}");
    let mut problems = Vec::new();
    for (id, body) in &c.bodies {
        let item = c.program.item(*id);
        let Some(node) = c.program.item_ast(*id) else { continue };
        let module = c.program.module(item.module);
        let mut a = Audit { c: &c, body, problems: Vec::new(), file: &module.file };
        // Only the parts a body covers: a struct's invariants, not its field defaults.
        match &node.kind {
            ast::ItemKind::Struct(s) => s.invariants.iter().for_each(|e| a.visit_expr(e)),
            ast::ItemKind::Fn(f) => {
                for e in f.requires.iter().chain(&f.ensures) {
                    a.visit_expr(e);
                }
                if let Some(b) = &f.body {
                    a.visit_block(b);
                }
            }
            _ => a.visit_item(node),
        }
        for b in &body.bindings {
            if b.ty.has_var() || b.ty.has_error() {
                a.problems.push(format!("binding `{}` has type {:?}", b.name, b.ty));
            }
        }
        for l in body.lambdas.values() {
            if Ty::Fn(Box::new(l.ty.clone())).has_var() {
                a.problems.push("lambda type has a variable".into());
            }
        }
        for r in body.res.values() {
            if let Res::Fn { type_args, .. } | Res::Variant { type_args, .. } = r {
                if type_args.iter().any(|t| t.has_var()) {
                    a.problems.push("resolution with an unresolved instantiation".into());
                }
            }
        }
        problems.extend(a.problems);
    }
    // Every function with a body has one.
    for item in &c.program.items[c.program.std_items..] {
        if let ItemKind::Fn(f) = &item.kind {
            if f.has_body && !c.bodies.contains_key(&item.id) {
                problems.push(format!("no body for {}", item.qualified));
            }
        }
    }
    problems
}

#[test]
fn examples_have_complete_typed_output() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples");
    let mut all = Vec::new();
    let mut entries: Vec<_> = std::fs::read_dir(&dir).unwrap().flatten().map(|e| e.path()).collect();
    entries.sort();
    for p in entries {
        if p.extension().is_none_or(|x| x != "gls") {
            continue;
        }
        let text = std::fs::read_to_string(&p).unwrap();
        all.extend(audit(&p.file_name().unwrap().to_string_lossy(), &text));
    }
    assert!(all.is_empty(), "typed output is incomplete:\n{}", all.join("\n"));
}

const FEATURES: &str = r#"use std.json
use std.sync.{Atom}

/// A point.
pub struct Point {
    x: Float,
    y: Float = 0.0,
}

impl Point {
    /// Moves it.
    pub fn shift(var self, by: Float)
        ensures self.x == old(self.x) + by
    {
        self.x += by
    }

    /// Builds one.
    pub fn new(x: Float) -> Self {
        Self { x, y: 0.0 }
    }
}

/// A stack.
pub struct Stack[T] {
    items: List[T],
}

impl Stack[T] {
    /// Pushes.
    pub fn push(var self, x: T) {
        self.items.push(x)
    }
}

/// Settings.
pub struct Config {
    retries: Int = 3,
}

fn biggest[T: Ord](xs: List[T]) -> Option[T] {
    var best: Option[T] = None
    for x in xs {
        best = match best {
            None => Some(x),
            Some(b) => if x > b { Some(x) } else { Some(b) },
        }
    }
    best
}

fn parse_all(lines: List[String]) -> Result[List[Int], String] {
    var out: List[Int] = []
    for line in lines {
        out.push(line.trim().parse_int().ok_or("bad: ${line}")?)
    }
    Ok(out)
}

fn twice(f: fn(Int) -> Int) -> fn(Int) -> Int {
    fn(x) => f(f(x))
}

fn counts(words: List[String]) -> Map[String, Int] {
    var m: Map[String, Int] = [:]
    for w in words {
        m[w] = m.get(w).unwrap_or(0) + 1
    }
    m
}

fn parallel(xs: List[Int]) -> List[Int] {
    scope {
        let tasks = xs.map(fn(x) => spawn x * 2)
        tasks.map(fn(t) => t.join())
    }
}

fn shared(xs: List[Int]) -> Int uses state {
    let total = Atom.new(0)
    for x in xs {
        total.update(fn(n) => n + x)
    }
    total.get()
}

fn decode(text: String) -> Result[Config, json.JsonError] {
    json.decode(text)
}

fn main() uses io, state {
    var p = Point.new(1.0)
    p.shift(by: 2.0)
    var s = Stack { items: [1] }
    s.push(2)
    var pair = (1, 2)
    pair.0 = 3
    print("${p.x} ${s.items} ${pair}")
    print(biggest([3, 1]))
    print(parse_all(["1"]))
    print(twice(fn(x) => x + 1)(1))
    print(counts(["a"]))
    print(parallel([1]))
    print(shared([1]))
    print(decode("{}"))
}

test "biggest" for x: Int in 0..10 {
    assert(biggest([x]) == Some(x))
}
"#;

#[test]
fn feature_program_has_complete_typed_output() {
    let problems = audit("features.gls", FEATURES);
    assert!(problems.is_empty(), "typed output is incomplete:\n{}", problems.join("\n"));
}

/// Release builds must check a 10,000-line file in under 0.5 s (§9.2).
#[test]
fn ten_thousand_lines_timing() {
    let mut src = String::new();
    let mut i = 0;
    while src.lines().count() < 10_000 {
        src.push_str(&format!(
            r#"/// A record.
pub struct Rec{i} {{
    id: Int,
    name: String,
    tags: List[String] = [],
}}

/// Kinds.
pub enum Kind{i} {{
    A(n: Int),
    B(s: String),
    C,
}}

/// Scores a record.
pub fn score{i}(r: Rec{i}, k: Kind{i}) -> Int {{
    let base = match k {{
        Kind{i}.A(n) => n * 2,
        Kind{i}.B(s) => s.len(),
        Kind{i}.C => 0,
    }}
    var total = base
    for t in r.tags {{
        if t.starts_with("x") {{
            total += t.len()
        }}
    }}
    let words = r.name.split_whitespace().map(fn(w) => w.to_upper()).filter(fn(w) => w.len() > 2)
    total + words.len() + r.id
}}

/// Parses.
pub fn parse{i}(lines: List[String]) -> Result[List[Int], String] {{
    var out: List[Int] = []
    for line in lines {{
        let n = line.trim().parse_int().ok_or("bad line: ${{line}}")?
        out.push(n)
    }}
    Ok(out)
}}

/// Prints.
pub fn report{i}(r: Rec{i}) uses io {{
    let m = ["a": 1, "b": 2]
    let total = m.entries().fold(0, fn(acc, e) => acc + e.value)
    print("${{r.name}}: ${{score{i}(r: r, k: Kind{i}.A(n: total))}}")
}}

"#
        ));
        i += 1;
    }
    let start = std::time::Instant::now();
    let c = check_source("big.gls", &src, CheckOptions::default());
    let elapsed = start.elapsed();
    assert!(c.diagnostics.is_empty(), "{:#?}", c.diagnostics.iter().take(3).collect::<Vec<_>>());
    eprintln!("checked {} lines in {:?}", src.lines().count(), elapsed);
    let limit = if cfg!(debug_assertions) { 10.0 } else { 0.5 };
    assert!(elapsed.as_secs_f64() < limit, "checking 10,000 lines took {elapsed:?}");
}

/// A `panic(...)` arm in a match whose value is discarded still gets a concrete type
/// (found by `examples/repos.gls`).
#[test]
fn discarded_match_with_panic_arm_is_typed() {
    let src = "fn f(x: Option[Int]) uses io {\n    match x {\n        Some(_) => {},\n        other => panic(\"got ${other}\"),\n    }\n}\n\nfn g(x: Option[Int]) uses io {\n    match x {\n        Some(_) => print(\"a\"),\n        None => panic(\"none\"),\n    }\n}\n\nfn h(x: Option[Int]) {\n    match x {\n        Some(_) => {},\n        None => panic(\"none\"),\n    }\n}\n\nfn k(x: Bool) {\n    if x {\n        panic(\"x\")\n    }\n}\n";
    let problems = audit("arms.gls", src);
    assert!(problems.is_empty(), "typed output is incomplete:\n{}", problems.join("\n"));
}
