//! Stdlib primitives: one match arm per [`Intrinsic`], mostly thin wrappers over
//! `glass_runtime`. Arguments arrive moved out of the call area (receiver first), so a
//! unique receiver can be reused in place (`xs.sorted()` on a list nobody else holds sorts
//! it without copying).
//!
//! Calls that may block (I/O, subprocesses) return `IOut::Block` with a `Job`: the
//! capability check runs here, on the VM thread, and the job carries `Send` copies of the
//! arguments to a helper thread ([`crate::reactor`]).

use crate::bytecode::{CPlace, IntrSite};
use crate::codec;
use crate::native::{
    chain, ChainSpec, KeyBy, KeyKind, Native, ParMap, SinkSpec, StageSpec, Wrap, WrapKind,
};
use crate::place::place_mut;
use crate::reactor::Job;
use crate::report::Fault;
use crate::show::{show, write_show};
use crate::value::{total_cmp, type_confusion, Handle, MapObj, SetObj, Value};
use crate::vm::{IOut, Vm};
use glass_ir::{Intrinsic, TypeId, OPTION_SOME, RESULT_OK};
use glass_runtime::num::{float, int};
use glass_runtime::{chars, fs, http, net, regex, time, GlassBytes, GlassStr, Panic};
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

fn take(v: &mut Value) -> Value {
    std::mem::take(v)
}

fn strs(items: Vec<GlassStr>) -> Value {
    Value::list(items.into_iter().map(Value::gstr).collect())
}

fn strings(items: Vec<String>) -> Value {
    Value::list(items.into_iter().map(Value::str).collect())
}

fn ints(items: &[Value]) -> Vec<i64> {
    items.iter().map(Value::as_int).collect()
}

fn string_map(pairs: &[(String, String)]) -> Value {
    let mut m = MapObj::default();
    for (k, v) in pairs {
        m.entry(Value::str(k.clone()))
            .or_insert_with(|| Value::str(v.clone()));
    }
    Value::map(m)
}

fn map_pairs(m: &Value) -> Vec<(String, String)> {
    m.as_map()
        .iter()
        .map(|(k, v)| (k.as_str().to_string(), v.as_str().to_string()))
        .collect()
}

pub(crate) fn fs_err(e: fs::FsError) -> Value {
    use fs::FsError::*;
    match e {
        NotFound { path } => Value::variant(0, vec![Value::str(path)]),
        PermissionDenied { path } => Value::variant(1, vec![Value::str(path)]),
        AlreadyExists { path } => Value::variant(2, vec![Value::str(path)]),
        Other { path, detail } => Value::variant(3, vec![Value::str(path), Value::str(detail)]),
    }
}

pub(crate) fn net_err(e: net::NetError) -> Value {
    use net::NetError::*;
    match e {
        Refused => Value::variant(0, vec![]),
        Timeout => Value::variant(1, vec![]),
        Closed => Value::variant(2, vec![]),
        Dns { host } => Value::variant(3, vec![Value::str(host)]),
        Io { detail } => Value::variant(4, vec![Value::str(detail)]),
    }
}

pub(crate) fn http_err(e: http::HttpError) -> Value {
    use http::HttpError::*;
    match e {
        InvalidUrl { url } => Value::variant(0, vec![Value::str(url)]),
        Connect { detail } => Value::variant(1, vec![Value::str(detail)]),
        Timeout => Value::variant(2, vec![]),
        Tls { detail } => Value::variant(3, vec![Value::str(detail)]),
        Protocol { detail } => Value::variant(4, vec![Value::str(detail)]),
    }
}

fn fs_result<T>(r: Result<T, fs::FsError>, ok: impl FnOnce(T) -> Value) -> Value {
    match r {
        Ok(v) => Value::ok(ok(v)),
        Err(e) => Value::err(fs_err(e)),
    }
}

fn net_result<T>(r: Result<T, net::NetError>, ok: impl FnOnce(T) -> Value) -> Value {
    match r {
        Ok(v) => Value::ok(ok(v)),
        Err(e) => Value::err(net_err(e)),
    }
}

fn response_value(r: http::Response) -> Value {
    Value::record(vec![
        Value::Int(r.status),
        string_map(&r.headers),
        Value::str(r.body),
    ])
}

pub(crate) fn request_value(r: http::Request) -> Value {
    Value::record(vec![
        Value::str(r.method),
        Value::str(r.path),
        string_map(&r.query),
        string_map(&r.headers),
        Value::str(r.body),
    ])
}

pub(crate) fn response_from(v: &Value) -> http::Response {
    let f = v.fields();
    http::Response {
        status: f[0].as_int(),
        headers: map_pairs(&f[1]),
        body: f[2].as_str().to_string(),
    }
}

pub(crate) fn http_result(r: Result<http::Response, http::HttpError>) -> Value {
    match r {
        Ok(resp) => Value::ok(response_value(resp)),
        Err(e) => Value::err(http_err(e)),
    }
}

/// The conversion of an `http.send` job's result (a redirect to a host that isn't granted
/// panics on the helper thread; the panic is raised in the calling task).
fn http_job_result(
    r: glass_runtime::RtResult<Result<http::Response, http::HttpError>>,
) -> Result<Value, Fault> {
    Ok(http_result(r?))
}

fn conn_value(c: net::Conn) -> Value {
    Value::Handle(Rc::new(Handle::Conn(c)))
}

pub(crate) fn proc_result(r: Result<glass_runtime::proc::Output, glass_runtime::proc::ProcError>) -> Value {
    match r {
        Ok(o) => Value::ok(Value::record(vec![
            Value::Int(o.status),
            Value::str(o.stdout),
            Value::str(o.stderr),
        ])),
        Err(glass_runtime::proc::ProcError::NotFound { program }) => {
            Value::err(Value::variant(0, vec![Value::str(program)]))
        }
        Err(glass_runtime::proc::ProcError::Failed { detail }) => {
            Value::err(Value::variant(1, vec![Value::str(detail)]))
        }
    }
}

fn unit_result(r: Result<(), fs::FsError>) -> Result<Value, Fault> {
    Ok(fs_result(r, |_| Value::Unit))
}

fn int_result(r: Result<i64, fs::FsError>) -> Result<Value, Fault> {
    Ok(fs_result(r, Value::Int))
}

fn strings_result(r: Result<Vec<String>, fs::FsError>) -> Result<Value, Fault> {
    Ok(fs_result(r, strings))
}

fn list_slice_fault(start: i64, end: i64, len: usize) -> Fault {
    Fault::from(Panic::index(format!(
        "slice {start}..{end} is out of range for a list of length {len}"
    )))
}

fn atom_get(a: &Rc<RefCell<Value>>) -> Result<Value, Fault> {
    let v = a.borrow().clone();
    if v.is_uninit() {
        return Err(Fault::panic(
            "this Atom is unusable: an earlier update panicked",
        ));
    }
    Ok(v)
}

fn handle(v: &Value) -> &Handle {
    match v {
        Value::Handle(h) => h,
        other => type_confusion("a handle", other),
    }
}

fn conn(v: &Value) -> &net::Conn {
    match handle(v) {
        Handle::Conn(c) => c,
        _ => type_confusion("Conn", v),
    }
}

fn server(v: &Value) -> &Arc<http::Server> {
    match handle(v) {
        Handle::Server(s) => s,
        _ => type_confusion("Server", v),
    }
}

fn listener(v: &Value) -> &Arc<net::Listener> {
    match handle(v) {
        Handle::Listener(l) => l,
        _ => type_confusion("Listener", v),
    }
}

fn regex_of(v: &Value) -> &regex::Regex {
    match handle(v) {
        Handle::Regex(r) => r,
        _ => type_confusion("Regex", v),
    }
}

impl Vm {
    /// Runs a (non-mutating) intrinsic.
    pub(crate) fn intrinsic(&mut self, site: &IntrSite, a: &mut [Value]) -> Result<IOut, Fault> {
        use Intrinsic::*;
        let prog = self.prog.clone();
        let types = &prog.module.types;
        let caps = &self.rt.caps;
        let i = |v: &Value| v.as_int();
        let fl = |v: &Value| v.as_float();
        let out = match site.intr {
            Print => {
                let s = show(types, &a[0], site.arg_tys[0]);
                self.rt.stdio.print(&s);
                Value::Unit
            }
            Eprint => {
                let s = show(types, &a[0], site.arg_tys[0]);
                self.rt.stdio.eprint(&s);
                Value::Unit
            }
            Show => Value::str(show(types, &a[0], site.arg_tys[0])),

            // ---- String ----
            StrLen => Value::Int(a[0].as_gstr().len()),
            StrIsEmpty => Value::Bool(a[0].as_gstr().is_empty()),
            StrChars => Value::list(
                a[0].as_gstr()
                    .chars()
                    .into_iter()
                    .map(Value::Char)
                    .collect(),
            ),
            StrBytes => Value::Bytes(a[0].as_gstr().bytes()),
            StrSlice => Value::gstr(a[0].as_gstr().slice(i(&a[1]), i(&a[2]))?),
            StrContains => Value::Bool(a[0].as_gstr().contains(a[1].as_str())),
            StrStartsWith => Value::Bool(a[0].as_gstr().starts_with(a[1].as_str())),
            StrEndsWith => Value::Bool(a[0].as_gstr().ends_with(a[1].as_str())),
            StrIndexOf => Value::option(a[0].as_gstr().index_of(a[1].as_str()).map(Value::Int)),
            StrSplit => strs(a[0].as_gstr().split(a[1].as_str())),
            StrSplitCount => Value::Int(a[0].as_gstr().split_count(a[1].as_str()) as i64),
            StrSplitWhitespace => strs(a[0].as_gstr().split_whitespace()),
            StrLines => strs(a[0].as_gstr().lines()),
            StrTrim => Value::gstr(a[0].as_gstr().trim()),
            StrTrimStart => Value::gstr(a[0].as_gstr().trim_start()),
            StrTrimEnd => Value::gstr(a[0].as_gstr().trim_end()),
            StrToUpper => Value::gstr(a[0].as_gstr().to_upper()),
            StrToLower => Value::gstr(a[0].as_gstr().to_lower()),
            StrReplace => Value::gstr(a[0].as_gstr().replace(a[1].as_str(), a[2].as_str())),
            StrRepeat => Value::gstr(a[0].as_gstr().repeat(i(&a[1]))?),
            StrPadLeft => Value::gstr(a[0].as_gstr().pad_left(i(&a[1]), a[2].as_char())),
            StrPadRight => Value::gstr(a[0].as_gstr().pad_right(i(&a[1]), a[2].as_char())),
            StrParseInt => Value::option(a[0].as_gstr().parse_int().map(Value::Int)),
            StrParseFloat => Value::option(a[0].as_gstr().parse_float().map(Value::Float)),

            // ---- Char ----
            CharIsDigit => Value::Bool(chars::is_digit(a[0].as_char())),
            CharIsAlpha => Value::Bool(chars::is_alpha(a[0].as_char())),
            CharIsAlphanumeric => Value::Bool(chars::is_alphanumeric(a[0].as_char())),
            CharIsWhitespace => Value::Bool(chars::is_whitespace(a[0].as_char())),
            CharIsUpper => Value::Bool(chars::is_upper(a[0].as_char())),
            CharIsLower => Value::Bool(chars::is_lower(a[0].as_char())),
            CharToUpper => Value::Char(chars::to_upper(a[0].as_char())),
            CharToLower => Value::Char(chars::to_lower(a[0].as_char())),
            CharToDigit => Value::option(chars::to_digit(a[0].as_char()).map(Value::Int)),
            CharCode => Value::Int(chars::code(a[0].as_char())),
            CharFromCode => Value::option(chars::from_code(i(&a[0])).map(Value::Char)),

            // ---- Int ----
            IntAbs => Value::Int(int::abs(i(&a[0]))?),
            IntMin => Value::Int(int::min(i(&a[0]), i(&a[1]))),
            IntMax => Value::Int(int::max(i(&a[0]), i(&a[1]))),
            IntClamp => Value::Int(int::clamp(i(&a[0]), i(&a[1]), i(&a[2]))?),
            IntPow => Value::Int(int::pow(i(&a[0]), i(&a[1]))?),
            IntToFloat => Value::Float(int::to_float(i(&a[0]))),
            IntWrappingAdd => Value::Int(int::wrapping_add(i(&a[0]), i(&a[1]))),
            IntWrappingSub => Value::Int(int::wrapping_sub(i(&a[0]), i(&a[1]))),
            IntWrappingMul => Value::Int(int::wrapping_mul(i(&a[0]), i(&a[1]))),

            // ---- Float ----
            FloatAbs => Value::Float(float::abs(fl(&a[0]))),
            FloatSqrt => Value::Float(float::sqrt(fl(&a[0]))),
            FloatFloor => Value::Float(float::floor(fl(&a[0]))),
            FloatCeil => Value::Float(float::ceil(fl(&a[0]))),
            FloatRound => Value::Float(float::round(fl(&a[0]))),
            FloatPow => Value::Float(float::pow(fl(&a[0]), fl(&a[1]))),
            FloatMin => Value::Float(float::min(fl(&a[0]), fl(&a[1]))),
            FloatMax => Value::Float(float::max(fl(&a[0]), fl(&a[1]))),
            FloatClamp => Value::Float(float::clamp(fl(&a[0]), fl(&a[1]), fl(&a[2]))?),
            FloatSin => Value::Float(float::sin(fl(&a[0]))),
            FloatCos => Value::Float(float::cos(fl(&a[0]))),
            FloatTan => Value::Float(float::tan(fl(&a[0]))),
            FloatExp => Value::Float(float::exp(fl(&a[0]))),
            FloatLn => Value::Float(float::ln(fl(&a[0]))),
            FloatLog10 => Value::Float(float::log10(fl(&a[0]))),
            FloatAtan2 => Value::Float(float::atan2(fl(&a[0]), fl(&a[1]))),
            FloatToInt => Value::Int(float::to_int(fl(&a[0]))?),
            FloatToFixed => Value::str(float::to_fixed(fl(&a[0]), i(&a[1]))?),
            FloatIsNan => Value::Bool(float::is_nan(fl(&a[0]))),
            FloatIsFinite => Value::Bool(float::is_finite(fl(&a[0]))),

            // ---- Bytes ----
            BytesFrom => Value::Bytes(GlassBytes::from_list(&ints(a[0].as_list()))?),
            BytesLen => Value::Int(a[0].as_bytes().len()),
            BytesIsEmpty => Value::Bool(a[0].as_bytes().is_empty()),
            BytesGet => Value::option(a[0].as_bytes().get(i(&a[1])).map(Value::Int)),
            BytesIndex => Value::Int(a[0].as_bytes().index(i(&a[1]))?),
            BytesSlice => Value::Bytes(a[0].as_bytes().slice(i(&a[1]), i(&a[2]))?),
            BytesToList => Value::list(
                a[0].as_bytes()
                    .to_list()
                    .into_iter()
                    .map(Value::Int)
                    .collect(),
            ),
            BytesDecodeUtf8 => Value::option(a[0].as_bytes().decode_utf8().map(Value::gstr)),

            // ---- List ----
            ListLen => Value::Int(a[0].as_list().len() as i64),
            ListIsEmpty => Value::Bool(a[0].as_list().is_empty()),
            ListGet => {
                let k = i(&a[1]);
                Value::option(
                    usize::try_from(k)
                        .ok()
                        .and_then(|u| a[0].as_list().get(u))
                        .cloned(),
                )
            }
            ListFirst => Value::option(a[0].as_list().first().cloned()),
            ListLast => Value::option(a[0].as_list().last().cloned()),
            ListSlice => {
                let (s, e) = (i(&a[1]), i(&a[2]));
                let items = a[0].as_list();
                if s < 0 || e < s || e as usize > items.len() {
                    return Err(list_slice_fault(s, e, items.len()));
                }
                Value::list(items[s as usize..e as usize].to_vec())
            }
            ListContains => Value::Bool(a[0].as_list().iter().any(|x| *x == a[1])),
            ListIndexOf => Value::option(
                a[0].as_list()
                    .iter()
                    .position(|x| *x == a[1])
                    .map(|p| Value::Int(p as i64)),
            ),
            ListMap => {
                let f = take(&mut a[1]);
                return Ok(IOut::Native(list_chain(
                    site.intr,
                    take(&mut a[0]),
                    vec![StageSpec::Map(f)],
                    SinkSpec::ToList,
                )));
            }
            ListParMap => {
                let max = i(&a[2]);
                if max < 0 {
                    return Err(Fault::from(Panic::invalid_arg(format!(
                        "par_map(max_tasks: {max}): max_tasks must be 0 (one task per core) or more"
                    ))));
                }
                let f = take(&mut a[1]);
                return Ok(IOut::Native(ParMap::new(
                    take(&mut a[0]).into_list(),
                    f,
                    max as usize,
                )));
            }
            ListFilter => {
                let f = take(&mut a[1]);
                return Ok(IOut::Native(list_chain(
                    site.intr,
                    take(&mut a[0]),
                    vec![StageSpec::Filter(f)],
                    SinkSpec::ToList,
                )));
            }
            ListFlatMap => {
                let f = take(&mut a[1]);
                return Ok(IOut::Native(list_chain(
                    site.intr,
                    take(&mut a[0]),
                    vec![StageSpec::FlatMap(f)],
                    SinkSpec::ToList,
                )));
            }
            ListFold => {
                let (init, f) = (take(&mut a[1]), take(&mut a[2]));
                return Ok(IOut::Native(list_chain(
                    site.intr,
                    take(&mut a[0]),
                    vec![],
                    SinkSpec::Fold(init, f),
                )));
            }
            ListAny => {
                return Ok(IOut::Native(list_chain(
                    site.intr,
                    take(&mut a[0]),
                    vec![],
                    SinkSpec::Any(take(&mut a[1])),
                )))
            }
            ListAll => {
                return Ok(IOut::Native(list_chain(
                    site.intr,
                    take(&mut a[0]),
                    vec![],
                    SinkSpec::All(take(&mut a[1])),
                )))
            }
            ListFind => {
                return Ok(IOut::Native(list_chain(
                    site.intr,
                    take(&mut a[0]),
                    vec![],
                    SinkSpec::Find(take(&mut a[1])),
                )))
            }
            ListSorted => {
                let mut items = take(&mut a[0]).into_list();
                items.sort_by(total_cmp);
                Value::list(items)
            }
            ListSortedBy | ListMinBy | ListMaxBy | ListGroupBy => {
                let kind = match site.intr {
                    ListSortedBy => KeyKind::SortedBy,
                    ListMinBy => KeyKind::MinBy,
                    ListMaxBy => KeyKind::MaxBy,
                    _ => KeyKind::GroupBy,
                };
                let f = take(&mut a[1]);
                return Ok(IOut::Native(KeyBy::new(
                    kind,
                    take(&mut a[0]).into_list(),
                    f,
                )));
            }
            ListIsSorted => Value::Bool(
                a[0].as_list()
                    .windows(2)
                    .all(|w| total_cmp(&w[0], &w[1]).is_le()),
            ),
            ListReversed => {
                let mut items = take(&mut a[0]).into_list();
                items.reverse();
                Value::list(items)
            }
            ListTake => {
                let n = i(&a[1]).max(0) as usize;
                let mut items = take(&mut a[0]).into_list();
                items.truncate(n);
                Value::list(items)
            }
            ListSkip => {
                let n = i(&a[1]).max(0) as usize;
                let mut items = take(&mut a[0]).into_list();
                let n = n.min(items.len());
                items.drain(..n);
                Value::list(items)
            }
            ListEnumerate => Value::list(
                take(&mut a[0])
                    .into_list()
                    .into_iter()
                    .enumerate()
                    .map(|(k, x)| Value::record(vec![Value::Int(k as i64), x]))
                    .collect(),
            ),
            ListZip => {
                let other = take(&mut a[1]).into_list();
                Value::list(
                    take(&mut a[0])
                        .into_list()
                        .into_iter()
                        .zip(other)
                        .map(|(x, y)| Value::record(vec![x, y]))
                        .collect(),
                )
            }
            ListJoin => {
                let elem = types.list_elem(site.arg_tys[0]).unwrap_or(TypeId::STRING);
                let sep = a[1].as_str();
                let mut s = String::new();
                for (k, x) in a[0].as_list().iter().enumerate() {
                    if k > 0 {
                        s.push_str(sep);
                    }
                    write_show(&mut s, types, x, elem, true, usize::MAX);
                }
                Value::str(s)
            }
            ListSum => {
                if site.ret == TypeId::FLOAT {
                    Value::Float(a[0].as_list().iter().map(Value::as_float).sum())
                } else {
                    let mut s: i64 = 0;
                    for x in a[0].as_list() {
                        s = int::add(s, x.as_int())?;
                    }
                    Value::Int(s)
                }
            }
            ListMin => Value::option(
                a[0].as_list()
                    .iter()
                    .reduce(|m, x| if total_cmp(x, m).is_lt() { x } else { m })
                    .cloned(),
            ),
            ListMax => Value::option(
                a[0].as_list()
                    .iter()
                    .reduce(|m, x| if total_cmp(x, m).is_gt() { x } else { m })
                    .cloned(),
            ),
            ListUnique => {
                let mut seen = SetObj::default();
                for x in take(&mut a[0]).into_list() {
                    seen.insert(x);
                }
                Value::list(seen.into_iter().collect())
            }
            RangeToList => {
                let (s, e, inclusive) = (i(&a[0]), i(&a[1]), a[2].as_bool());
                let items: Vec<Value> = if inclusive {
                    (s..=e).map(Value::Int).collect()
                } else {
                    (s..e).map(Value::Int).collect()
                };
                Value::list(items)
            }
            ListPush | ListPop | ListInsert | ListRemoveAt | ListClear | MapUpdate | MapRemove
            | MapClear | SetInsert | SetRemove | SetClear | BytesPush | BytesSet => {
                return Err(Fault::panic(format!(
                    "internal error: {} needs a place (CallMut)",
                    site.intr.name()
                )))
            }

            // ---- Map ----
            MapFrom => {
                let mut m = MapObj::default();
                for pair in take(&mut a[0]).into_list() {
                    let mut kv = pair.into_fields().into_iter();
                    let (k, v) = (kv.next().expect("key"), kv.next().expect("value"));
                    m.insert(k, v);
                }
                Value::map(m)
            }
            MapLen => Value::Int(a[0].as_map().len() as i64),
            MapIsEmpty => Value::Bool(a[0].as_map().is_empty()),
            MapGet => Value::option(a[0].as_map().get(&a[1]).cloned()),
            MapContainsKey => Value::Bool(a[0].as_map().contains_key(&a[1])),
            MapKeys => Value::list(a[0].as_map().keys().cloned().collect()),
            MapValues => Value::list(a[0].as_map().values().cloned().collect()),
            MapEntries => Value::list(
                a[0].as_map()
                    .iter()
                    .map(|(k, v)| Value::record(vec![k.clone(), v.clone()]))
                    .collect(),
            ),

            // ---- Set ----
            SetNew => Value::set(SetObj::default()),
            SetFrom => Value::set(take(&mut a[0]).into_list().into_iter().collect()),
            SetLen => Value::Int(a[0].as_set().len() as i64),
            SetIsEmpty => Value::Bool(a[0].as_set().is_empty()),
            SetContains => Value::Bool(a[0].as_set().contains(&a[1])),
            SetUnion => {
                let mut s = match take(&mut a[0]) {
                    Value::Set(rc) => Rc::try_unwrap(rc).unwrap_or_else(|rc| (*rc).clone()),
                    other => type_confusion("Set", &other),
                };
                for x in a[1].as_set() {
                    if !s.contains(x) {
                        s.insert(x.clone());
                    }
                }
                Value::set(s)
            }
            SetIntersection => {
                let other = a[1].as_set();
                Value::set(
                    a[0].as_set()
                        .iter()
                        .filter(|x| other.contains(*x))
                        .cloned()
                        .collect(),
                )
            }
            SetDifference => {
                let other = a[1].as_set();
                Value::set(
                    a[0].as_set()
                        .iter()
                        .filter(|x| !other.contains(*x))
                        .cloned()
                        .collect(),
                )
            }
            SetToList => Value::list(a[0].as_set().iter().cloned().collect()),

            // ---- Option ----
            OptionIsSome => Value::Bool(a[0].tag() == OPTION_SOME),
            OptionIsNone => Value::Bool(a[0].tag() != OPTION_SOME),
            OptionUnwrapOr => {
                let o = take(&mut a[0]);
                if o.tag() == OPTION_SOME {
                    o.into_fields().swap_remove(0)
                } else {
                    take(&mut a[1])
                }
            }
            OptionMap | OptionAndThen => {
                let o = take(&mut a[0]);
                if o.tag() != OPTION_SOME {
                    Value::none()
                } else {
                    let kind = if site.intr == OptionMap {
                        WrapKind::Some
                    } else {
                        WrapKind::Same
                    };
                    let x = o.into_fields().swap_remove(0);
                    return Ok(IOut::Native(Wrap::new(
                        site.intr.name(),
                        kind,
                        take(&mut a[1]),
                        x,
                    )));
                }
            }
            OptionOkOr => {
                let o = take(&mut a[0]);
                if o.tag() == OPTION_SOME {
                    Value::ok(o.into_fields().swap_remove(0))
                } else {
                    Value::err(take(&mut a[1]))
                }
            }
            OptionExpect => {
                let o = take(&mut a[0]);
                if o.tag() == OPTION_SOME {
                    o.into_fields().swap_remove(0)
                } else {
                    return Err(
                        Fault::new("R0008", format!("expect failed: {}", a[1].as_str()))
                            .note("the value was None"),
                    );
                }
            }

            // ---- Result ----
            ResultIsOk => Value::Bool(a[0].tag() == RESULT_OK),
            ResultIsErr => Value::Bool(a[0].tag() != RESULT_OK),
            ResultUnwrapOr => {
                let r = take(&mut a[0]);
                if r.tag() == RESULT_OK {
                    r.into_fields().swap_remove(0)
                } else {
                    take(&mut a[1])
                }
            }
            ResultMap | ResultAndThen => {
                let r = take(&mut a[0]);
                if r.tag() != RESULT_OK {
                    r
                } else {
                    let kind = if site.intr == ResultMap {
                        WrapKind::Ok
                    } else {
                        WrapKind::Same
                    };
                    let x = r.into_fields().swap_remove(0);
                    return Ok(IOut::Native(Wrap::new(
                        site.intr.name(),
                        kind,
                        take(&mut a[1]),
                        x,
                    )));
                }
            }
            ResultMapErr => {
                let r = take(&mut a[0]);
                if r.tag() == RESULT_OK {
                    r
                } else {
                    let e = r.into_fields().swap_remove(0);
                    return Ok(IOut::Native(Wrap::new(
                        "Result.map_err",
                        WrapKind::Err,
                        take(&mut a[1]),
                        e,
                    )));
                }
            }
            ResultOk => {
                let r = take(&mut a[0]);
                if r.tag() == RESULT_OK {
                    Value::some(r.into_fields().swap_remove(0))
                } else {
                    Value::none()
                }
            }
            ResultExpect => {
                let r = take(&mut a[0]);
                if r.tag() == RESULT_OK {
                    r.into_fields().swap_remove(0)
                } else {
                    let err_ty = types
                        .result_parts(site.arg_tys[0])
                        .map_or(TypeId::UNIT, |p| p.1);
                    let shown = crate::show::show_quoted(types, &r.fields()[0], err_ty);
                    return Err(
                        Fault::new("R0008", format!("expect failed: {}", a[1].as_str()))
                            .note(format!("the value was Err({shown})")),
                    );
                }
            }
            TaskJoin => return Err(Fault::panic("internal error: Task.join is an instruction")),

            // ---- io, fs, env, proc ----
            IoReadLine => Value::option(self.rt.stdio.read_line().map(Value::str)),
            IoReadAll => Value::str(self.rt.stdio.read_all()),
            FsReadText => {
                let op = fs::read_text_op(caps, a[0].as_str())?;
                return Ok(IOut::Block(Job::new(op, |r| Ok(fs_result(r, Value::str)))));
            }
            FsReadBytes => {
                let op = fs::read_bytes_op(caps, a[0].as_str())?;
                return Ok(IOut::Block(Job::new(op, |r| {
                    Ok(fs_result(r, |b| Value::Bytes(GlassBytes::from_vec(b))))
                })));
            }
            FsWriteText => {
                let op =
                    fs::write_bytes_op(caps, a[0].as_str(), a[1].as_str().as_bytes().to_vec())?;
                return Ok(IOut::Block(Job::new(op, unit_result)));
            }
            FsAppendText => {
                let op = fs::append_text_op(caps, a[0].as_str(), a[1].as_str().to_owned())?;
                return Ok(IOut::Block(Job::new(op, unit_result)));
            }
            FsWriteBytes => {
                let op =
                    fs::write_bytes_op(caps, a[0].as_str(), a[1].as_bytes().as_slice().to_vec())?;
                return Ok(IOut::Block(Job::new(op, unit_result)));
            }
            FsExists => Value::Bool(fs::exists(caps, a[0].as_str())?),
            FsIsDir => Value::Bool(fs::is_dir(caps, a[0].as_str())?),
            FsSize => {
                return Ok(IOut::Block(Job::new(
                    fs::size_op(caps, a[0].as_str())?,
                    int_result,
                )))
            }
            FsListDir => {
                return Ok(IOut::Block(Job::new(
                    fs::list_dir_op(caps, a[0].as_str())?,
                    strings_result,
                )))
            }
            FsWalk => {
                return Ok(IOut::Block(Job::new(
                    fs::walk_op(caps, a[0].as_str())?,
                    strings_result,
                )))
            }
            FsMakeDir => fs_result(fs::make_dir(caps, a[0].as_str())?, |_| Value::Unit),
            FsCopy => {
                return Ok(IOut::Block(Job::new(
                    fs::copy_op(caps, a[0].as_str(), a[1].as_str())?,
                    unit_result,
                )))
            }
            FsRename => fs_result(fs::rename(caps, a[0].as_str(), a[1].as_str())?, |_| {
                Value::Unit
            }),
            FsRemove => fs_result(fs::remove(caps, a[0].as_str())?, |_| Value::Unit),
            EnvGet => Value::option(glass_runtime::env::get(caps, a[0].as_str())?.map(Value::str)),
            ProcRun => {
                let args: Vec<String> = a[1]
                    .as_list()
                    .iter()
                    .map(|s| s.as_str().to_string())
                    .collect();
                let op = glass_runtime::proc::run_op(caps, a[0].as_str(), args)?;
                return Ok(IOut::Block(Job::new(op, |r| Ok(proc_result(r)))));
            }

            // ---- json, csv, cli ----
            JsonEncode => Value::str(codec::json_encode(
                types,
                &a[0],
                site.arg_tys[0],
                a[1].as_str(),
                false,
            )),
            JsonEncodePretty => Value::str(codec::json_encode(
                types,
                &a[0],
                site.arg_tys[0],
                a[1].as_str(),
                true,
            )),
            JsonDecode => {
                return Ok(codec::json_decode(
                    types,
                    a[0].as_str(),
                    a[1].as_str(),
                    site.ret,
                ))
            }
            CsvDecode => return Ok(codec::csv_decode(types, a[0].as_str(), site.ret)),
            CsvEncode => Value::str(codec::csv_encode(types, &a[0], site.arg_tys[0])),
            CsvParse => match glass_runtime::csv::parse(a[0].as_str()) {
                Ok(rows) => Value::ok(Value::list(rows.into_iter().map(strings).collect())),
                Err(e) => Value::err(codec::csv_err(e)),
            },
            CliParse => {
                let args: Vec<String> = a[0]
                    .as_list()
                    .iter()
                    .map(|s| s.as_str().to_string())
                    .collect();
                match codec::cli_parse(types, &args, site.ret) {
                    codec::CliOutcome::Value(v) => v,
                    codec::CliOutcome::Help(text) => {
                        self.rt.stdio.print(text.trim_end());
                        return Err(Fault::exit(0));
                    }
                }
            }

            // ---- http, net ----
            HttpGet | HttpPost | HttpSend => {
                let (method, url, body, headers, timeout) = match site.intr {
                    HttpGet => ("GET", a[0].as_str(), "", &a[1], i(&a[2])),
                    HttpPost => ("POST", a[0].as_str(), a[1].as_str(), &a[2], i(&a[3])),
                    _ => (a[0].as_str(), a[1].as_str(), a[2].as_str(), &a[3], i(&a[4])),
                };
                let shared = self.io.caps(caps);
                let op = http::send_op(shared, method, url, body, &map_pairs(headers), timeout)?;
                return Ok(IOut::Block(Job::new(op, http_job_result)));
            }
            HttpListen => match http::Server::bind(caps, i(&a[0]), a[1].as_str())? {
                Err(e) => Value::err(http_err(e)),
                Ok(server) => {
                    let h = Rc::new(Handle::Server(Arc::new(server)));
                    self.io.note_listener(&h);
                    Value::ok(Value::Handle(h))
                }
            },
            ServerPort => Value::Int(server(&a[0]).port() as i64),
            ServerServe => {
                let server = server(&a[0]).clone();
                server.serving.begin("server")?;
                let handler = take(&mut a[1]);
                return Ok(IOut::Native(crate::servers::HttpServe::start(self, server, handler)));
            }
            NetConnect => {
                let op = net::connect_op(caps, a[0].as_str(), i(&a[1]), i(&a[2]))?;
                return Ok(IOut::Block(Job::new(op, |r| Ok(net_result(r, conn_value)))));
            }
            NetListen => match net::Listener::bind(caps, i(&a[0]), a[1].as_str())? {
                Err(e) => Value::err(net_err(e)),
                Ok(listener) => {
                    let h = Rc::new(Handle::Listener(Arc::new(listener)));
                    self.io.note_listener(&h);
                    Value::ok(Value::Handle(h))
                }
            },
            ListenerPort => Value::Int(listener(&a[0]).port() as i64),
            ListenerServe => {
                let listener = listener(&a[0]).clone();
                listener.serving.begin("listener")?;
                let handler = take(&mut a[1]);
                return Ok(IOut::Native(crate::servers::NetListen::start(self, listener, handler)));
            }
            ConnRead => {
                let (c, max) = (conn(&a[0]).clone(), i(&a[1]));
                return Ok(IOut::Block(Job::new(
                    move || c.read(max),
                    |r| Ok(net_result(r?, |b| Value::Bytes(GlassBytes::from_vec(b)))),
                )));
            }
            ConnReadLine => {
                let c = conn(&a[0]).clone();
                return Ok(IOut::Block(Job::new(
                    move || c.read_line(),
                    |r| Ok(net_result(r, |l| Value::option(l.map(Value::str)))),
                )));
            }
            ConnWrite => {
                let (c, data) = (conn(&a[0]).clone(), a[1].as_bytes().as_slice().to_vec());
                return Ok(IOut::Block(Job::new(
                    move || c.write(&data),
                    |r| Ok(net_result(r, |_| Value::Unit)),
                )));
            }
            ConnWriteText => {
                let (c, text) = (conn(&a[0]).clone(), a[1].as_str().to_owned());
                return Ok(IOut::Block(Job::new(
                    move || c.write_text(&text),
                    |r| Ok(net_result(r, |_| Value::Unit)),
                )));
            }
            ConnClose => {
                conn(&a[0]).close();
                Value::Unit
            }

            // ---- sync ----
            AtomNew => Value::Atom(Rc::new(RefCell::new(take(&mut a[0])))),
            AtomGet => match &a[0] {
                Value::Atom(c) => atom_get(c)?,
                other => type_confusion("Atom", other),
            },
            AtomSet => {
                let v = take(&mut a[1]);
                match &a[0] {
                    Value::Atom(c) => *c.borrow_mut() = v,
                    other => type_confusion("Atom", other),
                }
                Value::Unit
            }
            AtomUpdate | AtomUpdateAndGet => match take(&mut a[0]) {
                Value::Atom(c) => {
                    let get = site.intr == AtomUpdateAndGet;
                    return Ok(IOut::Native(Box::new(Native::AtomUpdate(Box::new(
                        crate::native::AtomUpdate {
                            atom: c,
                            f: take(&mut a[1]),
                            get,
                        },
                    )))));
                }
                other => type_confusion("Atom", &other),
            },

            // ---- time, random, regex ----
            TimeNow => Value::Handle(Rc::new(Handle::Instant(self.rt.clock.now()))),
            TimeUnixMs => Value::Int(self.rt.clock.unix_ms()),
            TimeSleep => return Ok(IOut::Sleep(i(&a[0]))),
            TimeFormatIso => Value::str(time::format_iso(i(&a[0]))),
            TimeParseIso => Value::option(time::parse_iso(a[0].as_str()).map(Value::Int)),
            InstantElapsedMs => match handle(&a[0]) {
                Handle::Instant(t) => Value::Int(self.rt.clock.elapsed_ms(*t)),
                _ => type_confusion("Instant", &a[0]),
            },
            RandomInt => Value::Int(self.rt.random_int(i(&a[0]), i(&a[1]))?),
            RandomFloat => Value::Float(self.rt.random_float()),
            RandomChoice => {
                let items = a[0].as_list();
                let k = self.rt.rng().choice_index(items.len());
                Value::option(k.map(|k| items[k].clone()))
            }
            RandomShuffled => {
                let mut items = take(&mut a[0]).into_list();
                self.rt.rng().shuffle(&mut items);
                Value::list(items)
            }
            RegexNew => match regex::Regex::new(a[0].as_str()) {
                Ok(r) => Value::ok(Value::Handle(Rc::new(Handle::Regex(r)))),
                Err(regex::RegexError::Invalid { pattern, detail }) => Value::err(Value::variant(
                    0,
                    vec![Value::str(pattern), Value::str(detail)],
                )),
            },
            RegexIsMatch => Value::Bool(regex_of(&a[0]).is_match(a[1].as_str())),
            RegexFind => Value::option(regex_of(&a[0]).find(a[1].as_str()).map(|m| {
                Value::record(vec![
                    Value::str(m.text),
                    Value::Int(m.start),
                    Value::Int(m.end),
                ])
            })),
            RegexFindAll => strings(regex_of(&a[0]).find_all(a[1].as_str())),
            RegexCaptures => Value::option(regex_of(&a[0]).captures(a[1].as_str()).map(strings)),
            RegexReplaceAll => {
                Value::str(regex_of(&a[0]).replace_all(a[1].as_str(), a[2].as_str()))
            }
            RegexSplit => strings(regex_of(&a[0]).split(a[1].as_str())),
        };
        Ok(IOut::Val(out))
    }

    /// Runs a mutating (`var self`) intrinsic on a place.
    pub(crate) fn mut_intrinsic(
        &mut self,
        intr: Intrinsic,
        base: usize,
        place: &CPlace,
        a: &mut [Value],
        place_idx: u32,
    ) -> Result<IOut, Fault> {
        use Intrinsic::*;
        let prog = self.prog.clone();
        let types = &prog.module.types;
        let slot = place_mut(&mut self.regs, base, place, types, false)?;
        let out = match (intr, slot) {
            (ListPush, Value::List(rc)) => {
                Rc::make_mut(rc).0.push(take(&mut a[0]));
                Value::Unit
            }
            (ListPop, Value::List(rc)) => {
                if rc.0.is_empty() {
                    Value::none()
                } else {
                    Value::option(Rc::make_mut(rc).0.pop())
                }
            }
            (ListInsert, Value::List(rc)) => {
                let at = a[0].as_int();
                let len = rc.0.len();
                match usize::try_from(at).ok().filter(|u| *u <= len) {
                    Some(u) => Rc::make_mut(rc).0.insert(u, take(&mut a[1])),
                    None => {
                        return Err(Fault::from(Panic::index(format!(
                            "insert position {at} is out of range for a list of length {len}"
                        ))))
                    }
                }
                Value::Unit
            }
            (ListRemoveAt, Value::List(rc)) => {
                let at = a[0].as_int();
                let len = rc.0.len();
                match usize::try_from(at).ok().filter(|u| *u < len) {
                    Some(u) => {
                        Rc::make_mut(rc).0.remove(u);
                    }
                    None => return Err(crate::vm::index_fault(at, len)),
                }
                Value::Unit
            }
            (ListClear, v @ Value::List(_)) => {
                *v = Value::list(Vec::new());
                Value::Unit
            }
            (MapUpdate, Value::Map(rc)) => {
                let key = take(&mut a[0]);
                let default = take(&mut a[1]);
                let m = Rc::make_mut(rc);
                let cur = std::mem::take(m.entry(key.clone()).or_insert(default));
                let f = take(&mut a[2]);
                return Ok(IOut::Native(Box::new(Native::MapUpdate(Box::new(
                    crate::native::MapUpdate {
                        place: place_idx,
                        key,
                        f,
                        arg: Some(cur),
                    },
                )))));
            }
            (MapRemove, Value::Map(rc)) => {
                if rc.contains_key(&a[0]) {
                    Rc::make_mut(rc).shift_remove(&a[0]);
                }
                Value::Unit
            }
            (MapClear, v @ Value::Map(_)) => {
                *v = Value::map(MapObj::default());
                Value::Unit
            }
            (SetInsert, Value::Set(rc)) => {
                if !rc.contains(&a[0]) {
                    Rc::make_mut(rc).insert(take(&mut a[0]));
                }
                Value::Unit
            }
            (SetRemove, Value::Set(rc)) => {
                if rc.contains(&a[0]) {
                    Rc::make_mut(rc).shift_remove(&a[0]);
                }
                Value::Unit
            }
            (SetClear, v @ Value::Set(_)) => {
                *v = Value::set(SetObj::default());
                Value::Unit
            }
            (BytesPush, Value::Bytes(b)) => {
                b.push(a[0].as_int())?;
                Value::Unit
            }
            (BytesSet, Value::Bytes(b)) => {
                b.set(a[0].as_int(), a[1].as_int())?;
                Value::Unit
            }
            (i, v) => {
                return Err(Fault::panic(format!(
                    "internal error: {} can't change a {}",
                    i.name(),
                    v.kind()
                )))
            }
        };
        Ok(IOut::Val(out))
    }
}

fn list_chain(
    intr: Intrinsic,
    source: Value,
    stages: Vec<StageSpec>,
    sink: SinkSpec,
) -> Box<Native> {
    chain(
        intr.name(),
        ChainSpec {
            source,
            range: None,
            stages,
            sink,
        },
    )
}
