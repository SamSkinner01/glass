//! Syntax diagnostics: one snapshot per foreign-syntax (and related)
//! diagnostic, showing the JSON a tool sees and the source after applying
//! the certain fixes; plus recovery tests.
//!
//! Snapshots live in `tests/snapshots/`. Regenerate them with
//! `UPDATE_SNAPSHOTS=1 cargo test --offline -p glass_syntax`.

use glass_diag::{apply_certain_fixes, render_json_value, SourceFile};
use glass_syntax::parse_file;
use std::path::Path;

/// Compares `actual` with `tests/snapshots/<name>.snap`, or writes it when
/// `UPDATE_SNAPSHOTS` is set.
fn snapshot(name: &str, actual: &str) {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/snapshots").join(format!("{name}.snap"));
    if std::env::var_os("UPDATE_SNAPSHOTS").is_some() {
        std::fs::write(&path, actual).unwrap();
        return;
    }
    let expected = std::fs::read_to_string(&path)
        .unwrap_or_else(|_| panic!("missing snapshot {}; run with UPDATE_SNAPSHOTS=1 to create it", path.display()));
    if expected != actual {
        panic!("snapshot {name} differs (run with UPDATE_SNAPSHOTS=1 to accept)\n--- expected ---\n{expected}\n--- actual ---\n{actual}");
    }
}

/// Parses `src`, checks that the first diagnostic has `code`, snapshots the
/// JSON and the fixed source, and (when `clean`) checks that applying the
/// certain fixes leaves a file without syntax errors.
fn check(name: &str, code: &str, clean: bool, src: &str) {
    let file = SourceFile::new("case.gls", src);
    let (_, diags) = parse_file(&file);
    assert!(!diags.is_empty(), "{name}: expected a diagnostic");
    assert_eq!(diags[0].code, code, "{name}: wrong code; diagnostics: {:#?}", diags);
    let json: Vec<_> = diags.iter().map(render_json_value).collect();
    let (fixed, _) = apply_certain_fixes(src, &diags);
    let mut out = String::new();
    out.push_str("--- source\n");
    out.push_str(src);
    out.push_str("--- diagnostics\n");
    out.push_str(&serde_json::to_string_pretty(&json).unwrap());
    out.push_str("\n--- after certain fixes\n");
    out.push_str(&fixed);
    snapshot(name, &out);
    if clean {
        assert!(diags.iter().any(|d| d.fixes.iter().any(|f| f.certain)), "{name}: expected a certain fix");
        let (_, after) = parse_file(&SourceFile::new("fixed.gls", fixed.clone()));
        assert!(after.is_empty(), "{name}: fixed source still has diagnostics:\n{fixed}\n{after:#?}");
    }
}

macro_rules! cases {
    ($($name:ident: $code:literal, $clean:literal, $src:expr;)*) => {
        $(
            #[test]
            fn $name() {
                check(stringify!($name), $code, $clean, $src);
            }
        )*
    };
}

cases! {
    // The foreign-syntax list in PROMPT.md §4.
    if_let: "E0008", true, r#"fn f(x: Option[Int]) -> Int {
    if let Some(v) = x {
        v
    } else {
        0
    }
}
"#;
    rust_closure: "E0008", true, r#"fn f(xs: List[Int]) -> List[Int] {
    xs.map(|x| x * 2)
}
"#;
    arrow_function: "E0008", true, r#"fn f(xs: List[Int]) -> List[Int] {
    xs.map((x) => x * 2)
}
"#;
    vec_type: "E0008", true, r#"fn f(xs: Vec<Int>) -> Int {
    xs.len()
}
"#;
    angle_generics: "E0008", true, r#"fn f(xs: List<Int>, m: Map<String, List<Int>>) -> Int {
    xs.len() + m.len()
}
"#;
    array_suffix_type: "E0008", true, r#"fn f(xs: Int[]) -> Int {
    xs.len()
}
"#;
    double_colon_path: "E0008", true, r#"fn f() -> Shape {
    Shape::Circle(radius: 1.0)
}
"#;
    let_mut: "E0008", true, r#"fn f() -> Int {
    let mut n = 0
    n += 1
    n
}
"#;
    plus_plus: "E0008", true, r#"fn f() -> Int {
    var n = 0
    n++
    n
}
"#;
    minus_minus: "E0008", true, r#"fn f() -> Int {
    var n = 10
    n--
    n
}
"#;
    ternary: "E0008", true, r#"fn max(a: Int, b: Int) -> Int {
    a > b ? a : b
}
"#;
    null_literal: "E0008", true, r#"fn f() -> Option[Int] {
    null
}
"#;
    nil_literal: "E0008", true, r#"fn f() -> Option[Int] {
    return nil
}
"#;
    tilde_operator: "E0008", true, r#"fn f(x: Int) -> Int {
    ~x
}
"#;
    leading_minus_line: "E0009", true, r#"fn f(a: Int, b: Int) -> Int {
    let total = a
        - b
    total
}
"#;
    brace_interpolation: "E0007", true, r#"fn greet(name: String) -> String {
    "hello {name}"
}
"#;
    dollar_interpolation: "E0007", true, r#"fn greet(name: String) -> String {
    "hello $name"
}
"#;
    // Further foreign syntax with certain fixes.
    while_let: "E0008", true, r#"fn f(xs: List[Int]) {
    var s = xs
    while let Some(v) = s.pop() {
        print(v)
    }
}
"#;
    angle_generic_params: "E0008", true, r#"fn first<T>(xs: List[T]) -> Option[T] {
    xs.get(0)
}
"#;
    block_comment: "E0008", true, r#"/* Adds one. */
fn inc(x: Int) -> Int {
    x + 1
}
"#;
    ref_self: "E0008", true, r#"impl Point {
    fn norm(&self) -> Float {
        self.x
    }
}
"#;
    ref_mut_self: "E0008", true, r#"impl Point {
    fn reset(&mut self) {
        self.x = 0.0
    }
}
"#;
    brace_map_literal: "E0008", true, r#"fn f() -> Map[String, Int] {
    {"a": 1, "b": 2}
}
"#;
    pub_field: "E0005", true, r#"struct Point {
    pub x: Float,
    y: Float,
}
"#;
    struct_like_variant: "E0008", true, r#"enum Shape {
    Circle { radius: Float },
}
"#;
    positional_variant_payload: "E0008", false, r#"enum Shape {
    Circle(Float),
}
"#;
    reference_type: "E0005", true, r#"fn f(s: &String) -> Int {
    s.len()
}
"#;
    colon_return_type: "E0005", true, r#"fn f(): Int {
    1
}
"#;
    use_as: "E0005", true, r#"use std.json as j
"#;
    nul_escape: "E0003", true, r#"fn f() -> String {
    "a\0b"
}
"#;
    close_brace_escape: "E0003", true, r#"fn f() -> String {
    "\{literal\}"
}
"#;
    float_trailing_dot: "E0004", true, r#"fn f() -> Float {
    1.
}
"#;
    float_leading_dot: "E0004", true, r#"fn f() -> Float {
    .5
}
"#;
    chained_comparison: "E0016", false, r#"fn f(i: Int, n: Int) -> Bool {
    0 <= i < n
}
"#;
    lambda_missing_arrow: "E0005", true, r#"fn f(xs: List[Int]) -> List[Int] {
    xs.map(fn(x) { x * 2 })
}
"#;
    brace_on_its_own_line: "E0005", true, r#"fn f(x: Int) -> Int {
    if x > 0
    {
        return x
    }
    0
}
"#;
    arm_thin_arrow: "E0005", true, r#"fn f(x: Int) -> String {
    match x {
        0 -> "zero",
        _ -> "other",
    }
}
"#;
    // Python's one-line docstring habit: read as one string, not as the rest of the file.
    one_line_triple_string: "E0015", true, r##"fn f(n: Int) -> String {
    let a = """{"n": ${n}, "name": "café"}"""
    "é" + a
}
"##;
}

/// Phase 1 acceptance (d): independent errors are all reported, without
/// cascades.
#[test]
fn three_independent_errors_are_all_reported() {
    let src = r#"fn a() -> Int {
    let x = 1 + * 2
    x
}

fn b() -> List[Int] {
    [1, 2 3]
}

struct C {
    x Int,
    y: Int,
}

fn d() -> Int {
    42
}
"#;
    let file = SourceFile::new("three.gls", src);
    let (ast, diags) = parse_file(&file);
    let lines: Vec<u32> = diags.iter().map(|d| file.position(d.span.start).line).collect();
    assert_eq!(diags.len(), 3, "expected 3 diagnostics, got {lines:?}: {diags:#?}");
    assert_eq!(lines, vec![2, 7, 11]);
    // Everything after the errors still parses.
    assert_eq!(ast.items.len(), 4);
    let mut out = String::new();
    for d in &diags {
        out.push_str(&glass_diag::render_human(d, false));
        out.push('\n');
    }
    snapshot("three_independent_errors", &out);
}

#[test]
fn three_errors_in_one_function() {
    let src = "fn f() {\n    let a = (1, 2\n    let b = 3 +\n    let c = [1, 2]]\n    print(a, b, c)\n}\n";
    let file = SourceFile::new("one.gls", src);
    let (_, diags) = parse_file(&file);
    let lines: Vec<u32> = diags.iter().map(|d| file.position(d.span.start).line).collect();
    assert_eq!(lines, vec![2, 3, 4], "{diags:#?}");
}

#[test]
fn certain_fixes_are_applied_together() {
    // Several foreign constructs in one file: applying every certain fix
    // gives a file without errors.
    let src = r#"fn f(xs: Vec<Int>) -> Int {
    let mut total = 0
    for x in xs {
        total++
    }
    let ys = xs.map(|x| x * 2)
    if let Some(y) = ys.get(0) {
        total += y
    }
    total
}
"#;
    let file = SourceFile::new("many.gls", src);
    let (_, diags) = parse_file(&file);
    assert_eq!(diags.len(), 5, "{diags:#?}");
    let (fixed, n) = apply_certain_fixes(src, &diags);
    assert_eq!(n, 5);
    let (_, after) = parse_file(&SourceFile::new("fixed.gls", fixed.clone()));
    assert!(after.is_empty(), "{fixed}\n{after:#?}");
}
