//! Formatter behavior on small inputs.

use glass_diag::SourceFile;
use glass_fmt::{format_mode, format_source, FormatError};
use glass_syntax::ast::ParseMode;

fn fmt(src: &str) -> String {
    let out = format_source(&SourceFile::new("t.gls", src)).unwrap_or_else(|e| panic!("{e}"));
    // Every result is a fixed point.
    let again = format_source(&SourceFile::new("t.gls", out.clone())).unwrap();
    assert_eq!(again, out, "not idempotent");
    out
}

#[test]
fn canonical_spacing_and_indentation() {
    assert_eq!(
        fmt("fn f(a:Int,b:Int)->Int{\n  let x=a+b*2\n  x\n}\n"),
        "fn f(a: Int, b: Int) -> Int {\n    let x = a + b * 2\n    x\n}\n"
    );
}

#[test]
fn removes_stray_semicolons() {
    assert_eq!(fmt("fn f() {\n    let a = 1; let b = 2;\n    g(a, b);\n}\n"), "fn f() {\n    let a = 1\n    let b = 2\n    g(a, b)\n}\n");
}

#[test]
fn blank_lines_are_kept_but_collapsed() {
    assert_eq!(fmt("fn f() {\n    a()\n\n\n\n    b()\n}\nfn g() {}\n"), "fn f() {\n    a()\n\n    b()\n}\n\nfn g() {}\n");
    // Leading blank lines in a block go.
    assert_eq!(fmt("fn f() {\n\n    a()\n}\n"), "fn f() {\n    a()\n}\n");
}

#[test]
fn comments_are_preserved() {
    let src = "// File header.\n\n/// Adds.\nfn add(a: Int, b: Int) -> Int { // why\n    // before\n    a + b // after\n    // dangling\n}\n";
    assert_eq!(
        fmt(src),
        "// File header.\n\n/// Adds.\nfn add(a: Int, b: Int) -> Int { // why\n    // before\n    a + b // after\n    // dangling\n}\n"
    );
}

#[test]
fn long_calls_break_one_argument_per_line_with_trailing_comma() {
    let src = "fn f() {\n    let r = compute(first_argument_value, second_argument_value, third_argument_value, fourth_value_and_more)\n}\n";
    assert_eq!(
        fmt(src),
        "fn f() {\n    let r = compute(\n        first_argument_value,\n        second_argument_value,\n        third_argument_value,\n        fourth_value_and_more,\n    )\n}\n"
    );
    // ...and a list that fits loses its trailing comma.
    assert_eq!(fmt("fn f() {\n    g([1, 2, 3,],)\n}\n"), "fn f() {\n    g([1, 2, 3])\n}\n");
}

#[test]
fn long_method_chains_break_before_dots() {
    let src = "fn f() {\n    let r = users.filter(fn(u) => u.active).map(fn(u) => u.name).sorted().take(limit_of_results_here)\n}\n";
    assert_eq!(
        fmt(src),
        "fn f() {\n    let r = users.filter(fn(u) => u.active)\n        .map(fn(u) => u.name)\n        .sorted()\n        .take(limit_of_results_here)\n}\n"
    );
}

#[test]
fn long_binary_expressions_break_after_operators() {
    let src = "fn f() {\n    let total = first_operand_value_here + second_operand_value_here + third_operand_value_here_and_more\n}\n";
    assert_eq!(
        fmt(src),
        "fn f() {\n    let total = first_operand_value_here +\n        second_operand_value_here +\n        third_operand_value_here_and_more\n}\n"
    );
}

#[test]
fn block_lambdas_are_hugged() {
    let src = "fn f() {\n    xs.each(fn(x) => {\n        print(x)\n    })\n}\n";
    assert_eq!(fmt(src), src);
}

#[test]
fn match_arms_get_commas() {
    assert_eq!(
        fmt("fn f(x: Int) -> Int {\n    match x { 0 => 1, _ => { 2 } }\n}\n"),
        "fn f(x: Int) -> Int {\n    match x {\n        0 => 1,\n        _ => {\n            2\n        },\n    }\n}\n"
    );
}

#[test]
fn assignment_arms_stay_without_braces() {
    let src = "fn f(args: List[String]) {\n    var count = 0\n    var verbose = false\n    for a in args {\n        match a {\n            \"--count\"=>count+=1,\n            \"-v\" => verbose=true, // on\n            \"-q\" => { verbose = false }\n            _ => total_of_everything_so_far = compute(first_argument_value, second_argument_value, third_value),\n        }\n    }\n}\n";
    assert_eq!(
        fmt(src),
        "fn f(args: List[String]) {\n    var count = 0\n    var verbose = false\n    for a in args {\n        match a {\n            \"--count\" => count += 1,\n            \"-v\" => verbose = true, // on\n            \"-q\" => {\n                verbose = false\n            },\n            _ => total_of_everything_so_far = compute(\n                first_argument_value,\n                second_argument_value,\n                third_value,\n            ),\n        }\n    }\n}\n"
    );
}

#[test]
fn short_if_else_stays_on_one_line() {
    assert_eq!(fmt("fn f() {\n    let s = if a {\n        1\n    } else {\n        2\n    }\n}\n"), "fn f() {\n    let s = if a { 1 } else { 2 }\n}\n");
    // Without `else`, or as a statement with a block body, it's multi-line.
    assert_eq!(fmt("fn f() {\n    if a { g() }\n}\n"), "fn f() {\n    if a {\n        g()\n    }\n}\n");
}

#[test]
fn contracts_go_on_their_own_lines_in_canonical_order() {
    let src = "fn f(x: Int) -> Int ensures result > 0 uses io requires x > 0 { x }\n";
    assert_eq!(fmt(src), "fn f(x: Int) -> Int uses io\n    requires x > 0\n    ensures result > 0\n{\n    x\n}\n");
}

#[test]
fn declarations() {
    assert_eq!(
        fmt("pub struct P{x:Int,y:Int as \"why\"}\nenum E{A,B(v:Int)}\nuse std.http.{get,Response as R}\nconst N:Int=3\n"),
        "pub struct P {\n    x: Int,\n    y: Int as \"why\",\n}\n\nenum E {\n    A,\n    B(v: Int),\n}\n\nuse std.http.{get, Response as R}\nconst N: Int = 3\n"
    );
    assert_eq!(fmt("test \"t\" for n: Int in 0..10 {\n    assert(n >= 0)\n}\n"), "test \"t\" for n: Int in 0..10 {\n    assert(n >= 0)\n}\n");
}

#[test]
fn multiline_strings_are_reindented_without_changing_their_value() {
    let src = "fn f() -> String {\n        let s = \"\"\"\n                a\n                  b\n                \"\"\"\n    s\n}\n";
    assert_eq!(fmt(src), "fn f() -> String {\n    let s = \"\"\"\n        a\n          b\n        \"\"\"\n    s\n}\n");
}

#[test]
fn comments_in_odd_places_keep_the_statement_verbatim() {
    let src = "fn f() {\n    let v = if a {\n        1\n    } // then\n    else {\n        2\n    }\n    g( 1 )\n}\n";
    assert_eq!(fmt(src), "fn f() {\n    let v = if a {\n        1\n    } // then\n    else {\n        2\n    }\n    g(1)\n}\n");
}

#[test]
fn literals_are_printed_as_written() {
    assert_eq!(fmt("const A: Int = 0xFF_FF\nconst B: Float = 1.5e3\nconst C: String = r\"\\d+\"\n"), "const A: Int = 0xFF_FF\nconst B: Float = 1.5e3\nconst C: String = r\"\\d+\"\n");
}

#[test]
fn snippets_keep_statements_and_items_in_order() {
    let src = "let a = 1\nfn f() {}\nprint(a)\n";
    let out = format_mode(&SourceFile::new("s.gls", src), ParseMode::Snippet).unwrap();
    assert_eq!(out, "let a = 1\n\nfn f() {}\n\nprint(a)\n");
}

#[test]
fn outlines_format() {
    let src = "fn len(self)->Int\nimpl Box[T]{\nfn get(self)->T\n}\n";
    let out = format_mode(&SourceFile::new("o.gls", src), ParseMode::Outline).unwrap();
    assert_eq!(out, "fn len(self) -> Int\n\nimpl Box[T] {\n    fn get(self) -> T\n}\n");
}

#[test]
fn syntax_errors_are_returned_not_formatted() {
    match format_source(&SourceFile::new("bad.gls", "fn f( {\n")) {
        Err(FormatError::Syntax(d)) => assert!(!d.is_empty()),
        other => panic!("expected syntax error, got {other:?}"),
    }
}

/// Lists of short literals or names that don't fit on one line are packed into rows
/// (rustfmt's layout) instead of one element per line. Longer elements still get a line each.
#[test]
fn short_list_elements_are_packed_into_rows() {
    let src = "fn f() -> List[String] {\n    let xs = [\"ab\", \"cd\", \"ef\", \"gh\", \"ij\", \"kl\", \"mn\", \"op\", \"qr\", \"st\", \"uv\", \"wx\", \"yz\", \"aa\", \"bb\", \"cc\", \"dd\", \"ee\", \"ff\", \"gg\"]\n    let zs = [\"a long string element\", \"another long string element\", \"and a third one here\", \"four\"]\n    xs\n}\n";
    let want = "fn f() -> List[String] {\n    let xs = [\n        \"ab\", \"cd\", \"ef\", \"gh\", \"ij\", \"kl\", \"mn\", \"op\", \"qr\", \"st\", \"uv\", \"wx\", \"yz\", \"aa\", \"bb\",\n        \"cc\", \"dd\", \"ee\", \"ff\", \"gg\",\n    ]\n    let zs = [\n        \"a long string element\",\n        \"another long string element\",\n        \"and a third one here\",\n        \"four\",\n    ]\n    xs\n}\n";
    assert_eq!(fmt(src), want);
    // A short list that fits stays on one line.
    assert_eq!(fmt("fn f() -> List[Int] {\n    [1, 2, 3]\n}\n"), "fn f() -> List[Int] {\n    [1, 2, 3]\n}\n");
}
