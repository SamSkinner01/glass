//! VM values.
//!
//! A [`Value`] is 16 bytes: a tag plus one machine word (or a `u32` enum tag and an optional
//! pointer). Scalars are unboxed. Heap data is reference-counted with `Rc` (non-atomic, as
//! §4.12 requires for task-local data) and copy-on-write: mutation goes through
//! [`Rc::make_mut`], which mutates in place when the value is unique and copies otherwise.
//!
//! * `List`, `Record` (structs and tuples) and enum payloads share one heap object, [`Obj`],
//!   whose `Drop` is iterative, so dropping a million-node recursive value can't overflow the
//!   Rust stack (§9.1 item 13).
//! * `Map` and `Set` are insertion-ordered hash tables (`IndexMap`/`IndexSet`, as Python's
//!   dict). Equality and hashing ignore insertion order.
//! * Structural `==`, hashing and Show need no type information except for Show (names), so
//!   `==` and hashing live here as plain functions, iterative where data can be deep.

use glass_runtime::{GlassBytes, GlassStr};
use indexmap::{IndexMap, IndexSet};
use rustc_hash::{FxBuildHasher, FxHasher};
use std::cell::RefCell;
use std::cmp::Ordering;
use std::hash::{Hash, Hasher};
use std::rc::Rc;

pub type MapObj = IndexMap<Value, Value, FxBuildHasher>;
pub type SetObj = IndexSet<Value, FxBuildHasher>;

/// A Glass value at run time. Types are static, so the tag is only for safety and for the
/// type-free operations (`==`, hashing, ordering).
#[derive(Clone, Default)]
pub enum Value {
    /// An unassigned or moved-out register.
    #[default]
    Uninit,
    Unit,
    Bool(bool),
    Int(i64),
    Float(f64),
    Char(char),
    Str(Rc<GlassStr>),
    Bytes(GlassBytes),
    List(Rc<Obj>),
    /// A struct or a tuple: fields in declaration order.
    Record(Rc<Obj>),
    /// An enum value: the variant's tag and its payload fields (`None` when it has none).
    Enum(u32, Option<Rc<Obj>>),
    Map(Rc<MapObj>),
    Set(Rc<SetObj>),
    Closure(Rc<Closure>),
    Task(u32),
    Atom(Rc<RefCell<Value>>),
    Scope(u32),
    Handle(Rc<Handle>),
}

/// The heap object behind lists, records and enum payloads.
#[derive(Default)]
pub struct Obj(pub Vec<Value>);

impl Clone for Obj {
    fn clone(&self) -> Obj {
        Obj(self.0.clone())
    }
}

impl Drop for Obj {
    /// Iterative: children this object owns uniquely are flattened onto a work list instead
    /// of being dropped recursively.
    fn drop(&mut self) {
        if !self.0.iter().any(|v| {
            matches!(
                v,
                Value::List(_) | Value::Record(_) | Value::Enum(_, Some(_))
            )
        }) {
            return;
        }
        let mut stack = std::mem::take(&mut self.0);
        while let Some(v) = stack.pop() {
            match v {
                Value::List(rc) | Value::Record(rc) | Value::Enum(_, Some(rc)) => {
                    if let Ok(mut obj) = Rc::try_unwrap(rc) {
                        stack.append(&mut obj.0);
                    }
                }
                other => drop(other),
            }
        }
    }
}

/// A function value: a function and its captured values.
pub struct Closure {
    pub func: u32,
    pub captures: Vec<Value>,
}

/// Opaque stdlib handles.
pub enum Handle {
    Regex(glass_runtime::regex::Regex),
    Conn(glass_runtime::net::Conn),
    Instant(glass_runtime::time::Instant),
    /// `http.Server`: shared with the accept thread while it serves.
    Server(std::sync::Arc<glass_runtime::http::Server>),
    /// `net.Listener`: shared with the accept thread while it serves.
    Listener(std::sync::Arc<glass_runtime::net::Listener>),
}

impl Value {
    pub fn str(s: impl Into<String>) -> Value {
        Value::Str(Rc::new(GlassStr::from_string(s.into())))
    }

    pub fn gstr(s: GlassStr) -> Value {
        Value::Str(Rc::new(s))
    }

    pub fn list(items: Vec<Value>) -> Value {
        Value::List(Rc::new(Obj(items)))
    }

    pub fn record(fields: Vec<Value>) -> Value {
        Value::Record(Rc::new(Obj(fields)))
    }

    pub fn variant(tag: u32, fields: Vec<Value>) -> Value {
        if fields.is_empty() {
            Value::Enum(tag, None)
        } else {
            Value::Enum(tag, Some(Rc::new(Obj(fields))))
        }
    }

    pub fn some(v: Value) -> Value {
        Value::variant(glass_ir::OPTION_SOME, vec![v])
    }

    pub fn none() -> Value {
        Value::Enum(glass_ir::OPTION_NONE, None)
    }

    pub fn option(v: Option<Value>) -> Value {
        match v {
            Some(v) => Value::some(v),
            None => Value::none(),
        }
    }

    pub fn ok(v: Value) -> Value {
        Value::variant(glass_ir::RESULT_OK, vec![v])
    }

    pub fn err(e: Value) -> Value {
        Value::variant(glass_ir::RESULT_ERR, vec![e])
    }

    pub fn map(m: MapObj) -> Value {
        Value::Map(Rc::new(m))
    }

    pub fn set(s: SetObj) -> Value {
        Value::Set(Rc::new(s))
    }

    pub fn as_int(&self) -> i64 {
        match self {
            Value::Int(i) => *i,
            other => type_confusion("Int", other),
        }
    }

    pub fn as_float(&self) -> f64 {
        match self {
            Value::Float(f) => *f,
            other => type_confusion("Float", other),
        }
    }

    pub fn as_bool(&self) -> bool {
        match self {
            Value::Bool(b) => *b,
            other => type_confusion("Bool", other),
        }
    }

    pub fn as_char(&self) -> char {
        match self {
            Value::Char(c) => *c,
            other => type_confusion("Char", other),
        }
    }

    pub fn as_gstr(&self) -> &GlassStr {
        match self {
            Value::Str(s) => s,
            other => type_confusion("String", other),
        }
    }

    pub fn as_str(&self) -> &str {
        self.as_gstr().as_str()
    }

    pub fn as_bytes(&self) -> &GlassBytes {
        match self {
            Value::Bytes(b) => b,
            other => type_confusion("Bytes", other),
        }
    }

    /// The items of a list.
    pub fn as_list(&self) -> &[Value] {
        match self {
            Value::List(o) => &o.0,
            other => type_confusion("List", other),
        }
    }

    /// The fields of a record, or the payload of an enum value (empty for none).
    pub fn fields(&self) -> &[Value] {
        match self {
            Value::Record(o) => &o.0,
            Value::Enum(_, Some(o)) => &o.0,
            Value::Enum(_, None) => &[],
            other => type_confusion("a struct, tuple or enum", other),
        }
    }

    pub fn tag(&self) -> u32 {
        match self {
            Value::Enum(t, _) => *t,
            other => type_confusion("an enum", other),
        }
    }

    pub fn as_map(&self) -> &MapObj {
        match self {
            Value::Map(m) => m,
            other => type_confusion("Map", other),
        }
    }

    pub fn as_set(&self) -> &SetObj {
        match self {
            Value::Set(s) => s,
            other => type_confusion("Set", other),
        }
    }

    pub fn is_uninit(&self) -> bool {
        matches!(self, Value::Uninit)
    }

    /// Takes the list's items, without copying when the list is unique.
    pub fn into_list(self) -> Vec<Value> {
        match self {
            Value::List(rc) => match Rc::try_unwrap(rc) {
                Ok(mut o) => std::mem::take(&mut o.0),
                Err(rc) => {
                    crate::vm::note_list_copy();
                    rc.0.clone()
                }
            },
            other => type_confusion("List", &other),
        }
    }

    /// Takes the fields of a record or enum payload, without copying when unique.
    pub fn into_fields(self) -> Vec<Value> {
        match self {
            Value::Record(rc) | Value::Enum(_, Some(rc)) => match Rc::try_unwrap(rc) {
                Ok(mut o) => std::mem::take(&mut o.0),
                Err(rc) => rc.0.clone(),
            },
            Value::Enum(_, None) => Vec::new(),
            other => type_confusion("a struct, tuple or enum", &other),
        }
    }

    /// The `Some` payload of an `Option` value.
    pub fn as_option(&self) -> Option<&Value> {
        match self {
            Value::Enum(glass_ir::OPTION_SOME, Some(o)) => Some(&o.0[0]),
            Value::Enum(_, _) => None,
            other => type_confusion("Option", other),
        }
    }

    /// A short name of the value's kind, for internal errors.
    pub fn kind(&self) -> &'static str {
        match self {
            Value::Uninit => "uninit",
            Value::Unit => "unit",
            Value::Bool(_) => "Bool",
            Value::Int(_) => "Int",
            Value::Float(_) => "Float",
            Value::Char(_) => "Char",
            Value::Str(_) => "String",
            Value::Bytes(_) => "Bytes",
            Value::List(_) => "List",
            Value::Record(_) => "record",
            Value::Enum(..) => "enum",
            Value::Map(_) => "Map",
            Value::Set(_) => "Set",
            Value::Closure(_) => "fn",
            Value::Task(_) => "Task",
            Value::Atom(_) => "Atom",
            Value::Scope(_) => "Scope",
            Value::Handle(_) => "handle",
        }
    }
}

/// A value of the wrong kind reached an operation: a VM or IR bug (verified IR can't do this).
#[cold]
#[track_caller]
pub fn type_confusion(want: &str, got: &Value) -> ! {
    panic!(
        "glass VM internal error: expected {want}, found {} (unverified IR?)",
        got.kind()
    )
}

impl std::fmt::Debug for Value {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Value::Uninit => f.write_str("<uninit>"),
            Value::Unit => f.write_str("()"),
            Value::Bool(b) => write!(f, "{b}"),
            Value::Int(i) => write!(f, "{i}"),
            Value::Float(x) => f.write_str(&glass_runtime::show::float(*x)),
            Value::Char(c) => write!(f, "{c:?}"),
            Value::Str(s) => write!(f, "{:?}", s.as_str()),
            Value::Bytes(b) => write!(f, "Bytes({:?})", b.as_slice()),
            Value::List(o) => f.debug_list().entries(o.0.iter()).finish(),
            Value::Record(o) => {
                let mut t = f.debug_tuple("");
                for v in &o.0 {
                    t.field(v);
                }
                t.finish()
            }
            Value::Enum(tag, p) => {
                write!(f, "#{tag}")?;
                if let Some(p) = p {
                    let mut t = f.debug_tuple("");
                    for v in &p.0 {
                        t.field(v);
                    }
                    t.finish()?;
                }
                Ok(())
            }
            Value::Map(m) => f.debug_map().entries(m.iter()).finish(),
            Value::Set(s) => f.debug_set().entries(s.iter()).finish(),
            Value::Closure(c) => write!(f, "<fn f{}>", c.func),
            Value::Task(t) => write!(f, "<task {t}>"),
            Value::Atom(a) => write!(f, "Atom({:?})", a.borrow()),
            Value::Scope(s) => write!(f, "<scope {s}>"),
            Value::Handle(_) => f.write_str("<handle>"),
        }
    }
}

// ---------------------------------------------------------------------------------------
// Equality

/// Structural `==` (Glass semantics): IEEE for floats (NaN equals nothing), Map and Set
/// ignore insertion order. Iterative over lists, records and enum payloads.
pub fn values_eq(a: &Value, b: &Value) -> bool {
    // Fast paths that need no work list.
    match (a, b) {
        (Value::Int(x), Value::Int(y)) => return x == y,
        (Value::Str(x), Value::Str(y)) => return x.as_bytes() == y.as_bytes(),
        (Value::Bool(x), Value::Bool(y)) => return x == y,
        (Value::Char(x), Value::Char(y)) => return x == y,
        (Value::Float(x), Value::Float(y)) => return x == y,
        (Value::Enum(x, None), Value::Enum(y, None)) => return x == y,
        _ => {}
    }
    let mut stack: Vec<(&Value, &Value)> = vec![(a, b)];
    while let Some((x, y)) = stack.pop() {
        let same = match (x, y) {
            (Value::Uninit, Value::Uninit) | (Value::Unit, Value::Unit) => true,
            (Value::Bool(p), Value::Bool(q)) => p == q,
            (Value::Int(p), Value::Int(q)) => p == q,
            (Value::Float(p), Value::Float(q)) => p == q,
            (Value::Char(p), Value::Char(q)) => p == q,
            (Value::Str(p), Value::Str(q)) => p.as_bytes() == q.as_bytes(),
            (Value::Bytes(p), Value::Bytes(q)) => p.as_slice() == q.as_slice(),
            (Value::List(p), Value::List(q)) | (Value::Record(p), Value::Record(q)) => {
                if p.0.len() != q.0.len() {
                    false
                } else {
                    stack.extend(p.0.iter().zip(q.0.iter()));
                    true
                }
            }
            (Value::Enum(t, p), Value::Enum(u, q)) => {
                if t != u {
                    false
                } else {
                    match (p, q) {
                        (None, None) => true,
                        (Some(p), Some(q)) if p.0.len() == q.0.len() => {
                            stack.extend(p.0.iter().zip(q.0.iter()));
                            true
                        }
                        _ => false,
                    }
                }
            }
            (Value::Map(p), Value::Map(q)) => {
                if p.len() != q.len() {
                    false
                } else {
                    let mut ok = true;
                    for (k, v) in p.iter() {
                        match q.get(k) {
                            Some(w) => stack.push((v, w)),
                            None => {
                                ok = false;
                                break;
                            }
                        }
                    }
                    ok
                }
            }
            (Value::Set(p), Value::Set(q)) => p.len() == q.len() && p.iter().all(|k| q.contains(k)),
            (Value::Closure(p), Value::Closure(q)) => Rc::ptr_eq(p, q),
            (Value::Atom(p), Value::Atom(q)) => Rc::ptr_eq(p, q),
            (Value::Handle(p), Value::Handle(q)) => Rc::ptr_eq(p, q),
            (Value::Task(p), Value::Task(q)) | (Value::Scope(p), Value::Scope(q)) => p == q,
            _ => false,
        };
        if !same {
            return false;
        }
    }
    true
}

impl PartialEq for Value {
    fn eq(&self, other: &Value) -> bool {
        values_eq(self, other)
    }
}

// `Float` isn't `Hash` in Glass, so map keys never contain NaN and `==` is an equivalence
// on every value that can be a key.
impl Eq for Value {}

// ---------------------------------------------------------------------------------------
// Hashing

fn kind_byte(v: &Value) -> u8 {
    match v {
        Value::Uninit => 0,
        Value::Unit => 1,
        Value::Bool(_) => 2,
        Value::Int(_) => 3,
        Value::Float(_) => 4,
        Value::Char(_) => 5,
        Value::Str(_) => 6,
        Value::Bytes(_) => 7,
        Value::List(_) => 8,
        Value::Record(_) => 9,
        Value::Enum(..) => 10,
        Value::Map(_) => 11,
        Value::Set(_) => 12,
        Value::Closure(_) => 13,
        Value::Task(_) => 14,
        Value::Atom(_) => 15,
        Value::Scope(_) => 16,
        Value::Handle(_) => 17,
    }
}

fn hash_one<H: Hasher>(v: &Value, h: &mut H) {
    h.write_u8(kind_byte(v));
    match v {
        Value::Uninit | Value::Unit => {}
        Value::Bool(b) => h.write_u8(*b as u8),
        Value::Int(i) => h.write_i64(*i),
        Value::Float(f) => h.write_u64(if *f == 0.0 { 0 } else { f.to_bits() }),
        Value::Char(c) => h.write_u32(*c as u32),
        Value::Str(s) => {
            h.write(s.as_bytes());
            h.write_u8(0xff);
        }
        Value::Bytes(b) => {
            h.write_usize(b.as_slice().len());
            h.write(b.as_slice());
        }
        Value::List(o) | Value::Record(o) => h.write_usize(o.0.len()),
        Value::Enum(t, p) => {
            h.write_u32(*t);
            h.write_usize(p.as_ref().map_or(0, |p| p.0.len()));
        }
        Value::Map(m) => {
            // Order-independent: a sum of per-entry hashes.
            let mut acc: u64 = 0;
            for (k, v) in m.iter() {
                let mut eh = FxHasher::default();
                hash_value(k, &mut eh);
                hash_value(v, &mut eh);
                acc = acc.wrapping_add(eh.finish());
            }
            h.write_usize(m.len());
            h.write_u64(acc);
        }
        Value::Set(s) => {
            let mut acc: u64 = 0;
            for k in s.iter() {
                let mut eh = FxHasher::default();
                hash_value(k, &mut eh);
                acc = acc.wrapping_add(eh.finish());
            }
            h.write_usize(s.len());
            h.write_u64(acc);
        }
        Value::Closure(c) => h.write_usize(Rc::as_ptr(c) as usize),
        Value::Atom(a) => h.write_usize(Rc::as_ptr(a) as *const u8 as usize),
        Value::Handle(x) => h.write_usize(Rc::as_ptr(x) as *const u8 as usize),
        Value::Task(t) | Value::Scope(t) => h.write_u32(*t),
    }
}

/// Structural hashing, consistent with [`values_eq`] (Map and Set hash order-independently).
/// Iterative over lists, records and enum payloads.
pub fn hash_value<H: Hasher>(v: &Value, h: &mut H) {
    match v {
        Value::List(_) | Value::Record(_) | Value::Enum(_, Some(_)) => {
            let mut stack = vec![v];
            while let Some(v) = stack.pop() {
                hash_one(v, h);
                match v {
                    Value::List(o) | Value::Record(o) | Value::Enum(_, Some(o)) => {
                        stack.extend(o.0.iter().rev())
                    }
                    _ => {}
                }
            }
        }
        _ => hash_one(v, h),
    }
}

impl Hash for Value {
    fn hash<H: Hasher>(&self, state: &mut H) {
        hash_value(self, state)
    }
}

// ---------------------------------------------------------------------------------------
// Ordering

/// Structural ordering for `Int`, `Float`, `String`, `Char`, `Bool`, unit, and tuples and
/// lists of those (lexicographic). With `total`, floats use IEEE total order (NaN last, as
/// `sorted`, `min` and `max` require); without it, IEEE partial order (`<` on NaN is false).
pub fn compare(a: &Value, b: &Value, total: bool) -> Option<Ordering> {
    match (a, b) {
        (Value::Int(x), Value::Int(y)) => Some(x.cmp(y)),
        (Value::Float(x), Value::Float(y)) => {
            if total {
                Some(glass_runtime::num::float::total_cmp(*x, *y))
            } else {
                x.partial_cmp(y)
            }
        }
        (Value::Str(x), Value::Str(y)) => Some(x.as_bytes().cmp(y.as_bytes())),
        (Value::Char(x), Value::Char(y)) => Some(x.cmp(y)),
        (Value::Bool(x), Value::Bool(y)) => Some(x.cmp(y)),
        (Value::Unit, Value::Unit) => Some(Ordering::Equal),
        (Value::List(p), Value::List(q)) | (Value::Record(p), Value::Record(q)) => {
            for (x, y) in p.0.iter().zip(q.0.iter()) {
                match compare(x, y, total)? {
                    Ordering::Equal => {}
                    o => return Some(o),
                }
            }
            Some(p.0.len().cmp(&q.0.len()))
        }
        (Value::Enum(t, _), Value::Enum(u, _)) if t != u => Some(t.cmp(u)),
        (Value::Enum(_, p), Value::Enum(_, q)) => {
            let (p, q) = (
                p.as_ref().map_or(&[][..], |o| &o.0),
                q.as_ref().map_or(&[][..], |o| &o.0),
            );
            for (x, y) in p.iter().zip(q.iter()) {
                match compare(x, y, total)? {
                    Ordering::Equal => {}
                    o => return Some(o),
                }
            }
            Some(p.len().cmp(&q.len()))
        }
        _ => None,
    }
}

/// The total order used by `sorted`, `sorted_by`, `min`, `max`, `is_sorted`.
pub fn total_cmp(a: &Value, b: &Value) -> Ordering {
    compare(a, b, true).unwrap_or(Ordering::Equal)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn value_is_two_words() {
        assert_eq!(std::mem::size_of::<Value>(), 16);
    }

    #[test]
    fn map_equality_and_hash_ignore_order() {
        let mut a = MapObj::default();
        a.insert(Value::str("x"), Value::Int(1));
        a.insert(Value::str("y"), Value::Int(2));
        let mut b = MapObj::default();
        b.insert(Value::str("y"), Value::Int(2));
        b.insert(Value::str("x"), Value::Int(1));
        let (a, b) = (Value::map(a), Value::map(b));
        assert_eq!(a, b);
        let h = |v: &Value| {
            let mut s = FxHasher::default();
            v.hash(&mut s);
            s.finish()
        };
        assert_eq!(h(&a), h(&b));
    }

    #[test]
    fn nan_is_not_equal() {
        let a = Value::list(vec![Value::Float(f64::NAN)]);
        assert_ne!(a.clone(), a);
    }

    #[test]
    fn deep_drop_and_eq_are_iterative() {
        let mut v = Value::variant(0, vec![]);
        for i in 0..1_000_000 {
            v = Value::variant(1, vec![Value::Int(i), v]);
        }
        let w = v.clone();
        assert!(values_eq(&v, &w));
        let mut h = FxHasher::default();
        v.hash(&mut h);
        drop(w);
        drop(v);
    }
}
