//! Run-time reflection (ADR-235): converts native values to `glass_vm` values and back,
//! using the type table and layouts generated code embeds (`@glass.reflect`, see
//! `glass_codegen/src/typeblob.rs`). The type-directed stdlib (`json`, `csv`, `cli`), the
//! effect bridge and the property-test runner work on `glass_vm` values, so they are the
//! VM's own code and behave the same.
//!
//! Conversions copy: [`Reflect::to_value`] reads a native value without consuming it;
//! [`Reflect::write_value`] builds a fresh, owned native value.

use crate::alloc;
use crate::list::{self, ListObj};
use crate::map::{self, MapObj};
use crate::string::{self, GStr};
use crate::typeblob::{self, TyLayout};
use crate::TypeInfo;
use glass_ir::{FuncId, TestDef, Type, TypeId, TypeTable};
use glass_runtime::GlassBytes;
use glass_vm::value::{Handle, MapObj as VMap, SetObj as VSet, Value};
use std::collections::HashMap;
use std::ptr;
use std::rc::Rc;
use std::sync::OnceLock;

/// A function the runtime can call with reflected values: `thunk(argv, out)` takes owned
/// arguments through `argv` and writes the owned result to `out`.
#[repr(C)]
pub struct CallEntry {
    pub func: u64,
    pub thunk: unsafe extern "C" fn(*const *mut u8, *mut u8),
    pub params: *const u32,
    pub nparams: u64,
    pub ret: u64,
}

/// `@glass.reflect`.
#[repr(C)]
pub struct ReflectInfo {
    pub blob: *const u8,
    pub blob_len: u64,
    pub infos: *const *const TypeInfo,
    pub ntypes: u64,
    pub calls: *const CallEntry,
    pub ncalls: u64,
}

pub struct Reflect {
    pub types: TypeTable,
    layouts: Vec<Option<TyLayout>>,
    /// The tests of a test executable, by test number.
    pub tests: Vec<TestDef>,
    infos: Vec<*const TypeInfo>,
    calls: HashMap<u32, *const CallEntry>,
}

unsafe impl Send for Reflect {}
unsafe impl Sync for Reflect {}

static REFLECT: OnceLock<Reflect> = OnceLock::new();

/// The program's reflection data (decoded on first use).
pub fn reflect() -> &'static Reflect {
    REFLECT.get_or_init(|| unsafe {
        let info = crate::start::program_info().and_then(|i| i.reflect.as_ref()).expect("reflection data");
        let blob = std::slice::from_raw_parts(info.blob, info.blob_len as usize);
        let d = typeblob::decode(blob);
        let infos = std::slice::from_raw_parts(info.infos, info.ntypes as usize).to_vec();
        let mut calls = HashMap::new();
        for i in 0..info.ncalls as usize {
            let e = info.calls.add(i);
            calls.insert((*e).func as u32, e);
        }
        Reflect { types: d.types, layouts: d.layouts, tests: d.tests, infos, calls }
    })
}

/// The handle behind a `Regex`, `Conn` or `Instant` value: a counted box.
#[repr(C)]
pub struct HandleObj {
    pub rc: i64,
    pub h: Rc<Handle>,
}

pub unsafe fn new_handle(h: Handle) -> *mut HandleObj {
    let p = alloc::alloc(std::mem::size_of::<HandleObj>()) as *mut HandleObj;
    p.write(HandleObj { rc: 1, h: Rc::new(h) });
    p
}

/// The `glass_vm` value of a handle. Its `Rc` count isn't atomic, so while tasks run on
/// several threads (ADR-236) each conversion gets its own copy of the handle (a `Regex`
/// shares its compiled program, a `Conn` its socket) instead of a count on the shared one.
unsafe fn handle_value(p: *const HandleObj) -> Value {
    if !crate::mt() {
        return Value::Handle((*p).h.clone());
    }
    let h = match &*(*p).h {
        Handle::Regex(r) => Handle::Regex(r.clone()),
        Handle::Conn(c) => Handle::Conn(c.clone()),
        Handle::Instant(i) => Handle::Instant(*i),
        Handle::Server(s) => Handle::Server(s.clone()),
        Handle::Listener(l) => Handle::Listener(l.clone()),
    };
    Value::Handle(Rc::new(h))
}

#[no_mangle]
pub unsafe extern "C" fn glass_rt_handle_free(p: *mut HandleObj) {
    ptr::drop_in_place(p);
    alloc::free(p.cast(), std::mem::size_of::<HandleObj>());
}

/// A scratch buffer for one native value, 8-byte aligned.
pub struct Slot(Vec<u64>);

impl Slot {
    pub fn new(size: usize) -> Slot {
        Slot(vec![0u64; size.div_ceil(8).max(1)])
    }
    pub fn ptr(&mut self) -> *mut u8 {
        self.0.as_mut_ptr().cast()
    }
}

impl Reflect {
    pub fn info(&self, t: TypeId) -> *const TypeInfo {
        let p = self.infos.get(t.index()).copied().unwrap_or(ptr::null());
        assert!(!p.is_null(), "internal error: no type information for {}", self.types.display(t));
        p
    }

    pub(crate) fn layout(&self, t: TypeId) -> &TyLayout {
        match self.layouts.get(t.index()).and_then(|l| l.as_ref()) {
            Some(l) => l,
            None => panic!("internal error: no layout for {}", self.types.display(t)),
        }
    }

    /// The size of a value of type `t` in memory.
    pub fn size(&self, t: TypeId) -> usize {
        match self.types.get(t) {
            Type::Unit | Type::Bool => 1,
            Type::Char => 4,
            Type::Int | Type::Float => 8,
            Type::String | Type::Fn { .. } => 16,
            Type::List(_) | Type::Map(..) | Type::Set(_) | Type::Bytes | Type::Handle(_) | Type::Atom(_) | Type::Task(_) | Type::Scope => 8,
            _ => self.layout(t).size as usize,
        }
    }

    /// Releases the native value at `p`.
    pub unsafe fn drop_at(&self, p: *mut u8, t: TypeId) {
        match self.types.get(t) {
            Type::Unit | Type::Bool | Type::Int | Type::Float | Type::Char => {}
            _ => (*self.info(t)).drop_at(p),
        }
    }

    /// The `glass_vm` value of the native value at `p` (which stays valid).
    pub unsafe fn to_value(&self, p: *const u8, t: TypeId) -> Value {
        match self.types.get(t) {
            Type::Unit => Value::Unit,
            Type::Bool => Value::Bool(*p != 0),
            Type::Int => Value::Int(*(p as *const i64)),
            Type::Float => Value::Float(*(p as *const f64)),
            Type::Char => Value::Char(char::from_u32(*(p as *const u32)).unwrap_or('\u{fffd}')),
            Type::String => Value::str((*(p as *const GStr)).as_str()),
            Type::Bytes => Value::Bytes(GlassBytes::from_vec(crate::bytes::slice(*(p as *const *mut ListObj)).to_vec())),
            Type::List(e) => {
                let e = *e;
                let l = *(p as *const *mut ListObj);
                let size = self.size(e);
                let d = list::data(l);
                Value::list((0..(*l).len as usize).map(|i| self.to_value(d.add(i * size), e)).collect())
            }
            Type::Map(k, v) => {
                let (k, v) = (*k, *v);
                let mut out = VMap::default();
                map::for_each(*(p as *const *mut MapObj), |kp, vp| {
                    out.insert(self.to_value(kp, k), self.to_value(vp, v));
                });
                Value::map(out)
            }
            Type::Set(e) => {
                let e = *e;
                let mut out = VSet::default();
                map::for_each(*(p as *const *mut MapObj), |kp, _| {
                    out.insert(self.to_value(kp, e));
                });
                Value::set(out)
            }
            Type::Tuple(fs) => {
                let l = self.layout(t);
                Value::record(fs.iter().zip(l.offsets.iter()).map(|(f, o)| self.to_value(p.add(*o as usize), *f)).collect())
            }
            Type::Struct(_) => {
                let l = self.layout(t);
                let d = self.types.struct_def(t);
                Value::record(d.fields.iter().zip(l.offsets.iter()).map(|(f, o)| self.to_value(p.add(*o as usize), f.ty)).collect())
            }
            Type::Enum(_) => {
                let l = self.layout(t);
                let tag = *(p as *const u32);
                let var = &l.variants[tag as usize];
                let d = self.types.enum_def(t);
                let base = if var.boxed { *(p.add(l.payload as usize) as *const *const u8) } else { p.add(l.payload as usize) };
                let fields = d.variants[tag as usize]
                    .fields
                    .iter()
                    .zip(var.offsets.iter())
                    .map(|(f, o)| self.to_value(base.add(*o as usize), f.ty))
                    .collect();
                Value::variant(tag, fields)
            }
            Type::Handle(_) => handle_value(*(p as *const *mut HandleObj)),
            other => panic!("internal error: can't convert a {other:?} value"),
        }
    }

    /// Writes an owned native copy of `v` (of type `t`) to `dst`.
    pub unsafe fn write_value(&self, v: &Value, t: TypeId, dst: *mut u8) {
        match (self.types.get(t), v) {
            (Type::Unit, _) => *dst = 0,
            (Type::Bool, Value::Bool(b)) => *dst = *b as u8,
            (Type::Int, Value::Int(i)) => *(dst as *mut i64) = *i,
            (Type::Float, Value::Float(f)) => *(dst as *mut f64) = *f,
            (Type::Char, Value::Char(c)) => *(dst as *mut u32) = *c as u32,
            (Type::String, Value::Str(s)) => *(dst as *mut GStr) = string::from_str(s.as_str()),
            (Type::Bytes, Value::Bytes(b)) => *(dst as *mut *mut ListObj) = crate::bytes::from_slice(b.as_slice()),
            (Type::List(e), Value::List(o)) => {
                let e = *e;
                let size = self.size(e);
                let n = o.0.len();
                let l = list::alloc_list(n, size.max(1));
                for (i, x) in o.0.iter().enumerate() {
                    self.write_value(x, e, list::data(l).add(i * size));
                }
                if n > 0 {
                    (*l).len = n as i64;
                }
                *(dst as *mut *mut ListObj) = l;
            }
            (Type::Map(k, vt), Value::Map(m)) => {
                let (k, vt) = (*k, *vt);
                let (kti, vti) = (self.info(k), self.info(vt));
                let mut mp: *mut MapObj = ptr::null_mut();
                let mut key = Slot::new(self.size(k));
                for (kv, vv) in m.iter() {
                    self.write_value(kv, k, key.ptr());
                    let mut inserted = false;
                    let vp = map::glass_rt_map_slot(&mut mp, key.ptr(), true, &mut inserted, kti, vti, ptr::null());
                    if !inserted {
                        self.drop_at(vp, vt);
                    }
                    self.write_value(vv, vt, vp);
                    self.drop_at(key.ptr(), k);
                }
                *(dst as *mut *mut MapObj) = mp;
            }
            (Type::Set(e), Value::Set(s)) => {
                let e = *e;
                let kti = self.info(e);
                let mut mp: *mut MapObj = ptr::null_mut();
                let mut key = Slot::new(self.size(e));
                for x in s.iter() {
                    self.write_value(x, e, key.ptr());
                    map::glass_rt_set_insert(&mut mp, key.ptr(), kti);
                    self.drop_at(key.ptr(), e);
                }
                *(dst as *mut *mut MapObj) = mp;
            }
            (Type::Tuple(fs), Value::Record(o)) => {
                let l = self.layout(t);
                for ((f, o), x) in fs.iter().zip(l.offsets.iter()).zip(o.0.iter()) {
                    self.write_value(x, *f, dst.add(*o as usize));
                }
            }
            (Type::Struct(_), Value::Record(o)) => {
                let l = self.layout(t);
                let d = self.types.struct_def(t);
                for ((f, off), x) in d.fields.iter().zip(l.offsets.iter()).zip(o.0.iter()) {
                    self.write_value(x, f.ty, dst.add(*off as usize));
                }
            }
            (Type::Enum(_), Value::Enum(tag, payload)) => {
                let l = self.layout(t);
                ptr::write_bytes(dst, 0, l.size as usize);
                *(dst as *mut u32) = *tag;
                let var = &l.variants[*tag as usize];
                let d = self.types.enum_def(t);
                let fields = &d.variants[*tag as usize].fields;
                let base = if var.boxed {
                    let b = alloc::alloc(var.box_size as usize);
                    ptr::write_bytes(b, 0, var.box_size as usize);
                    *(b as *mut i64) = 1;
                    *(dst.add(l.payload as usize) as *mut *mut u8) = b;
                    b
                } else {
                    dst.add(l.payload as usize)
                };
                if let Some(p) = payload {
                    for ((f, o), x) in fields.iter().zip(var.offsets.iter()).zip(p.0.iter()) {
                        self.write_value(x, f.ty, base.add(*o as usize));
                    }
                }
            }
            (Type::Handle(_), Value::Handle(h)) => {
                let p = alloc::alloc(std::mem::size_of::<HandleObj>()) as *mut HandleObj;
                p.write(HandleObj { rc: 1, h: h.clone() });
                *(dst as *mut *mut HandleObj) = p;
            }
            (ty, v) => panic!("internal error: can't write {} as {ty:?}", glass_vm::show::show(&self.types, v, t)),
        }
    }

    /// The parameter types and result type of a function the runtime can call.
    pub fn signature(&self, f: FuncId) -> Option<(Vec<TypeId>, TypeId)> {
        let e = *self.calls.get(&f.0)?;
        unsafe {
            let ps = std::slice::from_raw_parts((*e).params, (*e).nparams as usize);
            Some((ps.iter().map(|p| TypeId(*p)).collect(), TypeId((*e).ret as u32)))
        }
    }

    /// Calls Glass function `f` with `args`, returning its result. A panic inside ends the
    /// process (or, under a catching context, the current task: see `sched`).
    pub unsafe fn call(&self, f: FuncId, args: &[Value]) -> Value {
        let e = *self.calls.get(&f.0).expect("internal error: the function isn't callable from the runtime");
        let ps = std::slice::from_raw_parts((*e).params, (*e).nparams as usize);
        let mut slots: Vec<Slot> = Vec::with_capacity(ps.len());
        for (p, a) in ps.iter().zip(args.iter()) {
            let mut s = Slot::new(self.size(TypeId(*p)));
            self.write_value(a, TypeId(*p), s.ptr());
            slots.push(s);
        }
        let argv: Vec<*mut u8> = slots.iter_mut().map(|s| s.ptr()).collect();
        let ret = TypeId((*e).ret as u32);
        let mut out = Slot::new(self.size(ret));
        ((*e).thunk)(argv.as_ptr(), out.ptr());
        let v = self.to_value(out.ptr(), ret);
        self.drop_at(out.ptr(), ret);
        v
    }
}

/// Show of a `Regex`, `Conn` or `Instant`, as on the VM.
#[no_mangle]
pub unsafe extern "C" fn glass_rt_show_handle(sb: *mut crate::show::Sb, p: *mut HandleObj) {
    let v = handle_value(p);
    let s = glass_vm::show::show(&TypeTable::new(), &v, TypeId::UNIT);
    (*sb).push(s.as_bytes());
}
