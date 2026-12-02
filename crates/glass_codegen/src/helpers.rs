//! Per-type helper functions, generated on demand: reference counting (`vdup`/`vdrop` on
//! values, `pdup`/`pdrop` through pointers), structural `==`, hashing, ordering (partial for
//! `<`, total for sorting), Show, the `TypeInfo` constants that generic runtime code uses,
//! and copy-on-write of boxed enum payloads.

use crate::emit::{Cg, Helper};
use glass_ir::{BuiltinEnum, Type, TypeId};
use std::fmt::Write as _;

const KIND_INT: u32 = 1;
const KIND_STRING: u32 = 2;
const KIND_CHAR: u32 = 3;
const KIND_BOOL: u32 = 4;
const KIND_FLOAT: u32 = 5;

impl Cg<'_> {
    /// `cond ? then : fallthrough`: emits `br cond, %then, %next` and starts `then`; returns
    /// the `next` label to start after the `then` code.
    fn if_then(&mut self, cond: &str) -> String {
        let (lt, ln) = (self.label(), self.label());
        self.emit(format!("br i1 {cond}, label %{lt}, label %{ln}"));
        self.start(&lt);
        ln
    }

    /// Adds (`dup`) or drops one reference to the object whose count is at `obj`: plain
    /// arithmetic, or atomic while tasks run on several threads (`@glass_rt_mt`, ADR-236;
    /// only in programs that start tasks, see `Cg::mt`). Returns the new count.
    fn rc_change(&mut self, obj: &str, dup: bool) -> String {
        let op = if dup { "add" } else { "sub" };
        if !self.mt {
            let rc = self.val(format!("load i64, ptr {obj}{}", crate::emit::TBAA_HDR));
            let n = self.val(format!("{op} i64 {rc}, 1"));
            self.emit(format!("store i64 {n}, ptr {obj}{}", crate::emit::TBAA_HDR));
            return n;
        }
        // Not an atomic load: the flag only changes while no other thread runs Glass code
        // (the scheduler's lock orders it), so this read never races.
        let mt = self.val("load i8, ptr @glass_rt_mt, align 1, !tbaa !8");
        let is_mt = self.val(format!("icmp ne i8 {mt}, 0"));
        let (la, lp, lj) = (self.label(), self.label(), self.label());
        self.emit(format!("br i1 {is_mt}, label %{la}, label %{lp}, !prof !0"));
        self.start(&la);
        let old = if dup {
            self.val(format!("atomicrmw add ptr {obj}, i64 1 monotonic, align 8"))
        } else {
            self.val(format!("atomicrmw sub ptr {obj}, i64 1 acq_rel, align 8"))
        };
        let na = self.val(format!("{} i64 {old}, 1", if dup { "add" } else { "sub" }));
        self.emit(format!("br label %{lj}"));
        self.start(&lp);
        let rc = self.val(format!("load i64, ptr {obj}{}", crate::emit::TBAA_HDR));
        let np = self.val(format!("{} i64 {rc}, 1", if dup { "add" } else { "sub" }));
        self.emit(format!("store i64 {np}, ptr {obj}{}", crate::emit::TBAA_HDR));
        self.emit(format!("br label %{lj}"));
        self.start(&lj);
        self.val(format!("phi i64 [{na}, %{la}], [{np}, %{lp}]"))
    }

    /// Splits on whether either string is on the heap (bit 63 of its second word): the
    /// runtime `call` handles that case, `inline` both strings stored in their values.
    /// Returns the `{ty}` result of whichever ran.
    fn str_split(
        &mut self,
        a: &str,
        b: &str,
        ty: &str,
        call: &str,
        inline: impl FnOnce(&mut Self, [String; 4]) -> String,
    ) -> String {
        let a0 = self.val(format!("extractvalue {{i64, i64}} {a}, 0"));
        let a1 = self.val(format!("extractvalue {{i64, i64}} {a}, 1"));
        let b0 = self.val(format!("extractvalue {{i64, i64}} {b}, 0"));
        let b1 = self.val(format!("extractvalue {{i64, i64}} {b}, 1"));
        let or = self.val(format!("or i64 {a1}, {b1}"));
        let heap = self.val(format!("icmp slt i64 {or}, 0"));
        let (lc, li, lj) = (self.label(), self.label(), self.label());
        self.emit(format!("br i1 {heap}, label %{lc}, label %{li}"));
        self.start(&lc);
        let rc = self.val(format!("call {call}({{i64, i64}} {a}, {{i64, i64}} {b})"));
        self.emit(format!("br label %{lj}"));
        self.start(&li);
        let ri = inline(self, [a0, a1, b0, b1]);
        self.emit(format!("br label %{lj}"));
        self.start(&lj);
        self.val(format!("phi {ty} [{rc}, %{lc}], [{ri}, %{li}]"))
    }

    /// `a == b` on strings. Inline strings are canonical (zero-padded, with the length and
    /// ASCII flag in the last byte), so two are equal exactly when their words are.
    fn str_eq(&mut self, a: &str, b: &str) -> String {
        self.str_split(a, b, "i1", "zeroext i1 @glass_rt_str_eq", |cg, [a0, a1, b0, b1]| {
            let e0 = cg.val(format!("icmp eq i64 {a0}, {b0}"));
            let e1 = cg.val(format!("icmp eq i64 {a1}, {b1}"));
            cg.val(format!("and i1 {e0}, {e1}"))
        })
    }

    /// The byte-wise order of two strings (-1, 0 or 1). Inline strings compare as
    /// big-endian numbers of their zero-padded bytes, then by length (a prefix first).
    fn str_cmp(&mut self, a: &str, b: &str) -> String {
        self.str_split(a, b, "i32", "i32 @glass_rt_str_cmp", |cg, [a0, a1, b0, b1]| {
            const BYTES: &str = "72057594037927935"; // 0x00FF_FFFF_FFFF_FFFF: drops the last byte
            let x0 = cg.val(format!("call i64 @llvm.bswap.i64(i64 {a0})"));
            let y0 = cg.val(format!("call i64 @llvm.bswap.i64(i64 {b0})"));
            let am = cg.val(format!("and i64 {a1}, {BYTES}"));
            let bm = cg.val(format!("and i64 {b1}, {BYTES}"));
            let x1 = cg.val(format!("call i64 @llvm.bswap.i64(i64 {am})"));
            let y1 = cg.val(format!("call i64 @llvm.bswap.i64(i64 {bm})"));
            let al = cg.val(format!("lshr i64 {a1}, 56"));
            let bl = cg.val(format!("lshr i64 {b1}, 56"));
            let x2 = cg.val(format!("and i64 {al}, 63"));
            let y2 = cg.val(format!("and i64 {bl}, 63"));
            let mut lt = cg.val(format!("icmp ult i64 {x2}, {y2}"));
            let mut gt = cg.val(format!("icmp ugt i64 {x2}, {y2}"));
            for (x, y) in [(x1, y1), (x0, y0)] {
                let l = cg.val(format!("icmp ult i64 {x}, {y}"));
                let g = cg.val(format!("icmp ugt i64 {x}, {y}"));
                let e = cg.val(format!("icmp eq i64 {x}, {y}"));
                lt = cg.val(format!("select i1 {e}, i1 {lt}, i1 {l}"));
                gt = cg.val(format!("select i1 {e}, i1 {gt}, i1 {g}"));
            }
            let r = cg.val(format!("select i1 {gt}, i32 1, i32 0"));
            cg.val(format!("select i1 {lt}, i32 -1, i32 {r}"))
        })
    }

    fn end_if(&mut self, next: &str) {
        self.emit(format!("br label %{next}"));
        self.start(next);
    }

    /// The field types of a struct or tuple.
    pub fn record_fields(&self, t: TypeId) -> Vec<TypeId> {
        match self.lay.types.get(t) {
            Type::Tuple(fs) => fs.clone(),
            Type::Struct(_) => self.lay.types.struct_def(t).fields.iter().map(|f| f.ty).collect(),
            _ => Vec::new(),
        }
    }

    fn variant_fields(&self, t: TypeId, k: usize) -> Vec<TypeId> {
        self.lay.types.enum_def(t).variants[k].fields.iter().map(|f| f.ty).collect()
    }

    pub fn gen_helper(&mut self, h: Helper, t: TypeId) {
        let name = self.helpers[&(h, t)].clone();
        if h == Helper::TypeInfo {
            self.gen_type_info(&name, t);
            return;
        }
        let saved = self.begin_fn();
        let ty = self.ty(t);
        let header = match h {
            Helper::VDup => {
                self.gen_vrc(t, true);
                format!("define internal void {name}({ty} %v) alwaysinline")
            }
            Helper::VDrop => {
                self.gen_vrc(t, false);
                format!("define internal void {name}({ty} %v) alwaysinline")
            }
            Helper::PDup => {
                self.gen_prc(t, true);
                format!("define internal void {name}(ptr %p)")
            }
            Helper::PDrop => {
                self.gen_prc(t, false);
                format!("define internal void {name}(ptr %p)")
            }
            Helper::PEq => {
                self.gen_eq(t);
                format!("define internal zeroext i1 {name}(ptr %a, ptr %b)")
            }
            Helper::PHash => {
                self.gen_hash(t);
                format!("define internal i64 {name}(ptr %a)")
            }
            Helper::PCmp => {
                self.gen_cmp(t, false);
                format!("define internal i32 {name}(ptr %a, ptr %b)")
            }
            Helper::PCmpTotal => {
                self.gen_cmp(t, true);
                format!("define internal i32 {name}(ptr %a, ptr %b)")
            }
            Helper::PShow => {
                self.gen_show(t);
                format!("define internal void {name}(ptr %sb, ptr %a)")
            }
            Helper::BoxUnique(k) => {
                self.gen_box_unique(t, k);
                format!("define internal ptr {name}(ptr %slot)")
            }
            Helper::TypeInfo => unreachable!(),
        };
        self.end_fn(&header, saved);
    }

    fn gen_type_info(&mut self, name: &str, t: TypeId) {
        let l = self.lay.get(t);
        let kind = match self.lay.types.get(t) {
            Type::Int => KIND_INT,
            Type::String => KIND_STRING,
            Type::Char => KIND_CHAR,
            Type::Bool => KIND_BOOL,
            Type::Float => KIND_FLOAT,
            _ => 0,
        };
        let (dup, drop) = if l.managed {
            (self.helper(Helper::PDup, t), self.helper(Helper::PDrop, t))
        } else {
            ("null".into(), "null".into())
        };
        let eq = self.helper(Helper::PEq, t);
        let hash = self.helper(Helper::PHash, t);
        let cmp = self.helper(Helper::PCmpTotal, t);
        let show = self.helper(Helper::PShow, t);
        self.global(format!(
            "{name} = private unnamed_addr constant {{i64, i64, i64, ptr, ptr, ptr, ptr, ptr, ptr}} {{i64 {}, i64 {}, i64 {kind}, ptr {dup}, ptr {drop}, ptr {eq}, ptr {hash}, ptr {cmp}, ptr {show}}}",
            l.size, l.align
        ));
    }

    /// Value-level count changes of strings, collections and function values.
    fn gen_vrc(&mut self, t: TypeId, dup: bool) {
        let (obj, cond) = match self.lay.types.get(t).clone() {
            Type::String => {
                let w0 = self.val("extractvalue {i64, i64} %v, 0");
                let w1 = self.val("extractvalue {i64, i64} %v, 1");
                let heap = self.val(format!("icmp slt i64 {w1}, 0"));
                let next = self.if_then(&heap);
                let p = self.val(format!("inttoptr i64 {w0} to ptr"));
                (p, next)
            }
            Type::Fn { .. } => {
                let env = self.val("extractvalue {ptr, ptr} %v, 1");
                let nn = self.val(format!("icmp ne ptr {env}, null"));
                let next = self.if_then(&nn);
                (env, next)
            }
            _ => {
                let nn = self.val("icmp ne ptr %v, null");
                let next = self.if_then(&nn);
                ("%v".to_string(), next)
            }
        };
        let rc2 = self.rc_change(&obj, dup);
        if !dup {
            let zero = self.val(format!("icmp eq i64 {rc2}, 0"));
            let n2 = self.if_then(&zero);
            match self.lay.types.get(t).clone() {
                Type::String => self.emit(format!("call void @glass_rt_str_free(ptr {obj})")),
                Type::List(e) => {
                    let ti = self.ti(e);
                    self.emit(format!("call void @glass_rt_list_free(ptr {obj}, ptr {ti})"));
                }
                Type::Map(..) | Type::Set(_) => self.emit(format!("call void @glass_rt_map_free(ptr {obj})")),
                Type::Bytes => self.emit(format!("call void @glass_rt_list_free(ptr {obj}, ptr @glass_rt_byte_info)")),
                Type::Handle(_) => self.emit(format!("call void @glass_rt_handle_free(ptr {obj})")),
                Type::Atom(_) => self.emit(format!("call void @glass_rt_atom_free(ptr {obj})")),
                Type::Fn { .. } => {
                    let dp = self.val(format!("getelementptr inbounds ptr, ptr {obj}, i64 1"));
                    let d = self.val(format!("load ptr, ptr {dp}"));
                    self.emit(format!("call void {d}(ptr {obj})"));
                }
                _ => {}
            }
            self.end_if(&n2);
        }
        self.end_if(&cond);
        self.emit("ret void");
    }

    /// Count changes through a pointer, for every managed type.
    fn gen_prc(&mut self, t: TypeId, dup: bool) {
        let kind = self.lay.types.get(t).clone();
        let ty = self.ty(t);
        match kind {
            Type::String | Type::List(_) | Type::Map(..) | Type::Set(_) | Type::Fn { .. } | Type::Bytes | Type::Handle(_) | Type::Atom(_) => {
                let v = self.val(format!("load {ty}, ptr %p"));
                let h = self.helper(if dup { Helper::VDup } else { Helper::VDrop }, t);
                self.emit(format!("call void {h}({ty} {v})"));
            }
            Type::Tuple(_) | Type::Struct(_) => {
                for (i, ft) in self.record_fields(t).into_iter().enumerate() {
                    if self.managed(ft) {
                        let fp = self.val(format!("getelementptr inbounds {ty}, ptr %p, i32 0, i32 {i}"));
                        let h = self.helper(if dup { Helper::PDup } else { Helper::PDrop }, ft);
                        self.emit(format!("call void {h}(ptr {fp})"));
                    }
                }
            }
            Type::Enum(_) => {
                let el = self.lay.enum_layout(t);
                let tagp = self.val(format!("getelementptr inbounds {ty}, ptr %p, i32 0, i32 0"));
                let tag = self.val(format!("load i32, ptr {tagp}"));
                let pay = self.val(format!("getelementptr inbounds {ty}, ptr %p, i32 0, i32 1"));
                let done = self.label();
                let mut arms = Vec::new();
                let mut bodies = Vec::new();
                for (k, v) in el.variants.iter().enumerate() {
                    let fields = self.variant_fields(t, k);
                    let any = v.boxed || fields.iter().any(|f| self.lay.managed(*f));
                    if !any {
                        continue;
                    }
                    let l = self.label();
                    arms.push(format!("i32 {k}, label %{l}"));
                    bodies.push((k, l));
                }
                self.emit(format!("switch i32 {tag}, label %{done} [{}]", arms.join(" ")));
                for (k, l) in bodies {
                    self.start(&l);
                    let v = el.variants[k].clone();
                    let fields = self.variant_fields(t, k);
                    if v.boxed {
                        let b = self.val(format!("load ptr, ptr {pay}"));
                        let nn = self.val(format!("icmp ne ptr {b}, null"));
                        let next = self.if_then(&nn);
                        let rc2 = self.rc_change(&b, dup);
                        if !dup {
                            let zero = self.val(format!("icmp eq i64 {rc2}, 0"));
                            let n2 = self.if_then(&zero);
                            for (i, ft) in fields.iter().enumerate() {
                                if self.managed(*ft) {
                                    let fp = self.val(format!("getelementptr inbounds {}, ptr {b}, i32 0, i32 1, i32 {i}", v.box_ty));
                                    let h = self.helper(Helper::PDrop, *ft);
                                    self.emit(format!("call void {h}(ptr {fp})"));
                                }
                            }
                            let size = self.lay.box_size(t, k);
                            self.emit(format!("call void @glass_rt_free(ptr {b}, i64 {size})"));
                            self.end_if(&n2);
                        }
                        self.end_if(&next);
                    } else {
                        for (i, ft) in fields.iter().enumerate() {
                            if self.managed(*ft) {
                                let fp = self.val(format!("getelementptr inbounds {}, ptr {pay}, i32 0, i32 {i}", v.ty));
                                let h = self.helper(if dup { Helper::PDup } else { Helper::PDrop }, *ft);
                                self.emit(format!("call void {h}(ptr {fp})"));
                            }
                        }
                    }
                    self.emit(format!("br label %{done}"));
                }
                self.start(&done);
            }
            _ => {}
        }
        self.emit("ret void");
    }

    fn gen_box_unique(&mut self, t: TypeId, k: u32) {
        let el = self.lay.enum_layout(t);
        let v = el.variants[k as usize].clone();
        let size = self.lay.box_size(t, k as usize);
        let b = self.val("load ptr, ptr %slot");
        let rc = self.val(format!("load i64, ptr {b}"));
        let unique = self.val(format!("icmp eq i64 {rc}, 1"));
        let (lu, lc) = (self.label(), self.label());
        self.emit(format!("br i1 {unique}, label %{lu}, label %{lc}"));
        self.start(&lu);
        self.emit(format!("ret ptr {b}"));
        self.start(&lc);
        let nb = self.val(format!("call ptr @glass_rt_alloc(i64 {size})"));
        self.emit(format!("call void @llvm.memcpy.p0.p0.i64(ptr {nb}, ptr {b}, i64 {size}, i1 false)"));
        self.emit(format!("store i64 1, ptr {nb}"));
        for (i, ft) in self.variant_fields(t, k as usize).into_iter().enumerate() {
            if self.managed(ft) {
                let fp = self.val(format!("getelementptr inbounds {}, ptr {nb}, i32 0, i32 1, i32 {i}", v.box_ty));
                let h = self.helper(Helper::PDup, ft);
                self.emit(format!("call void {h}(ptr {fp})"));
            }
        }
        // Another reference remains (the count was above one), so this never frees.
        self.rc_change(&b, false);
        self.emit(format!("store ptr {nb}, ptr %slot"));
        self.emit(format!("ret ptr {nb}"));
    }

    // ---- equality ----

    /// `a == b` for values of type `t`.
    pub fn eq_val(&mut self, t: TypeId, a: &str, b: &str) -> String {
        match self.lay.types.get(t) {
            Type::Unit => "true".into(),
            Type::Bool => self.val(format!("icmp eq i1 {a}, {b}")),
            Type::Int => self.val(format!("icmp eq i64 {a}, {b}")),
            Type::Char => self.val(format!("icmp eq i32 {a}, {b}")),
            Type::Float => self.val(format!("fcmp oeq double {a}, {b}")),
            Type::String => self.str_eq(a, b),
            _ => {
                let ty = self.ty(t);
                let pa = self.spill(&ty, a);
                let pb = self.spill(&ty, b);
                let h = self.helper(Helper::PEq, t);
                self.val(format!("call zeroext i1 {h}(ptr {pa}, ptr {pb})"))
            }
        }
    }

    /// `==` of the values at `pa`, `pb`.
    fn eq_at(&mut self, t: TypeId, pa: &str, pb: &str) -> String {
        match self.lay.types.get(t) {
            Type::Unit | Type::Bool | Type::Int | Type::Char | Type::Float | Type::String => {
                let ty = self.ty(t);
                let a = self.val(format!("load {ty}, ptr {pa}"));
                let b = self.val(format!("load {ty}, ptr {pb}"));
                self.eq_val(t, &a, &b)
            }
            _ => {
                let h = self.helper(Helper::PEq, t);
                self.val(format!("call zeroext i1 {h}(ptr {pa}, ptr {pb})"))
            }
        }
    }

    fn gen_eq(&mut self, t: TypeId) {
        let ty = self.ty(t);
        let kind = self.lay.types.get(t).clone();
        let fail = self.label();
        let mut fail_used = false;
        match kind {
            Type::Unit | Type::Bool | Type::Int | Type::Char | Type::Float | Type::String => {
                let r = self.eq_at(t, "%a", "%b");
                self.emit(format!("ret i1 {r}"));
            }
            Type::List(e) => {
                let ti = self.ti(e);
                let a = self.val("load ptr, ptr %a");
                let b = self.val("load ptr, ptr %b");
                let r = self.val(format!("call zeroext i1 @glass_rt_list_eq(ptr {a}, ptr {b}, ptr {ti})"));
                self.emit(format!("ret i1 {r}"));
            }
            Type::Map(k, v) => {
                let (kti, vti) = (self.ti(k), self.ti(v));
                let a = self.val("load ptr, ptr %a");
                let b = self.val("load ptr, ptr %b");
                let r = self.val(format!("call zeroext i1 @glass_rt_map_eq(ptr {a}, ptr {b}, ptr {kti}, ptr {vti})"));
                self.emit(format!("ret i1 {r}"));
            }
            Type::Set(k) => {
                let kti = self.ti(k);
                let a = self.val("load ptr, ptr %a");
                let b = self.val("load ptr, ptr %b");
                let r = self.val(format!("call zeroext i1 @glass_rt_map_eq(ptr {a}, ptr {b}, ptr {kti}, ptr @glass_rt_unit_info)"));
                self.emit(format!("ret i1 {r}"));
            }
            Type::Bytes => {
                let a = self.val("load ptr, ptr %a");
                let b = self.val("load ptr, ptr %b");
                let r = self.val(format!("call zeroext i1 @glass_rt_bytes_eq(ptr {a}, ptr {b})"));
                self.emit(format!("ret i1 {r}"));
            }
            Type::Handle(_) | Type::Atom(_) | Type::Task(_) | Type::Scope => {
                let a = self.val("load ptr, ptr %a");
                let b = self.val("load ptr, ptr %b");
                let r = self.val(format!("icmp eq ptr {a}, {b}"));
                self.emit(format!("ret i1 {r}"));
            }
            Type::Fn { .. } => {
                let a = self.val("load {ptr, ptr}, ptr %a");
                let b = self.val("load {ptr, ptr}, ptr %b");
                let (ca, cb) = (self.val(format!("extractvalue {{ptr, ptr}} {a}, 0")), self.val(format!("extractvalue {{ptr, ptr}} {b}, 0")));
                let (ea, eb) = (self.val(format!("extractvalue {{ptr, ptr}} {a}, 1")), self.val(format!("extractvalue {{ptr, ptr}} {b}, 1")));
                let c1 = self.val(format!("icmp eq ptr {ca}, {cb}"));
                let c2 = self.val(format!("icmp eq ptr {ea}, {eb}"));
                let r = self.val(format!("and i1 {c1}, {c2}"));
                self.emit(format!("ret i1 {r}"));
            }
            Type::Tuple(_) | Type::Struct(_) => {
                for (i, ft) in self.record_fields(t).into_iter().enumerate() {
                    let fa = self.val(format!("getelementptr inbounds {ty}, ptr %a, i32 0, i32 {i}"));
                    let fb = self.val(format!("getelementptr inbounds {ty}, ptr %b, i32 0, i32 {i}"));
                    let r = self.eq_at(ft, &fa, &fb);
                    let next = self.label();
                    self.emit(format!("br i1 {r}, label %{next}, label %{fail}"));
                    fail_used = true;
                    self.start(&next);
                }
                self.emit("ret i1 true");
            }
            Type::Enum(_) => {
                let el = self.lay.enum_layout(t);
                let ta = self.val(format!("getelementptr inbounds {ty}, ptr %a, i32 0, i32 0"));
                let tb = self.val(format!("getelementptr inbounds {ty}, ptr %b, i32 0, i32 0"));
                let ta = self.val(format!("load i32, ptr {ta}"));
                let tb = self.val(format!("load i32, ptr {tb}"));
                let same = self.val(format!("icmp eq i32 {ta}, {tb}"));
                let go = self.label();
                self.emit(format!("br i1 {same}, label %{go}, label %{fail}"));
                fail_used = true;
                self.start(&go);
                let ok = self.label();
                let mut arms = Vec::new();
                let mut bodies = Vec::new();
                for k in 0..el.variants.len() {
                    if self.variant_fields(t, k).is_empty() {
                        continue;
                    }
                    let l = self.label();
                    arms.push(format!("i32 {k}, label %{l}"));
                    bodies.push((k, l));
                }
                self.emit(format!("switch i32 {ta}, label %{ok} [{}]", arms.join(" ")));
                for (k, l) in bodies {
                    self.start(&l);
                    for (i, ft) in self.variant_fields(t, k).into_iter().enumerate() {
                        let fa = self.variant_field_ptr(t, "%a", k as u32, i as u32, false);
                        let fb = self.variant_field_ptr(t, "%b", k as u32, i as u32, false);
                        let r = self.eq_at(ft, &fa, &fb);
                        let next = self.label();
                        self.emit(format!("br i1 {r}, label %{next}, label %{fail}"));
                        self.start(&next);
                    }
                    self.emit(format!("br label %{ok}"));
                }
                self.start(&ok);
                self.emit("ret i1 true");
            }
        }
        if fail_used {
            self.start(&fail);
            self.emit("ret i1 false");
        }
    }

    // ---- hashing ----

    fn hash_at(&mut self, t: TypeId, p: &str) -> String {
        let h = self.helper(Helper::PHash, t);
        self.val(format!("call i64 {h}(ptr {p})"))
    }

    fn gen_hash(&mut self, t: TypeId) {
        let ty = self.ty(t);
        let kind = self.lay.types.get(t).clone();
        let r = match kind {
            Type::Unit => "7".to_string(),
            Type::Bool | Type::Char | Type::Int | Type::Float => {
                let v = self.val(format!("load {ty}, ptr %a"));
                let i = match kind {
                    Type::Bool => self.val(format!("zext i1 {v} to i64")),
                    Type::Char => self.val(format!("zext i32 {v} to i64")),
                    Type::Float => self.val(format!("bitcast double {v} to i64")),
                    _ => v,
                };
                self.val(format!("call i64 @glass_rt_int_hash(i64 {i})"))
            }
            Type::String => {
                let v = self.val("load {i64, i64}, ptr %a");
                self.val(format!("call i64 @glass_rt_str_hash({{i64, i64}} {v})"))
            }
            Type::List(e) => {
                let ti = self.ti(e);
                let v = self.val("load ptr, ptr %a");
                self.val(format!("call i64 @glass_rt_list_hash(ptr {v}, ptr {ti})"))
            }
            Type::Map(k, v) => {
                let (kti, vti) = (self.ti(k), self.ti(v));
                let m = self.val("load ptr, ptr %a");
                self.val(format!("call i64 @glass_rt_map_hash(ptr {m}, ptr {kti}, ptr {vti})"))
            }
            Type::Set(k) => {
                let kti = self.ti(k);
                let m = self.val("load ptr, ptr %a");
                self.val(format!("call i64 @glass_rt_map_hash(ptr {m}, ptr {kti}, ptr @glass_rt_unit_info)"))
            }
            Type::Bytes => {
                let v = self.val("load ptr, ptr %a");
                self.val(format!("call i64 @glass_rt_bytes_hash(ptr {v})"))
            }
            Type::Fn { .. } | Type::Handle(_) | Type::Atom(_) | Type::Task(_) | Type::Scope => {
                let v = self.val("load ptr, ptr %a");
                let i = self.val(format!("ptrtoint ptr {v} to i64"));
                self.val(format!("call i64 @glass_rt_int_hash(i64 {i})"))
            }
            Type::Tuple(_) | Type::Struct(_) => {
                let mut acc = "-7046029254386353131".to_string();
                for (i, ft) in self.record_fields(t).into_iter().enumerate() {
                    let fp = self.val(format!("getelementptr inbounds {ty}, ptr %a, i32 0, i32 {i}"));
                    let h = self.hash_at(ft, &fp);
                    let x = self.val(format!("xor i64 {acc}, {h}"));
                    acc = self.val(format!("call i64 @glass_rt_int_hash(i64 {x})"));
                }
                acc
            }
            Type::Enum(_) => {
                let el = self.lay.enum_layout(t);
                let tp = self.val(format!("getelementptr inbounds {ty}, ptr %a, i32 0, i32 0"));
                let tag = self.val(format!("load i32, ptr {tp}"));
                let tag64 = self.val(format!("zext i32 {tag} to i64"));
                let base = self.val(format!("call i64 @glass_rt_int_hash(i64 {tag64})"));
                let slot = self.alloca("i64");
                self.emit(format!("store i64 {base}, ptr {slot}"));
                let done = self.label();
                let mut arms = Vec::new();
                let mut bodies = Vec::new();
                for k in 0..el.variants.len() {
                    if self.variant_fields(t, k).is_empty() {
                        continue;
                    }
                    let l = self.label();
                    arms.push(format!("i32 {k}, label %{l}"));
                    bodies.push((k, l));
                }
                self.emit(format!("switch i32 {tag}, label %{done} [{}]", arms.join(" ")));
                for (k, l) in bodies {
                    self.start(&l);
                    let mut acc = base.clone();
                    for (i, ft) in self.variant_fields(t, k).into_iter().enumerate() {
                        let fp = self.variant_field_ptr(t, "%a", k as u32, i as u32, false);
                        let h = self.hash_at(ft, &fp);
                        let x = self.val(format!("xor i64 {acc}, {h}"));
                        acc = self.val(format!("call i64 @glass_rt_int_hash(i64 {x})"));
                    }
                    self.emit(format!("store i64 {acc}, ptr {slot}"));
                    self.emit(format!("br label %{done}"));
                }
                self.start(&done);
                self.val(format!("load i64, ptr {slot}"))
            }
        };
        self.emit(format!("ret i64 {r}"));
    }

    // ---- ordering ----

    /// -1, 0, 1 (2: unordered under `<`, for NaN) for values of type `t`.
    pub fn cmp_val(&mut self, t: TypeId, a: &str, b: &str, total: bool) -> String {
        match self.lay.types.get(t) {
            Type::Int | Type::Char | Type::Bool => {
                let ty = self.ty(t);
                let (lt, gt) = if matches!(self.lay.types.get(t), Type::Int) { ("slt", "sgt") } else { ("ult", "ugt") };
                let l = self.val(format!("icmp {lt} {ty} {a}, {b}"));
                let g = self.val(format!("icmp {gt} {ty} {a}, {b}"));
                let gi = self.val(format!("zext i1 {g} to i32"));
                self.val(format!("select i1 {l}, i32 -1, i32 {gi}"))
            }
            Type::Unit => "0".into(),
            Type::Float if total => self.val(format!("call i32 @glass_rt_float_total_cmp(double {a}, double {b})")),
            Type::Float => {
                let l = self.val(format!("fcmp olt double {a}, {b}"));
                let g = self.val(format!("fcmp ogt double {a}, {b}"));
                let e = self.val(format!("fcmp oeq double {a}, {b}"));
                let x = self.val(format!("select i1 {e}, i32 0, i32 2"));
                let y = self.val(format!("select i1 {g}, i32 1, i32 {x}"));
                self.val(format!("select i1 {l}, i32 -1, i32 {y}"))
            }
            Type::String => self.str_cmp(a, b),
            _ => {
                let ty = self.ty(t);
                let pa = self.spill(&ty, a);
                let pb = self.spill(&ty, b);
                let h = self.helper(if total { Helper::PCmpTotal } else { Helper::PCmp }, t);
                self.val(format!("call i32 {h}(ptr {pa}, ptr {pb})"))
            }
        }
    }

    pub fn cmp_at(&mut self, t: TypeId, pa: &str, pb: &str, total: bool) -> String {
        match self.lay.types.get(t) {
            Type::Int | Type::Char | Type::Bool | Type::Unit | Type::Float | Type::String => {
                let ty = self.ty(t);
                let a = self.val(format!("load {ty}, ptr {pa}"));
                let b = self.val(format!("load {ty}, ptr {pb}"));
                self.cmp_val(t, &a, &b, total)
            }
            _ => {
                let h = self.helper(if total { Helper::PCmpTotal } else { Helper::PCmp }, t);
                self.val(format!("call i32 {h}(ptr {pa}, ptr {pb})"))
            }
        }
    }

    fn gen_cmp(&mut self, t: TypeId, total: bool) {
        let ty = self.ty(t);
        let kind = self.lay.types.get(t).clone();
        let ret = self.label();
        let slot = self.alloca("i32");
        self.emit(format!("store i32 0, ptr {slot}"));
        // Stores `c` and returns it when it isn't 0.
        let check = |cg: &mut Cg, c: &str| {
            cg.emit(format!("store i32 {c}, ptr {slot}"));
            let nz = cg.val(format!("icmp ne i32 {c}, 0"));
            let next = cg.label();
            cg.emit(format!("br i1 {nz}, label %{ret}, label %{next}"));
            cg.start(&next);
        };
        match kind {
            Type::Int | Type::Char | Type::Bool | Type::Unit | Type::Float | Type::String => {
                let c = self.cmp_at(t, "%a", "%b", total);
                self.emit(format!("store i32 {c}, ptr {slot}"));
            }
            Type::Bytes => {
                let a = self.val("load ptr, ptr %a");
                let b = self.val("load ptr, ptr %b");
                let c = self.val(format!("call i32 @glass_rt_bytes_cmp(ptr {a}, ptr {b})"));
                self.emit(format!("store i32 {c}, ptr {slot}"));
            }
            Type::List(e) => {
                let a = self.val("load ptr, ptr %a");
                let b = self.val("load ptr, ptr %b");
                let size = self.lay.get(e).size;
                let h = self.helper(if total { Helper::PCmpTotal } else { Helper::PCmp }, e);
                let c = self.val(format!("call i32 @glass_rt_list_cmp(ptr {a}, ptr {b}, i64 {size}, ptr {h})"));
                self.emit(format!("store i32 {c}, ptr {slot}"));
            }
            Type::Tuple(_) | Type::Struct(_) => {
                for (i, ft) in self.record_fields(t).into_iter().enumerate() {
                    let fa = self.val(format!("getelementptr inbounds {ty}, ptr %a, i32 0, i32 {i}"));
                    let fb = self.val(format!("getelementptr inbounds {ty}, ptr %b, i32 0, i32 {i}"));
                    let c = self.cmp_at(ft, &fa, &fb, total);
                    check(self, &c);
                }
                self.emit(format!("store i32 0, ptr {slot}"));
            }
            Type::Enum(_) => {
                let el = self.lay.enum_layout(t);
                let ta = self.val(format!("getelementptr inbounds {ty}, ptr %a, i32 0, i32 0"));
                let tb = self.val(format!("getelementptr inbounds {ty}, ptr %b, i32 0, i32 0"));
                let ta = self.val(format!("load i32, ptr {ta}"));
                let tb = self.val(format!("load i32, ptr {tb}"));
                let c = self.cmp_val(TypeId::CHAR, &ta, &tb, total);
                check(self, &c);
                let done = self.label();
                let mut arms = Vec::new();
                let mut bodies = Vec::new();
                for k in 0..el.variants.len() {
                    if self.variant_fields(t, k).is_empty() {
                        continue;
                    }
                    let l = self.label();
                    arms.push(format!("i32 {k}, label %{l}"));
                    bodies.push((k, l));
                }
                self.emit(format!("switch i32 {ta}, label %{done} [{}]", arms.join(" ")));
                for (k, l) in bodies {
                    self.start(&l);
                    for (i, ft) in self.variant_fields(t, k).into_iter().enumerate() {
                        let fa = self.variant_field_ptr(t, "%a", k as u32, i as u32, false);
                        let fb = self.variant_field_ptr(t, "%b", k as u32, i as u32, false);
                        let c = self.cmp_at(ft, &fa, &fb, total);
                        check(self, &c);
                    }
                    self.emit(format!("br label %{done}"));
                }
                self.start(&done);
                self.emit(format!("store i32 0, ptr {slot}"));
            }
            _ => {
                let c = if total { "0" } else { "2" };
                self.emit(format!("store i32 {c}, ptr {slot}"));
            }
        }
        self.emit(format!("br label %{ret}"));
        self.start(&ret);
        let r = self.val(format!("load i32, ptr {slot}"));
        self.emit(format!("ret i32 {r}"));
    }

    // ---- Show ----

    pub fn lit(&mut self, sb: &str, s: &str) {
        let g = self.bytes_global(s.as_bytes());
        self.emit(format!("call void @glass_rt_sb_lit(ptr {sb}, ptr {g}, i64 {})", s.len()));
    }

    /// Appends `v` (type `t`) to the string builder `sb`; `top` prints a String or Char
    /// bare.
    pub fn show_val(&mut self, t: TypeId, sb: &str, v: &str, top: bool) {
        match self.lay.types.get(t) {
            Type::Unit => self.lit(sb, "()"),
            Type::Bool => self.emit(format!("call void @glass_rt_sb_bool(ptr {sb}, i1 zeroext {v})")),
            Type::Int => self.emit(format!("call void @glass_rt_sb_int(ptr {sb}, i64 {v})")),
            Type::Float => self.emit(format!("call void @glass_rt_sb_float(ptr {sb}, double {v})")),
            Type::Char => {
                let f = if top { "glass_rt_sb_char" } else { "glass_rt_sb_char_quoted" };
                self.emit(format!("call void @{f}(ptr {sb}, i32 {v})"));
            }
            Type::String => {
                let f = if top { "glass_rt_sb_str" } else { "glass_rt_sb_str_quoted" };
                self.emit(format!("call void @{f}(ptr {sb}, {{i64, i64}} {v})"));
            }
            _ => {
                let ty = self.ty(t);
                let p = self.spill(&ty, v);
                let h = self.helper(Helper::PShow, t);
                self.emit(format!("call void {h}(ptr {sb}, ptr {p})"));
            }
        }
    }

    /// Shows the value at `p`.
    pub fn show_at(&mut self, t: TypeId, sb: &str, p: &str, top: bool) {
        match self.lay.types.get(t) {
            Type::Unit | Type::Bool | Type::Int | Type::Float | Type::Char | Type::String => {
                let ty = self.ty(t);
                let v = self.val(format!("load {ty}, ptr {p}"));
                self.show_val(t, sb, &v, top);
            }
            _ => {
                let h = self.helper(Helper::PShow, t);
                self.emit(format!("call void {h}(ptr {sb}, ptr {p})"));
            }
        }
    }

    fn gen_show(&mut self, t: TypeId) {
        let ty = self.ty(t);
        let kind = self.lay.types.get(t).clone();
        match kind {
            Type::Unit | Type::Bool | Type::Int | Type::Float | Type::Char | Type::String => self.show_at(t, "%sb", "%a", false),
            Type::List(e) => {
                let ti = self.ti(e);
                let l = self.val("load ptr, ptr %a");
                self.emit(format!("call void @glass_rt_show_list(ptr %sb, ptr {l}, ptr {ti})"));
            }
            Type::Map(k, v) => {
                let (kti, vti) = (self.ti(k), self.ti(v));
                let m = self.val("load ptr, ptr %a");
                self.emit(format!("call void @glass_rt_show_map(ptr %sb, ptr {m}, ptr {kti}, ptr {vti}, i1 zeroext false)"));
            }
            Type::Set(k) => {
                let kti = self.ti(k);
                let m = self.val("load ptr, ptr %a");
                self.emit(format!("call void @glass_rt_show_map(ptr %sb, ptr {m}, ptr {kti}, ptr @glass_rt_unit_info, i1 zeroext true)"));
            }
            Type::Fn { .. } => self.lit("%sb", "<fn>"),
            Type::Task(_) => self.lit("%sb", "<task>"),
            Type::Scope => self.lit("%sb", "<scope>"),
            Type::Bytes => {
                let b = self.val("load ptr, ptr %a");
                self.emit(format!("call void @glass_rt_show_bytes(ptr %sb, ptr {b})"));
            }
            Type::Handle(_) => {
                let h = self.val("load ptr, ptr %a");
                self.emit(format!("call void @glass_rt_show_handle(ptr %sb, ptr {h})"));
            }
            Type::Atom(_) => {
                let h = self.val("load ptr, ptr %a");
                self.emit(format!("call void @glass_rt_show_atom(ptr %sb, ptr {h})"));
            }
            Type::Tuple(fs) => {
                self.lit("%sb", "(");
                for (i, ft) in fs.iter().enumerate() {
                    if i > 0 {
                        self.lit("%sb", ", ");
                    }
                    let fp = self.val(format!("getelementptr inbounds {ty}, ptr %a, i32 0, i32 {i}"));
                    self.show_at(*ft, "%sb", &fp, false);
                }
                self.lit("%sb", if fs.len() == 1 { ",)" } else { ")" });
            }
            Type::Struct(_) => {
                let d = self.lay.types.struct_def(t).clone();
                if d.fields.is_empty() {
                    self.lit("%sb", &format!("{} {{}}", d.name));
                } else {
                    self.lit("%sb", &format!("{} {{ ", d.name));
                    for (i, f) in d.fields.iter().enumerate() {
                        let sep = if i > 0 { ", " } else { "" };
                        self.lit("%sb", &format!("{sep}{}: ", f.name));
                        let fp = self.val(format!("getelementptr inbounds {ty}, ptr %a, i32 0, i32 {i}"));
                        self.show_at(f.ty, "%sb", &fp, false);
                    }
                    self.lit("%sb", " }");
                }
            }
            Type::Enum(_) => {
                let d = self.lay.types.enum_def(t).clone();
                let builtin = matches!(d.builtin, Some(BuiltinEnum::Option) | Some(BuiltinEnum::Result));
                let tp = self.val(format!("getelementptr inbounds {ty}, ptr %a, i32 0, i32 0"));
                let tag = self.val(format!("load i32, ptr {tp}"));
                let done = self.label();
                let mut arms = Vec::new();
                let mut bodies = Vec::new();
                for k in 0..d.variants.len() {
                    let l = self.label();
                    arms.push(format!("i32 {k}, label %{l}"));
                    bodies.push((k, l));
                }
                self.emit(format!("switch i32 {tag}, label %{done} [{}]", arms.join(" ")));
                for (k, l) in bodies {
                    self.start(&l);
                    let var = &d.variants[k];
                    if builtin {
                        self.lit("%sb", &var.name);
                        if let Some(f) = var.fields.first() {
                            self.lit("%sb", "(");
                            let fp = self.variant_field_ptr(t, "%a", k as u32, 0, false);
                            self.show_at(f.ty, "%sb", &fp, false);
                            self.lit("%sb", ")");
                        }
                    } else {
                        self.lit("%sb", &format!("{}.{}", d.name, var.name));
                        if !var.fields.is_empty() {
                            self.lit("%sb", "(");
                            for (i, f) in var.fields.iter().enumerate() {
                                let sep = if i > 0 { ", " } else { "" };
                                self.lit("%sb", &format!("{sep}{}: ", f.name));
                                let fp = self.variant_field_ptr(t, "%a", k as u32, i as u32, false);
                                self.show_at(f.ty, "%sb", &fp, false);
                            }
                            self.lit("%sb", ")");
                        }
                    }
                    self.emit(format!("br label %{done}"));
                }
                self.start(&done);
            }
        }
        self.emit("ret void");
    }
}

#[allow(dead_code)]
fn _w(s: &mut String) {
    let _ = write!(s, "");
}
