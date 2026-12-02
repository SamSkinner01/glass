//! Reference-count planning (Perceus, PROMPT.md §9.1 item 4).
//!
//! The IR has no explicit `dup`/`drop`. This pass decides, per function, where values are
//! duplicated and released, from **liveness** instead of from the IR's `Copy`/`Move` hints:
//!
//! * Every *owned* local holds exactly one reference while it is live. It is released right
//!   after its last use, or on a control-flow edge leaving its live range, so memory is
//!   freed as early as possible and nothing is released twice.
//! * Every operand is used either to **consume** (the value is stored, returned or passed
//!   to an owning parameter) or to **borrow** (only read during the operation). A consumed
//!   use of a local that dies there *transfers* its reference; any other consumed use
//!   duplicates it.
//! * **Borrowed locals**: a local defined only by reading part of another value
//!   (`x = t.left`, `x = xs[i]`, `x = y`) whose source isn't changed while `x` lives
//!   aliases the source with no count change; its uses keep the source alive instead. A
//!   tree walk or a `for` loop over a list then does no counting at all.
//! * **Borrow inference for parameters**: a parameter is *owned* (the caller hands over a
//!   reference) only when the function consumes it at its last use, so it can update it in
//!   place; otherwise it is *borrowed* (the caller keeps it). Function values always borrow.
//! * Captured values are borrowed from the closure's environment; a `var self` receiver is
//!   updated in place through a pointer to the caller's place.

use crate::layout::Layouts;
use glass_ir::*;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Class {
    /// Needs no counting (scalars and aggregates of scalars).
    Unmanaged,
    /// Holds one reference while live.
    Owned,
    /// Aliases (part of) its roots; never released.
    Borrowed,
    /// A parameter: owned (released by this function) or borrowed (kept by the caller).
    Param { owned: bool },
    /// A captured value, borrowed from the closure's environment.
    Capture,
    /// A `var self` receiver: the caller's storage, updated in place.
    InOut,
}

impl Class {
    /// Whether this function releases the local when it dies.
    pub fn releases(self) -> bool {
        matches!(self, Class::Owned | Class::Param { owned: true })
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    Consume,
    Borrow,
    /// The base of a place that is updated in place.
    MutBase,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct BitSet(Vec<u64>);

impl BitSet {
    pub fn new(n: usize) -> BitSet {
        BitSet(vec![0; n.div_ceil(64).max(1)])
    }
    pub fn insert(&mut self, i: usize) {
        self.0[i / 64] |= 1 << (i % 64);
    }
    pub fn remove(&mut self, i: usize) {
        self.0[i / 64] &= !(1 << (i % 64));
    }
    pub fn contains(&self, i: usize) -> bool {
        self.0[i / 64] & (1 << (i % 64)) != 0
    }
    pub fn union_with(&mut self, o: &BitSet) -> bool {
        let mut changed = false;
        for (a, b) in self.0.iter_mut().zip(&o.0) {
            let n = *a | *b;
            changed |= n != *a;
            *a = n;
        }
        changed
    }
    pub fn iter(&self) -> impl Iterator<Item = usize> + '_ {
        self.0.iter().enumerate().flat_map(|(w, bits)| (0..64).filter(move |b| bits & (1 << b) != 0).map(move |b| w * 64 + b))
    }
}

/// The per-function plan.
pub struct FnPlan {
    pub class: Vec<Class>,
    pub live_in: Vec<BitSet>,
    pub live_out: Vec<BitSet>,
    /// Live after instruction `i` of block `b` (`live_after[b][insts.len()]` is after the
    /// terminator's uses, i.e. `live_out`).
    pub live_after: Vec<Vec<BitSet>>,
}

/// Parameter conventions of every function: `owned[f][p]`.
pub struct Conventions {
    pub owned: Vec<Vec<bool>>,
}

impl Conventions {
    pub fn param_owned(&self, f: FuncId, p: usize) -> bool {
        self.owned[f.index()].get(p).copied().unwrap_or(false)
    }
}

/// How an intrinsic uses its operands (receiver first; for `CallMut`, the non-receiver
/// arguments only).
pub fn intrinsic_modes(i: Intrinsic, n: usize, call_mut: bool) -> Vec<Mode> {
    use Intrinsic::*;
    let mut modes = vec![Mode::Borrow; n];
    match (i, call_mut) {
        (ListPush, true) => modes[0] = Mode::Consume,
        (ListInsert, true) => modes[1] = Mode::Consume,
        (MapUpdate, true) => modes[1] = Mode::Consume,
        (ListFold, false) => modes[1] = Mode::Consume,
        // A list that dies at the call is sorted in place (when nothing else holds it).
        (ListSorted | ListSortedBy, false) => modes[0] = Mode::Consume,
        _ => {}
    }
    modes
}

/// Every local an instruction mentions, with how it is used, in a fixed order.
pub fn occurrences(inst: &InstKind, conv: &Conventions, m: &Module) -> Vec<(Local, Mode)> {
    let mut out = Vec::new();
    let op = |o: &Operand, mode: Mode, out: &mut Vec<(Local, Mode)>| {
        if let Some(l) = o.local() {
            out.push((l, mode));
        }
    };
    let place = |p: &Place, base: Mode, out: &mut Vec<(Local, Mode)>| {
        out.push((p.base, base));
        for pr in &p.proj {
            if let Proj::Index(o) | Proj::Key(o) = pr {
                if let Some(l) = o.local() {
                    out.push((l, Mode::Borrow));
                }
            }
        }
    };
    match inst {
        InstKind::Assign(_, rv) | InstKind::Eval(rv) => rvalue_occurrences(rv, conv, m, &mut out),
        InstKind::Store(p, v) => {
            if !p.proj.is_empty() {
                place(p, Mode::MutBase, &mut out);
            }
            op(v, Mode::Consume, &mut out);
        }
        InstKind::Modify(p, bop, v) => {
            place(p, Mode::MutBase, &mut out);
            let _ = bop;
            op(v, Mode::Borrow, &mut out);
        }
        InstKind::CallMut { place: p, callee, args, .. } => {
            place(p, Mode::MutBase, &mut out);
            match callee {
                MutCallee::Func(f) => {
                    for (k, a) in args.iter().enumerate() {
                        let mode = if conv.param_owned(*f, k + 1) { Mode::Consume } else { Mode::Borrow };
                        op(a, mode, &mut out);
                    }
                }
                MutCallee::Intrinsic(i) => {
                    let modes = intrinsic_modes(*i, args.len(), true);
                    for (a, md) in args.iter().zip(modes) {
                        op(a, md, &mut out);
                    }
                }
            }
        }
        InstKind::Check(c, kind) => {
            op(c, Mode::Borrow, &mut out);
            // A failed assert shows its parts, so they (and what they borrow from) stay
            // alive until the check.
            if let CheckKind::Assert(info) = kind {
                for p in &info.parts {
                    out.push((p.value, Mode::Borrow));
                }
            }
        }
        InstKind::CheckInvariant(p) => place(p, Mode::Borrow, &mut out),
        InstKind::ScopeExit { scope, .. } => out.push((*scope, Mode::Borrow)),
        InstKind::ScopeEnter(_) | InstKind::Dup(_) | InstKind::Drop(_) | InstKind::Nop => {}
    }
    out
}

pub fn rvalue_occurrences(rv: &Rvalue, conv: &Conventions, m: &Module, out: &mut Vec<(Local, Mode)>) {
    let op = |o: &Operand, mode: Mode, out: &mut Vec<(Local, Mode)>| {
        if let Some(l) = o.local() {
            out.push((l, mode));
        }
    };
    match rv {
        Rvalue::Use(o) => op(o, Mode::Consume, out),
        Rvalue::Read(p) => {
            out.push((p.base, Mode::Borrow));
            for pr in &p.proj {
                if let Proj::Index(o) | Proj::Key(o) = pr {
                    op(o, Mode::Borrow, out);
                }
            }
        }
        Rvalue::Unary(_, a) => op(a, Mode::Borrow, out),
        Rvalue::Binary(bop, a, b) => {
            let left = if matches!(bop, BinOp::ConcatStr | BinOp::ConcatList) { Mode::Consume } else { Mode::Borrow };
            op(a, left, out);
            op(b, Mode::Borrow, out);
        }
        Rvalue::Tuple(xs) | Rvalue::Struct(_, xs) | Rvalue::Variant(_, _, xs) | Rvalue::List(_, xs) | Rvalue::Closure(_, xs) => {
            for x in xs {
                op(x, Mode::Consume, out);
            }
        }
        Rvalue::Map(_, kvs) => {
            for (k, v) in kvs {
                op(k, Mode::Borrow, out);
                op(v, Mode::Consume, out);
            }
        }
        Rvalue::Call(f, args) => {
            for (k, a) in args.iter().enumerate() {
                let mode = if conv.param_owned(*f, k) { Mode::Consume } else { Mode::Borrow };
                op(a, mode, out);
            }
            let _ = m;
        }
        Rvalue::CallClosure(c, args) => {
            op(c, Mode::Borrow, out);
            for a in args {
                op(a, Mode::Borrow, out);
            }
        }
        Rvalue::Intrinsic(i, args) => {
            let modes = intrinsic_modes(*i, args.len(), false);
            for (a, md) in args.iter().zip(modes) {
                op(a, md, out);
            }
        }
        Rvalue::Chain(c) => {
            match &c.source {
                ChainSource::List(o) => op(o, Mode::Borrow, out),
                ChainSource::Range { start, end, .. } => {
                    op(start, Mode::Borrow, out);
                    op(end, Mode::Borrow, out);
                }
            }
            for s in &c.stages {
                match s {
                    ChainStage::Map(o) | ChainStage::Filter(o) | ChainStage::FlatMap(o) | ChainStage::Zip(o) | ChainStage::Take(o) | ChainStage::Skip(o) => {
                        op(o, Mode::Borrow, out)
                    }
                    ChainStage::Enumerate => {}
                }
            }
            match &c.sink {
                ChainSink::Any(o) | ChainSink::All(o) | ChainSink::Find(o) => op(o, Mode::Borrow, out),
                ChainSink::Fold { init, f } => {
                    op(init, Mode::Consume, out);
                    op(f, Mode::Borrow, out);
                }
                ChainSink::ToList | ChainSink::First | ChainSink::Sum | ChainSink::Len => {}
            }
        }
        Rvalue::Interp(parts) => {
            for p in parts {
                if let InterpPart::Show(o) = p {
                    op(o, Mode::Borrow, out);
                }
            }
        }
        Rvalue::Tag(o) => op(o, Mode::Borrow, out),
        Rvalue::Spawn { scope, body } => {
            op(scope, Mode::Borrow, out);
            op(body, Mode::Borrow, out);
        }
        Rvalue::Dbg(o, _) => op(o, Mode::Consume, out),
    }
}

/// Locals an instruction defines (overwrites without reading).
pub fn defs(inst: &InstKind) -> Vec<Local> {
    match inst {
        InstKind::Assign(d, _) | InstKind::ScopeEnter(d) => vec![*d],
        InstKind::CallMut { dst: Some(d), .. } => vec![*d],
        InstKind::Store(p, _) if p.proj.is_empty() => vec![p.base],
        _ => Vec::new(),
    }
}

fn term_uses(t: &Terminator) -> Vec<Local> {
    match t {
        Terminator::Branch { cond, .. } => cond.local().into_iter().collect(),
        Terminator::Switch { value, .. } | Terminator::SwitchInt { value, .. } => value.local().into_iter().collect(),
        Terminator::Return(o) | Terminator::Panic(_, o) => o.local().into_iter().collect(),
        _ => Vec::new(),
    }
}

pub fn successors(t: &Terminator) -> Vec<BlockId> {
    match t {
        Terminator::Goto(b) => vec![*b],
        Terminator::Branch { then_bb, else_bb, .. } => vec![*then_bb, *else_bb],
        Terminator::Switch { cases, default, .. } => {
            let mut v: Vec<BlockId> = cases.iter().map(|c| c.1).collect();
            v.extend(default.iter().copied());
            v
        }
        Terminator::SwitchInt { cases, default, .. } => {
            let mut v: Vec<BlockId> = cases.iter().map(|c| c.1).collect();
            v.push(*default);
            v
        }
        _ => Vec::new(),
    }
}

/// A candidate borrowed local's root: its one definition reads part of (or copies)
/// another local. (A local defined in several places, like the result of an `if`, would
/// keep every root alive wherever any of them could flow, so it owns its value instead.)
fn borrow_roots(f: &Function, l: Local) -> Option<Vec<Local>> {
    let mut roots = Vec::new();
    let mut any = false;
    for b in &f.blocks {
        for inst in &b.insts {
            match &inst.kind {
                InstKind::Assign(d, rv) if *d == l => {
                    if any {
                        return None;
                    }
                    any = true;
                    let r = match rv {
                        Rvalue::Use(Operand::Copy(r) | Operand::Move(r)) => *r,
                        Rvalue::Read(p) => p.base,
                        _ => return None,
                    };
                    if r == l {
                        return None;
                    }
                    if !roots.contains(&r) {
                        roots.push(r);
                    }
                }
                InstKind::CallMut { dst: Some(d), .. } if *d == l => return None,
                InstKind::Store(p, _) | InstKind::Modify(p, _, _) | InstKind::CallMut { place: p, .. } if p.base == l => {
                    return None
                }
                _ => {}
            }
        }
    }
    if any {
        Some(roots)
    } else {
        None
    }
}

/// Plans one function. `conv` is only used for operand modes (liveness doesn't depend on
/// it).
pub fn plan(m: &Module, fid: FuncId, layouts: &mut Layouts, conv: &Conventions) -> FnPlan {
    let f = m.func(fid);
    let n = f.locals.len();
    let np = f.nparams as usize;
    let nc = f.ncaptures as usize;
    let mut class = Vec::with_capacity(n);
    for (i, d) in f.locals.iter().enumerate() {
        let managed = layouts.managed(d.ty);
        let c = if f.var_self && i == 0 {
            Class::InOut
        } else if !managed {
            Class::Unmanaged
        } else if i < np {
            Class::Param { owned: conv.param_owned(fid, i) }
        } else if i < np + nc {
            Class::Capture
        } else {
            Class::Owned
        };
        class.push(c);
    }
    let mut roots: Vec<Vec<Local>> = vec![Vec::new(); n];
    let mut candidates: Vec<usize> = Vec::new();
    for i in np + nc..n {
        if class[i] != Class::Owned {
            continue;
        }
        if let Some(rs) = borrow_roots(f, Local(i as u32)) {
            if rs.iter().all(|r| class[r.index()] != Class::Unmanaged) {
                roots[i] = rs;
                candidates.push(i);
            }
        }
    }
    // Iterate: assume the candidates borrow, check that no root changes while they live,
    // and drop the ones that fail.
    loop {
        for &c in &candidates {
            class[c] = Class::Borrowed;
        }
        let (live_in, live_out, live_after) = liveness(f, &class, &roots, conv, m);
        let mut bad = Vec::new();
        for &c in &candidates {
            let rs = &roots[c];
            'scan: for (bi, b) in f.blocks.iter().enumerate() {
                for (ii, inst) in b.insts.iter().enumerate() {
                    let occ = occurrences(&inst.kind, conv, m);
                    let modifies = defs(&inst.kind).iter().any(|d| rs.contains(d))
                        || occ.iter().any(|(l, md)| *md == Mode::MutBase && rs.contains(l));
                    if !modifies {
                        continue;
                    }
                    let used_here = occ.iter().any(|(l, _)| l.index() == c);
                    if used_here || live_after[bi][ii].contains(c) {
                        bad.push(c);
                        break 'scan;
                    }
                }
            }
        }
        if bad.is_empty() {
            return FnPlan { class, live_in, live_out, live_after };
        }
        for c in &bad {
            class[*c] = Class::Owned;
            roots[*c].clear();
        }
        candidates.retain(|c| !bad.contains(c));
    }
}

/// All roots of `l`, transitively (`l` excluded).
fn root_closure(l: usize, class: &[Class], roots: &[Vec<Local>], out: &mut Vec<usize>) {
    if class[l] != Class::Borrowed {
        return;
    }
    for r in &roots[l] {
        let ri = r.index();
        if !out.contains(&ri) {
            out.push(ri);
            root_closure(ri, class, roots, out);
        }
    }
}

type Liveness = (Vec<BitSet>, Vec<BitSet>, Vec<Vec<BitSet>>);

fn liveness(f: &Function, class: &[Class], roots: &[Vec<Local>], conv: &Conventions, m: &Module) -> Liveness {
    let n = f.locals.len();
    let nb = f.blocks.len();
    // Uses (extended through borrow roots) and defs per instruction.
    let ext = |l: usize, set: &mut BitSet| {
        set.insert(l);
        let mut rs = Vec::new();
        root_closure(l, class, roots, &mut rs);
        for r in rs {
            set.insert(r);
        }
    };
    let mut inst_uses: Vec<Vec<BitSet>> = Vec::with_capacity(nb);
    let mut inst_defs: Vec<Vec<Vec<usize>>> = Vec::with_capacity(nb);
    for b in &f.blocks {
        let mut us = Vec::with_capacity(b.insts.len() + 1);
        let mut ds = Vec::with_capacity(b.insts.len());
        for inst in &b.insts {
            let mut u = BitSet::new(n);
            for (l, _) in occurrences(&inst.kind, conv, m) {
                ext(l.index(), &mut u);
            }
            us.push(u);
            ds.push(defs(&inst.kind).iter().map(|d| d.index()).collect());
        }
        let mut u = BitSet::new(n);
        for l in term_uses(&b.term) {
            ext(l.index(), &mut u);
        }
        if f.var_self && matches!(b.term, Terminator::Return(_)) {
            u.insert(0);
        }
        us.push(u);
        inst_uses.push(us);
        inst_defs.push(ds);
    }
    let mut live_in = vec![BitSet::new(n); nb];
    let mut live_out = vec![BitSet::new(n); nb];
    let succs: Vec<Vec<BlockId>> = f.blocks.iter().map(|b| successors(&b.term)).collect();
    let mut changed = true;
    while changed {
        changed = false;
        for bi in (0..nb).rev() {
            let mut out = BitSet::new(n);
            for s in &succs[bi] {
                out.union_with(&live_in[s.index()]);
            }
            let mut live = out.clone();
            live.union_with(&inst_uses[bi][f.blocks[bi].insts.len()]);
            for ii in (0..f.blocks[bi].insts.len()).rev() {
                for d in &inst_defs[bi][ii] {
                    live.remove(*d);
                }
                live.union_with(&inst_uses[bi][ii]);
            }
            if live != live_in[bi] {
                live_in[bi] = live;
                changed = true;
            }
            live_out[bi] = out;
        }
    }
    let mut live_after = Vec::with_capacity(nb);
    for bi in 0..nb {
        let k = f.blocks[bi].insts.len();
        let mut per = vec![BitSet::new(n); k + 1];
        per[k] = live_out[bi].clone();
        let mut live = live_out[bi].clone();
        live.union_with(&inst_uses[bi][k]);
        for ii in (0..k).rev() {
            per[ii] = live.clone();
            for d in &inst_defs[bi][ii] {
                live.remove(*d);
            }
            live.union_with(&inst_uses[bi][ii]);
        }
        live_after.push(per);
    }
    (live_in, live_out, live_after)
}

/// Infers which parameters are owned, to a fixpoint over the call graph.
pub fn conventions(m: &Module, layouts: &mut Layouts) -> (Conventions, Vec<FnPlan>) {
    let mut conv = Conventions { owned: m.functions.iter().map(|f| vec![false; f.nparams as usize]).collect() };
    let mut plans: Vec<FnPlan> = (0..m.functions.len()).map(|i| plan(m, FuncId(i as u32), layouts, &conv)).collect();
    loop {
        let mut changed = false;
        for (fi, f) in m.functions.iter().enumerate() {
            // Function values always borrow, so lambdas keep the closure convention.
            if f.kind == FuncKind::Lambda || f.ncaptures > 0 {
                continue;
            }
            let p = &plans[fi];
            for pi in 0..f.nparams as usize {
                if conv.owned[fi][pi] || (f.var_self && pi == 0) || !matches!(p.class[pi], Class::Param { .. }) {
                    continue;
                }
                if consumed_at_death(f, p, pi, &conv, m) {
                    conv.owned[fi][pi] = true;
                    changed = true;
                }
            }
        }
        if !changed {
            break;
        }
        plans = (0..m.functions.len()).map(|i| plan(m, FuncId(i as u32), layouts, &conv)).collect();
    }
    (conv, plans)
}

/// Whether parameter `pi` is consumed by an instruction where it dies (so owning it would
/// save a duplicate and allow updating it in place).
fn consumed_at_death(f: &Function, p: &FnPlan, pi: usize, conv: &Conventions, m: &Module) -> bool {
    for (bi, b) in f.blocks.iter().enumerate() {
        for (ii, inst) in b.insts.iter().enumerate() {
            let occ = occurrences(&inst.kind, conv, m);
            let mine: Vec<&(Local, Mode)> = occ.iter().filter(|(l, _)| l.index() == pi).collect();
            // Updated in place: the function needs its own reference.
            if mine.iter().any(|(_, md)| *md == Mode::MutBase) || defs(&inst.kind).iter().any(|d| d.index() == pi) {
                return true;
            }
            if mine.len() == 1 && mine[0].1 == Mode::Consume && !p.live_after[bi][ii].contains(pi) {
                return true;
            }
        }
        if let Terminator::Return(Operand::Copy(l) | Operand::Move(l)) = &b.term {
            if l.index() == pi {
                return true;
            }
        }
    }
    false
}
