//! Fused collection chains (`xs.map(f).filter(g).sum()`) as one loop nest, pushing each
//! element through every stage before the next is read (PROMPT.md §6, §9.1 item 6). No
//! intermediate lists are built; `take`, `zip`, `any`, `all`, `find` and `first` leave the
//! loops as soon as the result is known, as the VM's pull-based chains do.

use crate::emit::Cg;
use crate::ownership::{FnPlan, Mode};
use glass_ir::*;

/// An element flowing through the chain: its type, value, and whether this code owns it
/// (a list item is borrowed from the list; a function result is owned).
#[derive(Clone)]
struct Elem {
    t: TypeId,
    v: String,
    owned: bool,
}

struct Stage {
    kind: StageKind,
    /// Type of the elements entering this stage.
    input: TypeId,
}

enum StageKind {
    Map { ft: TypeId, f: String },
    Filter { ft: TypeId, f: String },
    FlatMap { ft: TypeId, f: String, lt: TypeId },
    Enumerate { counter: String },
    Zip { other: String, et: TypeId, idx: String },
    Take { rem: String },
    Skip { rem: String },
}

enum Sink {
    ToList { slot: String, et: TypeId },
    Any { ft: TypeId, f: String, res: String },
    All { ft: TypeId, f: String, res: String },
    Find { ft: TypeId, f: String, res: String, ot: TypeId },
    First { res: String, ot: TypeId },
    Fold { ft: TypeId, f: String, acc: String, at: TypeId },
    Sum { acc: String, float: bool },
    Len { acc: String },
}

struct Ctx {
    stages: Vec<Stage>,
    sink: Sink,
    exit: String,
    /// Owned containers to release on an early exit (innermost last).
    cleanups: Vec<(TypeId, String)>,
}

fn fn_ret(cg: &Cg, ft: TypeId) -> TypeId {
    match cg.lay.types.get(ft) {
        Type::Fn { ret, .. } => *ret,
        _ => TypeId::UNIT,
    }
}

/// The element type a source yields.
fn source_elem(cg: &mut Cg, c: &Chain) -> TypeId {
    match &c.source {
        ChainSource::Range { .. } => TypeId::INT,
        ChainSource::List(o) => {
            let t = cg.op_ty(o).unwrap_or(TypeId::UNIT);
            match cg.lay.types.get(t) {
                Type::List(e) | Type::Set(e) => *e,
                _ => TypeId::UNIT,
            }
        }
    }
}

/// Element types entering each stage, then the sink's.
fn elem_types(cg: &mut Cg, c: &Chain) -> Vec<TypeId> {
    let mut e = source_elem(cg, c);
    let mut out = vec![e];
    for s in &c.stages {
        e = match s {
            ChainStage::Map(f) => {
                let ft = cg.op_ty(f).unwrap_or(TypeId::UNIT);
                fn_ret(cg, ft)
            }
            ChainStage::FlatMap(f) => {
                let ft = cg.op_ty(f).unwrap_or(TypeId::UNIT);
                let r = fn_ret(cg, ft);
                cg.lay.types.list_elem(r).unwrap_or(TypeId::UNIT)
            }
            ChainStage::Enumerate => cg.lay.types.tuple(vec![TypeId::INT, e]),
            ChainStage::Zip(o) => {
                let ot = cg.op_ty(o).unwrap_or(TypeId::UNIT);
                let e2 = match cg.lay.types.get(ot) {
                    Type::List(x) | Type::Set(x) => *x,
                    _ => TypeId::UNIT,
                };
                cg.lay.types.tuple(vec![e, e2])
            }
            ChainStage::Filter(_) | ChainStage::Take(_) | ChainStage::Skip(_) => e,
        };
        out.push(e);
    }
    out
}

pub fn chain_result_type(cg: &mut Cg, c: &Chain) -> TypeId {
    let tys = elem_types(cg, c);
    let e = *tys.last().expect("source type");
    match &c.sink {
        ChainSink::ToList => cg.lay.types.list(e),
        ChainSink::Any(_) | ChainSink::All(_) => TypeId::BOOL,
        ChainSink::Find(_) | ChainSink::First => cg.lay.types.option(e),
        ChainSink::Fold { init, .. } => cg.op_ty(init).unwrap_or(TypeId::UNIT),
        ChainSink::Sum => e,
        ChainSink::Len => TypeId::INT,
    }
}

/// A list to iterate for a `List` or `Set` operand, and whether it must be released.
fn iterable(cg: &mut Cg, plan: &FnPlan, o: &Operand) -> (String, TypeId, bool) {
    let t = cg.op_ty(o).unwrap_or(TypeId::UNIT);
    let v = cg.operand(plan, o, t, Mode::Borrow);
    match cg.lay.types.get(t).clone() {
        Type::Set(e) => {
            let kti = cg.ti(e);
            let l = cg.val(format!("call ptr @glass_rt_map_keys(ptr {v}, ptr {kti})"));
            let lt = cg.lay.types.list(e);
            (l, lt, true)
        }
        _ => (v, t, false),
    }
}

pub fn emit_chain(cg: &mut Cg, plan: &FnPlan, c: &Chain, t: TypeId) -> String {
    let tys = elem_types(cg, c);
    let exit = cg.label();
    let mut top_cleanups: Vec<(TypeId, String)> = Vec::new();
    // Source operands first, in order.
    enum Src {
        List { l: String, et: TypeId },
        Range { start: String, end: String, inclusive: bool },
    }
    let src = match &c.source {
        ChainSource::List(o) => {
            let (l, lt, owned) = iterable(cg, plan, o);
            if owned {
                top_cleanups.push((lt, l.clone()));
            }
            Src::List { l, et: tys[0] }
        }
        ChainSource::Range { start, end, inclusive } => {
            let s = cg.operand(plan, start, TypeId::INT, Mode::Borrow);
            let e = cg.operand(plan, end, TypeId::INT, Mode::Borrow);
            Src::Range { start: s, end: e, inclusive: *inclusive }
        }
    };
    let mut stages = Vec::new();
    let mut cut_now: Vec<String> = Vec::new();
    for (k, s) in c.stages.iter().enumerate() {
        let input = tys[k];
        let kind = match s {
            ChainStage::Map(f) | ChainStage::Filter(f) | ChainStage::FlatMap(f) => {
                let ft = cg.op_ty(f).unwrap_or(TypeId::UNIT);
                let fv = cg.operand(plan, f, ft, Mode::Borrow);
                match s {
                    ChainStage::Map(_) => StageKind::Map { ft, f: fv },
                    ChainStage::Filter(_) => StageKind::Filter { ft, f: fv },
                    _ => StageKind::FlatMap { ft, f: fv, lt: fn_ret(cg, ft) },
                }
            }
            ChainStage::Enumerate => {
                let counter = cg.alloca("i64");
                cg.emit(format!("store i64 0, ptr {counter}"));
                StageKind::Enumerate { counter }
            }
            ChainStage::Zip(o) => {
                let (l, lt, owned) = iterable(cg, plan, o);
                if owned {
                    top_cleanups.push((lt, l.clone()));
                }
                let et = cg.lay.types.list_elem(lt).unwrap_or(TypeId::UNIT);
                let idx = cg.alloca("i64");
                cg.emit(format!("store i64 0, ptr {idx}"));
                StageKind::Zip { other: l, et, idx }
            }
            ChainStage::Take(n) | ChainStage::Skip(n) => {
                let nv = cg.operand(plan, n, TypeId::INT, Mode::Borrow);
                let rem = cg.alloca("i64");
                let pos = cg.val(format!("call i64 @llvm.smax.i64(i64 {nv}, i64 0)"));
                cg.emit(format!("store i64 {pos}, ptr {rem}"));
                if matches!(s, ChainStage::Take(_)) {
                    let z = cg.val(format!("icmp eq i64 {pos}, 0"));
                    cut_now.push(z);
                    StageKind::Take { rem }
                } else {
                    StageKind::Skip { rem }
                }
            }
        };
        stages.push(Stage { kind, input });
    }
    let last = *tys.last().expect("types");
    let sink = match &c.sink {
        ChainSink::ToList => {
            let slot = cg.alloca("ptr");
            let hint = match &src {
                Src::List { l, .. } if !c.stages.iter().any(|s| matches!(s, ChainStage::FlatMap(_))) => cg.list_len(l),
                _ => "0".to_string(),
            };
            let ti = cg.ti(last);
            let l = cg.val(format!("call ptr @glass_rt_list_alloc(i64 {hint}, ptr {ti})"));
            cg.emit(format!("store ptr {l}, ptr {slot}"));
            Sink::ToList { slot, et: last }
        }
        ChainSink::Any(f) | ChainSink::All(f) | ChainSink::Find(f) => {
            let ft = cg.op_ty(f).unwrap_or(TypeId::UNIT);
            let fv = cg.operand(plan, f, ft, Mode::Borrow);
            match &c.sink {
                ChainSink::Find(_) => {
                    let ot = cg.lay.types.option(last);
                    let oty = cg.ty(ot);
                    let res = cg.alloca(&oty);
                    cg.emit(format!("store {oty} zeroinitializer, ptr {res}"));
                    Sink::Find { ft, f: fv, res, ot }
                }
                ChainSink::Any(_) => {
                    let res = cg.alloca("i1");
                    cg.emit(format!("store i1 false, ptr {res}"));
                    Sink::Any { ft, f: fv, res }
                }
                _ => {
                    let res = cg.alloca("i1");
                    cg.emit(format!("store i1 true, ptr {res}"));
                    Sink::All { ft, f: fv, res }
                }
            }
        }
        ChainSink::First => {
            let ot = cg.lay.types.option(last);
            let oty = cg.ty(ot);
            let res = cg.alloca(&oty);
            cg.emit(format!("store {oty} zeroinitializer, ptr {res}"));
            Sink::First { res, ot }
        }
        ChainSink::Fold { init, f } => {
            let at = cg.op_ty(init).unwrap_or(t);
            let iv = cg.operand(plan, init, at, Mode::Consume);
            let ft = cg.op_ty(f).unwrap_or(TypeId::UNIT);
            let fv = cg.operand(plan, f, ft, Mode::Borrow);
            let aty = cg.ty(at);
            let acc = cg.alloca(&aty);
            cg.emit(format!("store {aty} {iv}, ptr {acc}"));
            Sink::Fold { ft, f: fv, acc, at }
        }
        ChainSink::Sum => {
            let float = last == TypeId::FLOAT;
            let acc = cg.alloca(if float { "double" } else { "i64" });
            cg.emit(format!("store {} {}, ptr {acc}", if float { "double" } else { "i64" }, if float { "0.0" } else { "0" }));
            Sink::Sum { acc, float }
        }
        ChainSink::Len => {
            let acc = cg.alloca("i64");
            cg.emit(format!("store i64 0, ptr {acc}"));
            Sink::Len { acc }
        }
    };
    let mut ctx = Ctx { stages, sink, exit: exit.clone(), cleanups: top_cleanups.clone() };
    // A `take(0)` lets nothing through.
    let finish = cg.label();
    for z in cut_now {
        let go = cg.label();
        cg.emit(format!("br i1 {z}, label %{finish}, label %{go}"));
        cg.start(&go);
    }
    match src {
        Src::List { l, et } => {
            let n = cg.list_len(&l);
            let idx = cg.alloca("i64");
            cg.emit(format!("store i64 0, ptr {idx}"));
            let (lh, lb) = (cg.label(), cg.label());
            cg.emit(format!("br label %{lh}"));
            cg.start(&lh);
            let i = cg.val(format!("load i64, ptr {idx}"));
            let more = cg.val(format!("icmp slt i64 {i}, {n}"));
            cg.emit(format!("br i1 {more}, label %{lb}, label %{finish}"));
            cg.start(&lb);
            let p = cg.item_ptr(et, &l, &i);
            let ety = cg.ty(et);
            let x = cg.val(format!("load {ety}, ptr {p}{}", crate::emit::tbaa_val(&ety)));
            let i2 = cg.val(format!("add i64 {i}, 1"));
            cg.emit(format!("store i64 {i2}, ptr {idx}"));
            stage(cg, &mut ctx, 0, Elem { t: et, v: x, owned: false });
            cg.emit(format!("br label %{lh}"));
        }
        Src::Range { start, end, inclusive } => {
            let iv = cg.alloca("i64");
            cg.emit(format!("store i64 {start}, ptr {iv}"));
            let (lh, lb) = (cg.label(), cg.label());
            cg.emit(format!("br label %{lh}"));
            cg.start(&lh);
            let i = cg.val(format!("load i64, ptr {iv}"));
            let more = cg.val(format!("icmp {} i64 {i}, {end}", if inclusive { "sle" } else { "slt" }));
            cg.emit(format!("br i1 {more}, label %{lb}, label %{finish}"));
            cg.start(&lb);
            stage(cg, &mut ctx, 0, Elem { t: TypeId::INT, v: i.clone(), owned: false });
            if inclusive {
                let at_end = cg.val(format!("icmp eq i64 {i}, {end}"));
                let step = cg.label();
                cg.emit(format!("br i1 {at_end}, label %{finish}, label %{step}"));
                cg.start(&step);
            }
            let i2 = cg.val(format!("add i64 {i}, 1"));
            cg.emit(format!("store i64 {i2}, ptr {iv}"));
            cg.emit(format!("br label %{lh}"));
        }
    }
    cg.start(&finish);
    for (ct, cv) in top_cleanups.iter().rev() {
        cg.drop_val(*ct, cv);
    }
    cg.emit(format!("br label %{exit}"));
    cg.start(&exit);
    match &ctx.sink {
        Sink::ToList { slot, .. } => cg.val(format!("load ptr, ptr {slot}")),
        Sink::Any { res, .. } | Sink::All { res, .. } => cg.val(format!("load i1, ptr {res}")),
        Sink::Find { res, ot, .. } | Sink::First { res, ot } => {
            let oty = cg.ty(*ot);
            cg.val(format!("load {oty}, ptr {res}"))
        }
        Sink::Fold { acc, at, .. } => {
            let aty = cg.ty(*at);
            cg.val(format!("load {aty}, ptr {acc}"))
        }
        Sink::Sum { acc, float } => cg.val(format!("load {}, ptr {acc}", if *float { "double" } else { "i64" })),
        Sink::Len { acc } => cg.val(format!("load i64, ptr {acc}")),
    }
}

/// Releases every pending container and leaves the chain.
fn early_exit(cg: &mut Cg, ctx: &Ctx) {
    for (t, v) in ctx.cleanups.iter().rev() {
        cg.drop_val(*t, v);
    }
    cg.emit(format!("br label %{}", ctx.exit));
}

fn release(cg: &mut Cg, x: &Elem) {
    if x.owned {
        cg.drop_val(x.t, &x.v);
    }
}

/// `x` as an owned value.
fn own(cg: &mut Cg, x: &Elem) -> String {
    if !x.owned {
        cg.dup_val(x.t, &x.v);
    }
    x.v.clone()
}

fn call1(cg: &mut Cg, ft: TypeId, f: &str, x: &Elem) -> String {
    let ty = cg.ty(x.t);
    cg.call_fn_value(ft, f, &[(ty, x.v.clone())])
}

/// Emits the processing of `x` from stage `k` on. Control continues after the emitted code
/// (to fetch the next element) unless the chain ends early.
fn stage(cg: &mut Cg, ctx: &mut Ctx, k: usize, x: Elem) {
    if k == ctx.stages.len() {
        sink(cg, ctx, x);
        return;
    }
    let next_t = if k + 1 < ctx.stages.len() { ctx.stages[k + 1].input } else { TypeId::UNIT };
    let _ = ctx.stages[k].input;
    match &ctx.stages[k].kind {
        StageKind::Map { ft, f } => {
            let (ft, f) = (*ft, f.clone());
            let y = call1(cg, ft, &f, &x);
            release(cg, &x);
            let yt = fn_ret(cg, ft);
            stage(cg, ctx, k + 1, Elem { t: yt, v: y, owned: true });
        }
        StageKind::Filter { ft, f } => {
            let (ft, f) = (*ft, f.clone());
            let keep = call1(cg, ft, &f, &x);
            let (ly, ln, lc) = (cg.label(), cg.label(), cg.label());
            cg.emit(format!("br i1 {keep}, label %{ly}, label %{ln}"));
            cg.start(&ly);
            stage(cg, ctx, k + 1, x.clone());
            cg.emit(format!("br label %{lc}"));
            cg.start(&ln);
            release(cg, &x);
            cg.emit(format!("br label %{lc}"));
            cg.start(&lc);
        }
        StageKind::FlatMap { ft, f, lt } => {
            let (ft, f, lt) = (*ft, f.clone(), *lt);
            let l = call1(cg, ft, &f, &x);
            release(cg, &x);
            let et = cg.lay.types.list_elem(lt).unwrap_or(TypeId::UNIT);
            ctx.cleanups.push((lt, l.clone()));
            let n = cg.list_len(&l);
            let idx = cg.alloca("i64");
            cg.emit(format!("store i64 0, ptr {idx}"));
            let (lh, lb, le) = (cg.label(), cg.label(), cg.label());
            cg.emit(format!("br label %{lh}"));
            cg.start(&lh);
            let i = cg.val(format!("load i64, ptr {idx}"));
            let more = cg.val(format!("icmp slt i64 {i}, {n}"));
            cg.emit(format!("br i1 {more}, label %{lb}, label %{le}"));
            cg.start(&lb);
            let p = cg.item_ptr(et, &l, &i);
            let ety = cg.ty(et);
            let y = cg.val(format!("load {ety}, ptr {p}{}", crate::emit::tbaa_val(&ety)));
            let i2 = cg.val(format!("add i64 {i}, 1"));
            cg.emit(format!("store i64 {i2}, ptr {idx}"));
            stage(cg, ctx, k + 1, Elem { t: et, v: y, owned: false });
            cg.emit(format!("br label %{lh}"));
            cg.start(&le);
            ctx.cleanups.pop();
            cg.drop_val(lt, &l);
        }
        StageKind::Enumerate { counter } => {
            let counter = counter.clone();
            let i = cg.val(format!("load i64, ptr {counter}"));
            let i2 = cg.val(format!("add i64 {i}, 1"));
            cg.emit(format!("store i64 {i2}, ptr {counter}"));
            let tt = cg.lay.types.tuple(vec![TypeId::INT, x.t]);
            let tty = cg.ty(tt);
            let xty = cg.ty(x.t);
            let a = cg.val(format!("insertvalue {tty} poison, i64 {i}, 0"));
            let b = cg.val(format!("insertvalue {tty} {a}, {xty} {}, 1", x.v));
            let _ = next_t;
            stage(cg, ctx, k + 1, Elem { t: tt, v: b, owned: x.owned });
        }
        StageKind::Zip { other, et, idx } => {
            let (other, et, idx) = (other.clone(), *et, idx.clone());
            let n = cg.list_len(&other);
            let j = cg.val(format!("load i64, ptr {idx}"));
            let done = cg.val(format!("icmp sge i64 {j}, {n}"));
            let (lcut, lgo) = (cg.label(), cg.label());
            cg.emit(format!("br i1 {done}, label %{lcut}, label %{lgo}"));
            cg.start(&lcut);
            release(cg, &x);
            early_exit(cg, ctx);
            cg.start(&lgo);
            let j2 = cg.val(format!("add i64 {j}, 1"));
            cg.emit(format!("store i64 {j2}, ptr {idx}"));
            let p = cg.item_ptr(et, &other, &j);
            let ety = cg.ty(et);
            let y = cg.val(format!("load {ety}, ptr {p}{}", crate::emit::tbaa_val(&ety)));
            if x.owned {
                cg.dup_val(et, &y);
            }
            let tt = cg.lay.types.tuple(vec![x.t, et]);
            let tty = cg.ty(tt);
            let xty = cg.ty(x.t);
            let a = cg.val(format!("insertvalue {tty} poison, {xty} {}, 0", x.v));
            let b = cg.val(format!("insertvalue {tty} {a}, {ety} {y}, 1"));
            stage(cg, ctx, k + 1, Elem { t: tt, v: b, owned: x.owned });
        }
        StageKind::Take { rem } => {
            let rem = rem.clone();
            let r = cg.val(format!("load i64, ptr {rem}"));
            let r2 = cg.val(format!("sub i64 {r}, 1"));
            cg.emit(format!("store i64 {r2}, ptr {rem}"));
            stage(cg, ctx, k + 1, x);
            let z = cg.val(format!("icmp eq i64 {r2}, 0"));
            let (lcut, lgo) = (cg.label(), cg.label());
            cg.emit(format!("br i1 {z}, label %{lcut}, label %{lgo}"));
            cg.start(&lcut);
            early_exit(cg, ctx);
            cg.start(&lgo);
        }
        StageKind::Skip { rem } => {
            let rem = rem.clone();
            let r = cg.val(format!("load i64, ptr {rem}"));
            let skipping = cg.val(format!("icmp sgt i64 {r}, 0"));
            let (ls, lp, lc) = (cg.label(), cg.label(), cg.label());
            cg.emit(format!("br i1 {skipping}, label %{ls}, label %{lp}"));
            cg.start(&ls);
            let r2 = cg.val(format!("sub i64 {r}, 1"));
            cg.emit(format!("store i64 {r2}, ptr {rem}"));
            release(cg, &x);
            cg.emit(format!("br label %{lc}"));
            cg.start(&lp);
            stage(cg, ctx, k + 1, x);
            cg.emit(format!("br label %{lc}"));
            cg.start(&lc);
        }
    }
}

fn sink(cg: &mut Cg, ctx: &mut Ctx, x: Elem) {
    match &ctx.sink {
        Sink::ToList { slot, et } => {
            let (slot, et) = (slot.clone(), *et);
            let v = own(cg, &x);
            cg.push(et, &slot, &v);
        }
        Sink::Any { ft, f, res } | Sink::All { ft, f, res } => {
            let any = matches!(ctx.sink, Sink::Any { .. });
            let (ft, f, res) = (*ft, f.clone(), res.clone());
            let r = call1(cg, ft, &f, &x);
            release(cg, &x);
            let (lhit, lgo) = (cg.label(), cg.label());
            if any {
                cg.emit(format!("br i1 {r}, label %{lhit}, label %{lgo}"));
            } else {
                cg.emit(format!("br i1 {r}, label %{lgo}, label %{lhit}"));
            }
            cg.start(&lhit);
            cg.emit(format!("store i1 {any}, ptr {res}"));
            early_exit(cg, ctx);
            cg.start(&lgo);
        }
        Sink::Find { ft, f, res, ot } => {
            let (ft, f, res, ot) = (*ft, f.clone(), res.clone(), *ot);
            let r = call1(cg, ft, &f, &x);
            let (lhit, lgo) = (cg.label(), cg.label());
            cg.emit(format!("br i1 {r}, label %{lhit}, label %{lgo}"));
            cg.start(&lhit);
            let v = own(cg, &x);
            let s = cg.some(ot, x.t, &v);
            let oty = cg.ty(ot);
            cg.emit(format!("store {oty} {s}, ptr {res}"));
            early_exit(cg, ctx);
            cg.start(&lgo);
            release(cg, &x);
        }
        Sink::First { res, ot } => {
            let (res, ot) = (res.clone(), *ot);
            let v = own(cg, &x);
            let s = cg.some(ot, x.t, &v);
            let oty = cg.ty(ot);
            cg.emit(format!("store {oty} {s}, ptr {res}"));
            early_exit(cg, ctx);
            // Unreachable continuation for the enclosing loop code.
            let dead = cg.label();
            cg.start(&dead);
        }
        Sink::Fold { ft, f, acc, at } => {
            let (ft, f, acc, at) = (*ft, f.clone(), acc.clone(), *at);
            let aty = cg.ty(at);
            let a = cg.val(format!("load {aty}, ptr {acc}"));
            let xty = cg.ty(x.t);
            let r = cg.call_fn_value(ft, &f, &[(aty.clone(), a.clone()), (xty, x.v.clone())]);
            cg.drop_val(at, &a);
            cg.emit(format!("store {aty} {r}, ptr {acc}"));
            release(cg, &x);
        }
        Sink::Sum { acc, float } => {
            let (acc, float) = (acc.clone(), *float);
            if float {
                let a = cg.val(format!("load double, ptr {acc}"));
                let s = cg.val(format!("fadd double {a}, {}", x.v));
                cg.emit(format!("store double {s}, ptr {acc}"));
            } else {
                let a = cg.val(format!("load i64, ptr {acc}"));
                let r = cg.val(format!("call {{i64, i1}} @llvm.sadd.with.overflow.i64(i64 {a}, i64 {})", x.v));
                let s = cg.overflow_check(&r, 0, &a, &x.v);
                cg.emit(format!("store i64 {s}, ptr {acc}"));
            }
        }
        Sink::Len { acc } => {
            let acc = acc.clone();
            let a = cg.val(format!("load i64, ptr {acc}"));
            let s = cg.val(format!("add i64 {a}, 1"));
            cg.emit(format!("store i64 {s}, ptr {acc}"));
            release(cg, &x);
        }
    }
}
