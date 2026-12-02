//! Phase 2 acceptance: one snapshot per error and warning code the checker
//! emits (bad program → JSON diagnostics → human-readable output, which
//! also shows secondary labels → source after certain fixes), and
//! for programs marked `clean`, applying the certain fixes repeatedly
//! leaves a program without errors.
//!
//! Snapshots live in `tests/snapshots/`. Regenerate them with
//! `UPDATE_SNAPSHOTS=1 cargo test --offline -p glass_check`.

use glass_check::{check_modules, check_source, CheckOptions, EffectSet, SourceModule, UseResolution};
use glass_diag::{apply_certain_fixes, render_human, render_json_value, Diagnostic, Severity, SourceFile};
use std::path::Path;
use std::sync::Arc;

fn snapshot(name: &str, actual: &str) {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/snapshots").join(format!("{name}.snap"));
    if std::env::var_os("UPDATE_SNAPSHOTS").is_some() {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, actual).unwrap();
        return;
    }
    let expected = std::fs::read_to_string(&path)
        .unwrap_or_else(|_| panic!("missing snapshot {}; run with UPDATE_SNAPSHOTS=1 to create it", path.display()));
    if expected != actual {
        panic!("snapshot {name} differs (run with UPDATE_SNAPSHOTS=1 to accept)\n--- expected ---\n{expected}\n--- actual ---\n{actual}");
    }
}

fn errors(diags: &[Diagnostic]) -> Vec<String> {
    diags.iter().filter(|d| d.severity == Severity::Error).map(|d| format!("{}: {}", d.code, d.message)).collect()
}

/// Applies certain fixes and re-checks until nothing changes (at most 10 rounds).
fn fix_to_fixpoint(src: &str, opts: CheckOptions) -> (String, Vec<Diagnostic>) {
    let mut text = src.to_string();
    for _ in 0..10 {
        let c = check_source("case.gls", &text, opts);
        let (next, n) = apply_certain_fixes(&text, &c.diagnostics);
        if n == 0 || next == text {
            return (text, c.diagnostics);
        }
        text = next;
    }
    let c = check_source("case.gls", &text, opts);
    (text, c.diagnostics)
}

/// The JSON diagnostics, then the human-readable rendering.
fn render_diags(diags: &[Diagnostic]) -> String {
    let json: Vec<_> = diags.iter().map(render_json_value).collect();
    let human: Vec<String> = diags.iter().map(|d| render_human(d, false)).collect();
    format!("--- diagnostics\n{}\n--- human\n{}", serde_json::to_string_pretty(&json).unwrap(), human.join("\n"))
}

fn render(src: &str, diags: &[Diagnostic], fixed: &str) -> String {
    let mut out = String::new();
    out.push_str("--- source\n");
    out.push_str(src);
    out.push_str(&render_diags(diags));
    out.push_str("--- after certain fixes\n");
    out.push_str(fixed);
    out
}

fn check_opts(name: &str, code: &str, clean: bool, src: &str, opts: CheckOptions) {
    let c = check_source("case.gls", src, opts);
    assert!(
        c.diagnostics.iter().any(|d| d.code == code),
        "{name}: expected {code}; got:\n{}",
        c.diagnostics.iter().map(|d| format!("{} {}", d.code, d.message)).collect::<Vec<_>>().join("\n")
    );
    let (fixed, after) = fix_to_fixpoint(src, opts);
    snapshot(name, &render(src, &c.diagnostics, &fixed));
    if clean {
        assert!(c.diagnostics.iter().any(|d| d.code == code && d.fixes.iter().any(|f| f.certain)), "{name}: expected a certain fix for {code}");
        let errs = errors(&after);
        assert!(errs.is_empty(), "{name}: still has errors after certain fixes:\n{fixed}\n{}", errs.join("\n"));
    }
}

fn check(name: &str, code: &str, clean: bool, src: &str) {
    check_opts(name, code, clean, src, CheckOptions::default());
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
    // ---- names, modules, items ----
    e0014_assign_to_constant: "E0014", false, r#"const LIMIT: Int = 3

fn reset() {
    LIMIT = 4
}
"#;
    e0101_unknown_name: "E0101", false, r#"fn total(count: Int) -> Int {
    cout + 1
}
"#;
    e0101_foreign_function: "E0101", true, r#"fn greet(name: String) {
    println("hello ${name}")
}
"#;
    e0101_variant_without_enum: "E0101", true, r#"enum Light {
    Red,
    Green,
}

fn start() -> Light {
    Red
}
"#;
    e0102_unknown_field: "E0102", false, r#"struct User {
    name: String,
    email: String,
}

fn contact(u: User) -> String {
    u.mail
}
"#;
    e0103_unknown_method: "E0103", true, r#"fn count(xs: List[Int]) -> Int {
    xs.length()
}
"#;
    e0103_to_string: "E0103", true, r#"fn label(n: Int) -> String {
    n.to_string()
}
"#;
    e0103_sort_in_place: "E0103", true, r#"fn ranked(scores: List[Int]) -> List[Int] {
    var xs = scores
    xs.sort()
    xs
}
"#;
    e0104_unknown_module: "E0104", true, r#"use std.jsn

fn main() {}
"#;
    e0105_duplicate_definition: "E0105", false, r#"fn area() -> Int {
    1
}

fn area() -> Int {
    2
}
"#;
    e0106_unknown_type: "E0106", true, r#"fn double(x: i32) -> Int {
    x * 2
}
"#;
    e0107_unknown_variant: "E0107", false, r#"enum Shape {
    Circle(radius: Float),
    Empty,
}

fn none() -> Shape {
    Shape.Nothing
}
"#;
    e0111_type_arguments: "E0111", false, r#"fn first(xs: List[Int, String]) -> Int {
    0
}
"#;
    e0112_duplicate_field: "E0112", false, r#"struct Point {
    x: Int,
    x: Int,
}
"#;
    e0113_missing_field: "E0113", false, r#"struct Point {
    x: Int,
    y: Int,
}

fn origin() -> Point {
    Point { x: 0 }
}
"#;
    e0114_self_outside_impl: "E0114", false, r#"fn make() -> Self {
    todo()
}
"#;
    e0115_unused_import: "E0115", true, r#"use std.json
use std.math

fn circle(r: Float) -> Float {
    math.PI * r * r
}
"#;
    e0116_naming_case: "E0116", true, r#"fn sumAll(xs: List[Int]) -> Int {
    var runningTotal = 0
    for x in xs {
        runningTotal += x
    }
    runningTotal
}

fn report(xs: List[Int]) -> Int {
    sumAll(xs)
}
"#;
    e0116_parameter_case: "E0116", true, r#"fn resize(imageWidth: Int, scale: Int = 2) -> Int {
    imageWidth * scale
}

fn thumb() -> Int {
    resize(imageWidth: 64)
}
"#;
    e0117_default_not_literal: "E0117", false, r#"fn wait(ms: Int = 60 * 1000) -> Int {
    ms
}
"#;
    e0118_invalid_main: "E0118", false, r#"fn main(count: Int) {}
"#;
    e0119_impl_builtin: "E0119", false, r#"impl Int {
    fn double(self) -> Int {
        self * 2
    }
}
"#;

    // ---- calls ----
    e0201_too_many_arguments: "E0201", false, r#"fn square(x: Int) -> Int {
    x * x
}

fn nine() -> Int {
    square(3, 4)
}
"#;
    e0202_unknown_argument_name: "E0202", false, r#"fn resize(width: Int, height: Int) -> Int {
    width * height
}

fn area() -> Int {
    resize(width: 3, heigth: 4)
}
"#;
    e0203_argument_twice: "E0203", false, r#"fn scale(x: Int, factor: Int = 2) -> Int {
    x * factor
}

fn six() -> Int {
    scale(x: 3, x: 4)
}
"#;
    e0205_not_callable: "E0205", false, r#"fn apply() -> Int {
    let n = 3
    n(4)
}
"#;
    e0206_missing_argument: "E0206", false, r#"fn greet(name: String, greeting: String) -> String {
    "${greeting}, ${name}"
}

fn hello() -> String {
    greet(name: "Ada")
}
"#;
    e0207_named_arguments: "E0207", true, r#"fn resize(width: Int, height: Int) -> Int {
    width * height
}

fn area() -> Int {
    resize(640, 480)
}
"#;
    e0207_type_parameter: "E0207", true, r#"fn pair[T](first: T, count: Int) -> (T, Int) {
    (first, count)
}

fn make() -> (Int, Int) {
    pair(1, 2)
}
"#;
    e0208_type_arguments_at_call: "E0208", true, r#"fn first[T](xs: List[T]) -> Option[T] {
    xs.get(0)
}

fn head() -> Option[Int] {
    first[Int]([1, 2])
}
"#;
    e0209_constructor_as_function: "E0209", true, r#"fn wrap(xs: List[Int]) -> List[Option[Int]] {
    xs.map(Some)
}
"#;

    // ---- types ----
    e0301_type_mismatch: "E0301", false, r#"fn parse() -> Int {
    let n: Int = "3"
    n
}
"#;
    e0301_int_for_float: "E0301", true, r#"fn half(x: Float) -> Float {
    let two: Float = 2
    x / two
}
"#;
    e0302_cannot_infer: "E0302", false, r#"fn empty() -> Int {
    let xs = []
    0
}
"#;
    e0303_missing_trait: "E0303", false, r#"fn index(xs: List[Float]) -> Map[Float, Int] {
    [:]
}
"#;
    e0303_unbounded_generic: "E0303", false, r#"fn show[T](x: T) -> String {
    "${x}"
}
"#;
    e0304_question_mark: "E0304", false, r#"fn parse(s: String) -> Int {
    s.parse_int()?
}
"#;
    e0304_error_types_differ: "E0304", false, r#"enum AppError {
    Bad,
}

fn load(s: String) -> Result[Int, AppError] {
    let n = parse(s)?
    Ok(n)
}

fn parse(s: String) -> Result[Int, String] {
    s.parse_int().ok_or("not a number")
}
"#;
    e0305_mixed_arithmetic: "E0305", true, r#"fn total(price: Float) -> Float {
    price * 2
}
"#;
    e0305_string_plus_int: "E0305", false, r#"fn label(n: Int) -> String {
    "count: " + n
}
"#;
    e0306_non_bool_condition: "E0306", false, r#"fn first(xs: List[Int]) -> Int {
    if xs {
        xs[0]
    } else {
        0
    }
}
"#;
    e0308_if_without_else: "E0308", false, r#"fn sign(x: Int) -> Int {
    let s: Int = if x > 0 { 1 }
    s
}
"#;
    e0309_literal_out_of_range: "E0309", false, r#"fn big() -> Int {
    99999999999999999999
}
"#;
    e0310_return_type_mismatch: "E0310", false, r#"fn name() -> Int {
    "Ada"
}
"#;
    e0311_iterate_map: "E0311", true, r#"fn total(counts: Map[String, Int]) -> Int {
    var sum = 0
    for e in counts {
        sum += e.value
    }
    sum
}
"#;

    // ---- patterns ----
    e0401_unreachable_arm: "E0401", false, r#"fn describe(n: Int) -> String {
    match n {
        _ => "many",
        1 => "one",
    }
}
"#;
    e0402_pattern_type: "E0402", false, r#"fn describe(n: Int) -> String {
    match n {
        "one" => "one",
        _ => "many",
    }
}
"#;
    e0403_refutable_let: "E0403", false, r#"fn first(xs: List[Int]) -> Int {
    let Some(x) = xs.get(0)
    x
}
"#;
    e0404_missing_parentheses: "E0404", true, r#"enum Shape {
    Circle(radius: Float),
    Empty,
}

fn round(s: Shape) -> Bool {
    match s {
        Shape.Circle => true,
        Shape.Empty => false,
    }
}
"#;
    e0013_named_argument_shorthand: "E0013", true, r#"fn bar(width: Int, height: Int) -> Int {
    width * height
}

fn area(width: Int, height: Int) -> Int {
    bar(width:, height:)
}
"#;
    e0404_rest_in_builtin_variant: "E0404", true, r#"fn value(r: Result[Int, String]) -> Int {
    match r {
        Ok(n) => n,
        Err(..) => 0,
    }
}
"#;
    e0405_positional_payload: "E0405", true, r#"enum Shape {
    Rect(width: Float, height: Float),
    Empty,
}

fn area(s: Shape) -> Float {
    match s {
        Shape.Rect(w, h) => w * h,
        Shape.Empty => 0.0,
    }
}
"#;
    e0406_or_pattern_bindings: "E0406", false, r#"enum Event {
    Click(x: Int),
    Key(code: Int),
}

fn value(e: Event) -> Int {
    match e {
        Event.Click(x) | Event.Key(code) => x,
    }
}
"#;
    e0410_non_exhaustive: "E0410", true, r#"enum Shape {
    Circle(radius: Float),
    Rect(width: Float, height: Float),
    Empty,
}

fn area(s: Shape) -> Float {
    match s {
        Shape.Circle(radius) => 3.14 * radius * radius,
    }
}
"#;

    // ---- mutation, places, unused ----
    e0501_assign_to_let: "E0501", true, r#"fn count(xs: List[Int]) -> Int {
    let n = 0
    for x in xs {
        n += x
    }
    n
}
"#;
    e0502_mutating_temporary: "E0502", false, r#"fn numbers() -> List[Int] {
    [1, 2]
}

fn grow() {
    numbers().push(3)
}
"#;
    e0503_unused_value: "E0503", false, r#"fn sort(xs: List[Int]) -> List[Int] {
    xs.sorted()
    xs
}
"#;
    e0504_unused_variable: "E0504", true, r#"fn area(w: Int, h: Int) -> Int {
    let unused = w + 1
    w * h
}
"#;
    e0505_var_never_mutated: "E0505", true, r#"fn double(x: Int) -> Int {
    var y = x * 2
    y
}
"#;
    e0506_mutation_in_lambda: "E0506", false, r#"fn total(xs: List[Int]) -> Int {
    var sum = 0
    let _ = xs.map(fn(x) => {
        sum += x
        x
    })
    sum
}
"#;
    e0507_break_outside_loop: "E0507", false, r#"fn stop() {
    break
}
"#;

    // ---- effects ----
    e0601_undeclared_effect: "E0601", true, r#"fn greet(name: String) {
    print("hello ${name}")
}
"#;
    e0601_effects_in_source_order: "E0601", true, r#"use std.fs

fn show_file(path: String) -> Result[(), fs.FsError] {
    let text = fs.read_text(path)?
    print(text)
    Ok(())
}

fn show_twice(path: String) -> Result[(), fs.FsError] uses io {
    print("twice:")
    show_file(path)?
    show_file(path)
}
"#;
    e0601_propagates_to_callers: "E0601", true, r#"use std.fs

fn read(path: String) -> String {
    fs.read_text(path).unwrap_or("")
}

fn count(path: String) -> Int {
    read(path).len()
}

fn report(path: String) -> String uses io {
    "${count(path)}"
}
"#;
    e0602_unknown_effect: "E0602", true, r#"fn fetch() uses network {}
"#;
    e0603_effectful_update: "E0603", false, r#"use std.sync

fn bump(counter: sync.Atom[Int]) uses state, io {
    counter.update(fn(n) => {
        print("bump")
        n + 1
    })
}
"#;
    e0606_stored_function_effects: "E0606", false, r#"struct Handler {
    on_event: fn(Int) -> (),
}

fn make() -> Handler {
    Handler { on_event: fn(n) => print("${n}") }
}
"#;

    // ---- contracts, tests ----
    e0701_contract_not_bool: "E0701", false, r#"fn withdraw(balance: Int, amount: Int) -> Int
    requires amount
{
    balance - amount
}
"#;
    e0702_result_outside_ensures: "E0702", false, r#"fn double(x: Int) -> Int
    requires result > 0
{
    x * 2
}
"#;
    e0703_old_outside_ensures: "E0703", false, r#"fn double(x: Int) -> Int
    requires old(x) > 0
{
    x * 2
}
"#;
    e0704_effectful_contract: "E0704", false, r#"use std.time

fn stamp(x: Int) -> Int
    requires time.unix_ms() > 0
{
    x
}
"#;
    e0705_input_not_generatable: "E0705", false, r#"test "functions can't be generated" for f: fn(Int) -> Int {
    assert(f(1) == f(1))
}
"#;
    e0706_range_on_string: "E0706", false, r#"test "ranges bound numbers" for s: String in 1..3 {
    assert(s.len() >= 0)
}
"#;

    // ---- concurrency ----
    e0801_spawn_outside_scope: "E0801", false, r#"fn work() -> Int {
    1
}

fn start() -> Int {
    let t = spawn work()
    t.join()
}
"#;
    e0802_task_escapes: "E0802", false, r#"fn work() -> Int {
    1
}

fn start() -> Int {
    let t = scope {
        spawn work()
    }
    t.join()
}
"#;
    e0803_task_in_signature: "E0803", false, r#"fn wait(t: Task[Int]) -> Int {
    t.join()
}
"#;

    // ---- warnings ----
    w0101_hole: "W0101", false, r#"fn area(w: Int, h: Int) -> Int {
    todo()
}
"#;
    w0102_dbg: "W0102", false, r#"fn score(word: String) -> Int {
    dbg(word.len()) * 10
}
"#;
    w0103_wildcard_on_local_enum: "W0103", false, r#"enum Light {
    Red,
    Yellow,
    Green,
}

fn go(l: Light) -> Bool {
    match l {
        Light.Green => true,
        _ => false,
    }
}
"#;
    w0104_missing_doc: "W0104", false, r#"pub fn area(w: Int, h: Int) -> Int {
    w * h
}
"#;
}

#[test]
fn e0605_dbg_strict() {
    check_opts("e0605_dbg_strict", "E0605", false, "fn score(word: String) -> Int {\n    dbg(word.len()) * 10\n}\n", CheckOptions { strict: true, release: false });
}

// ---------------------------------------------------------------------------
// Match arms that assign (ADR-219), and no cascades after a syntax error
// ---------------------------------------------------------------------------

fn codes(src: &str) -> Vec<&'static str> {
    check_source("case.gls", src, CheckOptions::default()).diagnostics.iter().map(|d| d.code).collect()
}

/// An arm's body may be an assignment; the arm's value is `()`.
#[test]
fn ok_assignment_arms() {
    let src = r#"struct Opts {
    ignore_case: Bool,
    count: Int,
}

fn parse_args(args: List[String]) -> (Opts, List[String], Int) {
    var opts = Opts { ignore_case: false, count: 0 }
    var patterns: List[String] = []
    var seen: Map[String, Bool] = [:]
    var i = 0
    while i < args.len() {
        match args[i] {
            "--ignore-case" => opts.ignore_case = true,
            "--count" => opts.count += 1,
            "--" => i = args.len(),
            a if a.starts_with("-") => seen[a] = true,
            _ => patterns.push(args[i]),
        }
        i += 1
    }
    (opts, patterns, seen.len())
}
"#;
    let c = check_source("case.gls", src, CheckOptions::default());
    assert!(c.diagnostics.is_empty(), "{:#?}", c.diagnostics);
    snapshot("ok_assignment_arms", &render(src, &c.diagnostics, src));
}

/// The place rules apply to an arm's assignment as to a statement, and the
/// arm's value is `()`.
#[test]
fn assignment_arms_follow_the_place_rules() {
    let arm = |decl: &str, body: &str| format!("fn f(x: Int, n: Int) -> Int {{\n    {decl}\n    match x {{\n        0 => {body},\n        _ => {{}},\n    }}\n    t\n}}\n");
    assert_eq!(codes(&arm("let t = 0", "t = 1")), vec!["E0501"]);
    assert_eq!(codes(&arm("var t = 0", "n += 1")), vec!["E0505", "E0501"]);
    assert_eq!(codes(&arm("var t = 0", "t = \"one\"")), vec!["E0301"]);
    assert_eq!(codes(&arm("var t = 0", "t -= n")), Vec::<&str>::new());
    let lambda = "fn f(xs: List[Int]) -> Int {\n    var t = 0\n    let _ = xs.map(fn(x) => match x {\n        0 => t += 1,\n        _ => {},\n    })\n    t\n}\n";
    assert_eq!(codes(lambda), vec!["E0506"]);
    // In value position the arm is `()`.
    let src = "fn f(x: Int) -> Int {\n    var t = 0\n    let r = match x {\n        0 => 1,\n        _ => t = 2,\n    }\n    r + t\n}\n";
    let c = check_source("case.gls", src, CheckOptions::default());
    let msgs: Vec<String> = c.diagnostics.iter().map(|d| format!("{}: {}", d.code, d.message)).collect();
    assert_eq!(msgs, vec!["E0301: expected `Int` because the first arm (line 4) has that type, found `()`: an assignment has no value"]);
    assert_eq!(&src[c.diagnostics[0].span.start as usize..c.diagnostics[0].span.end as usize], "t = 2");
}

/// A function with a syntax error gets no unused-value or unused-binding
/// lints (E0503, E0504, E0505): recovery may have dropped the code that
/// used them. Here each arm used to add E0503 and each `var` E0505.
#[test]
fn e0005_no_cascade_in_arms() {
    let src = r#"fn parse_flags(args: List[String]) -> (Bool, Bool) {
    var ignore_case = false
    var count = false
    for a in args {
        match a {
            "--ignore-case" => ignore_case := true,
            "--count" => count := true,
            _ => {},
        }
    }
    (ignore_case, count)
}
"#;
    check("e0005_no_cascade_in_arms", "E0005", false, src);
    assert_eq!(codes(src), vec!["E0005", "E0005"]);
}

/// Only the function with the syntax error is spared: `shipping` still
/// gets its E0504.
#[test]
fn e0005_no_cascade_unused_binding() {
    let src = r#"fn invoice_total(prices: List[Int], counts: List[Int]) -> Int {
    var total = 0
    var i = 0
    while i < prices.len() {
        let count = counts[i]
        total += prices[i] count
        i += 1
    }
    total
}

fn shipping(weight: Int) -> Int {
    let unused = weight * 2
    weight + 5
}
"#;
    check("e0005_no_cascade_unused_binding", "E0005", false, src);
    assert_eq!(codes(src), vec!["E0005", "E0504"]);
}

/// Regression: a name used only as a map key in an assignment target is
/// used (`index_expr` reads the index even inside a target).
#[test]
fn map_key_in_assignment_target_is_used() {
    let src = "fn zeros(dates: List[String]) -> Map[String, Int] {\n    var by_date: Map[String, Int] = [:]\n    for d in dates {\n        by_date[d] = 0\n    }\n    by_date\n}\n";
    assert_eq!(codes(src), Vec::<&str>::new());
}

// ---------------------------------------------------------------------------
// Several modules
// ---------------------------------------------------------------------------

/// Checks modules `(name, package, text)`; `use` paths name modules directly.
fn check_multi(mods: &[(&str, usize, &str)], limits: &[Option<EffectSet>]) -> Vec<Diagnostic> {
    let sources: Vec<SourceModule> = mods
        .iter()
        .map(|(name, pkg, text)| {
            let file = SourceFile::new(format!("{name}.gls"), *text);
            let (ast, _) = glass_syntax::parse_file(&file);
            SourceModule { name: name.to_string(), package: *pkg, file, ast: Arc::new(ast), report: *pkg == 0 }
        })
        .collect();
    let names: Vec<String> = mods.iter().map(|m| m.0.to_string()).collect();
    let resolve = |_: usize, path: &[String]| -> UseResolution {
        if path[0] == "std" {
            return UseResolution::Std;
        }
        match names.iter().position(|n| *n == path.join(".")) {
            Some(i) => UseResolution::Module(i),
            None => UseResolution::NotFound("no such module".into()),
        }
    };
    let editable: Vec<bool> = (0..limits.len()).map(|p| p == 0).collect();
    check_modules(sources, &resolve, limits, &editable, CheckOptions::default()).diagnostics
}

fn render_multi(mods: &[(&str, usize, &str)], diags: &[Diagnostic]) -> String {
    let mut out = String::new();
    for (name, _, text) in mods {
        out.push_str(&format!("--- {name}.gls\n{text}"));
    }
    out.push_str(&render_diags(diags));
    out
}

#[test]
fn e0108_private_item() {
    let mods = [
        ("main", 0, "use geometry.{area}\n\nfn main() uses io {\n    print(area(2))\n}\n"),
        ("geometry", 0, "/// Area of a square.\nfn area(side: Int) -> Int {\n    side * side\n}\n"),
    ];
    let d = check_multi(&mods, &[None]);
    assert!(d.iter().any(|d| d.code == "E0108"), "{d:#?}");
    snapshot("e0108_private_item", &render_multi(&mods, &d));
}

#[test]
fn e0109_import_cycle() {
    let mods = [
        ("a", 0, "use b\n\n/// One.\npub fn one() -> Int {\n    b.two() - 1\n}\n"),
        ("b", 0, "use a\n\n/// Two.\npub fn two() -> Int {\n    a.one() + 1\n}\n"),
    ];
    let d = check_multi(&mods, &[None]);
    assert!(d.iter().any(|d| d.code == "E0109"), "{d:#?}");
    snapshot("e0109_import_cycle", &render_multi(&mods, &d));
}

#[test]
fn e0119_impl_in_other_module() {
    let mods = [
        ("shapes", 0, "use point.{Point}\n\nimpl Point {\n    fn norm(self) -> Int {\n        self.x\n    }\n}\n"),
        ("point", 0, "/// A point.\npub struct Point {\n    x: Int,\n}\n"),
    ];
    let d = check_multi(&mods, &[None]);
    assert!(d.iter().any(|d| d.code == "E0119"), "{d:#?}");
    snapshot("e0119_impl_in_other_module", &render_multi(&mods, &d));
}

#[test]
fn e0604_dependency_limit() {
    // Package 1 (`textkit`) is limited to no effects, but its function
    // would need `io` once its missing `uses` is added.
    let mods = [
        ("main", 0, "use textkit.wrap\n\nfn main() uses io {\n    print(wrap.shout(\"hi\"))\n}\n"),
        ("textkit.wrap", 1, "/// Shouts.\npub fn shout(s: String) -> String {\n    print(s)\n    s.to_upper()\n}\n"),
    ];
    let d = check_multi(&mods, &[None, Some(EffectSet::EMPTY)]);
    assert!(d.iter().any(|d| d.code == "E0604"), "{d:#?}");
    snapshot("e0604_dependency_limit", &render_multi(&mods, &d));
}

// ---------------------------------------------------------------------------
// Programs that must check clean
// ---------------------------------------------------------------------------

#[test]
fn examples_check_clean() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples");
    let mut n = 0;
    for e in std::fs::read_dir(&dir).unwrap() {
        let p = e.unwrap().path();
        if p.extension().is_none_or(|x| x != "gls") {
            continue;
        }
        let text = std::fs::read_to_string(&p).unwrap();
        let c = check_source(&p.display().to_string(), &text, CheckOptions::default());
        let shown: Vec<String> = c.diagnostics.iter().map(|d| glass_diag::render_human(d, false)).collect();
        assert!(c.diagnostics.is_empty(), "{} has diagnostics:\n{}", p.display(), shown.join("\n"));
        n += 1;
    }
    assert!(n >= 5);
}

/// The two programs of PROMPT.md §3 are `examples/word_count.gls` and
/// `examples/repos.gls`; this checks they still match the prompt.
#[test]
fn prompt_examples_check_clean() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let prompt = std::fs::read_to_string(root.join("PROMPT.md")).unwrap();
    let start = prompt.find("## 3. A taste of Glass").unwrap();
    let end = prompt[start..].find("## 4.").map(|e| start + e).unwrap();
    let blocks = glass_syntax::doc_blocks::extract(&prompt[start..end]);
    let programs: Vec<_> = blocks.iter().filter(|b| b.tag == "glass").collect();
    assert_eq!(programs.len(), 2, "expected two programs in §3");
    for b in programs {
        let c = check_source("prompt.gls", &b.code, CheckOptions::default());
        let shown: Vec<String> = c.diagnostics.iter().map(|d| glass_diag::render_human(d, false)).collect();
        assert!(c.diagnostics.is_empty(), "PROMPT.md §3 example has diagnostics:\n{}\n{}", b.code, shown.join("\n"));
    }
}

/// `assert x == y` and `print x` (Python's statement forms) get one E0005
/// each, with a certain fix that adds the parentheses and leaves no errors.
#[test]
fn e0005_call_without_parens() {
    let src = r#"fn double(x: Int) -> Int {
    x * 2
}

test "doubles" {
    assert double(2) == 4
    print "checked"
}
"#;
    check("e0005_call_without_parens", "E0005", true, src);
    assert_eq!(codes(src), vec!["E0005", "E0005"]);
}

#[test]
fn e0110_missing_parameter_type() {
    let src = r#"/// Adds two numbers.
pub fn add(a, b: Int) -> Int {
    a + b
}
"#;
    check("e0110_missing_parameter_type", "E0110", false, src);
}

#[test]
fn e0001_unexpected_character() {
    check("e0001_unexpected_character", "E0001", false, "fn f() -> Int {\n    1 @ 2\n}\n");
}

#[test]
fn e0002_unterminated_string() {
    check("e0002_unterminated_string", "E0002", false, "fn f() -> String {\n    \"abc\n}\n");
}

#[test]
fn e0010_char_literal_with_two_characters() {
    check("e0010_char_literal_with_two_characters", "E0010", false, "fn f() -> String {\n    'ab'\n}\n");
}

/// A name used only in a mistaken interpolation isn't "unused": E0007's fix makes it a
/// use, and an E0504 `_name` rename would conflict with it.
#[test]
fn e0007_name_counts_as_used() {
    let src = "fn main() uses io {\n    let name = \"Ada\"\n    print(\"hello {name}\")\n}\n";
    check("e0007_name_counts_as_used", "E0007", true, src);
    assert_eq!(codes(src), vec!["E0007"]);
}

/// ADR-200: a struct literal in a condition head gets one diagnostic and the parentheses
/// as a certain fix, whether the body is on one line or several.
#[test]
fn e0005_struct_literal_in_condition_head() {
    let src = "struct P {\n    x: Int,\n    y: Int,\n}\n\nfn f(p: P) -> Int {\n    if p == P { x: 1, y: 2 } {\n        1\n    } else {\n        0\n    }\n}\n\nfn g(p: P) -> Bool {\n    match p == P { x: 0, y: 0 } {\n        true => true,\n        false => false,\n    }\n}\n";
    check("e0005_struct_literal_in_condition_head", "E0005", true, src);
    assert_eq!(codes(src), vec!["E0005", "E0005"]);
}

/// LANGUAGE.md "Habits from other languages": `f"..."` and `lambda x: e`.
#[test]
fn e0008_python_fstring_and_lambda() {
    let src = "fn main() uses io {\n    let name = \"Ada\"\n    print(f\"hello {name}\")\n    let xs = [1, 2, 3].map(lambda x: x + 1)\n    print(\"${xs}\")\n}\n";
    check("e0008_python_fstring_and_lambda", "E0008", true, src);
    assert_eq!(codes(src), vec!["E0008", "E0007", "E0008"]);
}

/// `sys.argv` / `os.Args`: one error naming `main`'s parameter, with a maybe fix.
#[test]
fn e0101_sys_argv() {
    let src = "fn main(args: List[String]) uses io {\n    print(sys.argv[1])\n    print(args.len())\n}\n";
    check("e0101_sys_argv", "E0101", false, src);
    assert_eq!(codes(src), vec!["E0101"]);
}

/// ADR-252 replaced `http.serve(port, handler)` and `net.listen(port, handler)`: each is one
/// error whose certain fix is the same call in the new API, with the same type. The new
/// `net.listen(port, host)` isn't mistaken for the old one.
#[test]
fn e0101_replaced_server_calls() {
    let src = r#"use std.http
use std.net

fn handle(req: http.Request) -> http.Response {
    http.Response { status: 200, body: req.path }
}

fn main() -> Result[(), http.HttpError] uses net {
    http.serve(port: 8080, handler: handle)
}

fn tcp() -> Result[(), net.NetError] uses net {
    net.listen(7000, fn(c) => c.close())
}

fn bind_any() -> Result[net.Listener, net.NetError] uses net {
    net.listen(7000, "0.0.0.0")
}
"#;
    check("e0101_replaced_server_calls", "E0101", true, src);
    assert_eq!(codes(src), vec!["E0101", "E0101"]);
}

/// A lambda with the wrong number of parameters is one error, not two.
#[test]
fn e0201_lambda_arity_no_cascade() {
    let src = "fn f() -> List[Int] {\n    [1, 2].map(fn() => 0)\n}\n";
    check("e0201_lambda_arity_no_cascade", "E0201", false, src);
    assert_eq!(codes(src), vec!["E0201"]);
}

/// Cascades the audit found: each of these is one diagnostic, not several.
#[test]
fn cascades_are_single_diagnostics() {
    let cases: [(&str, &[&str]); 5] = [
        ("fn f() -> Bool {\n    1 < 2 < 3\n}\n", &["E0016"]),
        ("fn f() -> List[Int] {\n    let a = [1, 2\n    a\n}\n", &["E0006"]),
        ("fn f() -> List[Int] {\n    let xs = [\n        1,\n        2\n        3,\n    ]\n    xs\n}\n", &["E0012"]),
        ("struct K {\n    w: Float,\n}\n\nfn f(m: Map[K, Int]) -> Int {\n    m.len()\n}\n", &["E0303"]),
        ("use std.json\n\nfn f() -> String {\n    std::json.encode(1)\n}\n", &["E0008"]),
    ];
    for (src, want) in cases {
        assert_eq!(codes(src), want.to_vec(), "{src}");
    }
}

/// `std.json.x` is explained, with `json.x` (and the import, if missing) as the fix.
#[test]
fn e0101_std_module_path() {
    let src = "fn f() -> String {\n    std.json.encode(1)\n}\n";
    check("e0101_std_module_path", "E0101", true, src);
    assert_eq!(codes(src), vec!["E0101"]);
}

/// `requires` written among a struct's fields: one E0005, moved into the header by the fix.
#[test]
fn e0005_struct_invariant_in_body() {
    let src = "struct Repo {\n    name: String,\n    stars: Int,\n    requires stars >= 0\n}\n\nfn f(r: Repo) -> Int {\n    r.stars\n}\n";
    check("e0005_struct_invariant_in_body", "E0005", true, src);
    assert_eq!(codes(src), vec!["E0005"]);
}

/// Format specs (`{x:.2f}`, `{n:>4}`) are mistaken interpolation too, translated to Glass's
/// formatting methods. Padding fixes are certain; `to_fixed` needs a Float, so it's a maybe.
#[test]
fn e0007_format_specs() {
    let src = "fn f(x: Float, n: Int) -> String {\n    \"{x:.2f} {n:>4} {n:05d}\"\n}\n";
    check("e0007_format_specs", "E0007", false, src);
    assert_eq!(codes(src), vec!["E0007", "E0007", "E0007"]);
}

/// Rust's `loop { ... }`: one E0008, rewritten to `while true` by its certain fix.
#[test]
fn e0008_rust_loop() {
    let src = "fn f() -> Int {\n    var i = 0\n    loop {\n        i += 1\n        if i > 3 {\n            break\n        }\n    }\n    i\n}\n";
    check("e0008_rust_loop", "E0008", true, src);
    assert_eq!(codes(src), vec!["E0008"]);
}

/// Rust macros: one E0008 each, rewritten to Glass by certain fixes.
#[test]
fn e0008_rust_macros() {
    let src = "fn main() uses io {\n    let x = 5\n    println!(\"x = {} and {:?}\", x, x + 1)\n    let v = vec![1, 2, 3]\n    assert_eq!(v.len(), 3)\n    let s = format!(\"n={x}\")\n    print(s)\n}\n";
    check("e0008_rust_macros", "E0008", true, src);
    assert_eq!(codes(src), vec!["E0008", "E0008", "E0008", "E0008"]);
}
