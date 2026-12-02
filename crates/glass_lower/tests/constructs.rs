//! End-to-end tests: every language construct, checked, lowered and run on the VM.

mod common;
use common::*;

fn expect(src: &str, want: &str) {
    let got = output(src);
    assert_eq!(got.trim_end(), want.trim_end(), "\n--- program ---\n{src}");
}

/// Runs `src`, expecting a panic with `code`; returns the report.
fn expect_panic(src: &str, code: &str) -> Box<glass_vm::PanicReport> {
    let r = run(src);
    let p = r.panic.unwrap_or_else(|| panic!("expected a panic, got exit {} and stdout:\n{}", r.exit, r.stdout));
    assert_eq!(p.code, code, "{}", p.render());
    assert_eq!(r.exit, 101);
    p
}

fn line_of(p: &glass_vm::PanicReport) -> u32 {
    p.file.as_ref().map(|f| f.position(p.span.start).line).unwrap_or(0)
}

#[test]
fn functions_defaults_named_arguments_and_recursion() {
    expect(
        r#"
fn greet(name: String, greeting: String = "Hello") -> String {
    "${greeting}, ${name}!"
}

fn fact(n: Int) -> Int {
    if n <= 1 { 1 } else { n * fact(n - 1) }
}

fn main() uses io {
    print(greet("Ada"))
    print(greet(name: "Bob", greeting: "Hi"))
    print(fact(20))
}
"#,
        "Hello, Ada!\nHi, Bob!\n2432902008176640000",
    );
}

#[test]
fn methods_var_self_static_and_field_defaults() {
    expect(
        r#"
struct Counter {
    count: Int,
    step: Int = 1,
}

impl Counter {
    fn new() -> Self {
        Self { count: 0 }
    }

    fn bump(var self) -> Int {
        self.count += self.step
        self.count
    }

    fn twice(self) -> Int {
        self.count * 2
    }
}

fn main() uses io {
    var c = Counter.new()
    let _ = c.bump()
    let n = c.bump()
    print("${n} ${c.twice()} ${c}")
    var cs = [Counter { count: 5, step: 10 }]
    let _ = cs[0].bump()
    print(cs[0].count)
}
"#,
        "2 4 Counter { count: 2, step: 1 }\n15",
    );
}

#[test]
fn generics_are_monomorphized() {
    expect(
        r#"
struct Stack[T] {
    items: List[T],
}

impl Stack[T] {
    fn push(var self, x: T) {
        self.items.push(x)
    }

    fn peek(self) -> Option[T] {
        self.items.last()
    }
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

fn pair[A, B](a: A, b: B) -> (A, B) {
    (a, b)
}

fn main() uses io {
    print(biggest([3, 9, 2]))
    print(biggest(["pear", "apple"]))
    let none: List[Float] = []
    print(biggest(none))
    var s = Stack { items: [1] }
    s.push(2)
    print(s.peek())
    var t = Stack { items: ["a"] }
    t.push("b")
    print(t.items)
    print(pair(a: 1, b: "x"))
}
"#,
        "Some(9)\nSome(\"pear\")\nNone\nSome(2)\n[\"a\", \"b\"]\n(1, \"x\")",
    );
}

#[test]
fn lambdas_closures_and_function_values() {
    expect(
        r#"
fn twice(f: fn(Int) -> Int) -> fn(Int) -> Int {
    fn(x) => f(f(x))
}

fn add(a: Int, b: Int) -> Int {
    a + b
}

fn apply(f: fn(Int, Int) -> Int, x: Int, y: Int) -> Int {
    f(x, y)
}

struct Handler {
    run: fn(Int) -> Int,
}

fn main() uses io {
    let k = 10
    let add_k = fn(x: Int) => x + k
    print(twice(add_k)(1))
    print(apply(add, x: 2, y: 3))
    let h = Handler { run: fn(x) => x * 3 }
    print(h.run(4))
    let nested = fn(a: Int) => fn(b: Int) => a * 100 + b * k
    print(nested(1)(2))
    let early = fn(x: Int) => {
        if x < 0 {
            return 0
        }
        x * 2
    }
    print("${early(-5)} ${early(5)}")
    print([1, 2, 3].map(fn(x) => x * k))
}
"#,
        "21\n5\n12\n120\n0 10\n[10, 20, 30]",
    );
}

#[test]
fn enums_options_results_and_match() {
    expect(
        r#"
enum Shape {
    Circle(radius: Float),
    Rect(width: Float, height: Float),
    Empty,
}

fn describe(s: Shape) -> String {
    match s {
        Shape.Circle(radius) if radius > 10.0 => "big circle",
        Shape.Circle(..) => "circle",
        Shape.Rect(width: w, height: h) if w == h => "square ${w}",
        Shape.Rect(width, ..) => "rect ${width}",
        Shape.Empty => "empty",
    }
}

fn classify(n: Int) -> String {
    match n {
        0 => "zero",
        1 | 2 | 3 => "small",
        -1 => "minus one",
        _ => "other",
    }
}

fn word(s: String) -> Int {
    match s {
        "one" => 1,
        "two" => 2,
        _ => 0,
    }
}

fn nested(x: Option[Result[Int, String]]) -> String {
    match x {
        Some(Ok(n)) if n > 100 => "big ${n}",
        Some(Ok(n)) => "ok ${n}",
        Some(Err(e)) => "err ${e}",
        None => "none",
    }
}

fn main() uses io {
    for s in [Shape.Circle(radius: 20.0), Shape.Circle(radius: 1.0), Shape.Rect(width: 2.0, height: 2.0), Shape.Rect(width: 1.0, height: 3.0), Shape.Empty] {
        print(describe(s))
    }
    print("${classify(0)} ${classify(2)} ${classify(-1)} ${classify(7)}")
    print(word("two") + word("one") + word("x"))
    print("${nested(Some(Ok(500)))}, ${nested(Some(Ok(5)))}, ${nested(Some(Err("bad")))}, ${nested(None)}")
    let t = (1, ("a", true))
    match t {
        (1, (s, true)) => print("matched ${s}"),
        _ => print("no"),
    }
    let c = 'x'
    let kind = match c {
        'a' | 'e' | 'i' | 'o' | 'u' => "vowel",
        _ => "consonant",
    }
    print(kind)
    print(Shape.Rect(width: 1.0, height: 2.0))
}
"#,
        "big circle\ncircle\nsquare 2.0\nrect 1.0\nempty\nzero small minus one other\n3\nbig 500, ok 5, err bad, none\nmatched a\nconsonant\nShape.Rect(width: 1.0, height: 2.0)",
    );
}

/// ADR-219: an arm's body may be an assignment; the arm's value is `()`.
#[test]
fn match_arms_that_assign() {
    let base = r#"
struct Opts
    requires count <= 2
{
    ignore_case: Bool,
    count: Int,
}

fn parse(args: List[String]) -> (Opts, List[String], Map[String, Int]) {
    var opts = Opts { ignore_case: false, count: 0 }
    var patterns: List[String] = []
    var seen: Map[String, Int] = [:]
    var i = 0
    while i < args.len() {
        match args[i] {
            "--ignore-case" => opts.ignore_case = true,
            "--count" => opts.count += 1,
            "--" => i = args.len(),
            a if a.starts_with("-") => seen[a] = i,
            _ => patterns.push(args[i]),
        }
        i += 1
    }
    (opts, patterns, seen)
}
"#;
    expect(
        &format!(
            "{base}\nfn main() uses io {{\n    let (opts, patterns, seen) = parse([\"--count\", \"foo\", \"-x\", \"--ignore-case\", \"--count\", \"bar\", \"--\", \"baz\"])\n    print(opts)\n    print(patterns)\n    print(seen)\n    var n = 1\n    let r = match n {{\n        1 => n *= 5,\n        _ => {{}},\n    }}\n    print(\"${{n}} ${{r}}\")\n}}\n"
        ),
        "Opts { ignore_case: true, count: 2 }\n[\"foo\", \"bar\"]\n[\"-x\": 2]\n5 ()",
    );
    // The assignment checks the struct's invariant like a statement does.
    let p = expect_panic(&format!("{base}\nfn main() uses io {{\n    print(parse([\"--count\", \"--count\", \"--count\"]))\n}}\n"), "R0006");
    assert_eq!(line_of(&p), 17, "{}", p.render());
}

#[test]
fn loops_ranges_break_continue() {
    expect(
        r#"
fn main() uses io {
    var total = 0
    for i in 0..10 {
        if i == 7 {
            break
        }
        if i % 2 == 0 {
            continue
        }
        total += i
    }
    print(total)
    var inc = 0
    for i in 1..=4 {
        inc += i
    }
    print(inc)
    let r = 2..5
    var xs: List[Int] = []
    for i in r {
        xs.push(i)
    }
    let r2 = 2..=5
    for i in r2 {
        xs.push(i * 10)
    }
    print(xs)
    var n = 0
    while n < 100 {
        n += 7
    }
    print(n)
    let s = Set.from([3, 1, 3, 2])
    var seen: List[Int] = []
    for x in s {
        seen.push(x)
    }
    print(seen)
    for (i, w) in ["a", "b"].enumerate() {
        print("${i}=${w}")
    }
    var edge = 0
    for _ in 9223372036854775805..=9223372036854775807 {
        edge += 1
    }
    print(edge)
    print((0..5).to_list())
    print((1..=3).to_list())
}
"#,
        "9\n10\n[2, 3, 4, 20, 30, 40, 50]\n105\n[3, 1, 2]\n0=a\n1=b\n3\n[0, 1, 2, 3, 4]\n[1, 2, 3]",
    );
}

#[test]
fn loops_iterate_a_snapshot_of_the_list() {
    expect(
        r#"
fn main() uses io {
    var xs = [1, 2, 3]
    for x in xs {
        xs.push(x * 10)
    }
    print(xs)
}
"#,
        "[1, 2, 3, 10, 20, 30]",
    );
}

#[test]
fn return_and_try_are_local_to_lambdas() {
    expect(
        r#"
fn parse_all(lines: List[String]) -> Result[List[Int], String] {
    var out: List[Int] = []
    for line in lines {
        out.push(line.trim().parse_int().ok_or("bad: ${line}")?)
    }
    Ok(out)
}

fn first_even(xs: List[Int]) -> Option[Int] {
    for x in xs {
        if x % 2 == 0 {
            return Some(x)
        }
    }
    None
}

fn sum_firsts(xs: List[List[Int]]) -> Option[Int] {
    Some(xs.first()?.first()? + 1)
}

fn main() uses io {
    print(parse_all(["1", " 2 "]))
    print(parse_all(["1", "x"]))
    print(first_even([1, 3, 4, 6]))
    print(first_even([1]))
    print(sum_firsts([[5]]))
    print(sum_firsts([[]]))
    let parsed = ["1", "x", "3"].map(fn(s) => {
        let n = s.parse_int().ok_or("not a number")?
        Ok(n * 2)
    })
    print(parsed)
}
"#,
        "Ok([1, 2])\nErr(\"bad: x\")\nSome(4)\nNone\nSome(6)\nNone\n[Ok(2), Err(\"not a number\"), Ok(6)]",
    );
}

#[test]
fn operators_and_overflow_checks() {
    expect(
        r#"
fn main() uses io {
    print(7 / 2)
    print(-7 % 3)
    print(7.0 / 2.0)
    print(1 << 4)
    print(256 >> 2)
    print(6 & 3)
    print(6 | 3)
    print(6 ^ 3)
    print(!0)
    print(-9223372036854775808)
    print(Int.MAX)
    print(!true || false && true)
    print("ab" + "cd")
    print([1] + [2, 3])
    print(3 == 3 && "a" < "b" && [1, 2] < [1, 3])
    print(2.5 >= 2.5)
    let x = 5
    print(-x)
    print(-(2.5))
}
"#,
        "3\n-1\n3.5\n16\n64\n2\n7\n5\n-1\n-9223372036854775808\n9223372036854775807\nfalse\nabcd\n[1, 2, 3]\ntrue\ntrue\n-5\n-2.5",
    );
    let p = expect_panic(
        r#"
fn add(a: Int, b: Int) -> Int {
    a + b
}

fn main() uses io {
    print(add(a: Int.MAX, b: 1))
}
"#,
        "R0002",
    );
    assert_eq!(line_of(&p), 3);
    expect_panic("fn main() uses io {\n    let z = 0\n    print(1 / z)\n}\n", "R0005");
    expect_panic("fn main() uses io {\n    let s = 64\n    print(1 << s)\n}\n", "R0010");
}

#[test]
fn places_and_compound_assignment() {
    expect(
        r#"
struct Inner {
    n: Int,
}

struct Outer {
    inner: Inner,
    tags: List[String],
}

fn main() uses io {
    var m: Map[String, Int] = [:]
    m["a"] = 1
    m["a"] += 5
    m["b"] = 2
    print(m)
    var o = Outer { inner: Inner { n: 1 }, tags: [] }
    o.inner.n *= 10
    o.tags.push("x")
    o.tags[0] = "y"
    print(o)
    var grid = [[1, 2], [3, 4]]
    grid[1][0] -= 3
    print(grid)
    var pair = (1, "a")
    pair.0 = 9
    print(pair)
    var s = "a"
    s += "b"
    s = s + "c"
    print(s)
    var groups: Map[String, List[Int]] = ["k": []]
    groups["k"].push(1)
    print(groups)
    var xs = [1, 2, 3]
    let ys = xs
    xs[0] = 100
    print("${xs} ${ys}")
}
"#,
        "[\"a\": 6, \"b\": 2]\nOuter { inner: Inner { n: 10 }, tags: [\"y\"] }\n[[1, 2], [0, 4]]\n(9, \"a\")\nabc\n[\"k\": [1]]\n[100, 2, 3] [1, 2, 3]",
    );
    expect_panic("fn main() uses io {\n    let xs = [1]\n    print(xs[3])\n}\n", "R0003");
    expect_panic("fn main() uses io {\n    let m = [\"a\": 1]\n    print(m[\"b\"])\n}\n", "R0004");
}

#[test]
fn let_var_shadowing_and_consts() {
    expect(
        r#"
const LIMIT: Int = 3
const NAMES: List[String] = ["a", "b"]
const PAIR: (Int, Bool) = (1, true)
const NOTHING: Option[Int] = None

fn main() uses io {
    let x = 1
    let x = x + 1
    var y = x
    y *= 10
    let (a, (b, c)) = (1, (2, 3))
    print("${x} ${y} ${a + b + c}")
    print("${LIMIT} ${NAMES} ${PAIR} ${NOTHING}")
    print(Int.MIN)
    print(Float.INFINITY)
}
"#,
        "2 20 6\n3 [\"a\", \"b\"] (1, true) None\n-9223372036854775808\ninf",
    );
}

#[test]
fn strings_interpolation_and_stdlib_calls() {
    expect(
        r#"
use std.math

fn main() uses io {
    let name = "Glass"
    print("Hello, ${name}! ${1 + 2} ${[1, 2]} ${'c'} ${3.5} ${Some("x")}")
    print("abc".pad_left(5))
    print("abc".pad_left(5, fill: '*'))
    print("a,b,,c".split(","))
    print("Hello".to_upper().chars().len())
    print("${math.PI.to_fixed(3)}")
    print(json_like())
    let m = ["x": 1, "y": 2]
    print(m.get("y").unwrap_or(0) + m.get("z").unwrap_or(7))
    print(m.keys())
    print(Some(3).map(fn(v) => v * 2))
    print(Ok(1).map_err(fn(e: String) => e.len()))
}

fn json_like() -> String {
    "{\"a\": 1}"
}
"#,
        "Hello, Glass! 3 [1, 2] c 3.5 Some(\"x\")\n  abc\n**abc\n[\"a\", \"b\", \"\", \"c\"]\n5\n3.142\n{\"a\": 1}\n9\n[\"x\", \"y\"]\nSome(6)\nOk(1)",
    );
}

#[test]
fn json_decode_and_encode() {
    expect(
        r#"
use std.json

struct Config {
    name: String,
    retries: Int = 3,
    tags: List[String] = [],
}

fn decode(text: String) -> Result[Config, json.JsonError] {
    json.decode(text)
}

fn main() uses io {
    print(decode("{\"name\": \"a\"}"))
    print(json.encode(Config { name: "b", retries: 1, tags: ["t"] }))
    match decode("{}") {
        Ok(_) => print("unexpected"),
        Err(e) => print("error: ${e}"),
    }
}
"#,
        "Ok(Config { name: \"a\", retries: 3, tags: [] })\n{\"name\":\"b\",\"retries\":1,\"tags\":[\"t\"]}\nerror: JsonError.Shape(path: \"$.name\", expected: \"a String\", found: \"missing\")",
    );
}

#[test]
fn cli_parse_help_shows_the_doc_comments() {
    let src = r#"
use std.cli

/// Counts the words in a file.
/// Prints one line per word.
struct Opts {
    /// Only show the top N words.
    top: Int = 10,
    /// Skip blank lines.
    skip_blank: Bool,
    path: Option[String],
    rest: List[String],
}

fn main(args: List[String]) uses io {
    let r: Result[Opts, cli.CliError] = cli.parse(args)
    match r {
        Ok(o) => print(o),
        Err(e) => print("error: ${e}"),
    }
}
"#;
    let r = run_args(src, &["--help"]);
    assert_eq!(r.exit, 0, "stderr: {}", r.stderr);
    let help = r.stdout;
    assert!(help.contains("\nCounts the words in a file.\nPrints one line per word.\n"), "no struct doc in:\n{help}");
    assert!(help.contains("--top <Int>      Only show the top N words. (default: 10)\n"), "no field doc in:\n{help}");
    assert!(help.contains("--skip-blank     Skip blank lines.\n"), "no field doc in:\n{help}");
    // A field without a doc still gets a row.
    assert!(help.contains("--path <String>"), "{help}");
    let r = run_args(src, &["--top", "3", "x"]);
    assert_eq!(r.stdout, "Opts { top: 3, skip_blank: false, path: None, rest: [\"x\"] }\n");
}

#[test]
fn contracts_requires_blames_the_caller() {
    let p = expect_panic(
        r#"
fn withdraw(balance: Int, amount: Int) -> Int
    requires amount > 0, amount <= balance
    ensures result >= 0
{
    balance - amount
}

fn main() uses io {
    print(withdraw(balance: 10, amount: 3))
    print(withdraw(balance: 10, amount: 30))
}
"#,
        "R0006",
    );
    assert!(p.message.contains("requires `amount <= balance`"), "{}", p.message);
    // The report points at the call in main.
    assert_eq!(line_of(&p), 11, "{}", p.render());
}

#[test]
fn contracts_ensures_with_result_and_old() {
    let src = r#"
struct Account {
    balance: Int,
}

impl Account {
    fn deposit(var self, amount: Int)
        ensures self.balance == old(self.balance) + amount
    {
        if amount > 1000 {
            self.balance += 1
            return
        }
        self.balance += amount
    }
}

fn halve(n: Int) -> Int
    ensures result * 2 == n
{
    n / 2
}

fn main() uses io {
    var a = Account { balance: 5 }
    a.deposit(10)
    print(a.balance)
    print(halve(8))
    a.deposit(5000)
}
"#;
    let r = run(src);
    assert_eq!(r.stdout, "15\n4\n");
    let p = r.panic.expect("a panic");
    assert_eq!(p.code, "R0006");
    assert!(p.message.contains("ensures"), "{}", p.message);
    assert_eq!(p.trace[0].function, "Account.deposit");
}

#[test]
fn struct_invariants_at_construction_assignment_and_methods() {
    let base = r#"
struct Span
    requires start <= end
{
    start: Int,
    end: Int,
}

impl Span {
    fn widen(var self, by: Int) {
        self.end += by
        if by > 100 {
            self.start = self.end + 1
            return
        }
    }
}
"#;
    // Valid uses.
    expect(&format!("{base}\nfn main() uses io {{\n    var s = Span {{ start: 1, end: 2 }}\n    s.widen(3)\n    s.end = 9\n    print(s)\n}}\n"), "Span { start: 1, end: 9 }");
    // Construction.
    let p = expect_panic(&format!("{base}\nfn main() uses io {{\n    let s = Span {{ start: 3, end: 2 }}\n    print(s)\n}}\n"), "R0006");
    assert!(p.message.contains("invariant `start <= end` of `Span`"), "{}", p.message);
    // Direct field assignment.
    expect_panic(&format!("{base}\nfn main() uses io {{\n    var s = Span {{ start: 1, end: 2 }}\n    s.end = 0\n    print(s)\n}}\n"), "R0006");
    // A var self method's early return.
    expect_panic(&format!("{base}\nfn main() uses io {{\n    var s = Span {{ start: 1, end: 2 }}\n    s.widen(500)\n    print(s)\n}}\n"), "R0006");
}

#[test]
fn holes_panic_with_r0007() {
    let p = expect_panic("fn later() -> Int {\n    todo()\n}\n\nfn main() uses io {\n    print(later())\n}\n", "R0007");
    assert_eq!(line_of(&p), 2);
    let p = expect_panic("fn main() uses io {\n    let x: Int = todo(\"pick a number\")\n    print(x)\n}\n", "R0007");
    assert!(p.message.contains("pick a number"), "{}", p.message);
}

#[test]
fn explicit_panics_and_traces_show_lines_and_arguments() {
    let p = expect_panic(
        r#"
fn check(n: Int, label: String) -> Int {
    if n > 2 {
        panic("too big: ${label}")
    }
    n
}

fn outer(xs: List[Int]) -> Int {
    xs.map(fn(x) => check(x, label: "item")).len()
}

fn main() uses io {
    print(outer([1, 2, 3]))
}
"#,
        "R0001",
    );
    assert_eq!(p.message, "too big: item");
    assert_eq!(line_of(&p), 4);
    let top = &p.trace[0];
    assert_eq!(top.function, "check");
    assert_eq!(top.args, vec![("n".to_string(), "3".to_string()), ("label".to_string(), "\"item\"".to_string())]);
    let names: Vec<&str> = p.trace.iter().map(|f| f.function.as_str()).collect();
    assert!(names.contains(&"outer") && names.contains(&"main"), "{names:?}");
    let outer = p.trace.iter().find(|f| f.function == "outer").unwrap();
    assert_eq!(outer.location().unwrap(), "main.gls:10:5");
}

#[test]
fn dbg_prints_and_returns() {
    let r = run("fn main() uses io {\n    let x = dbg(1 + 2)\n    print(x)\n}\n");
    assert_eq!(r.stdout, "3\n");
    assert_eq!(r.stderr, "main.gls:2: 1 + 2 = 3\n");
}

#[test]
fn main_err_and_args() {
    let r = run_args(
        "fn main(args: List[String]) -> Result[(), String] uses io {\n    let who = args.get(0).ok_or(\"usage: hi NAME\")?\n    print(\"hi ${who}\")\n    Ok(())\n}\n",
        &["ann"],
    );
    assert_eq!((r.stdout.as_str(), r.exit), ("hi ann\n", 0));
    let r = run_args(
        "fn main(args: List[String]) -> Result[(), String] uses io {\n    let who = args.get(0).ok_or(\"usage: hi NAME\")?\n    print(\"hi ${who}\")\n    Ok(())\n}\n",
        &[],
    );
    assert_eq!(r.exit, 1);
    assert_eq!(r.stderr, "error: usage: hi NAME\n");
}

#[test]
fn scope_spawn_join_par_map_and_atom() {
    expect(
        r#"
use std.sync.{Atom}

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

fn fib(n: Int) -> Int {
    if n < 2 { n } else { fib(n - 1) + fib(n - 2) }
}

fn first_big(xs: List[Int]) -> Int {
    scope {
        for x in xs {
            let t = spawn fib(x)
            if x > 5 {
                return t.join()
            }
        }
        0
    }
}

fn main() uses io, state {
    print(parallel([1, 2, 3]))
    print(shared([1, 2, 3, 4]))
    print([10, 20, 15].par_map(fn(n) => fib(n), max_tasks: 2))
    print(first_big([1, 2, 10, 20]))
    let n = 4
    let r = scope {
        let a = spawn fib(n)
        let b = spawn {
            let m = n + 1
            fib(m)
        }
        a.join() + b.join()
    }
    print(r)
}
"#,
        "[2, 4, 6]\n10\n[55, 6765, 610]\n55\n8",
    );
}

#[test]
fn chains_fuse_element_by_element() {
    expect(
        r#"
fn main() uses io {
    print([1, 0].map(fn(x) => 100 / x).take(1))
    print([1, 2, 3, 4, 5, 6].filter(fn(x) => x % 2 == 0).map(fn(x) => x * x).sum())
    print((0..10).to_list().map(fn(x) => x * 2).filter(fn(x) => x > 5).take(2))
    print(["a", "b"].enumerate().map(fn(p) => "${p.0}:${p.1}"))
    print([1, 2, 3].zip(["x", "y"]).map(fn(p) => p.1))
    print([1, 2, 3].map(fn(x) => x + 1).any(fn(x) => x == 4))
    print([1, 2, 3].map(fn(x) => x + 1).all(fn(x) => x > 1))
    print([5, 6, 7].skip(1).find(fn(x) => x > 5))
    print([[1, 2], [3]].flat_map(fn(x) => x).map(fn(x) => x * 10).fold(0, fn(a, x) => a + x))
    print([3, 1, 2].map(fn(x) => x).first())
    print([1.5, 2.5].map(fn(x) => x * 2.0).sum())
    print([1, 2, 3].filter(fn(x) => x > 1).len())
}
"#,
        "[100]\n56\n[6, 8]\n[\"0:a\", \"1:b\"]\n[\"x\", \"y\"]\ntrue\ntrue\nSome(6)\n60\nSome(3)\n8.0\n2",
    );
}

#[test]
fn impure_chains_run_eagerly_in_order() {
    expect(
        r#"
fn main() uses io {
    let xs = [1, 2, 3].map(fn(x) => {
        print("map ${x}")
        x
    }).take(1)
    print(xs)
}
"#,
        "map 1\nmap 2\nmap 3\n[1]",
    );
}

#[test]
fn tests_and_power_assert() {
    let src = r#"
fn total(xs: List[Int]) -> Int {
    xs.fold(0, fn(a, x) => a + x)
}

test "passes" {
    assert(total([1, 2]) == 3)
}

test "fails with values" {
    let xs = [1, 2, 3]
    assert(total(xs) == 7 && xs.len() > 1)
}
"#;
    let reports = tests(src, 0);
    assert!(reports[0].passed);
    let r = &reports[1];
    assert!(!r.passed);
    let d = r.failure.as_ref().unwrap();
    assert_eq!(d.code, "T0001");
    let notes = d.notes.join("\n");
    assert!(notes.contains("`total(xs)` = 6"), "{notes}");
    assert!(notes.contains("`xs` = [1, 2, 3]"), "{notes}");
    assert!(notes.contains("`xs.len() > 1` = not evaluated"), "{notes}");
}

#[test]
fn property_tests_with_ranges_requires_and_seeds() {
    let src = r#"
fn clamp_add(a: Int, b: Int) -> Int {
    if a + b > 1000 { 1000 } else { a + b }
}

test "stays below the cap" for a: Int in 0..=600, b: Int in 0..=600 {
    assert(clamp_add(a: a, b: b) <= 1000)
}

test "even halves" for n: Int requires n % 2 == 0 {
    assert((n / 2) * 2 == n)
}

test "wrong on purpose" for xs: List[Int] {
    assert(xs.len() < 3)
}

test "impossible filter" for n: Int requires n == 123456789 {
    assert(true)
}
"#;
    let a = tests(src, 42);
    assert!(a[0].passed && a[0].cases == 100);
    assert!(a[1].passed);
    assert!(!a[2].passed);
    assert_eq!(a[2].failure.as_ref().unwrap().code, "T0002");
    let ce = a[2].counterexample.clone().unwrap();
    assert_eq!(ce.len(), 1);
    assert!(ce[0].starts_with("xs = ["), "{ce:?}");
    assert_eq!(a[3].failure.as_ref().unwrap().code, "T0003");
    // The same seed reproduces the same failure exactly.
    let b = tests(src, 42);
    assert_eq!(a[2].counterexample, b[2].counterexample);
    assert_eq!(a[2].failure.as_ref().unwrap().notes, b[2].failure.as_ref().unwrap().notes);
}

#[test]
fn bytes_and_sets() {
    expect(
        r#"
fn main() uses io {
    let b = "hi".bytes()
    print(b[0])
    print(b.len())
    var s: Set[String] = Set.new()
    s.insert("a")
    s.insert("a")
    s.insert("b")
    print(s.len())
    print(s.contains("b"))
}
"#,
        "104\n2\n2\ntrue",
    );
}

#[test]
fn std_functions_as_values() {
    expect(
        r#"
fn main() uses io {
    let _ = ["a", "b"].map(print)
    print([97, 98].map(Char.from_code))
}
"#,
        "a\nb\n[Some('a'), Some('b')]",
    );
}

#[test]
fn equality_of_structs_enums_and_collections() {
    expect(
        r#"
struct P {
    x: Int,
}

enum E {
    A(n: Int),
    B,
}

fn main() uses io {
    print(P { x: 1 } == P { x: 1 })
    print(E.A(n: 1) != E.B)
    print([P { x: 1 }] == [P { x: 2 }])
    print((1, "a") == (1, "a"))
    print(["a": 1, "b": 2] == ["b": 2, "a": 1])
}
"#,
        "true\ntrue\nfalse\ntrue\ntrue",
    );
}

#[test]
fn shorthand_recursive_types_enum_methods_and_generic_values() {
    expect(
        r#"
struct Point {
    x: Int,
    y: Int,
}

enum Tree {
    Leaf,
    Node(left: Tree, value: Int, right: Tree),
}

impl Tree {
    fn insert(self, v: Int) -> Tree {
        match self {
            Tree.Leaf => Tree.Node(left: Tree.Leaf, value: v, right: Tree.Leaf),
            Tree.Node(left, value, right) => if v < value {
                Tree.Node(left: left.insert(v), value: value, right: right)
            } else {
                Tree.Node(left: left, value: value, right: right.insert(v))
            },
        }
    }

    fn to_list(self) -> List[Int] {
        match self {
            Tree.Leaf => [],
            Tree.Node(left, value, right) => left.to_list() + [value] + right.to_list(),
        }
    }
}

struct Scaler {
    factor: Int,
}

impl Scaler {
    fn scale_all(self, xs: List[Int]) -> List[Int] {
        xs.map(fn(x) => x * self.factor)
    }
}

fn identity[T](x: T) -> T {
    x
}

fn main() uses io {
    let x = 1
    let y = 2
    print(Point { x, y })
    var t = Tree.Leaf
    for v in [5, 2, 8, 1, 9] {
        t = t.insert(v)
    }
    print(t.to_list())
    print(Scaler { factor: 3 }.scale_all([1, 2]))
    print(["a", "b"].map(identity))
    var n = 0
    while true {
        n += 1
        if n == 3 {
            continue
        }
        if n > 5 {
            break
        }
    }
    print(n)
    var k = 1
    let add_k = fn(v: Int) => v + k
    k = 10
    print("${add_k(1)} ${k}")
}
"#,
        "Point { x: 1, y: 2 }\n[1, 2, 5, 8, 9]\n[3, 6]\n[\"a\", \"b\"]\n6\n2 10",
    );
}

#[test]
fn property_inputs_respect_struct_invariants() {
    let src = r#"
struct Span
    requires start <= end
{
    start: Int,
    end: Int,
}

fn ordered(s: Span) -> Bool {
    s.start <= s.end
}

test "generated spans are ordered" for s: Span {
    assert(ordered(s))
}

test "a broken property shows a struct" for s: Span {
    assert(s.start == s.end)
}
"#;
    let r = tests(src, 3);
    assert!(r[0].passed, "{:?}", r[0].failure);
    assert!(!r[1].passed);
    let ce = r[1].counterexample.clone().unwrap();
    assert!(ce[0].starts_with("s = Span { start: "), "{ce:?}");
}

/// `b[i] = v` and `b[i] op= v` on Bytes, through a local and through a field,
/// keep value semantics (a copy taken before the write doesn't change).
#[test]
fn bytes_element_assignment() {
    expect(
        r#"struct Buf {
    data: Bytes,
}

fn main() uses io {
    var b = Bytes.from([1, 2, 3])
    b[0] = 9
    b[1] += 40
    let c = b
    b[2] = 7
    print("${b.to_list()} ${c.to_list()}")
    var buf = Buf { data: Bytes.from([0, 0]) }
    buf.data[1] = 255
    print("${buf.data.to_list()}")
}
"#,
        "[9, 42, 7] [9, 42, 3]\n[0, 255]\n",
    );
    expect_panic("fn main() {\n    var b = Bytes.from([1])\n    b[0] = 256\n    let _ = b\n}\n", "R0013");
    expect_panic("fn main() {\n    var b = Bytes.from([1])\n    b[1] = 0\n    let _ = b\n}\n", "R0003");
}
