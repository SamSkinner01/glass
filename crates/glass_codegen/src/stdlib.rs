//! The rest of the stdlib in native code: `Bytes`, `Atom`, tasks and `par_map`, a few hot
//! effects called directly (`sleep`, `random.int`, `random.float`, `time.unix_ms`), and
//! the effect bridge for everything else (ADR-234): files, environment, subprocesses, HTTP
//! and sockets, JSON, CSV, `cli.parse`, regexes and the rest of `time` and `random` call
//! `glass_rt_intrinsic` with their operands spilled to memory and their types, and the
//! runtime runs the VM's implementation on `glass_vm` values (reflect.rs).

use crate::emit::Cg;
use crate::ownership::{FnPlan, Mode};
use glass_ir::*;

impl Cg<'_> {
    /// The type of a bridge operand: its own, or a stand-in for a constant typed by its
    /// context (the conversion of an empty collection or `None` doesn't depend on it).
    fn bridge_ty(&mut self, a: &Operand) -> TypeId {
        if let Some(t) = self.op_ty(a) {
            return t;
        }
        let types = &mut self.lay.types;
        match a {
            Operand::Const(Const::EmptyList) => types.list(TypeId::STRING),
            Operand::Const(Const::EmptyMap) => types.map(TypeId::STRING, TypeId::STRING),
            Operand::Const(Const::EmptySet) => types.set(TypeId::STRING),
            Operand::Const(Const::None) => types.option(TypeId::STRING),
            _ => TypeId::UNIT,
        }
    }

    /// `glass_rt_intrinsic(index, argv, types, n, ret, out, site)`: the VM's implementation of
    /// `i` on converted values.
    pub fn bridge(&mut self, plan: &FnPlan, i: Intrinsic, a: &[Operand], t: TypeId) -> String {
        let n = a.len();
        let argv = if n == 0 { "null".to_string() } else { self.alloca(&format!("[{n} x ptr]")) };
        let mut tys = Vec::with_capacity(n);
        for (k, op) in a.iter().enumerate() {
            let at = self.bridge_ty(op);
            let v = self.operand(plan, op, at, Mode::Borrow);
            let ty = self.ty(at);
            let p = self.spill(&ty, &v);
            let slot = self.val(format!("getelementptr inbounds [{n} x ptr], ptr {argv}, i64 0, i64 {k}"));
            self.emit(format!("store ptr {p}, ptr {slot}"));
            tys.push(at);
        }
        let tys_c = if n == 0 { "null".to_string() } else { self.type_ids(&tys) };
        self.reflect(t);
        let rty = self.ty(t);
        let out = self.alloca(&rty);
        let site = self.site();
        let idx = Intrinsic::ALL.iter().position(|x| *x == i).expect("intrinsic index");
        self.emit(format!(
            "call void @glass_rt_intrinsic(i32 {idx}, ptr {argv}, ptr {tys_c}, i32 {n}, i32 {}, ptr {out}, ptr {site})",
            t.0
        ));
        self.val(format!("load {rty}, ptr {out}"))
    }

    /// `void gclo.T(ptr code, ptr env, ptr argv, ptr out)`: calls a function value of type
    /// `ft` with the borrowed arguments `argv` points to and writes the owned result to
    /// `out` (the runtime calls function values through it: `spawn`, `par_map`, `Atom.update`).
    pub fn clo_thunk(&mut self, ft: TypeId) -> String {
        if let Some(n) = self.clo_thunks.get(&ft) {
            return n.clone();
        }
        let name = format!("@\"gclo.{}\"", ft.0);
        self.clo_thunks.insert(ft, name.clone());
        let (params, ret) = match self.lay.types.get(ft).clone() {
            Type::Fn { params, ret } => (params, ret),
            _ => (Vec::new(), TypeId::UNIT),
        };
        let saved = self.begin_fn();
        let mut tys = vec!["ptr".to_string()];
        let mut vals = vec!["ptr %env".to_string()];
        for (i, p) in params.iter().enumerate() {
            let ty = self.ty(*p);
            let pp = self.val(format!("getelementptr inbounds ptr, ptr %argv, i64 {i}"));
            let ap = self.val(format!("load ptr, ptr {pp}"));
            let v = self.val(format!("load {ty}, ptr {ap}"));
            tys.push(ty.clone());
            vals.push(format!("{ty} {v}"));
        }
        tys.push("ptr".into());
        vals.push("ptr null".into());
        let rty = self.ty(ret);
        let r = self.val(format!("call {rty} ({}) %code({})", tys.join(", "), vals.join(", ")));
        self.emit(format!("store {rty} {r}, ptr %out"));
        self.emit("ret void");
        self.end_fn(&format!("define internal void {name}(ptr %code, ptr %env, ptr %argv, ptr %out)"), saved);
        name
    }

    /// `(code, env)` of a borrowed function value.
    fn fn_parts(&mut self, fv: &str) -> (String, String) {
        let code = self.val(format!("extractvalue {{ptr, ptr}} {fv}, 0"));
        let env = self.val(format!("extractvalue {{ptr, ptr}} {fv}, 1"));
        (code, env)
    }

    /// `spawn f()` in `scope`: the task gets its own reference to the function value.
    pub fn spawn(&mut self, plan: &FnPlan, scope: &Operand, body: &Operand, t: TypeId) -> String {
        let sc = self.operand(plan, scope, TypeId::SCOPE, Mode::Borrow);
        let ft = self.op_ty(body).unwrap_or(TypeId::UNIT);
        let fv = self.operand(plan, body, ft, Mode::Borrow);
        self.dup_val(ft, &fv);
        let rt = match self.lay.types.get(t) {
            Type::Task(r) => *r,
            _ => TypeId::UNIT,
        };
        let thunk = self.clo_thunk(ft);
        let (code, env) = self.fn_parts(&fv);
        let size = self.lay.get(rt).size;
        let ti = self.ti(rt);
        self.val(format!("call ptr @glass_rt_spawn(ptr {sc}, ptr {thunk}, ptr {code}, ptr {env}, i64 {size}, ptr {ti})"))
    }

    /// Intrinsics outside `intrinsics.rs`; `None` if `i` isn't one of them.
    pub fn stdlib_intrinsic(&mut self, plan: &FnPlan, i: Intrinsic, a: &[Operand], t: TypeId) -> Option<String> {
        use Intrinsic::*;
        let site = self.site();
        let r = match i {
            // ---- Bytes ----
            BytesFrom => {
                let lt = self.op_ty(&a[0]).unwrap_or_else(|| self.lay.types.list(TypeId::INT));
                let l = self.operand(plan, &a[0], lt, Mode::Borrow);
                self.val(format!("call ptr @glass_rt_bytes_from_list(ptr {l}, ptr {site})"))
            }
            BytesLen | BytesIsEmpty => {
                let b = self.operand(plan, &a[0], TypeId::BYTES, Mode::Borrow);
                let lp = self.val(format!("getelementptr inbounds i64, ptr {b}, i64 1"));
                let n = self.val(format!("load i64, ptr {lp}"));
                if i == BytesLen {
                    n
                } else {
                    self.val(format!("icmp eq i64 {n}, 0"))
                }
            }
            BytesGet => {
                let b = self.operand(plan, &a[0], TypeId::BYTES, Mode::Borrow);
                let k = self.operand(plan, &a[1], TypeId::INT, Mode::Borrow);
                let lp = self.val(format!("getelementptr inbounds i64, ptr {b}, i64 1"));
                let n = self.val(format!("load i64, ptr {lp}"));
                let ok = self.val(format!("icmp ult i64 {k}, {n}"));
                self.opt_if(t, &ok, |cg| {
                    let p = cg.val(format!("getelementptr inbounds i8, ptr {b}, i64 24"));
                    let q = cg.val(format!("getelementptr inbounds i8, ptr {p}, i64 {k}"));
                    let x = cg.val(format!("load i8, ptr {q}"));
                    cg.val(format!("zext i8 {x} to i64"))
                })
            }
            BytesIndex => {
                let b = self.operand(plan, &a[0], TypeId::BYTES, Mode::Borrow);
                let k = self.operand(plan, &a[1], TypeId::INT, Mode::Borrow);
                self.val(format!("call i64 @glass_rt_bytes_index(ptr {b}, i64 {k}, ptr {site})"))
            }
            BytesSlice => {
                let b = self.operand(plan, &a[0], TypeId::BYTES, Mode::Borrow);
                let s = self.operand(plan, &a[1], TypeId::INT, Mode::Borrow);
                let e = self.operand(plan, &a[2], TypeId::INT, Mode::Borrow);
                self.val(format!("call ptr @glass_rt_bytes_slice(ptr {b}, i64 {s}, i64 {e}, ptr {site})"))
            }
            BytesToList => {
                let b = self.operand(plan, &a[0], TypeId::BYTES, Mode::Borrow);
                self.val(format!("call ptr @glass_rt_bytes_to_list(ptr {b})"))
            }
            BytesDecodeUtf8 => {
                let b = self.operand(plan, &a[0], TypeId::BYTES, Mode::Borrow);
                let out = self.alloca("{i64, i64}");
                let ok = self.val(format!("call zeroext i1 @glass_rt_bytes_decode_utf8(ptr {b}, ptr {out})"));
                self.opt_if(t, &ok, |cg| cg.val(format!("load {{i64, i64}}, ptr {out}")))
            }
            StrBytes => {
                let s = self.operand(plan, &a[0], TypeId::STRING, Mode::Borrow);
                self.val(format!("call ptr @glass_rt_str_bytes({{i64, i64}} {s})"))
            }

            // ---- tasks ----
            TaskJoin => {
                let tt = self.op_ty(&a[0]).unwrap_or(TypeId::UNIT);
                let task = self.operand(plan, &a[0], tt, Mode::Borrow);
                let ty = self.ty(t);
                let out = self.alloca(&ty);
                self.emit(format!("store {ty} zeroinitializer, ptr {out}"));
                self.emit(format!("call void @glass_rt_join(ptr {task}, ptr {out})"));
                self.val(format!("load {ty}, ptr {out}"))
            }
            ListParMap => {
                let lt = self.op_ty(&a[0]).unwrap_or(t);
                let et = self.lay.types.list_elem(lt).unwrap_or(TypeId::UNIT);
                let ot = self.lay.types.list_elem(t).unwrap_or(TypeId::UNIT);
                let xs = self.operand(plan, &a[0], lt, Mode::Borrow);
                let ft = self.op_ty(&a[1]).unwrap_or(TypeId::UNIT);
                let fv = self.operand(plan, &a[1], ft, Mode::Borrow);
                let max = self.operand(plan, &a[2], TypeId::INT, Mode::Borrow);
                let thunk = self.clo_thunk(ft);
                let (code, env) = self.fn_parts(&fv);
                let size = self.lay.get(et).size;
                let oti = self.ti(ot);
                self.val(format!(
                    "call ptr @glass_rt_par_map(ptr {xs}, ptr {thunk}, ptr {code}, ptr {env}, i64 {size}, ptr {oti}, i64 {max}, ptr {site})"
                ))
            }

            // ---- Atom ----
            AtomNew => {
                let vt = self.op_ty(&a[0]).unwrap_or(TypeId::UNIT);
                let v = self.operand(plan, &a[0], vt, Mode::Borrow);
                let ty = self.ty(vt);
                let p = self.spill(&ty, &v);
                let ti = self.ti(vt);
                self.val(format!("call ptr @glass_rt_atom_new(ptr {p}, ptr {ti})"))
            }
            AtomGet => {
                let at = self.op_ty(&a[0]).unwrap_or(TypeId::UNIT);
                let atom = self.operand(plan, &a[0], at, Mode::Borrow);
                let ty = self.ty(t);
                let out = self.alloca(&ty);
                self.emit(format!("call void @glass_rt_atom_get(ptr {atom}, ptr {out}, ptr {site})"));
                self.val(format!("load {ty}, ptr {out}"))
            }
            AtomSet => {
                let at = self.op_ty(&a[0]).unwrap_or(TypeId::UNIT);
                let vt = match self.lay.types.get(at) {
                    Type::Atom(v) => *v,
                    _ => TypeId::UNIT,
                };
                let atom = self.operand(plan, &a[0], at, Mode::Borrow);
                let v = self.operand(plan, &a[1], vt, Mode::Borrow);
                let ty = self.ty(vt);
                let p = self.spill(&ty, &v);
                self.emit(format!("call void @glass_rt_atom_set(ptr {atom}, ptr {p})"));
                "0".into()
            }
            AtomUpdate | AtomUpdateAndGet => {
                let at = self.op_ty(&a[0]).unwrap_or(TypeId::UNIT);
                let atom = self.operand(plan, &a[0], at, Mode::Borrow);
                let ft = self.op_ty(&a[1]).unwrap_or(TypeId::UNIT);
                let fv = self.operand(plan, &a[1], ft, Mode::Borrow);
                let thunk = self.clo_thunk(ft);
                let (code, env) = self.fn_parts(&fv);
                if i == AtomUpdate {
                    self.emit(format!(
                        "call void @glass_rt_atom_update(ptr {atom}, ptr {thunk}, ptr {code}, ptr {env}, ptr null, ptr {site})"
                    ));
                    "0".into()
                } else {
                    let ty = self.ty(t);
                    let out = self.alloca(&ty);
                    self.emit(format!(
                        "call void @glass_rt_atom_update(ptr {atom}, ptr {thunk}, ptr {code}, ptr {env}, ptr {out}, ptr {site})"
                    ));
                    self.val(format!("load {ty}, ptr {out}"))
                }
            }

            // ---- hot effects, called directly ----
            TimeSleep => {
                let ms = self.operand(plan, &a[0], TypeId::INT, Mode::Borrow);
                self.emit(format!("call void @glass_rt_sleep(i64 {ms})"));
                "0".into()
            }
            TimeUnixMs => self.val("call i64 @glass_rt_time_unix_ms()"),
            RandomInt => {
                let lo = self.operand(plan, &a[0], TypeId::INT, Mode::Borrow);
                let hi = self.operand(plan, &a[1], TypeId::INT, Mode::Borrow);
                self.val(format!("call i64 @glass_rt_random_int(i64 {lo}, i64 {hi}, ptr {site})"))
            }
            RandomFloat => self.val("call double @glass_rt_random_float()"),

            // ---- servers: a task per request or connection ----
            ServerServe | ListenerServe => {
                let ht = self.op_ty(&a[0]).unwrap_or(TypeId::UNIT);
                let server = self.operand(plan, &a[0], ht, Mode::Borrow);
                let ft = self.op_ty(&a[1]).unwrap_or(TypeId::UNIT);
                let fv = self.operand(plan, &a[1], ft, Mode::Borrow);
                let (params, fret) = match self.lay.types.get(ft).clone() {
                    Type::Fn { params, ret } => (params, ret),
                    _ => (Vec::new(), TypeId::UNIT),
                };
                let arg = params.first().copied().unwrap_or(TypeId::UNIT);
                self.reflect(arg);
                self.reflect(fret);
                self.reflect(t);
                let thunk = self.clo_thunk(ft);
                let (code, env) = self.fn_parts(&fv);
                let ty = self.ty(t);
                let out = self.alloca(&ty);
                let kind = if i == ServerServe { 0 } else { 1 };
                self.emit(format!(
                    "call void @glass_rt_serve(i32 {kind}, ptr {server}, ptr {thunk}, ptr {code}, ptr {env}, i32 {}, i32 {}, i32 {}, ptr {out}, ptr {site})",
                    arg.0, fret.0, t.0
                ));
                self.val(format!("load {ty}, ptr {out}"))
            }

            _ if i.effect().is_some() || is_bridged(i) => self.bridge(plan, i, a, t),
            _ => return None,
        };
        Some(r)
    }

    /// Mutating `Bytes` methods on a place.
    pub fn bytes_call_mut(&mut self, plan: &FnPlan, i: Intrinsic, place: &Place, a: &[Operand]) -> Option<String> {
        let site = self.site();
        match i {
            Intrinsic::BytesPush => {
                let x = self.operand(plan, &a[0], TypeId::INT, Mode::Borrow);
                let slot = self.place_ptr(plan, place, true, None);
                let tmp = self.tmp_slot(&slot);
                self.emit(format!("call void @glass_rt_bytes_push(ptr {tmp}, i64 {x}, ptr {site})"));
                self.slot_back(&tmp, &slot);
                Some("0".into())
            }
            Intrinsic::BytesSet => {
                let k = self.operand(plan, &a[0], TypeId::INT, Mode::Borrow);
                let x = self.operand(plan, &a[1], TypeId::INT, Mode::Borrow);
                let slot = self.place_ptr(plan, place, true, None);
                let tmp = self.tmp_slot(&slot);
                self.emit(format!("call void @glass_rt_bytes_set(ptr {tmp}, i64 {k}, i64 {x}, ptr {site})"));
                self.slot_back(&tmp, &slot);
                Some("0".into())
            }
            _ => None,
        }
    }
}

/// Pure stdlib functions that also go through the bridge (they're type-directed or rare).
fn is_bridged(i: Intrinsic) -> bool {
    use Intrinsic::*;
    matches!(
        i,
        JsonEncode
            | JsonEncodePretty
            | JsonDecode
            | CsvDecode
            | CsvEncode
            | CsvParse
            | TimeFormatIso
            | TimeParseIso
            | RegexNew
            | RegexIsMatch
            | RegexFind
            | RegexFindAll
            | RegexCaptures
            | RegexReplaceAll
            | RegexSplit
            | ServerPort
            | ListenerPort
    )
}

/// The `glass_rt_*` declarations the code in this file uses.
pub const STDLIB_DECLS: &str = "\
declare void @glass_rt_intrinsic(i32, ptr, ptr, i32, i32, ptr, ptr)
declare ptr @glass_rt_bytes_from_list(ptr, ptr)
declare i64 @glass_rt_bytes_index(ptr, i64, ptr)
declare ptr @glass_rt_bytes_slice(ptr, i64, i64, ptr)
declare ptr @glass_rt_bytes_to_list(ptr)
declare zeroext i1 @glass_rt_bytes_decode_utf8(ptr, ptr)
declare ptr @glass_rt_str_bytes({i64, i64})
declare void @glass_rt_bytes_push(ptr, i64, ptr)
declare void @glass_rt_bytes_set(ptr, i64, i64, ptr)
declare ptr @glass_rt_bytes_concat(ptr, ptr)
declare zeroext i1 @glass_rt_bytes_eq(ptr, ptr)
declare i64 @glass_rt_bytes_hash(ptr)
declare i32 @glass_rt_bytes_cmp(ptr, ptr)
declare void @glass_rt_show_bytes(ptr, ptr)
@glass_rt_byte_info = external global i8
@glass_rt_mt = external global i8
declare void @glass_rt_handle_free(ptr)
declare void @glass_rt_show_handle(ptr, ptr)
declare ptr @glass_rt_atom_new(ptr, ptr)
declare void @glass_rt_atom_free(ptr)
declare void @glass_rt_atom_get(ptr, ptr, ptr)
declare void @glass_rt_atom_set(ptr, ptr)
declare void @glass_rt_atom_update(ptr, ptr, ptr, ptr, ptr, ptr)
declare void @glass_rt_show_atom(ptr, ptr)
declare ptr @glass_rt_scope_enter()
declare void @glass_rt_scope_exit(ptr, i1 zeroext)
declare ptr @glass_rt_spawn(ptr, ptr, ptr, ptr, i64, ptr)
declare void @glass_rt_join(ptr, ptr)
declare ptr @glass_rt_par_map(ptr, ptr, ptr, ptr, i64, ptr, i64, ptr)
declare void @glass_rt_sleep(i64)
declare i64 @glass_rt_time_unix_ms()
declare i64 @glass_rt_random_int(i64, i64, ptr)
declare double @glass_rt_random_float()
declare void @glass_rt_serve(i32, ptr, ptr, ptr, ptr, i32, i32, i32, ptr, ptr)
";
