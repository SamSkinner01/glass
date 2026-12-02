//! Run-time type information (`@glass.reflect`): what the native runtime needs to convert
//! between native values and `glass_vm` values, so the type-directed stdlib (`json`, `csv`,
//! `cli`, the effect bridge) and the property-test runner are shared with the VM (ADR-233).
//!
//! * the whole [`glass_ir::TypeTable`] and the layouts of the reflected types
//!   ([`crate::typeblob`]);
//! * a `TypeInfo` per reflected type (indexed by type id), so the runtime can build lists,
//!   maps and sets and release values;
//! * a call thunk per function the runtime calls with reflected values (struct invariants,
//!   test bodies and their `requires`): `void gcall.F(ptr argv, ptr out)` takes owned
//!   arguments through `argv` (an array of pointers) and writes the result to `out`. Each
//!   entry is `{i64 func, ptr thunk, ptr param_types, i64 nparams, i64 ret_type}`.

use crate::emit::Cg;
use crate::typeblob::{self, TyLayout, VarLayout};
use glass_ir::{FuncId, TestDef, Type, TypeId};
use std::collections::BTreeSet;
use std::fmt::Write as _;

impl Cg<'_> {
    /// Registers `t` (and everything inside it) for run-time reflection.
    pub fn reflect(&mut self, t: TypeId) {
        self.reflect_roots.push(t);
    }

    /// A constant `[n x i32]` holding type ids, for runtime calls that take several types.
    pub fn type_ids(&mut self, ts: &[TypeId]) -> String {
        for t in ts {
            self.reflect(*t);
        }
        let key: Vec<u32> = ts.iter().map(|t| t.0).collect();
        if let Some(n) = self.tys_consts.get(&key) {
            return n.clone();
        }
        let n = format!("@\"gtys.{}\"", self.tys_consts.len());
        let items: Vec<String> = key.iter().map(|t| format!("i32 {t}")).collect();
        self.global(format!("{n} = private unnamed_addr constant [{} x i32] [{}]", key.len(), items.join(", ")));
        self.tys_consts.insert(key, n.clone());
        n
    }

    /// Every type reachable from the roots; also records the invariant functions they need.
    pub fn reflect_closure(&mut self) -> BTreeSet<u32> {
        let mut seen = BTreeSet::new();
        let mut work: Vec<TypeId> = self.reflect_roots.clone();
        while let Some(t) = work.pop() {
            if !seen.insert(t.0) {
                continue;
            }
            match self.lay.types.get(t).clone() {
                Type::List(e) | Type::Set(e) | Type::Atom(e) => work.push(e),
                Type::Map(k, v) => {
                    work.push(k);
                    work.push(v);
                }
                Type::Tuple(fs) => work.extend(fs),
                Type::Struct(_) => {
                    let d = self.lay.types.struct_def(t).clone();
                    work.extend(d.fields.iter().map(|f| f.ty));
                    for inv in &d.invariants {
                        self.reflect_calls.insert(inv.func);
                    }
                }
                Type::Enum(_) => {
                    let d = self.lay.types.enum_def(t).clone();
                    for v in &d.variants {
                        work.extend(v.fields.iter().map(|f| f.ty));
                    }
                }
                _ => {}
            }
        }
        seen
    }

    fn layout_of(&mut self, t: TypeId) -> TyLayout {
        let l = self.lay.get(t);
        let mut out = TyLayout { size: l.size as u32, ..TyLayout::default() };
        match self.lay.types.get(t).clone() {
            Type::Tuple(fs) => out.offsets = self.lay.field_offsets(&fs).iter().map(|o| *o as u32).collect(),
            Type::Struct(_) => {
                let fs: Vec<TypeId> = self.lay.types.struct_def(t).fields.iter().map(|f| f.ty).collect();
                out.offsets = self.lay.field_offsets(&fs).iter().map(|o| *o as u32).collect();
            }
            Type::Enum(_) => {
                let el = self.lay.enum_layout(t);
                out.payload = l.align as u32;
                for (k, v) in el.variants.iter().enumerate() {
                    let offs = self.lay.field_offsets(&v.fields);
                    if v.boxed {
                        let box_size = self.lay.box_size(t, k) as u32;
                        out.variants.push(VarLayout { boxed: true, offsets: offs.iter().map(|o| *o as u32 + 8).collect(), box_size });
                    } else {
                        out.variants.push(VarLayout { boxed: false, offsets: offs.iter().map(|o| *o as u32).collect(), box_size: 0 });
                    }
                }
            }
            _ => {}
        }
        out
    }

    /// Emits `@glass.reflect`. `tests` are the tests of a test executable, in the order of
    /// its test numbers (empty for a program).
    pub fn emit_reflection(&mut self, tests: &[TestDef]) {
        let closure = self.reflect_closure();
        let mut layouts = Vec::new();
        for &t in &closure {
            let l = self.layout_of(TypeId(t));
            layouts.push((TypeId(t), l));
        }
        let n = self.lay.types.len();
        let mut infos = vec!["ptr null".to_string(); n];
        for &t in &closure {
            let ti = self.ti(TypeId(t));
            infos[t as usize] = format!("ptr {ti}");
        }
        let blob = typeblob::encode(&self.lay.types, &layouts, tests);
        let b = self.bytes_global(&blob);
        let mut calls = Vec::new();
        let funcs: Vec<FuncId> = self.reflect_calls.iter().copied().collect();
        for f in funcs {
            let thunk = self.call_thunk(f);
            let func = self.m.func(f);
            let ps: Vec<TypeId> = (0..func.nparams as usize).map(|i| func.locals[i].ty).collect();
            let ret = func.ret;
            let pt = self.type_ids(&ps);
            calls.push(format!("{{i64, ptr, ptr, i64, i64}} {{i64 {}, ptr {thunk}, ptr {pt}, i64 {}, i64 {}}}", f.0, ps.len(), ret.0));
        }
        let mut g = String::new();
        let _ = writeln!(g, "@glass.reflect.types = private constant [{n} x ptr] [{}]", infos.join(", "));
        let _ = writeln!(
            g,
            "@glass.reflect.calls = private constant [{} x {{i64, ptr, ptr, i64, i64}}] [{}]",
            calls.len(),
            calls.join(", ")
        );
        let _ = write!(
            g,
            "@glass.reflect = private constant {{ptr, i64, ptr, i64, ptr, i64}} {{ptr {b}, i64 {}, ptr @glass.reflect.types, i64 {n}, ptr @glass.reflect.calls, i64 {}}}",
            blob.len(),
            calls.len()
        );
        self.global(g);
    }

    /// `void gcall.F(ptr argv, ptr out)`: calls `F` with the owned values `argv` points to.
    fn call_thunk(&mut self, f: FuncId) -> String {
        let name = format!("@\"gcall.{}\"", f.0);
        let m = self.m;
        let gf = m.func(f);
        let saved = self.begin_fn();
        let prev = (self.cur, self.cur_file, self.cur_span);
        self.cur = Some(f);
        let mut args = Vec::new();
        let mut owned = Vec::new();
        for i in 0..gf.nparams as usize {
            let t = gf.locals[i].ty;
            let ty = self.ty(t);
            let pp = self.val(format!("getelementptr inbounds ptr, ptr %argv, i64 {i}"));
            let p = self.val(format!("load ptr, ptr {pp}"));
            let v = self.val(format!("load {ty}, ptr {p}"));
            args.push(format!("{ty} {v}"));
            owned.push((t, v, self.conv.param_owned(f, i)));
        }
        if self.needs_site[f.index()] {
            args.push("ptr null".into());
        }
        let ret = self.ty(gf.ret);
        let fname = self.names[f.index()].clone();
        let r = self.val(format!("call {ret} {fname}({})", args.join(", ")));
        for (t, v, own) in owned {
            if !own {
                self.drop_val(t, &v);
            }
        }
        self.emit(format!("store {ret} {r}, ptr %out"));
        self.emit("ret void");
        self.end_fn(&format!("define internal void {name}(ptr %argv, ptr %out)"), saved);
        (self.cur, self.cur_file, self.cur_span) = prev;
        name
    }
}
