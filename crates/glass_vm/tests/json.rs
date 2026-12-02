//! `std.json`, `std.csv` and `std.cli` through the type metadata.

mod common;
use common::*;
use glass_ir::*;
use glass_vm::Value;

struct Types {
    user: TypeId,
    shape: TypeId,
    lu: TypeId,
    json_err: TypeId,
}

fn types(m: &mut Module) -> Types {
    let ls = m.types.list(TypeId::STRING);
    let oi = m.types.option(TypeId::INT);
    let user = m.types.new_struct(
        "User",
        vec![
            FieldDef::new("name", TypeId::STRING),
            FieldDef::new("created_at", TypeId::STRING).wire("createdAt"),
            FieldDef::new("tags", ls),
            FieldDef::new("age", oi),
            FieldDef::new("admin", TypeId::BOOL)
                .wire("isAdmin")
                .default(Const::Bool(false)),
        ],
    );
    let shape = m.types.new_enum(
        "Shape",
        vec![
            VariantDef::new("Circle", vec![FieldDef::new("radius", TypeId::FLOAT)]).wire("circle"),
            VariantDef::new("Square", vec![FieldDef::new("side", TypeId::FLOAT)]).wire("square"),
        ],
    );
    let lu = m.types.list(user);
    let json_err = m.types.std(StdType::JsonError);
    Types {
        user,
        shape,
        lu,
        json_err,
    }
}

#[test]
fn struct_with_wire_names_round_trips() {
    let mut m = Module::new();
    let t = types(&mut m);
    let res = m.types.result(t.lu, t.json_err);
    // fn main() -> String { let u = User {...}; let text = json.encode([u]); let back: List[User] = json.decode(text)?; ... }
    let main = m.declare_fn("main", &[], TypeId::STRING);
    {
        let mut b = m.build(main);
        let tags = b.list(TypeId::STRING, vec!["a".into(), "b\"q".into()]);
        let age = b.none(TypeId::INT);
        let u = b.make_struct(
            t.user,
            vec![
                "Ada".into(),
                "2026-01-01".into(),
                tags.into(),
                age.into(),
                true.into(),
            ],
        );
        let us = b.list(t.user, vec![u.into()]);
        let text = b.intrinsic(Intrinsic::JsonEncode, vec![us.into(), "type".into()]);
        let back = b.intrinsic_typed(Intrinsic::JsonDecode, vec![text.into(), "type".into()], res);
        let ok = b.ok(us, t.json_err);
        let same = b.binary(BinOp::Eq, back, ok);
        let s = b.interp(vec![sh(text), lit(" "), sh(same)]);
        b.ret(s);
        b.finish();
    }
    let mut vm = vm(m);
    assert_eq!(
        vm.call(main, vec![]).unwrap().as_str(),
        r#"[{"name":"Ada","createdAt":"2026-01-01","tags":["a","b\"q"],"age":null,"isAdmin":true}] true"#
    );
}

fn decode_users(text: &str) -> String {
    let mut m = Module::new();
    let t = types(&mut m);
    let res = m.types.result(t.lu, t.json_err);
    let main = m.declare_fn("main", &[("text", TypeId::STRING)], TypeId::STRING);
    {
        let mut b = m.build(main);
        let text = b.param(0);
        let r = b.intrinsic_typed(Intrinsic::JsonDecode, vec![text.into(), "type".into()], res);
        let s = b.show(r);
        b.ret(s);
        b.finish();
    }
    let mut vm = vm(m);
    vm.call(main, vec![Value::str(text)])
        .unwrap()
        .as_str()
        .to_string()
}

#[test]
fn decoding_is_lenient_about_optional_data_and_strict_about_types() {
    // Missing Option and defaulted fields, unknown keys, and an integral float for an Int.
    assert_eq!(
        decode_users(r#"[{"name":"A","createdAt":"x","tags":[],"age":8.0,"extra":1}]"#),
        r#"Ok([User { name: "A", created_at: "x", tags: [], age: Some(8), admin: false }])"#
    );
    assert_eq!(
        decode_users(r#"[{"name":"A","createdAt":"x","tags":[], "age": 8.5}]"#),
        r#"Err(JsonError.Shape(path: "$[0].age", expected: "an Int", found: "number 8.5"))"#
    );
    assert_eq!(
        decode_users(r#"[{"name":"A","tags":[]}]"#),
        r#"Err(JsonError.Shape(path: "$[0].createdAt", expected: "a String", found: "missing"))"#
    );
    assert!(decode_users("[1,").starts_with("Err(JsonError.Syntax(line: 1"));
}

#[test]
fn enums_use_the_tag_key_and_wire_names() {
    let mut m = Module::new();
    let t = types(&mut m);
    let ls = m.types.list(t.shape);
    let res = m.types.result(ls, t.json_err);
    let main = m.declare_fn("main", &[], TypeId::STRING);
    {
        let mut b = m.build(main);
        let c = b.make_variant(t.shape, 0, vec![1.5.into()]);
        let s = b.make_variant(t.shape, 1, vec![2.0.into()]);
        let xs = b.list(t.shape, vec![c.into(), s.into()]);
        let text = b.intrinsic(Intrinsic::JsonEncode, vec![xs.into(), "kind".into()]);
        let back = b.intrinsic_typed(Intrinsic::JsonDecode, vec![text.into(), "kind".into()], res);
        let bad = b.intrinsic_typed(
            Intrinsic::JsonDecode,
            vec![r#"[{"kind":"hex"}]"#.into(), "kind".into()],
            res,
        );
        let out = b.interp(vec![sh(text), lit(" "), sh(back), lit(" "), sh(bad)]);
        b.ret(out);
        b.finish();
    }
    let mut vm = vm(m);
    assert_eq!(
        vm.call(main, vec![]).unwrap().as_str(),
        r#"[{"kind":"circle","radius":1.5},{"kind":"square","side":2.0}] Ok([Shape.Circle(radius: 1.5), Shape.Square(side: 2.0)]) Err(JsonError.Shape(path: "$[0].kind", expected: "one of circle, square", found: "string \"hex\""))"#
    );
}

#[test]
fn maps_json_values_and_pretty_printing() {
    let mut m = Module::new();
    let t = types(&mut m);
    let _ = t;
    let mi = m.types.map(TypeId::STRING, TypeId::INT);
    let mk = m.types.map(TypeId::INT, TypeId::STRING);
    let jv = m.types.std(StdType::JsonValue);
    let je = m.types.std(StdType::JsonError);
    let rj = m.types.result(jv, je);
    let main = m.declare_fn("main", &[], TypeId::STRING);
    {
        let mut b = m.build(main);
        let a = b.map(
            TypeId::STRING,
            TypeId::INT,
            vec![("b".into(), 1.into()), ("a".into(), 2.into())],
        );
        let k = b.map(TypeId::INT, TypeId::STRING, vec![(1.into(), "x".into())]);
        let ta = b.intrinsic(Intrinsic::JsonEncode, vec![a.into(), "type".into()]);
        let tk = b.intrinsic(Intrinsic::JsonEncode, vec![k.into(), "type".into()]);
        let pretty = b.intrinsic(Intrinsic::JsonEncodePretty, vec![a.into(), "type".into()]);
        let v = b.intrinsic_typed(
            Intrinsic::JsonDecode,
            vec![r#"{"n": [1, 2.5, null, true, "s"]}"#.into(), "type".into()],
            rj,
        );
        let out = b.interp(vec![
            sh(ta),
            lit(" "),
            sh(tk),
            lit(" "),
            sh(pretty),
            lit(" "),
            sh(v),
        ]);
        b.ret(out);
        b.finish();
        let _ = (mi, mk);
    }
    let mut vm = vm(m);
    assert_eq!(
        vm.call(main, vec![]).unwrap().as_str(),
        "{\"b\":1,\"a\":2} [[1,\"x\"]] {\n  \"b\": 1,\n  \"a\": 2\n} Ok(Value.Object(fields: [\"n\": Value.Array(items: \
         [Value.Number(value: 1.0), Value.Number(value: 2.5), Value.Null, Value.Bool(value: true), Value.Text(value: \"s\")])]))"
    );
}

#[test]
fn decoding_checks_invariants() {
    let mut m = Module::new();
    let range = m.types.new_struct(
        "Span",
        vec![
            FieldDef::new("lo", TypeId::INT),
            FieldDef::new("hi", TypeId::INT),
        ],
    );
    let inv = m.declare(
        FnSig::new(
            "Span.invariant#0",
            vec![("self".into(), range)],
            TypeId::BOOL,
        )
        .kind(FuncKind::Contract),
    );
    {
        let mut b = m.build(inv);
        let s = b.param(0);
        let lo = b.field(s, 0);
        let hi = b.field(s, 1);
        let ok = b.binary(BinOp::LeInt, lo, hi);
        b.ret(ok);
        b.finish();
    }
    m.types.add_invariant(range, "lo <= hi", inv);
    let lr = m.types.list(range);
    let je = m.types.std(StdType::JsonError);
    let res = m.types.result(lr, je);
    let main = m.declare_fn("main", &[("text", TypeId::STRING)], TypeId::STRING);
    {
        let mut b = m.build(main);
        let text = b.param(0);
        let r = b.intrinsic_typed(Intrinsic::JsonDecode, vec![text.into(), "type".into()], res);
        let s = b.show(r);
        b.ret(s);
        b.finish();
    }
    let mut vm = vm(m);
    let ok = vm
        .call(main, vec![Value::str(r#"[{"lo":1,"hi":2}]"#)])
        .unwrap();
    assert_eq!(ok.as_str(), "Ok([Span { lo: 1, hi: 2 }])");
    let bad = vm
        .call(
            main,
            vec![Value::str(r#"[{"lo":1,"hi":2},{"lo":5,"hi":2}]"#)],
        )
        .unwrap();
    assert_eq!(
        bad.as_str(),
        r#"Err(JsonError.Invariant(path: "$[1]", detail: "invariant `lo <= hi` of `Span` failed"))"#
    );
}

#[test]
fn csv_decode_and_encode() {
    let mut m = Module::new();
    let of = m.types.option(TypeId::FLOAT);
    let row = m.types.new_struct(
        "Row",
        vec![
            FieldDef::new("name", TypeId::STRING),
            FieldDef::new("qty", TypeId::INT),
            FieldDef::new("price", of).wire("unit price"),
            FieldDef::new("ok", TypeId::BOOL).default(Const::Bool(true)),
        ],
    );
    let lr = m.types.list(row);
    let ce = m.types.std(StdType::CsvError);
    let res = m.types.result(lr, ce);
    let main = m.declare_fn("main", &[("text", TypeId::STRING)], TypeId::STRING);
    {
        let mut b = m.build(main);
        let text = b.param(0);
        let r = b.intrinsic_typed(Intrinsic::CsvDecode, vec![text.into()], res);
        let empty = b.list(row, vec![]);
        let rows = b.intrinsic(Intrinsic::ResultUnwrapOr, vec![r.into(), empty.into()]);
        let back = b.intrinsic(Intrinsic::CsvEncode, vec![rows.into()]);
        let s = b.interp(vec![sh(r), lit("|"), sh(back)]);
        b.ret(s);
        b.finish();
    }
    let mut vm = vm(m);
    let out = vm
        .call(
            main,
            vec![Value::str("name,qty,unit price\n\"a, b\",2,1.5\nc,3,\n")],
        )
        .unwrap();
    assert_eq!(
        out.as_str(),
        "Ok([Row { name: \"a, b\", qty: 2, price: Some(1.5), ok: true }, Row { name: \"c\", qty: 3, price: None, ok: true }])|\
         name,qty,unit price,ok\n\"a, b\",2,1.5,true\nc,3,,true\n"
    );
    let bad = vm
        .call(main, vec![Value::str("name,qty,unit price\na,x,1\n")])
        .unwrap();
    assert!(
        bad.as_str()
            .starts_with("Err(CsvError.Field(line: 2, column: \"qty\""),
        "{}",
        bad.as_str()
    );
}

#[test]
fn cli_parse_fills_a_struct() {
    let mut m = Module::new();
    let ls = m.types.list(TypeId::STRING);
    let oi = m.types.option(TypeId::INT);
    let opts = m.types.new_struct(
        "Options",
        vec![
            FieldDef::new("input", TypeId::STRING).doc("The file to read"),
            FieldDef::new("skip_blank", TypeId::BOOL),
            FieldDef::new("limit", oi),
            FieldDef::new("sep", TypeId::STRING).default(Const::Str(",".into())),
            FieldDef::new("rest", ls),
        ],
    );
    let ce = m.types.std(StdType::CliError);
    let res = m.types.result(opts, ce);
    let main = m.declare_fn("main", &[("args", ls)], TypeId::STRING);
    {
        let mut b = m.build(main);
        let args = b.param(0);
        let r = b.intrinsic_typed(Intrinsic::CliParse, vec![args.into()], res);
        let s = b.show(r);
        b.ret(s);
        b.finish();
    }
    let mut vm = vm(m);
    let args = |xs: &[&str]| vec![Value::list(xs.iter().map(|s| Value::str(*s)).collect())];
    let out = vm
        .call(
            main,
            args(&["--input", "a.csv", "--skip-blank", "--limit=5", "x", "y"]),
        )
        .unwrap();
    assert_eq!(
        out.as_str(),
        "Ok(Options { input: \"a.csv\", skip_blank: true, limit: Some(5), sep: \",\", rest: [\"x\", \"y\"] })"
    );
    let out = vm.call(main, args(&["--limit", "5"])).unwrap();
    assert_eq!(out.as_str(), "Err(CliError.Missing(flag: \"--input\"))");
    let out = vm
        .call(main, args(&["--input", "a", "--limit", "many"]))
        .unwrap();
    assert_eq!(
        out.as_str(),
        "Err(CliError.Invalid(flag: \"--limit\", detail: \"expected an Int, found \\\"many\\\"\"))"
    );
    let out = vm.call(main, args(&["--nope"])).unwrap();
    assert_eq!(out.as_str(), "Err(CliError.Unknown(flag: \"--nope\"))");
    match vm.call(main, args(&["--help"])) {
        Err(glass_vm::Failure::Exit(0)) => {}
        other => panic!("expected exit(0), got {other:?}"),
    }
    let help = stdout(&vm);
    assert!(
        help.contains("--input <String>") && help.contains("The file to read (required)"),
        "{help}"
    );
}
