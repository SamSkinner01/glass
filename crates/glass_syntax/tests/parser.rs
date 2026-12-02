//! Parser behavior: precedence, the newline rule (D1), recovery shapes,
//! literals, and the declaration forms from the decisions file.

use glass_diag::SourceFile;
use glass_syntax::ast::*;
use glass_syntax::{parse_file, parse_outline, parse_snippet};

/// Parses `src` as a snippet and returns its statements as S-expressions,
/// one per line, plus the diagnostic codes.
fn sx(src: &str) -> (String, Vec<String>) {
    let file = SourceFile::new("t.gls", src);
    let (ast, diags) = parse_snippet(&file);
    let mut out = Vec::new();
    for it in &ast.items {
        if let ItemKind::Fn(f) = &it.kind {
            if f.synthetic {
                for s in &f.body.as_ref().unwrap().stmts {
                    out.push(stmt(s));
                }
            }
        }
    }
    (out.join("\n"), diags.iter().map(|d| d.code.to_string()).collect())
}

/// S-expressions for a snippet that must parse without diagnostics.
fn ok(src: &str) -> String {
    let (s, d) = sx(src);
    assert!(d.is_empty(), "unexpected diagnostics {d:?} for:\n{src}");
    s
}

fn stmt(s: &Stmt) -> String {
    match &s.kind {
        StmtKind::Let { is_var, pat, value, .. } => format!("({} {} {})", if *is_var { "var" } else { "let" }, pat_s(pat), expr(value)),
        StmtKind::Assign { target, op, value } => format!("({} {} {})", op.as_str(), expr(target), expr(value)),
        StmtKind::Expr(e) => expr(e),
    }
}

fn args(a: &[Arg]) -> String {
    a.iter()
        .map(|a| match &a.name {
            Some(n) => format!(" {}:{}", n.name, expr(&a.value)),
            None => format!(" {}", expr(&a.value)),
        })
        .collect()
}

fn expr(e: &Expr) -> String {
    match &e.kind {
        ExprKind::Int { value } => value.map(|v| v.to_string()).unwrap_or("int?".into()),
        ExprKind::Float { value } => format!("{value:?}"),
        ExprKind::Bool(b) => b.to_string(),
        ExprKind::Char(c) => format!("{c:?}"),
        ExprKind::Str(s) => {
            let parts: Vec<String> = s
                .parts
                .iter()
                .map(|p| match p {
                    StrPart::Text { value, .. } => format!("{value:?}"),
                    StrPart::Interp(e) => format!("${{{}}}", expr(e)),
                })
                .collect();
            format!("(str {})", parts.join(" "))
        }
        ExprKind::Name(i) => i.name.clone(),
        ExprKind::SelfValue => "self".into(),
        ExprKind::Result => "result".into(),
        ExprKind::Old(x) => format!("(old {})", expr(x)),
        ExprKind::Paren(x) => format!("(paren {})", expr(x)),
        ExprKind::Tuple(xs) => format!("(tuple{})", xs.iter().map(|x| format!(" {}", expr(x))).collect::<String>()),
        ExprKind::List(xs) => format!("[{}]", xs.iter().map(expr).collect::<Vec<_>>().join(" ")),
        ExprKind::Map(es) => format!("[map{}]", es.iter().map(|m| format!(" {}:{}", expr(&m.key), expr(&m.value))).collect::<String>()),
        ExprKind::StructLit { path, fields, .. } => format!(
            "(new {}{})",
            path.to_dotted(),
            fields.iter().map(|f| format!(" {}:{}", f.name.name, f.value.as_ref().map(expr).unwrap_or("_".into()))).collect::<String>()
        ),
        ExprKind::Field { base, name } => format!("(. {} {})", expr(base), if name.is_missing() { "<missing>" } else { &name.name }),
        ExprKind::TupleField { base, index, .. } => format!("(. {} {index})", expr(base)),
        ExprKind::Index { base, index } => format!("(idx {} {})", expr(base), expr(index)),
        ExprKind::Call { callee, args: a, .. } => format!("(call {}{})", expr(callee), args(a)),
        ExprKind::MethodCall { receiver, method, args: a, .. } => format!("(.{} {}{})", method.name, expr(receiver), args(a)),
        ExprKind::Unary { op, operand } => format!("({} {})", op.as_str(), expr(operand)),
        ExprKind::Binary { op, lhs, rhs } => format!("({} {} {})", op.as_str(), expr(lhs), expr(rhs)),
        ExprKind::Range { start, end, inclusive } => format!("({} {} {})", if *inclusive { "..=" } else { ".." }, expr(start), expr(end)),
        ExprKind::Try(x) => format!("(? {})", expr(x)),
        ExprKind::If { cond, then_block, else_branch } => match else_branch {
            Some(e) => format!("(if {} {} {})", expr(cond), block(then_block), expr(e)),
            None => format!("(if {} {})", expr(cond), block(then_block)),
        },
        ExprKind::Match { scrutinee, arms, .. } => format!(
            "(match {}{})",
            expr(scrutinee),
            arms.iter()
                .map(|a| match &a.guard {
                    Some(g) => format!(" [{} if {} => {}]", pat_s(&a.pat), expr(g), expr(&a.body)),
                    None => format!(" [{} => {}]", pat_s(&a.pat), expr(&a.body)),
                })
                .collect::<String>()
        ),
        ExprKind::Block(b) => block(b),
        ExprKind::Lambda { params, body } => {
            format!("(fn [{}] {})", params.iter().map(|p| p.name.name.clone()).collect::<Vec<_>>().join(" "), expr(body))
        }
        ExprKind::For { pat, iter, body } => format!("(for {} {} {})", pat_s(pat), expr(iter), block(body)),
        ExprKind::While { cond, body } => format!("(while {} {})", expr(cond), block(body)),
        ExprKind::Break => "break".into(),
        ExprKind::Continue => "continue".into(),
        ExprKind::Return(v) => match v {
            Some(v) => format!("(return {})", expr(v)),
            None => "(return)".into(),
        },
        ExprKind::Scope(b) => format!("(scope {})", block(b)),
        ExprKind::Spawn(x) => format!("(spawn {})", expr(x)),
        ExprKind::Error => "<error>".into(),
    }
}

fn block(b: &Block) -> String {
    format!("{{{}}}", b.stmts.iter().map(stmt).collect::<Vec<_>>().join("; "))
}

fn pat_s(p: &Pat) -> String {
    match &p.kind {
        PatKind::Wildcard => "_".into(),
        PatKind::Binding(i) => i.name.clone(),
        PatKind::Lit(l) => match l {
            LitPat::Int { value, negative } => format!("{}{}", if *negative { "-" } else { "" }, value.unwrap_or(0)),
            LitPat::Float { value, negative } => format!("{}{value:?}", if *negative { "-" } else { "" }),
            LitPat::Str(s) => format!("{:?}", s.as_plain().unwrap_or_default()),
            LitPat::Char(c) => format!("{c:?}"),
            LitPat::Bool(b) => b.to_string(),
        },
        PatKind::Tuple(ps) => format!("(tuple{})", ps.iter().map(|p| format!(" {}", pat_s(p))).collect::<String>()),
        PatKind::Variant { path, args } => match args {
            None => path.to_dotted(),
            Some(a) => {
                let mut parts: Vec<String> = a
                    .fields
                    .iter()
                    .map(|f| match &f.name {
                        Some(n) => format!("{}:{}", n.name, pat_s(&f.pat)),
                        None => pat_s(&f.pat),
                    })
                    .collect();
                if a.rest.is_some() {
                    parts.push("..".into());
                }
                format!("{}({})", path.to_dotted(), parts.join(" "))
            }
        },
        PatKind::Or(ps) => ps.iter().map(pat_s).collect::<Vec<_>>().join(" | "),
        PatKind::Error => "<error>".into(),
    }
}

// ----- precedence -----

#[test]
fn arithmetic_and_logic_precedence() {
    assert_eq!(ok("a + b * c - d"), "(- (+ a (* b c)) d)");
    assert_eq!(ok("a || b && c == d"), "(|| a (&& b (== c d)))");
    assert_eq!(ok("a & b | c ^ d"), "(| (& a b) (^ c d))");
    assert_eq!(ok("1 << 2 + 3"), "(<< 1 (+ 2 3))");
    assert_eq!(ok("x & 1 == 0"), "(== (& x 1) 0)");
    assert_eq!(ok("a..b + 1"), "(.. a (+ b 1))");
    assert_eq!(ok("0..=n"), "(..= 0 n)");
}

#[test]
fn postfix_binds_tighter_than_prefix() {
    // D9: `-a.b()?` is `-((a.b())?)`.
    assert_eq!(ok("-a.b()?"), "(- (? (.b a)))");
    assert_eq!(ok("!xs[0].ok"), "(! (. (idx xs 0) ok))");
    assert_eq!(ok("-2 * 3"), "(* (- 2) 3)");
}

#[test]
fn calls_fields_and_literals() {
    assert_eq!(ok("f(1, name: x)"), "(call f 1 name:x)");
    assert_eq!(ok("p.0.1"), "(. (. p 0) 1)");
    assert_eq!(ok("Point { x: 1, y }"), "(new Point x:1 y:_)");
    assert_eq!(ok("[1, 2]"), "[1 2]");
    assert_eq!(ok("[:]"), "[map]");
    assert_eq!(ok("[\"a\": 1]"), "[map (str \"a\"):1]");
    assert_eq!(ok("(1,)"), "(tuple 1)");
    assert_eq!(ok("()"), "(tuple)");
    assert_eq!(ok("xs.map(fn(x) => x * 2)"), "(.map xs (fn [x] (* x 2)))");
}

#[test]
fn comparisons_do_not_chain() {
    let (_, d) = sx("a < b < c");
    assert_eq!(d, vec!["E0016"]);
    let (_, d) = sx("a == b == c");
    assert_eq!(d, vec!["E0016"]);
}

#[test]
fn no_struct_literal_in_conditions() {
    // `if x == Y {` reads `{` as the block, not a struct literal.
    assert_eq!(ok("if x == Y { 1 } else { 2 }"), "(if (== x Y) {1} {2})");
    assert_eq!(ok("for p in points { p }"), "(for p points {p})");
}

// ----- the newline rule (D1) -----

#[test]
fn trailing_operator_continues_the_line() {
    assert_eq!(ok("let t = price * quantity +\n    shipping"), "(let t (+ (* price quantity) shipping))");
    assert_eq!(ok("let ok = a &&\n    b"), "(let ok (&& a b))");
}

#[test]
fn leading_dot_continues_the_line() {
    assert_eq!(ok("users\n    .filter(fn(u) => u.active)\n    .len()"), "(.len (.filter users (fn [u] (. u active))))");
}

#[test]
fn newline_ends_a_statement() {
    assert_eq!(ok("let a = 1\nlet b = a\nf(b)"), "(let a 1)\n(let b a)\n(call f b)");
    // A `(` or `[` on the next line starts a new statement.
    assert_eq!(ok("f\n(1, 2)"), "f\n(tuple 1 2)");
    assert_eq!(ok("x\n[1]"), "x\n[1]");
}

#[test]
fn newlines_inside_brackets_are_insignificant() {
    assert_eq!(ok("f(\n    1,\n    2\n)"), "(call f 1 2)");
    assert_eq!(ok("let xs = [\n    1,\n    2,\n]"), "(let xs [1 2])");
    assert_eq!(ok("let p = Point {\n    x: 1,\n    y: 2,\n}"), "(let p (new Point x:1 y:2))");
}

#[test]
fn line_starting_with_minus_is_an_error() {
    let (_, d) = sx("let a = b\n    - c");
    assert_eq!(d, vec!["E0009"]);
}

#[test]
fn a_line_break_inside_an_incomplete_statement_still_ends_it() {
    // §4.1 is a token rule: a newline not covered by (a)-(c) ends the
    // statement even if the statement is incomplete.
    assert_eq!(sx("let x\n    = 1").1, vec!["E0005"]);
    assert_eq!(sx("let x:\n    Int = 1").1, vec!["E0005"]);
    assert_eq!(sx("for x\n    in xs {}").1, vec!["E0005"]);
    assert_eq!(sx("let y = !\n    x").1, vec!["E0013"]);
    assert_eq!(sx("let y = -\n    x").1, vec!["E0013"]);
    assert_eq!(ok("let y = x -\n    z"), "(let y (- x z))");
    // ...but `=`, `,`, `=>`, `->` and binary operators at the end of a line continue it.
    assert_eq!(ok("let x =\n    1"), "(let x 1)");
}

#[test]
fn else_may_start_a_line_but_a_body_brace_may_not() {
    assert_eq!(ok("if a {\n    1\n}\nelse {\n    2\n}"), "(if a {1} {2})");
    let (s, d) = sx("if a\n{\n    1\n}");
    assert_eq!(d, vec!["E0005"]);
    assert_eq!(s, "(if a {1})");
    // Arm bodies and match braces follow the same rule.
    assert_eq!(ok("match x {\n    0 => a\n}"), "(match x [0 => a])");
    assert_eq!(sx("match x\n{\n    _ => 0\n}").1, vec!["E0005"]);
}

#[test]
fn leading_logical_operator_continues() {
    // A line may start with a binary operator other than `-`.
    assert_eq!(ok("let ok = a\n    && b"), "(let ok (&& a b))");
}

// ----- statements -----

#[test]
fn assignments_and_shadowing() {
    assert_eq!(ok("var x = 1\nx += 2\nx = x * 3"), "(var x 1)\n(+= x 2)\n(= x (* x 3))");
    assert_eq!(ok("let x = 1\nlet x = x + 1"), "(let x 1)\n(let x (+ x 1))");
    let (_, d) = sx("f() = 1");
    assert_eq!(d, vec!["E0014"]);
}

#[test]
fn stray_semicolons_are_accepted() {
    assert_eq!(ok("let a = 1; let b = 2;"), "(let a 1)\n(let b 2)");
}

#[test]
fn match_arms() {
    let src = "match s {\n    Shape.Circle(radius) => radius,\n    Shape.Rect(width: w, ..) if w > 0 => w,\n    Shape.Empty | Shape.Dot => 0,\n    _ => {\n        1\n    }\n}";
    assert_eq!(
        ok(src),
        "(match s [Shape.Circle(radius) => radius] [Shape.Rect(width:w ..) if (> w 0) => w] [Shape.Empty | Shape.Dot => 0] [_ => {1}])"
    );
    assert_eq!(ok("match n { 0 => a, -1 => b, _ => c }"), "(match n [0 => a] [-1 => b] [_ => c])");
    assert_eq!(ok("match r { Ok(v) => v, Err(e) => 0 }"), "(match r [Ok(v) => v] [Err(e) => 0])");
}

/// The arms of the snippet's first statement, a `match`.
fn arms_of(src: &str) -> Vec<MatchArm> {
    let (ast, d) = parse_snippet(&SourceFile::new("t.gls", src));
    assert!(d.is_empty(), "{d:#?}");
    let ItemKind::Fn(f) = &ast.items[0].kind else { panic!() };
    match &f.body.as_ref().unwrap().stmts[0].kind {
        StmtKind::Expr(Expr { kind: ExprKind::Match { arms, .. }, .. }) => arms.clone(),
        _ => panic!("not a match"),
    }
}

/// ADR-219: an arm body may be an assignment. It is a block holding just
/// that statement, as if it were written `=> { place = value }`, but the
/// block has no braces.
#[test]
fn match_arm_assignment() {
    let src = "match a {\n    \"--ignore-case\" => ignore_case = true,\n    \"--count\" => count += 1,\n    _ => patterns.push(a),\n}";
    assert_eq!(
        ok(src),
        "(match a [\"--ignore-case\" => {(= ignore_case true)}] [\"--count\" => {(+= count 1)}] [_ => (.push patterns a)])"
    );
    // Any place and any assignment operator; guards work as usual.
    assert_eq!(
        ok("match k { 0 if on => self.items[i].n <<= 2, _ => t.0 = x }"),
        "(match k [0 if on => {(<<= (. (idx (. self items) i) n) 2)}] [_ => {(= (. t 0) x)}])"
    );
    // The assignment operator continues the line.
    assert_eq!(ok("match x {\n    0 => a =\n        1,\n}"), "(match x [0 => {(= a 1)}])");
    // Without braces the block's span is the assignment's; braces stay a
    // block of their own.
    let src = "match x {\n    0 => a = 1,\n    _ => { a = 2 },\n}";
    let arms = arms_of(src);
    let ExprKind::Block(b) = &arms[0].body.kind else { panic!() };
    let s = b.bare_assignment().expect("bare assignment");
    assert_eq!(&src[s.span.start as usize..s.span.end as usize], "a = 1");
    assert_eq!(arms[0].body.span, s.span);
    let ExprKind::Block(b) = &arms[1].body.kind else { panic!() };
    assert!(b.bare_assignment().is_none());
    // Like any body that isn't a block, it needs a comma before the next arm.
    assert_eq!(sx("match x {\n    0 => a = 1\n    _ => b = 2\n}").1, vec!["E0012"]);
    // A line break before the operator ends the arm.
    assert!(!sx("match x {\n    0 => a\n        = 1,\n}").1.is_empty());
    // The target must be a place, and `++` gets the statement's fix.
    assert_eq!(sx("match x { 0 => f() = 1, _ => {} }").1, vec!["E0014"]);
    assert_eq!(sx("match x { 0 => n++, _ => {} }"), ("(match x [0 => {(+= n 1)}] [_ => {}])".to_string(), vec!["E0008".to_string()]));
    // The `->` recovery accepts it too.
    assert_eq!(sx("match x { 0 -> a = 1, _ => {} }"), ("(match x [0 => {(= a 1)}] [_ => {}])".to_string(), vec!["E0005".to_string()]));
}

#[test]
fn syntax_errors_are_recorded() {
    let src = "fn f() {\n    let x = )\n}\n\nfn g() {\n    1\n}\n";
    let (ast, d) = parse_file(&SourceFile::new("t.gls", src));
    assert!(!d.is_empty());
    let spans: Vec<_> = d.iter().filter(|d| d.is_error()).map(|d| d.span).collect();
    assert_eq!(ast.syntax_errors, spans);
    let (ast, d) = parse_file(&SourceFile::new("t.gls", "fn g() {\n    1\n}\n"));
    assert!(d.is_empty() && ast.syntax_errors.is_empty());
}

#[test]
fn control_flow_expressions() {
    assert_eq!(ok("while i < n { i += 1 }"), "(while (< i n) {(+= i 1)})");
    assert_eq!(ok("for (k, v) in m { break }"), "(for (tuple k v) m {break})");
    assert_eq!(ok("if a { 1 } else if b { 2 } else { 3 }"), "(if a {1} (if b {2} {3}))");
    assert_eq!(ok("scope { spawn work(1) }"), "(scope {(spawn (call work 1))})");
    assert_eq!(ok("return"), "(return)");
}

// ----- literals -----

#[test]
fn number_literals() {
    assert_eq!(ok("1_000_000"), "1000000");
    assert_eq!(ok("0xff + 0o17 + 0b1010"), "(+ (+ 255 15) 10)");
    assert_eq!(ok("1.5e3"), "1500.0");
    assert_eq!(ok("1e9"), "1000000000.0");
}

#[test]
fn escapes() {
    // ADR-203: \n \r \t \\ \" \' \$ \{ \u{HEX}, in strings and chars.
    assert_eq!(ok(r#""a\n\r\t\\\"\'\$\{\u{41}""#), r#"(str "a\n\r\t\\\"'${A")"#);
    assert_eq!(ok(r"'\''"), r"'\''");
    assert_eq!(ok(r"'\r'"), r"'\r'");
    assert_eq!(sx(r#""\0""#).1, vec!["E0003"]);
    assert_eq!(sx(r#""\q""#).1, vec!["E0003"]);
    assert_eq!(sx(r"'\0'").1, vec!["E0003"]);
}

#[test]
fn interpolation() {
    assert_eq!(ok(r#""hi ${user.name}!""#), r#"(str "hi " ${(. user name)} "!")"#);
    assert_eq!(ok(r#""${f("}")} and ${m["k"]}""#), r#"(str ${(call f (str "}"))} " and " ${(idx m (str "k"))})"#);
    assert_eq!(ok(r#""${ [1, 2].map(fn(x) => { x }) }""#), r#"(str ${(.map [1 2] (fn [x] {x}))})"#);
    assert_eq!(ok(r#"r"raw ${not} \n""#), r#"(str "raw ${not} \\n")"#);
}

#[test]
fn multiline_strings() {
    let src = "let s = \"\"\"\n    <ul>\n      <li>${x}</li>\n    \"quoted\"\n\n    </ul>\n    \"\"\"";
    assert_eq!(ok(src), r#"(let s (str "<ul>\n  <li>" ${x} "</li>\n\"quoted\"\n\n</ul>"))"#);
    // Text after the opening quotes, or under-indented lines, are errors.
    assert_eq!(sx("let s = \"\"\"hi\n    \"\"\"").1, vec!["E0015"]);
    assert_eq!(sx("let s = \"\"\"\n  a\n    \"\"\"").1, vec!["E0015"]);
    // A one-line `"""..."""` is one error, and non-ASCII text after it doesn't panic.
    assert_eq!(sx("let s = \"\"\"{\"x\": 1}\"\"\"\nlet t = \"é\"").1, vec!["E0015"]);
    assert_eq!(ok("let s = \"\"\"\n    café ☕\n    \"\"\""), r#"(let s (str "café ☕"))"#);
}

// ----- recovery -----

#[test]
fn dangling_dot_gives_field_with_missing_name() {
    let (s, d) = sx("let x = foo.\nlet y = 1");
    assert_eq!(s, "(let x (. foo <missing>))\n(let y 1)");
    assert_eq!(d, vec!["E0005"]);
}

#[test]
fn errors_do_not_cascade() {
    // One bad token gives one diagnostic, and the next statements parse.
    let (s, d) = sx("let a = 1 +* 2\nlet b = 3");
    assert_eq!(d.len(), 1, "{d:?}");
    assert!(s.ends_with("(let b 3)"));
}

#[test]
fn unclosed_list_stops_at_the_next_statement() {
    let (s, d) = sx("let a = f(1, 2\nlet b = 3");
    assert_eq!(d, vec!["E0006"]);
    assert_eq!(s, "(let a (call f 1 2))\n(let b 3)");
}

// ----- declarations -----

fn items(src: &str) -> Vec<Item> {
    let file = SourceFile::new("t.gls", src);
    let (ast, diags) = parse_file(&file);
    assert!(diags.is_empty(), "{diags:#?}");
    ast.items
}

#[test]
fn function_header() {
    let it = items("/// Doc one.\n/// Doc two.\npub fn get[T: Eq + Show](self, key: T, n: Int = 3) -> Option[T] uses net, fs\n    requires n > 0\n    ensures result.is_some()\n{\n    None\n}\n");
    let ItemKind::Fn(f) = &it[0].kind else { panic!() };
    assert!(it[0].is_pub);
    assert_eq!(it[0].docs.as_ref().unwrap().text, "Doc one.\nDoc two.");
    assert_eq!(f.generics[0].bounds.iter().map(|b| b.name.as_str()).collect::<Vec<_>>(), ["Eq", "Show"]);
    assert!(f.self_param.as_ref().is_some_and(|s| !s.is_var));
    assert_eq!(f.params.len(), 2);
    assert!(f.params[1].default.is_some());
    assert_eq!(f.uses.iter().map(|u| u.name.as_str()).collect::<Vec<_>>(), ["net", "fs"]);
    assert_eq!((f.requires.len(), f.ensures.len()), (1, 1));
    assert_eq!(glass_syntax::type_to_string(f.ret.as_ref().unwrap()), "Option[T]");
}

#[test]
fn struct_enum_and_wire_names() {
    let it = items("struct User requires age >= 0 {\n    name: String as \"user_name\",\n    age: Int = 0,\n}\nenum Kind {\n    Admin as \"ADMIN\",\n    Guest(since: Int),\n}\n");
    let ItemKind::Struct(s) = &it[0].kind else { panic!() };
    assert_eq!(s.invariants.len(), 1);
    assert_eq!(s.fields[0].wire_name.as_ref().unwrap().value, "user_name");
    assert!(s.fields[1].default.is_some());
    let ItemKind::Enum(e) = &it[1].kind else { panic!() };
    assert_eq!(e.variants[0].wire_name.as_ref().unwrap().value, "ADMIN");
    assert_eq!(e.variants[1].fields.as_ref().unwrap()[0].name.name, "since");
}

#[test]
fn tests_with_inputs_and_requires() {
    // D4 and D13: `in a..b` / `a..=b` input ranges, and test `requires`.
    let it = items("test \"sorted\" for xs: List[Int], n: Int in 0..=10 requires xs.len() > 0 {\n    assert(n >= 0)\n}\n");
    let ItemKind::Test(t) = &it[0].kind else { panic!() };
    assert_eq!(t.name, "sorted");
    assert_eq!(t.inputs.len(), 2);
    assert!(t.inputs[0].range.is_none());
    assert!(t.inputs[1].range.as_ref().unwrap().inclusive);
    assert_eq!(t.requires.len(), 1);
}

#[test]
fn use_forms() {
    let it = items("use std.json\nuse std.http.{get, Response as Resp}\n");
    let ItemKind::Use(u) = &it[1].kind else { panic!() };
    assert_eq!(u.path.to_dotted(), "std.http");
    let names: Vec<_> = u.items.as_ref().unwrap().iter().map(|i| (i.name.name.clone(), i.alias.as_ref().map(|a| a.name.clone()))).collect();
    assert_eq!(names, [("get".to_string(), None), ("Response".to_string(), Some("Resp".to_string()))]);
}

#[test]
fn impl_blocks_and_consts() {
    let it = items("const MAX: Int = 10\nimpl Point {\n    const ORIGIN: Point = Point { x: 0, y: 0 }\n    fn moved(var self, dx: Int) {\n        self.x += dx\n    }\n}\n");
    let ItemKind::Impl(i) = &it[1].kind else { panic!() };
    assert_eq!(i.members.len(), 2);
    let ItemKind::Fn(f) = &i.members[1].kind else { panic!() };
    assert!(f.self_param.as_ref().unwrap().is_var);
}

#[test]
fn outline_mode_allows_bodiless_declarations() {
    let src = "fn len(self) -> Int\nconst PI: Float\nimpl List[T] {\n    fn push(var self, x: T)\n}\n";
    let (ast, d) = parse_outline(&SourceFile::new("o.gls", src));
    assert!(d.is_empty(), "{d:#?}");
    assert_eq!(ast.items.len(), 3);
    // The same text is an error in a normal file.
    let (_, d) = parse_file(&SourceFile::new("n.gls", src));
    assert!(!d.is_empty());
}

/// A field named with a keyword is reported as one: not as a misplaced struct invariant
/// (`requires`) or the start of a test item (`test`), and the struct still parses.
#[test]
fn keyword_field_names_are_reported_as_names() {
    let src = "struct P {\n    requires: List[String],\n    test: Int,\n    name: String,\n}\n\nfn f() -> Int {\n    1\n}\n";
    let (ast, d) = parse_file(&SourceFile::new("k.gls", src));
    let msgs: Vec<&str> = d.iter().map(|d| d.message.as_str()).collect();
    assert_eq!(
        msgs,
        vec!["expected a field name, found the keyword `requires`", "expected a field name, found the keyword `test`"],
        "{d:#?}"
    );
    assert_eq!(ast.items.len(), 2);
}

#[test]
fn ids_are_dense() {
    let file = SourceFile::new("t.gls", "fn f(x: Int) -> Int {\n    let y = x + 1\n    match y { 0 => 1, n => n }\n}\n");
    let (ast, d) = parse_file(&file);
    assert!(d.is_empty());
    struct Ids(Vec<u32>, Vec<u32>);
    impl glass_syntax::visit::Visitor for Ids {
        fn visit_expr(&mut self, e: &Expr) {
            self.0.push(e.id.0);
            glass_syntax::visit::walk_expr(self, e);
        }
        fn visit_pat(&mut self, p: &Pat) {
            self.1.push(p.id.0);
            glass_syntax::visit::walk_pat(self, p);
        }
    }
    let mut ids = Ids(Vec::new(), Vec::new());
    glass_syntax::visit::walk_file(&mut ids, &ast);
    ids.0.sort();
    ids.1.sort();
    assert_eq!(ids.0, (0..ast.expr_count).collect::<Vec<_>>());
    assert_eq!(ids.1, (0..ast.pat_count).collect::<Vec<_>>());
}

#[test]
fn examples_parse_cleanly() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples");
    let mut n = 0;
    for e in std::fs::read_dir(&dir).unwrap().flatten() {
        let p = e.path();
        if p.extension().is_some_and(|x| x == "gls") {
            let file = SourceFile::new(p.display().to_string(), std::fs::read_to_string(&p).unwrap());
            let (_, d) = parse_file(&file);
            assert!(d.is_empty(), "{}: {d:#?}", p.display());
            n += 1;
        }
    }
    assert!(n >= 2);
}
