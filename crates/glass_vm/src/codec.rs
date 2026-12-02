//! `std.json`, `std.csv` and `std.cli`, driven by the IR's type metadata (field names, wire
//! names, defaults, docs, variants, invariants).
//!
//! JSON mapping (ADR-123): structs are objects keyed by wire names in field order; enums are
//! objects whose tag key holds the variant's wire name, next to the payload fields; `Option`
//! is `null` or the value; `Map[String, V]` is an object and other maps are arrays of
//! `[key, value]` pairs; tuples, lists, sets and `Bytes` are arrays; `Char` is a
//! one-character string; `()` is `null`; `json.Value` maps directly. Decoding accepts a
//! missing or `null` key for an `Option` field, uses defaults for missing keys, ignores
//! unknown keys, and then checks struct invariants (innermost first).

use crate::compile::const_value;
use crate::native::{DecodeCheck, DecodeChecks, Native};
use crate::value::{MapObj, SetObj, Value};
use crate::vm::IOut;
use glass_ir::{BuiltinEnum, FieldDef, StructDef, Type, TypeId, TypeTable, OPTION_SOME};
use glass_runtime::csv::{self, CsvError, CsvWriter};
use glass_runtime::json::{self, JsonError, JsonPath, JsonValue, JsonWriter};
use glass_runtime::show;

pub(crate) fn json_err(e: JsonError) -> Value {
    match e {
        JsonError::Syntax { line, col, detail } => Value::variant(
            0,
            vec![Value::Int(line), Value::Int(col), Value::str(detail)],
        ),
        JsonError::Shape {
            path,
            expected,
            found,
        } => Value::variant(
            1,
            vec![Value::str(path), Value::str(expected), Value::str(found)],
        ),
        JsonError::Invariant { path, detail } => {
            Value::variant(2, vec![Value::str(path), Value::str(detail)])
        }
    }
}

pub(crate) fn csv_err(e: CsvError) -> Value {
    match e {
        CsvError::Syntax { line, detail } => {
            Value::variant(0, vec![Value::Int(line), Value::str(detail)])
        }
        CsvError::Field {
            line,
            column,
            detail,
        } => Value::variant(
            1,
            vec![Value::Int(line), Value::str(column), Value::str(detail)],
        ),
    }
}

// ---------------------------------------------------------------------------------------
// JSON encoding

enum J<'a> {
    V(&'a Value, TypeId),
    BeginArr,
    EndArr,
    EndObj,
    Key(&'a str),
}

/// `json.encode` / `json.encode_pretty`. Iterative.
pub(crate) fn json_encode(
    types: &TypeTable,
    v: &Value,
    ty: TypeId,
    tag: &str,
    pretty: bool,
) -> String {
    let mut w = if pretty {
        JsonWriter::pretty()
    } else {
        JsonWriter::compact()
    };
    let mut stack: Vec<J> = vec![J::V(v, ty)];
    while let Some(item) = stack.pop() {
        let (v, ty) = match item {
            J::BeginArr => {
                w.begin_array();
                continue;
            }
            J::EndArr => {
                w.end_array();
                continue;
            }
            J::EndObj => {
                w.end_object();
                continue;
            }
            J::Key(k) => {
                w.key(k);
                continue;
            }
            J::V(v, ty) => (v, ty),
        };
        match (v, types.get(ty)) {
            (Value::Unit, _) => w.null(),
            (Value::Bool(b), _) => w.bool(*b),
            (Value::Int(i), _) => w.int(*i),
            (Value::Float(f), _) => w.float(*f),
            (Value::Char(c), _) => w.string(c.encode_utf8(&mut [0; 4])),
            (Value::Str(s), _) => w.string(s.as_str()),
            (Value::Bytes(b), _) => {
                w.begin_array();
                for x in b.as_slice() {
                    w.int(*x as i64);
                }
                w.end_array();
            }
            (Value::List(o), t) => {
                let e = match t {
                    Type::List(e) => *e,
                    _ => ty,
                };
                w.begin_array();
                stack.push(J::EndArr);
                stack.extend(o.0.iter().rev().map(|x| J::V(x, e)));
            }
            (Value::Set(s), t) => {
                let e = match t {
                    Type::Set(e) => *e,
                    _ => ty,
                };
                w.begin_array();
                stack.push(J::EndArr);
                stack.extend(s.iter().rev().map(|x| J::V(x, e)));
            }
            (Value::Map(m), Type::Map(kt, vt)) => {
                if *kt == TypeId::STRING {
                    w.begin_object();
                    stack.push(J::EndObj);
                    for (k, x) in m.iter().rev() {
                        stack.push(J::V(x, *vt));
                        stack.push(J::Key(k.as_str()));
                    }
                } else {
                    w.begin_array();
                    stack.push(J::EndArr);
                    for (k, x) in m.iter().rev() {
                        stack.push(J::EndArr);
                        stack.push(J::V(x, *vt));
                        stack.push(J::V(k, *kt));
                        stack.push(J::BeginArr);
                    }
                }
            }
            (Value::Record(o), Type::Tuple(es)) => {
                w.begin_array();
                stack.push(J::EndArr);
                stack.extend(o.0.iter().zip(es.iter()).rev().map(|(x, t)| J::V(x, *t)));
            }
            (Value::Record(o), Type::Struct(_)) => {
                let d = types.struct_def(ty);
                w.begin_object();
                stack.push(J::EndObj);
                for (x, f) in o.0.iter().zip(d.fields.iter()).rev() {
                    stack.push(J::V(x, f.ty));
                    stack.push(J::Key(f.wire_name()));
                }
            }
            (Value::Enum(t, p), Type::Enum(_)) => {
                let d = types.enum_def(ty);
                let fields = p.as_ref().map_or(&[][..], |p| &p.0[..]);
                match d.builtin {
                    Some(BuiltinEnum::Option) => {
                        if *t == OPTION_SOME {
                            stack.push(J::V(&fields[0], d.variants[1].fields[0].ty));
                        } else {
                            w.null();
                        }
                    }
                    Some(BuiltinEnum::JsonValue) => match t {
                        0 => w.null(),
                        1 => w.bool(fields[0].as_bool()),
                        2 => {
                            let f = fields[0].as_float();
                            if f.fract() == 0.0 && f.abs() < 9.0e15 {
                                w.int(f as i64)
                            } else {
                                w.float(f)
                            }
                        }
                        3 => w.string(fields[0].as_str()),
                        _ => stack.push(J::V(&fields[0], d.variants[*t as usize].fields[0].ty)),
                    },
                    _ => {
                        let var = &d.variants[*t as usize];
                        w.begin_object();
                        w.key(tag);
                        w.string(var.wire_name());
                        stack.push(J::EndObj);
                        for (x, f) in fields.iter().zip(var.fields.iter()).rev() {
                            stack.push(J::V(x, f.ty));
                            stack.push(J::Key(f.wire_name()));
                        }
                    }
                }
            }
            _ => w.null(),
        }
    }
    w.finish()
}

// ---------------------------------------------------------------------------------------
// JSON decoding

struct Decoder<'t> {
    types: &'t TypeTable,
    tag: &'t str,
    checks: Vec<DecodeCheck>,
}

fn kind_name(types: &TypeTable, ty: TypeId) -> String {
    match types.get(ty) {
        Type::Unit => "null".into(),
        Type::Bool => "a Bool".into(),
        Type::Int => "an Int".into(),
        Type::Float => "a Float".into(),
        Type::Char => "a one-character string".into(),
        Type::String => "a String".into(),
        Type::Bytes => "an array of bytes".into(),
        Type::List(_) | Type::Set(_) | Type::Tuple(_) => "an array".into(),
        Type::Map(k, _) if *k == TypeId::STRING => "an object".into(),
        Type::Map(..) => "an array of [key, value] pairs".into(),
        Type::Struct(_) | Type::Enum(_) => "an object".into(),
        _ => types.display(ty),
    }
}

impl Decoder<'_> {
    fn shape(&self, path: &JsonPath, ty: TypeId, found: Option<&JsonValue>) -> JsonError {
        JsonError::shape(path, kind_name(self.types, ty), found)
    }

    fn field_value(
        &mut self,
        f: &FieldDef,
        obj: &indexmap::IndexMap<String, JsonValue>,
        path: &mut JsonPath,
    ) -> Result<Value, JsonError> {
        let key = f.wire_name();
        let is_opt = self.types.is_option(f.ty);
        match obj.get(key) {
            Some(JsonValue::Null) if is_opt => Ok(Value::none()),
            Some(jv) => {
                path.push_key(key);
                let v = self.decode(f.ty, jv, path)?;
                path.pop();
                Ok(v)
            }
            None if is_opt => Ok(Value::none()),
            None => match &f.default {
                Some(c) => Ok(const_value(c)),
                None => {
                    path.push_key(key);
                    let e = self.shape(path, f.ty, None);
                    path.pop();
                    Err(e)
                }
            },
        }
    }

    fn decode(
        &mut self,
        ty: TypeId,
        jv: &JsonValue,
        path: &mut JsonPath,
    ) -> Result<Value, JsonError> {
        let types = self.types;
        let bad = |me: &Self, path: &JsonPath| Err(me.shape(path, ty, Some(jv)));
        match types.get(ty) {
            Type::Unit => match jv {
                JsonValue::Null => Ok(Value::Unit),
                _ => bad(self, path),
            },
            Type::Bool => match jv {
                JsonValue::Bool(b) => Ok(Value::Bool(*b)),
                _ => bad(self, path),
            },
            Type::Int => match jv.as_int() {
                Some(i) => Ok(Value::Int(i)),
                None => bad(self, path),
            },
            Type::Float => match jv {
                JsonValue::Int(i) => Ok(Value::Float(*i as f64)),
                JsonValue::Float(f) => Ok(Value::Float(*f)),
                _ => bad(self, path),
            },
            Type::Char => match jv {
                JsonValue::String(s) if s.chars().count() == 1 => {
                    Ok(Value::Char(s.chars().next().expect("one char")))
                }
                _ => bad(self, path),
            },
            Type::String => match jv {
                JsonValue::String(s) => Ok(Value::str(s.clone())),
                _ => bad(self, path),
            },
            Type::Bytes => match jv {
                JsonValue::Array(items) => {
                    let mut out = Vec::with_capacity(items.len());
                    for (i, x) in items.iter().enumerate() {
                        match x.as_int().and_then(|b| u8::try_from(b).ok()) {
                            Some(b) => out.push(b),
                            None => {
                                path.push_index(i);
                                let e = JsonError::shape(path, "a byte (0..=255)", Some(x));
                                path.pop();
                                return Err(e);
                            }
                        }
                    }
                    Ok(Value::Bytes(glass_runtime::GlassBytes::from_vec(out)))
                }
                _ => bad(self, path),
            },
            Type::List(e) | Type::Set(e) => {
                let JsonValue::Array(items) = jv else {
                    return bad(self, path);
                };
                let e = *e;
                let mut out = Vec::with_capacity(items.len());
                for (i, x) in items.iter().enumerate() {
                    path.push_index(i);
                    out.push(self.decode(e, x, path)?);
                    path.pop();
                }
                if matches!(types.get(ty), Type::Set(_)) {
                    Ok(Value::set(out.into_iter().collect::<SetObj>()))
                } else {
                    Ok(Value::list(out))
                }
            }
            Type::Tuple(es) => {
                let JsonValue::Array(items) = jv else {
                    return bad(self, path);
                };
                if items.len() != es.len() {
                    return Err(JsonError::shape(
                        path,
                        format!("an array of {} items", es.len()),
                        Some(jv),
                    ));
                }
                let es = es.clone();
                let mut out = Vec::with_capacity(es.len());
                for (i, (x, t)) in items.iter().zip(es.iter()).enumerate() {
                    path.push_index(i);
                    out.push(self.decode(*t, x, path)?);
                    path.pop();
                }
                Ok(Value::record(out))
            }
            Type::Map(kt, vt) => {
                let (kt, vt) = (*kt, *vt);
                let mut m = MapObj::default();
                if kt == TypeId::STRING {
                    let JsonValue::Object(obj) = jv else {
                        return bad(self, path);
                    };
                    for (k, x) in obj {
                        path.push_key(k);
                        let v = self.decode(vt, x, path)?;
                        path.pop();
                        m.insert(Value::str(k.clone()), v);
                    }
                } else {
                    let JsonValue::Array(items) = jv else {
                        return bad(self, path);
                    };
                    for (i, pair) in items.iter().enumerate() {
                        path.push_index(i);
                        let JsonValue::Array(kv) = pair else {
                            return Err(JsonError::shape(path, "a [key, value] pair", Some(pair)));
                        };
                        if kv.len() != 2 {
                            return Err(JsonError::shape(path, "a [key, value] pair", Some(pair)));
                        }
                        path.push_index(0);
                        let k = self.decode(kt, &kv[0], path)?;
                        path.pop();
                        path.push_index(1);
                        let v = self.decode(vt, &kv[1], path)?;
                        path.pop();
                        path.pop();
                        m.insert(k, v);
                    }
                }
                Ok(Value::map(m))
            }
            Type::Struct(_) => {
                let JsonValue::Object(obj) = jv else {
                    return bad(self, path);
                };
                let d: &StructDef = types.struct_def(ty);
                let mut out = Vec::with_capacity(d.fields.len());
                for f in &d.fields {
                    out.push(self.field_value(f, obj, path)?);
                }
                let v = Value::record(out);
                for inv in &d.invariants {
                    self.checks.push(DecodeCheck {
                        path: path.to_string(),
                        value: v.clone(),
                        func: inv.func,
                        clause: inv.clause.clone(),
                        type_name: d.name.clone(),
                        line: 0,
                    });
                }
                Ok(v)
            }
            Type::Enum(_) => {
                let d = types.enum_def(ty);
                match d.builtin {
                    Some(BuiltinEnum::Option) => match jv {
                        JsonValue::Null => Ok(Value::none()),
                        _ => Ok(Value::some(self.decode(
                            d.variants[1].fields[0].ty,
                            jv,
                            path,
                        )?)),
                    },
                    Some(BuiltinEnum::JsonValue) => Ok(json_value_to_glass(types, ty, jv)),
                    _ => {
                        let JsonValue::Object(obj) = jv else {
                            return bad(self, path);
                        };
                        let tag = self.tag;
                        let Some(tv) = obj.get(tag) else {
                            path.push_key(tag);
                            let e = JsonError::shape(
                                path,
                                format!("a `{tag}` key naming a {} variant", d.name),
                                None,
                            );
                            path.pop();
                            return Err(e);
                        };
                        let name = tv.as_str().unwrap_or("");
                        let Some(vi) = d.variants.iter().position(|v| v.wire_name() == name) else {
                            path.push_key(tag);
                            let names: Vec<&str> =
                                d.variants.iter().map(|v| v.wire_name()).collect();
                            let e = JsonError::shape(
                                path,
                                format!("one of {}", names.join(", ")),
                                Some(tv),
                            );
                            path.pop();
                            return Err(e);
                        };
                        let var = &d.variants[vi];
                        let mut out = Vec::with_capacity(var.fields.len());
                        for f in &var.fields {
                            out.push(self.field_value(f, obj, path)?);
                        }
                        Ok(Value::variant(vi as u32, out))
                    }
                }
            }
            _ => bad(self, path),
        }
    }
}

/// A parsed JSON tree as a Glass `json.Value`. Iterative.
fn json_value_to_glass(types: &TypeTable, ty: TypeId, jv: &JsonValue) -> Value {
    let _ = types.enum_def(ty);
    enum W<'a> {
        Visit(&'a JsonValue),
        Array(usize),
        Object(Vec<&'a str>),
    }
    let mut work = vec![W::Visit(jv)];
    let mut out: Vec<Value> = Vec::new();
    while let Some(w) = work.pop() {
        match w {
            W::Visit(v) => match v {
                JsonValue::Null => out.push(Value::variant(0, vec![])),
                JsonValue::Bool(b) => out.push(Value::variant(1, vec![Value::Bool(*b)])),
                JsonValue::Int(i) => out.push(Value::variant(2, vec![Value::Float(*i as f64)])),
                JsonValue::Float(f) => out.push(Value::variant(2, vec![Value::Float(*f)])),
                JsonValue::String(s) => out.push(Value::variant(3, vec![Value::str(s.clone())])),
                JsonValue::Array(items) => {
                    work.push(W::Array(items.len()));
                    work.extend(items.iter().rev().map(W::Visit));
                }
                JsonValue::Object(obj) => {
                    work.push(W::Object(obj.keys().map(String::as_str).collect()));
                    work.extend(obj.values().rev().map(W::Visit));
                }
            },
            W::Array(n) => {
                let items = out.split_off(out.len() - n);
                out.push(Value::variant(4, vec![Value::list(items)]));
            }
            W::Object(keys) => {
                let vals = out.split_off(out.len() - keys.len());
                let m: MapObj = keys.into_iter().map(|k| Value::str(k)).zip(vals).collect();
                out.push(Value::variant(5, vec![Value::map(m)]));
            }
        }
    }
    out.pop().expect("one value")
}

/// `json.decode(text, tag)` into `ret = Result[T, JsonError]`.
pub(crate) fn json_decode(types: &TypeTable, text: &str, tag: &str, ret: TypeId) -> IOut {
    let target = types.result_parts(ret).map_or(ret, |p| p.0);
    let jv = match json::parse(text) {
        Ok(v) => v,
        Err(e) => return IOut::Val(Value::err(json_err(e))),
    };
    let mut d = Decoder {
        types,
        tag,
        checks: Vec::new(),
    };
    let mut path = JsonPath::root();
    match d.decode(target, &jv, &mut path) {
        Err(e) => IOut::Val(Value::err(json_err(e))),
        Ok(v) if d.checks.is_empty() => IOut::Val(Value::ok(v)),
        Ok(v) => IOut::Native(Box::new(Native::DecodeChecks(Box::new(DecodeChecks {
            result: v,
            checks: d.checks,
            next: 0,
            csv: false,
        })))),
    }
}

// ---------------------------------------------------------------------------------------
// CSV

fn csv_cell(
    line: i64,
    column: &str,
    cell: &str,
    ty: TypeId,
    types: &TypeTable,
) -> Result<Value, CsvError> {
    if let Some(inner) = types.option_inner(ty) {
        if csv::cell_is_none(cell) {
            return Ok(Value::none());
        }
        return Ok(Value::some(csv_cell(line, column, cell, inner, types)?));
    }
    Ok(match types.get(ty) {
        Type::String => Value::str(cell),
        Type::Int => Value::Int(csv::cell_int(line, column, cell)?),
        Type::Float => Value::Float(csv::cell_float(line, column, cell)?),
        Type::Bool => Value::Bool(csv::cell_bool(line, column, cell)?),
        _ => {
            return Err(CsvError::Field {
                line,
                column: column.to_string(),
                detail: format!("CSV can't hold a {}", types.display(ty)),
            })
        }
    })
}

/// `csv.decode(text)` into `ret = Result[List[T], CsvError]`.
pub(crate) fn csv_decode(types: &TypeTable, text: &str, ret: TypeId) -> IOut {
    let list_ty = types.result_parts(ret).map_or(ret, |p| p.0);
    let row_ty = types.list_elem(list_ty).unwrap_or(list_ty);
    let fail = |e: CsvError| IOut::Val(Value::err(csv_err(e)));
    let table = match csv::parse_table(text) {
        Ok(t) => t,
        Err(e) => return fail(e),
    };
    if !matches!(types.get(row_ty), Type::Struct(_)) {
        return fail(CsvError::Syntax {
            line: 1,
            detail: format!("csv.decode needs a struct, not {}", types.display(row_ty)),
        });
    }
    let d = types.struct_def(row_ty);
    if table.header.is_empty() && table.rows.is_empty() {
        return IOut::Val(Value::ok(Value::list(Vec::new())));
    }
    let mut cols = Vec::with_capacity(d.fields.len());
    for f in &d.fields {
        let c = table.column(f.wire_name());
        if c.is_none() && !types.is_option(f.ty) && f.default.is_none() {
            return fail(table.missing_column(f.wire_name()));
        }
        cols.push(c);
    }
    let mut rows = Vec::with_capacity(table.rows.len());
    let mut checks = Vec::new();
    for rec in &table.rows {
        let mut out = Vec::with_capacity(d.fields.len());
        for (f, c) in d.fields.iter().zip(cols.iter()) {
            let v = match c {
                Some(i) => match csv_cell(rec.line, f.wire_name(), &rec.fields[*i], f.ty, types) {
                    Ok(v) => v,
                    Err(e) => return fail(e),
                },
                None => match &f.default {
                    Some(k) => const_value(k),
                    None => Value::none(),
                },
            };
            out.push(v);
        }
        let v = Value::record(out);
        for inv in &d.invariants {
            checks.push(DecodeCheck {
                path: String::new(),
                value: v.clone(),
                func: inv.func,
                clause: inv.clause.clone(),
                type_name: d.name.clone(),
                line: rec.line,
            });
        }
        rows.push(v);
    }
    let result = Value::list(rows);
    if checks.is_empty() {
        IOut::Val(Value::ok(result))
    } else {
        IOut::Native(Box::new(Native::DecodeChecks(Box::new(DecodeChecks {
            result,
            checks,
            next: 0,
            csv: true,
        }))))
    }
}

fn csv_text(types: &TypeTable, v: &Value, ty: TypeId) -> String {
    match v {
        Value::Str(s) => s.as_str().to_string(),
        Value::Int(i) => i.to_string(),
        Value::Float(f) => show::float(*f),
        Value::Bool(b) => show::bool(*b).to_string(),
        Value::Enum(t, p) if types.is_option(ty) => {
            if *t == OPTION_SOME {
                let inner = types.option_inner(ty).unwrap_or(TypeId::STRING);
                csv_text(types, &p.as_ref().expect("payload").0[0], inner)
            } else {
                String::new()
            }
        }
        other => crate::show::show(types, other, ty),
    }
}

/// `csv.encode(rows)`: a header of wire names, then one record per row.
pub(crate) fn csv_encode(types: &TypeTable, rows: &Value, list_ty: TypeId) -> String {
    let row_ty = types.list_elem(list_ty).unwrap_or(list_ty);
    let mut w = CsvWriter::new();
    if !matches!(types.get(row_ty), Type::Struct(_)) {
        return String::new();
    }
    let d = types.struct_def(row_ty);
    let header: Vec<&str> = d.fields.iter().map(|f| f.wire_name()).collect();
    w.row(&header);
    for r in rows.as_list() {
        let cells: Vec<String> = r
            .fields()
            .iter()
            .zip(d.fields.iter())
            .map(|(v, f)| csv_text(types, v, f.ty))
            .collect();
        w.row(&cells);
    }
    w.finish()
}

// ---------------------------------------------------------------------------------------
// cli.parse

pub enum CliOutcome {
    Value(Value),
    Help(String),
}

fn kebab(name: &str) -> String {
    name.replace('_', "-")
}

fn flag_name(f: &FieldDef) -> String {
    format!("--{}", f.wire.clone().unwrap_or_else(|| kebab(&f.name)))
}

fn cli_err(tag: u32, flag: &str, detail: Option<String>) -> Value {
    let mut fields = vec![Value::str(flag)];
    if let Some(d) = detail {
        fields.push(Value::str(d));
    }
    Value::err(Value::variant(tag, fields))
}

fn cli_scalar(types: &TypeTable, ty: TypeId, text: &str) -> Result<Value, String> {
    if let Some(inner) = types.option_inner(ty) {
        return cli_scalar(types, inner, text).map(Value::some);
    }
    let quoted = show::quote_str(text);
    match types.get(ty) {
        Type::String => Ok(Value::str(text)),
        Type::Int => glass_runtime::str::parse_int(text)
            .map(Value::Int)
            .ok_or(format!("expected an Int, found {quoted}")),
        Type::Float => glass_runtime::str::parse_float(text)
            .map(Value::Float)
            .ok_or(format!("expected a Float, found {quoted}")),
        Type::Bool => match text {
            "true" => Ok(Value::Bool(true)),
            "false" => Ok(Value::Bool(false)),
            _ => Err(format!("expected true or false, found {quoted}")),
        },
        Type::Char if text.chars().count() == 1 => {
            Ok(Value::Char(text.chars().next().expect("one char")))
        }
        _ => Err(format!("a flag can't hold a {}", types.display(ty))),
    }
}

fn cli_help(types: &TypeTable, d: &StructDef) -> String {
    let mut s = String::new();
    let rest = d.fields.iter().any(|f| f.name == "rest");
    s.push_str(&format!(
        "Usage: [options]{}\n",
        if rest { " [args...]" } else { "" }
    ));
    if let Some(doc) = &d.doc {
        s.push('\n');
        s.push_str(doc.trim());
        s.push('\n');
    }
    s.push_str("\nOptions:\n");
    let mut rows: Vec<(String, String)> = Vec::new();
    for f in &d.fields {
        if f.name == "rest" {
            continue;
        }
        let is_bool = f.ty == TypeId::BOOL;
        let left = if is_bool {
            flag_name(f)
        } else {
            let inner = types
                .option_inner(f.ty)
                .or_else(|| types.list_elem(f.ty))
                .unwrap_or(f.ty);
            format!("{} <{}>", flag_name(f), types.display(inner))
        };
        let mut right = f.doc.clone().unwrap_or_default().trim().to_string();
        if let Some(c) = &f.default {
            let v = const_value(c);
            let shown = crate::show::show_quoted(types, &v, f.ty);
            right = if right.is_empty() {
                format!("(default: {shown})")
            } else {
                format!("{right} (default: {shown})")
            };
        } else if !is_bool && !types.is_option(f.ty) && types.list_elem(f.ty).is_none() {
            right = if right.is_empty() {
                "(required)".to_string()
            } else {
                format!("{right} (required)")
            };
        }
        rows.push((left, right));
    }
    rows.push(("--help".into(), "Show this help".into()));
    let width = rows.iter().map(|r| r.0.len()).max().unwrap_or(0);
    for (l, r) in rows {
        s.push_str(&format!("  {l:width$}  {r}\n"));
    }
    s
}

/// `cli.parse(args)` into `ret = Result[T, CliError]`.
pub(crate) fn cli_parse(types: &TypeTable, args: &[String], ret: TypeId) -> CliOutcome {
    let target = types.result_parts(ret).map_or(ret, |p| p.0);
    if !matches!(types.get(target), Type::Struct(_)) {
        return CliOutcome::Value(cli_err(
            2,
            "",
            Some(format!(
                "cli.parse needs a struct, not {}",
                types.display(target)
            )),
        ));
    }
    let d = types.struct_def(target);
    let flags: Vec<String> = d.fields.iter().map(flag_name).collect();
    let rest_idx = d
        .fields
        .iter()
        .position(|f| f.name == "rest" && types.list_elem(f.ty) == Some(TypeId::STRING));
    let mut vals: Vec<Option<Value>> = vec![None; d.fields.len()];
    let mut rest: Vec<Value> = Vec::new();
    let mut i = 0;
    let mut positional_only = false;
    while i < args.len() {
        let a = &args[i];
        i += 1;
        if !positional_only && a == "--help" {
            return CliOutcome::Help(cli_help(types, d));
        }
        if !positional_only && a == "--" {
            positional_only = true;
            continue;
        }
        if positional_only || !a.starts_with("--") {
            match rest_idx {
                Some(_) => rest.push(Value::str(a.clone())),
                None => return CliOutcome::Value(cli_err(0, a, None)),
            }
            continue;
        }
        let (name, inline) = match a.split_once('=') {
            Some((n, v)) => (n.to_string(), Some(v.to_string())),
            None => (a.clone(), None),
        };
        let Some(fi) = flags
            .iter()
            .position(|f| *f == name)
            .filter(|&k| Some(k) != rest_idx)
        else {
            return CliOutcome::Value(cli_err(0, &name, None));
        };
        let f = &d.fields[fi];
        if f.ty == TypeId::BOOL {
            let v = match inline.as_deref() {
                None => Value::Bool(true),
                Some(t) => match cli_scalar(types, f.ty, t) {
                    Ok(v) => v,
                    Err(e) => return CliOutcome::Value(cli_err(2, &name, Some(e))),
                },
            };
            vals[fi] = Some(v);
            continue;
        }
        let text = match inline {
            Some(t) => t,
            None => {
                if i >= args.len() {
                    return CliOutcome::Value(cli_err(2, &name, Some("expects a value".into())));
                }
                i += 1;
                args[i - 1].clone()
            }
        };
        if let Some(elem) = types.list_elem(f.ty) {
            let v = match cli_scalar(types, elem, &text) {
                Ok(v) => v,
                Err(e) => return CliOutcome::Value(cli_err(2, &name, Some(e))),
            };
            match &mut vals[fi] {
                Some(Value::List(rc)) => std::rc::Rc::make_mut(rc).0.push(v),
                slot => *slot = Some(Value::list(vec![v])),
            }
            continue;
        }
        match cli_scalar(types, f.ty, &text) {
            Ok(v) => vals[fi] = Some(v),
            Err(e) => return CliOutcome::Value(cli_err(2, &name, Some(e))),
        }
    }
    let mut out = Vec::with_capacity(d.fields.len());
    for (k, (f, v)) in d.fields.iter().zip(vals).enumerate() {
        let v = match v {
            Some(v) => v,
            None if Some(k) == rest_idx => Value::list(std::mem::take(&mut rest)),
            None => match &f.default {
                Some(c) => const_value(c),
                None if f.ty == TypeId::BOOL => Value::Bool(false),
                None if types.is_option(f.ty) => Value::none(),
                None if types.list_elem(f.ty).is_some() => Value::list(Vec::new()),
                None => return CliOutcome::Value(cli_err(1, &flags[k], None)),
            },
        };
        out.push(v);
    }
    CliOutcome::Value(Value::ok(Value::record(out)))
}
