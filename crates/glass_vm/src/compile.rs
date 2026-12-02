//! IR → bytecode.

use crate::bytecode::*;
use crate::value::{MapObj, SetObj, Value};
use glass_ir::{
    BinOp, Chain, ChainSink, ChainSource, ChainStage, CheckKind, Const, FuncId, Function, InstKind,
    InterpPart, Intrinsic, Local, Module, MutCallee, Operand, PanicKind, Place, Proj, Rvalue, Span,
    Terminator, Type, TypeId, UnOp,
};
use rustc_hash::FxHashSet;

/// Compile errors are IR bugs (the IR wasn't verified, or is too big for the VM's limits).
#[derive(Debug, Clone)]
pub struct CompileError(pub String);

impl std::fmt::Display for CompileError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for CompileError {}

/// Converts a constant to a value. Context-typed constants need no type at run time.
pub fn const_value(c: &Const) -> Value {
    match c {
        Const::Unit => Value::Unit,
        Const::Bool(b) => Value::Bool(*b),
        Const::Int(i) => Value::Int(*i),
        Const::Float(f) => Value::Float(*f),
        Const::Char(c) => Value::Char(*c),
        Const::Str(s) => Value::str(s.clone()),
        Const::EmptyList => Value::list(Vec::new()),
        Const::EmptyMap => Value::map(MapObj::default()),
        Const::EmptySet => Value::set(SetObj::default()),
        Const::None => Value::none(),
    }
}

pub fn compile_function(m: &Module, id: FuncId) -> Result<Proto, CompileError> {
    let f = m.func(id);
    let mut c = Compiler::new(m, f, id)?;
    if f.defined {
        c.run()?;
    } else {
        c.emit(Op::Unreachable);
    }
    Ok(c.finish())
}

fn for_each_operand(k: &InstKind, mut g: impl FnMut(&Operand)) {
    fn place(p: &Place, g: &mut impl FnMut(&Operand)) {
        for pr in &p.proj {
            if let Proj::Index(o) | Proj::Key(o) = pr {
                g(o);
            }
        }
    }
    fn rv(r: &Rvalue, g: &mut impl FnMut(&Operand)) {
        match r {
            Rvalue::Use(o) | Rvalue::Unary(_, o) | Rvalue::Tag(o) | Rvalue::Dbg(o, _) => g(o),
            Rvalue::Read(p) => place(p, g),
            Rvalue::Binary(_, a, b) => {
                g(a);
                g(b);
            }
            Rvalue::Tuple(v)
            | Rvalue::Struct(_, v)
            | Rvalue::Variant(_, _, v)
            | Rvalue::List(_, v)
            | Rvalue::Closure(_, v)
            | Rvalue::Call(_, v)
            | Rvalue::Intrinsic(_, v) => v.iter().for_each(|o| g(o)),
            Rvalue::Map(_, v) => v.iter().for_each(|(a, b)| {
                g(a);
                g(b)
            }),
            Rvalue::CallClosure(c, v) => {
                g(c);
                v.iter().for_each(|o| g(o));
            }
            Rvalue::Chain(c) => {
                match &c.source {
                    ChainSource::List(o) => g(o),
                    ChainSource::Range { start, end, .. } => {
                        g(start);
                        g(end)
                    }
                }
                for s in &c.stages {
                    match s {
                        ChainStage::Map(o)
                        | ChainStage::Filter(o)
                        | ChainStage::FlatMap(o)
                        | ChainStage::Zip(o)
                        | ChainStage::Take(o)
                        | ChainStage::Skip(o) => g(o),
                        ChainStage::Enumerate => {}
                    }
                }
                match &c.sink {
                    ChainSink::Any(o) | ChainSink::All(o) | ChainSink::Find(o) => g(o),
                    ChainSink::Fold { init, f } => {
                        g(init);
                        g(f)
                    }
                    _ => {}
                }
            }
            Rvalue::Interp(parts) => parts.iter().for_each(|p| {
                if let InterpPart::Show(o) = p {
                    g(o)
                }
            }),
            Rvalue::Spawn { scope, body } => {
                g(scope);
                g(body)
            }
        }
    }
    match k {
        InstKind::Assign(_, r) | InstKind::Eval(r) => rv(r, &mut g),
        InstKind::Store(p, o) | InstKind::Modify(p, _, o) => {
            place(p, &mut g);
            g(o);
        }
        InstKind::CallMut { place: p, args, .. } => {
            place(p, &mut g);
            args.iter().for_each(&mut g);
        }
        InstKind::Check(o, _) => g(o),
        InstKind::CheckInvariant(p) => place(p, &mut g),
        _ => {}
    }
}

fn term_operands(t: &Terminator, mut g: impl FnMut(&Operand)) {
    match t {
        Terminator::Branch { cond, .. } => g(cond),
        Terminator::Switch { value, .. } | Terminator::SwitchInt { value, .. } => g(value),
        Terminator::Return(o) | Terminator::Panic(_, o) => g(o),
        _ => {}
    }
}

// ---------------------------------------------------------------------------------------
// Last-use concatenation

/// A concatenation whose left side is a `Copy` of a local: `Assign(_, Binary(Concat*, Copy(l), _))`.
fn concat_left(k: &InstKind) -> Option<Local> {
    match k {
        InstKind::Assign(
            _,
            Rvalue::Binary(
                BinOp::ConcatStr | BinOp::ConcatList | BinOp::ConcatBytes,
                Operand::Copy(l),
                _,
            ),
        ) => Some(*l),
        // `xs.sorted()`, `xs.sorted_by(key)`, `xs.reversed()`, `xs.unique()`: a receiver that
        // dies here is taken, so a unique list is reordered without a second copy.
        InstKind::Assign(
            _,
            Rvalue::Intrinsic(
                Intrinsic::ListSorted
                | Intrinsic::ListSortedBy
                | Intrinsic::ListReversed
                | Intrinsic::ListUnique,
                args,
            ),
        ) => match args.first() {
            Some(Operand::Copy(l)) => Some(*l),
            _ => None,
        },
        _ => None,
    }
}

/// Whether the instruction `concat_left` matched reads `l` again in another operand (then
/// the first read can't take it).
fn left_read_again(k: &InstKind, l: Local) -> bool {
    let same = |o: &Operand| matches!(o, Operand::Copy(r) | Operand::Move(r) if *r == l);
    match k {
        InstKind::Assign(_, Rvalue::Binary(_, _, right)) => same(right),
        InstKind::Assign(_, Rvalue::Intrinsic(_, args)) => args[1..].iter().any(same),
        _ => true,
    }
}

/// Calls `use_` with every local `k` reads and then `def` with every local it overwrites
/// whole. Place bases are read (a partial write keeps the rest of the value), except the
/// base of a projection-free `Store`, which is overwritten.
fn inst_locals(k: &InstKind, mut use_: impl FnMut(Local), mut def: impl FnMut(Local)) {
    for_each_operand(k, |o| {
        if let Operand::Copy(l) | Operand::Move(l) = o {
            use_(*l)
        }
    });
    match k {
        InstKind::Assign(d, rv) => {
            if let Rvalue::Read(p) = rv {
                use_(p.base);
            }
            def(*d);
        }
        InstKind::Eval(Rvalue::Read(p))
        | InstKind::Modify(p, _, _)
        | InstKind::CheckInvariant(p) => use_(p.base),
        InstKind::Store(p, _) => {
            if p.proj.is_empty() {
                def(p.base);
            } else {
                use_(p.base);
            }
        }
        InstKind::CallMut { place, dst, .. } => {
            use_(place.base);
            if let Some(d) = dst {
                def(*d);
            }
        }
        InstKind::Check(_, CheckKind::Assert(info)) => {
            info.parts.iter().for_each(|p| use_(p.value))
        }
        InstKind::ScopeEnter(l) => def(*l),
        InstKind::ScopeExit { scope: l, .. } | InstKind::Dup(l) | InstKind::Drop(l) => use_(*l),
        _ => {}
    }
}

/// The instructions (as `(block, index)`) that concatenate onto a local that is dead
/// afterwards, found by a backward liveness analysis over the CFG.
///
/// The VM honors the IR's `Move` hints, but the lowering reads named locals with `Copy`,
/// so in `xs = xs + [x]` (`%t = concat_list %xs, ...; %xs = move %t`) and in
/// `fn(g) => g + [x]` the register still held the list while `concat` ran: the list was
/// never unique, every append copied it, and building a list in a loop was quadratic.
/// Taking the left side out of its register instead lets a unique buffer grow in place
/// (PROMPT.md §9.1 item 13, "unique append"). The native backend gets the same effect from
/// its own liveness-based ownership pass.
///
/// A `var self` receiver (local 0) is written back to the caller's place on return, so
/// it is live at every `Return` and never moved here.
fn dead_concat_lefts(f: &Function) -> FxHashSet<(u32, u32)> {
    let mut out = FxHashSet::default();
    let any = f
        .blocks
        .iter()
        .any(|b| b.insts.iter().any(|i| concat_left(&i.kind).is_some()));
    if !any {
        return out;
    }
    let n = f.locals.len();
    let words = n.div_ceil(64).max(1);
    type Set = Vec<u64>;
    let has = |s: &Set, l: Local| s[l.index() / 64] & (1 << (l.index() % 64)) != 0;
    let add = |s: &mut Set, l: Local| s[l.index() / 64] |= 1 << (l.index() % 64);
    let del = |s: &mut Set, l: Local| s[l.index() / 64] &= !(1 << (l.index() % 64));
    // The locals a terminator reads, and its successors.
    let term_uses = |t: &Terminator, s: &mut Set| {
        term_operands(t, |o| {
            if let Operand::Copy(l) | Operand::Move(l) = o {
                add(s, *l)
            }
        });
        if f.var_self && n > 0 && matches!(t, Terminator::Return(_)) {
            add(s, Local(0));
        }
    };
    let succs = |t: &Terminator| -> Vec<usize> {
        match t {
            Terminator::Goto(b) => vec![b.index()],
            Terminator::Branch {
                then_bb, else_bb, ..
            } => vec![then_bb.index(), else_bb.index()],
            Terminator::Switch { cases, default, .. } => cases
                .iter()
                .map(|(_, b)| b.index())
                .chain(default.iter().map(|b| b.index()))
                .collect(),
            Terminator::SwitchInt { cases, default, .. } => cases
                .iter()
                .map(|(_, b)| b.index())
                .chain(std::iter::once(default.index()))
                .collect(),
            _ => Vec::new(),
        }
    };
    // Per block: `gen` (read before any write in the block) and `kill` (written).
    let nb = f.blocks.len();
    let mut gen = vec![vec![0u64; words]; nb];
    let mut kill = vec![vec![0u64; words]; nb];
    for (bi, b) in f.blocks.iter().enumerate() {
        let (g, k) = (&mut gen[bi], &mut kill[bi]);
        term_uses(&b.term, g);
        for i in b.insts.iter().rev() {
            let mut defs = Vec::new();
            let mut uses = Vec::new();
            inst_locals(&i.kind, |l| uses.push(l), |l| defs.push(l));
            for d in defs {
                del(g, d);
                add(k, d);
            }
            for u in uses {
                add(g, u);
            }
        }
    }
    let succ: Vec<Vec<usize>> = f.blocks.iter().map(|b| succs(&b.term)).collect();
    let mut live_in = vec![vec![0u64; words]; nb];
    let mut live_out = vec![vec![0u64; words]; nb];
    let mut changed = true;
    while changed {
        changed = false;
        for bi in (0..nb).rev() {
            let mut o = vec![0u64; words];
            for &s in &succ[bi] {
                if let Some(li) = live_in.get(s) {
                    for (a, b) in o.iter_mut().zip(li) {
                        *a |= *b;
                    }
                }
            }
            let i: Set = o
                .iter()
                .zip(&gen[bi])
                .zip(&kill[bi])
                .map(|((o, g), k)| g | (o & !k))
                .collect();
            if i != live_in[bi] {
                live_in[bi] = i;
                changed = true;
            }
            live_out[bi] = o;
        }
    }
    // Walk each block backward from its live-out set to find the dead left sides.
    for (bi, b) in f.blocks.iter().enumerate() {
        let mut live = live_out[bi].clone();
        term_uses(&b.term, &mut live);
        for (ii, i) in b.insts.iter().enumerate().rev() {
            if let Some(l) = concat_left(&i.kind) {
                let also_right = left_read_again(&i.kind, l);
                let receiver = f.var_self && l.index() == 0;
                if !has(&live, l) && !also_right && !receiver {
                    out.insert((bi as u32, ii as u32));
                }
            }
            let mut defs = Vec::new();
            let mut uses = Vec::new();
            inst_locals(&i.kind, |l| uses.push(l), |l| defs.push(l));
            for d in defs {
                del(&mut live, d);
            }
            for u in uses {
                add(&mut live, u);
            }
        }
    }
    out
}

enum Fixup {
    /// `code[pc]` jumps to the block.
    Jump(usize, u32),
    Switch(usize, usize, u32),
    IntCase(usize, usize, u32),
    IntDefault(usize, u32),
}

struct Compiler<'a> {
    m: &'a Module,
    f: &'a Function,
    proto: Proto,
    nlocals: usize,
    temp_base: usize,
    temp_next: usize,
    call_area: usize,
    max_call: usize,
    uses: Vec<u32>,
    span: Span,
    block_pc: Vec<u32>,
    fixups: Vec<Fixup>,
    /// Concatenations whose left local dies there ([`dead_concat_lefts`]).
    dead_concat: FxHashSet<(u32, u32)>,
    /// The instruction being compiled, as `(block, index)`.
    at: (u32, u32),
}

fn reg(n: usize) -> Result<R, CompileError> {
    R::try_from(n).map_err(|_| CompileError("function needs more than 65535 registers".into()))
}

impl<'a> Compiler<'a> {
    fn new(m: &'a Module, f: &'a Function, id: FuncId) -> Result<Compiler<'a>, CompileError> {
        let nlocals = f.locals.len();
        let mut uses = vec![0u32; nlocals];
        let mut max_consts = 0usize;
        for b in &f.blocks {
            for i in &b.insts {
                let mut n = 0;
                for_each_operand(&i.kind, |o| match o {
                    Operand::Copy(l) | Operand::Move(l) => {
                        if let Some(u) = uses.get_mut(l.index()) {
                            *u += 1
                        }
                    }
                    Operand::Const(_) => n += 1,
                });
                if let InstKind::Check(_, CheckKind::Assert(info)) = &i.kind {
                    for p in &info.parts {
                        if let Some(u) = uses.get_mut(p.value.index()) {
                            *u += 1;
                        }
                    }
                }
                match &i.kind {
                    InstKind::Store(p, _)
                    | InstKind::Modify(p, _, _)
                    | InstKind::CheckInvariant(p) => uses[p.base.index()] += 1,
                    InstKind::CallMut { place, .. } => uses[place.base.index()] += 1,
                    InstKind::Assign(_, Rvalue::Read(p)) | InstKind::Eval(Rvalue::Read(p)) => {
                        uses[p.base.index()] += 1
                    }
                    _ => {}
                }
                max_consts = max_consts.max(n);
            }
            let mut n = 0;
            term_operands(&b.term, |o| match o {
                Operand::Copy(l) | Operand::Move(l) => {
                    if let Some(u) = uses.get_mut(l.index()) {
                        *u += 1
                    }
                }
                Operand::Const(_) => n += 1,
            });
            max_consts = max_consts.max(n);
        }
        // One extra temp for a discarded result.
        let ntemps = max_consts + 1;
        let temp_base = nlocals;
        let call_area = nlocals + ntemps;
        reg(call_area + 1)?;
        let params = (0..f.nparams as usize)
            .map(|i| {
                (
                    f.locals[i].name.clone().unwrap_or_else(|| format!("_{i}")),
                    f.locals[i].ty,
                )
            })
            .collect();
        Ok(Compiler {
            m,
            f,
            proto: Proto {
                func: id,
                missing: !f.defined,
                name: f.name.clone(),
                nparams: f.nparams as u16,
                ncaptures: f.ncaptures as u16,
                nregs: 0,
                call_area: 0,
                var_self: f.var_self,
                code: Vec::new(),
                spans: Vec::new(),
                file: f.file,
                consts: Vec::new(),
                switch_tables: Vec::new(),
                int_tables: Vec::new(),
                intr_sites: Vec::new(),
                places: Vec::new(),
                callmut_sites: Vec::new(),
                chain_sites: Vec::new(),
                interp_sites: Vec::new(),
                check_sites: Vec::new(),
                dbg_sites: Vec::new(),
                params,
                local_types: f.locals.iter().map(|l| l.ty).collect(),
            },
            nlocals,
            temp_base,
            temp_next: temp_base,
            call_area,
            max_call: 0,
            uses,
            span: f.span,
            block_pc: vec![0; f.blocks.len()],
            fixups: Vec::new(),
            dead_concat: dead_concat_lefts(f),
            at: (0, 0),
        })
    }

    fn finish(mut self) -> Proto {
        for fx in std::mem::take(&mut self.fixups) {
            match fx {
                Fixup::Jump(pc, b) => {
                    let t = self.block_pc[b as usize];
                    match &mut self.proto.code[pc] {
                        Op::Jmp { t: x }
                        | Op::JmpIf { t: x, .. }
                        | Op::JmpIfNot { t: x, .. }
                        | Op::JCmpI { t: x, .. }
                        | Op::JCmpIK { t: x, .. } => *x = t,
                        other => panic!("fixup on {other:?}"),
                    }
                }
                Fixup::Switch(table, i, b) => {
                    self.proto.switch_tables[table][i] = self.block_pc[b as usize]
                }
                Fixup::IntCase(table, i, b) => {
                    self.proto.int_tables[table].0[i].1 = self.block_pc[b as usize]
                }
                Fixup::IntDefault(table, b) => {
                    self.proto.int_tables[table].1 = self.block_pc[b as usize]
                }
            }
        }
        self.proto.nregs = (self.call_area + self.max_call + 1) as u32;
        self.proto.call_area = self.call_area as u32;
        for (cases, _) in &mut self.proto.int_tables {
            cases.sort_by_key(|c| c.0);
        }
        self.proto
    }

    fn ty(&self, l: Local) -> TypeId {
        self.f.locals[l.index()].ty
    }

    fn op_ty(&self, o: &Operand) -> TypeId {
        match o {
            Operand::Copy(l) | Operand::Move(l) => self.ty(*l),
            Operand::Const(c) => c.prim_type().unwrap_or(TypeId::UNIT),
        }
    }

    fn emit(&mut self, op: Op) -> usize {
        self.proto.code.push(op);
        self.proto.spans.push(self.span);
        self.proto.code.len() - 1
    }

    fn temp(&mut self) -> Result<R, CompileError> {
        let r = self.temp_next;
        self.temp_next += 1;
        assert!(
            self.temp_next <= self.call_area,
            "temp budget exceeded in {}",
            self.f.name
        );
        reg(r)
    }

    fn konst(&mut self, v: Value) -> u32 {
        self.proto.consts.push(v);
        self.proto.consts.len() as u32 - 1
    }

    fn load_const(&mut self, dst: R, c: &Const) {
        match c {
            Const::Int(i) if i32::try_from(*i).is_ok() => {
                self.emit(Op::LoadInt { dst, v: *i as i32 });
            }
            Const::Unit => {
                self.emit(Op::LoadUnit { dst });
            }
            other => {
                let k = self.konst(const_value(other));
                self.emit(Op::LoadK { dst, k });
            }
        }
    }

    /// A register holding the operand's value, for reading.
    fn read_reg(&mut self, o: &Operand) -> Result<R, CompileError> {
        match o {
            Operand::Copy(l) | Operand::Move(l) => reg(l.index()),
            Operand::Const(c) => {
                let t = self.temp()?;
                self.load_const(t, c);
                Ok(t)
            }
        }
    }

    /// Writes the operand into `dst` (moving if it's a `Move`).
    fn put(&mut self, dst: R, o: &Operand) -> Result<(), CompileError> {
        match o {
            Operand::Copy(l) => {
                let src = reg(l.index())?;
                if src != dst {
                    self.emit(Op::Copy { dst, src });
                }
            }
            Operand::Move(l) => {
                let src = reg(l.index())?;
                if src != dst {
                    self.emit(Op::Move { dst, src });
                }
            }
            Operand::Const(c) => self.load_const(dst, c),
        }
        Ok(())
    }

    /// Writes operands to the call area at `offset..`; returns the area's first register.
    fn put_args<'o>(
        &mut self,
        offset: usize,
        ops: impl IntoIterator<Item = &'o Operand>,
    ) -> Result<R, CompileError> {
        let mut n = offset;
        for o in ops {
            let r = reg(self.call_area + n)?;
            self.put(r, o)?;
            n += 1;
        }
        self.max_call = self.max_call.max(n);
        reg(self.call_area)
    }

    fn src_mv(&mut self, o: &Operand) -> Result<(R, bool), CompileError> {
        Ok((self.read_reg(o)?, matches!(o, Operand::Move(_))))
    }

    fn place(&mut self, p: &Place) -> Result<u32, CompileError> {
        let ty = glass_ir::place_type(&self.m.types, self.f, p).map_err(CompileError)?;
        let mut proj = Vec::new();
        for pr in &p.proj {
            proj.push(match pr {
                Proj::Field(i) => CProj::Field(*i),
                Proj::VariantField { field, .. } => CProj::VField(*field),
                Proj::Index(o) => CProj::Index(self.read_reg(o)?),
                Proj::Key(o) => CProj::Key(self.read_reg(o)?, self.op_ty(o)),
            });
        }
        self.proto.places.push(CPlace {
            base: reg(p.base.index())?,
            proj,
            ty,
        });
        Ok(self.proto.places.len() as u32 - 1)
    }

    fn run(&mut self) -> Result<(), CompileError> {
        let nblocks = self.f.blocks.len();
        for bi in 0..nblocks {
            self.block_pc[bi] = self.proto.code.len() as u32;
            let b = &self.f.blocks[bi];
            let next = if bi + 1 < nblocks {
                Some(bi as u32 + 1)
            } else {
                None
            };
            // A branch on an Int comparison computed just before it fuses into one jump.
            let fused = match (&b.term, b.insts.last()) {
                (
                    Terminator::Branch {
                        cond: Operand::Copy(c) | Operand::Move(c),
                        ..
                    },
                    Some(glass_ir::Inst {
                        kind: InstKind::Assign(d, Rvalue::Binary(op, x, y)),
                        ..
                    }),
                ) if c == d && self.uses[c.index()] == 1 && int_cmp(*op).is_some() => {
                    Some((*op, x.clone(), y.clone()))
                }
                _ => None,
            };
            let n = if fused.is_some() {
                b.insts.len() - 1
            } else {
                b.insts.len()
            };
            for (ii, inst) in b.insts[..n].iter().enumerate() {
                self.at = (bi as u32, ii as u32);
                self.span = inst.span;
                self.temp_next = self.temp_base;
                self.inst(&inst.kind)?;
            }
            self.span = b.term_span;
            self.temp_next = self.temp_base;
            if let Some((op, x, y)) = fused {
                if let Some(last) = b.insts.last() {
                    self.span = last.span;
                }
                let Terminator::Branch {
                    then_bb, else_bb, ..
                } = &b.term
                else {
                    unreachable!()
                };
                self.fused_branch(
                    int_cmp(op).expect("checked"),
                    &x,
                    &y,
                    then_bb.0,
                    else_bb.0,
                    next,
                )?;
            } else {
                self.term(&b.term, next)?;
            }
        }
        Ok(())
    }

    fn jump(&mut self, op: Op, target: u32) {
        let pc = self.emit(op);
        self.fixups.push(Fixup::Jump(pc, target));
    }

    fn fused_branch(
        &mut self,
        cmp: Cmp,
        x: &Operand,
        y: &Operand,
        t: u32,
        e: u32,
        next: Option<u32>,
    ) -> Result<(), CompileError> {
        // Normalize constants to the right-hand side.
        let (cmp, x, y) = match (x, y) {
            (Operand::Const(_), Operand::Copy(_) | Operand::Move(_)) => (swap(cmp), y, x),
            _ => (cmp, x, y),
        };
        let a = self.read_reg(x)?;
        let k = match y {
            Operand::Const(Const::Int(k)) => i16::try_from(*k).ok(),
            _ => None,
        };
        let mk = |me: &mut Self, cmp: Cmp| -> Result<Op, CompileError> {
            Ok(match k {
                Some(k) => Op::JCmpIK {
                    a,
                    k,
                    op: cmp,
                    t: 0,
                },
                None => {
                    let b = me.read_reg(y)?;
                    Op::JCmpI {
                        a,
                        b,
                        op: cmp,
                        t: 0,
                    }
                }
            })
        };
        if next == Some(t) {
            let op = mk(self, cmp.negate())?;
            self.jump(op, e);
        } else {
            let op = mk(self, cmp)?;
            self.jump(op, t);
            if next != Some(e) {
                self.jump(Op::Jmp { t: 0 }, e);
            }
        }
        Ok(())
    }

    fn term(&mut self, t: &Terminator, next: Option<u32>) -> Result<(), CompileError> {
        match t {
            Terminator::Goto(b) => {
                if next != Some(b.0) {
                    self.jump(Op::Jmp { t: 0 }, b.0);
                }
            }
            Terminator::Branch {
                cond,
                then_bb,
                else_bb,
            } => {
                let c = self.read_reg(cond)?;
                if next == Some(then_bb.0) {
                    self.jump(Op::JmpIfNot { c, t: 0 }, else_bb.0);
                } else {
                    self.jump(Op::JmpIf { c, t: 0 }, then_bb.0);
                    if next != Some(else_bb.0) {
                        self.jump(Op::Jmp { t: 0 }, else_bb.0);
                    }
                }
            }
            Terminator::Switch {
                value,
                cases,
                default,
            } => {
                let v = self.read_reg(value)?;
                let ty = self.op_ty(value);
                let nvariants = match self.m.types.get(ty) {
                    Type::Enum(_) => self.m.types.enum_def(ty).variants.len(),
                    _ => {
                        return Err(CompileError(format!(
                            "{}: switch on a non-enum",
                            self.f.name
                        )))
                    }
                };
                let table = self.proto.switch_tables.len();
                self.proto.switch_tables.push(vec![u32::MAX; nvariants]);
                let mut covered = vec![false; nvariants];
                for (tag, b) in cases {
                    let i = *tag as usize;
                    if i < nvariants {
                        covered[i] = true;
                        self.fixups.push(Fixup::Switch(table, i, b.0));
                    }
                }
                if let Some(d) = default {
                    for (i, c) in covered.iter().enumerate() {
                        if !c {
                            self.fixups.push(Fixup::Switch(table, i, d.0));
                        }
                    }
                }
                self.emit(Op::Switch {
                    v,
                    table: table as u32,
                });
            }
            Terminator::SwitchInt {
                value,
                cases,
                default,
            } => {
                let v = self.read_reg(value)?;
                let table = self.proto.int_tables.len();
                self.proto
                    .int_tables
                    .push((cases.iter().map(|(k, _)| (*k, 0)).collect(), 0));
                for (i, (_, b)) in cases.iter().enumerate() {
                    self.fixups.push(Fixup::IntCase(table, i, b.0));
                }
                self.fixups.push(Fixup::IntDefault(table, default.0));
                self.emit(Op::SwitchInt {
                    v,
                    table: table as u32,
                });
            }
            Terminator::Return(o) => {
                let src = self.read_reg(o)?;
                self.emit(Op::Ret { src });
            }
            Terminator::Panic(kind, msg) => {
                let msg = self.read_reg(msg)?;
                self.emit(Op::Panic {
                    msg,
                    todo: *kind == PanicKind::Todo,
                });
            }
            Terminator::Unreachable => {
                self.emit(Op::Unreachable);
            }
            Terminator::Missing => {
                return Err(CompileError(format!(
                    "{}: a block has no terminator",
                    self.f.name
                )));
            }
        }
        Ok(())
    }

    fn inst(&mut self, k: &InstKind) -> Result<(), CompileError> {
        match k {
            InstKind::Assign(dst, rv) => {
                let d = reg(dst.index())?;
                if let (Rvalue::Binary(op, Operand::Copy(l), b), true) =
                    (rv, self.dead_concat.contains(&self.at))
                {
                    // The left side dies here: take it, so a unique buffer grows in place.
                    return self.binary(d, *op, &Operand::Move(*l), b);
                }
                if let (Rvalue::Intrinsic(intr, args), true) = (rv, self.dead_concat.contains(&self.at)) {
                    // The receiver of a sort dies here: take it, so a unique list is
                    // reordered in place instead of copied first.
                    let mut args = args.clone();
                    if let Some(Operand::Copy(l)) = args.first() {
                        args[0] = Operand::Move(*l);
                    }
                    return self.rvalue(d, self.ty(*dst), &Rvalue::Intrinsic(*intr, args));
                }
                self.rvalue(d, self.ty(*dst), rv)?;
            }
            InstKind::Eval(rv) => {
                let d = self.temp()?;
                let ty = match rv {
                    Rvalue::Intrinsic(..) | Rvalue::Call(..) | Rvalue::CallClosure(..) => {
                        TypeId::UNIT
                    }
                    _ => TypeId::UNIT,
                };
                self.rvalue(d, ty, rv)?;
            }
            InstKind::Store(p, v) => {
                if p.proj.is_empty() {
                    self.put(reg(p.base.index())?, v)?;
                } else if let [Proj::Field(i)] = &p.proj[..] {
                    let (src, mv) = self.src_mv(v)?;
                    self.emit(Op::SetField {
                        obj: reg(p.base.index())?,
                        i: *i as u16,
                        src,
                        mv,
                    });
                } else if let [Proj::Index(ix)] = &p.proj[..] {
                    let idx = self.read_reg(ix)?;
                    let (src, mv) = self.src_mv(v)?;
                    self.emit(Op::SetIndex {
                        list: reg(p.base.index())?,
                        idx,
                        src,
                        mv,
                    });
                } else {
                    let place = self.place(p)?;
                    let (src, mv) = self.src_mv(v)?;
                    self.emit(Op::StorePlace { place, src, mv });
                }
            }
            InstKind::Modify(p, op, v) => {
                let simple = p.proj.is_empty()
                    && !matches!(
                        op,
                        BinOp::ConcatStr | BinOp::ConcatList | BinOp::ConcatBytes
                    );
                if simple {
                    let base = Operand::Copy(p.base);
                    let d = reg(p.base.index())?;
                    self.binary(d, *op, &base, v)?;
                } else {
                    let place = self.place(p)?;
                    let src = self.read_reg(v)?;
                    self.emit(Op::ModifyPlace {
                        place,
                        src,
                        op: *op,
                    });
                }
            }
            InstKind::CallMut {
                place: p,
                callee,
                args,
                dst,
            } => {
                if let (MutCallee::Intrinsic(Intrinsic::ListPush), true, Some(a)) =
                    (callee, p.proj.is_empty(), args.first())
                {
                    let (src, mv) = self.src_mv(a)?;
                    self.emit(Op::ListPush {
                        list: reg(p.base.index())?,
                        src,
                        mv,
                    });
                    return Ok(());
                }
                let place = self.place(p)?;
                let ptype = glass_ir::place_type(&self.m.types, self.f, p).map_err(CompileError)?;
                let (callee, offset, ret) = match callee {
                    MutCallee::Func(fid) => (CMutCallee::Func(fid.0), 1, self.m.func(*fid).ret),
                    MutCallee::Intrinsic(i) => (
                        CMutCallee::Intrinsic(*i),
                        0,
                        dst.map(|d| self.ty(d)).unwrap_or(TypeId::UNIT),
                    ),
                };
                let base = self.put_args(offset, args.iter())?;
                if offset == 1 {
                    self.max_call = self.max_call.max(args.len() + 1);
                }
                let mut arg_tys = vec![ptype];
                arg_tys.extend(args.iter().map(|a| self.op_ty(a)));
                let dst = match dst {
                    Some(d) => Some(reg(d.index())?),
                    None => None,
                };
                self.proto.callmut_sites.push(CallMutSite {
                    place,
                    callee,
                    base,
                    n: args.len() as u16,
                    dst,
                    arg_tys,
                    ret,
                });
                let site = self.proto.callmut_sites.len() as u32 - 1;
                self.emit(Op::CallMut { site });
            }
            InstKind::Check(c, kind) => {
                let cr = self.read_reg(c)?;
                let parts = match kind {
                    CheckKind::Assert(info) => info
                        .parts
                        .iter()
                        .map(|p| Ok((reg(p.value.index())?, self.ty(p.value))))
                        .collect::<Result<_, CompileError>>()?,
                    _ => Vec::new(),
                };
                self.proto.check_sites.push(CheckSite {
                    kind: kind.clone(),
                    parts,
                });
                let site = self.proto.check_sites.len() as u32 - 1;
                self.emit(Op::Check { c: cr, site });
            }
            InstKind::CheckInvariant(p) => {
                let place = self.place(p)?;
                self.emit(Op::CheckInv { place });
            }
            InstKind::ScopeEnter(l) => {
                self.emit(Op::ScopeEnter {
                    dst: reg(l.index())?,
                });
            }
            InstKind::ScopeExit { scope, cancel } => {
                self.emit(Op::ScopeExit {
                    scope: reg(scope.index())?,
                    cancel: *cancel,
                });
            }
            InstKind::Dup(_) | InstKind::Drop(_) | InstKind::Nop => {}
        }
        Ok(())
    }

    fn binary(&mut self, d: R, op: BinOp, a: &Operand, b: &Operand) -> Result<(), CompileError> {
        let small = |o: &Operand| match o {
            Operand::Const(Const::Int(k)) => i16::try_from(*k).ok(),
            _ => None,
        };
        if let Some(cmp) = int_cmp(op) {
            if let Some(k) = small(b) {
                let a = self.read_reg(a)?;
                self.emit(Op::CmpIK {
                    dst: d,
                    a,
                    k,
                    op: cmp,
                });
                return Ok(());
            }
            if let (Some(k), false) = (small(a), matches!(b, Operand::Const(_))) {
                let b = self.read_reg(b)?;
                self.emit(Op::CmpIK {
                    dst: d,
                    a: b,
                    k,
                    op: swap(cmp),
                });
                return Ok(());
            }
        }
        match op {
            BinOp::AddInt => {
                if let Some(k) = small(b) {
                    let a = self.read_reg(a)?;
                    self.emit(Op::AddIK { dst: d, a, k });
                    return Ok(());
                }
                if let Some(k) = small(a) {
                    let b = self.read_reg(b)?;
                    self.emit(Op::AddIK { dst: d, a: b, k });
                    return Ok(());
                }
            }
            BinOp::SubInt => {
                if let Some(k) = small(b) {
                    let a = self.read_reg(a)?;
                    self.emit(Op::SubIK { dst: d, a, k });
                    return Ok(());
                }
            }
            _ => {}
        }
        let mv = matches!(a, Operand::Move(_));
        let ra = self.read_reg(a)?;
        let rb = self.read_reg(b)?;
        let (a, b) = (ra, rb);
        let o = match op {
            BinOp::AddInt => Op::AddI { dst: d, a, b },
            BinOp::SubInt => Op::SubI { dst: d, a, b },
            BinOp::MulInt => Op::MulI { dst: d, a, b },
            BinOp::DivInt => Op::DivI { dst: d, a, b },
            BinOp::RemInt => Op::RemI { dst: d, a, b },
            BinOp::Shl => Op::IntOp {
                dst: d,
                a,
                b,
                op: IntOp::Shl,
            },
            BinOp::Shr => Op::IntOp {
                dst: d,
                a,
                b,
                op: IntOp::Shr,
            },
            BinOp::BitAnd => Op::IntOp {
                dst: d,
                a,
                b,
                op: IntOp::And,
            },
            BinOp::BitOr => Op::IntOp {
                dst: d,
                a,
                b,
                op: IntOp::Or,
            },
            BinOp::BitXor => Op::IntOp {
                dst: d,
                a,
                b,
                op: IntOp::Xor,
            },
            BinOp::EqInt
            | BinOp::NeInt
            | BinOp::LtInt
            | BinOp::LeInt
            | BinOp::GtInt
            | BinOp::GeInt => Op::CmpI {
                dst: d,
                a,
                b,
                op: int_cmp(op).expect("int comparison"),
            },
            BinOp::AddFloat => Op::AddF { dst: d, a, b },
            BinOp::SubFloat => Op::SubF { dst: d, a, b },
            BinOp::MulFloat => Op::MulF { dst: d, a, b },
            BinOp::DivFloat => Op::DivF { dst: d, a, b },
            BinOp::RemFloat => Op::RemF { dst: d, a, b },
            BinOp::EqFloat => Op::CmpF {
                dst: d,
                a,
                b,
                op: Cmp::Eq,
            },
            BinOp::NeFloat => Op::CmpF {
                dst: d,
                a,
                b,
                op: Cmp::Ne,
            },
            BinOp::LtFloat => Op::CmpF {
                dst: d,
                a,
                b,
                op: Cmp::Lt,
            },
            BinOp::LeFloat => Op::CmpF {
                dst: d,
                a,
                b,
                op: Cmp::Le,
            },
            BinOp::GtFloat => Op::CmpF {
                dst: d,
                a,
                b,
                op: Cmp::Gt,
            },
            BinOp::GeFloat => Op::CmpF {
                dst: d,
                a,
                b,
                op: Cmp::Ge,
            },
            BinOp::Eq => Op::CmpV {
                dst: d,
                a,
                b,
                op: Cmp::Eq,
            },
            BinOp::Ne => Op::CmpV {
                dst: d,
                a,
                b,
                op: Cmp::Ne,
            },
            BinOp::Lt => Op::CmpV {
                dst: d,
                a,
                b,
                op: Cmp::Lt,
            },
            BinOp::Le => Op::CmpV {
                dst: d,
                a,
                b,
                op: Cmp::Le,
            },
            BinOp::Gt => Op::CmpV {
                dst: d,
                a,
                b,
                op: Cmp::Gt,
            },
            BinOp::Ge => Op::CmpV {
                dst: d,
                a,
                b,
                op: Cmp::Ge,
            },
            BinOp::ConcatStr => Op::Concat {
                dst: d,
                a,
                b,
                kind: ConcatKind::Str,
                mv,
            },
            BinOp::ConcatList => Op::Concat {
                dst: d,
                a,
                b,
                kind: ConcatKind::List,
                mv,
            },
            BinOp::ConcatBytes => Op::Concat {
                dst: d,
                a,
                b,
                kind: ConcatKind::Bytes,
                mv,
            },
        };
        self.emit(o);
        Ok(())
    }

    fn rvalue(&mut self, d: R, dty: TypeId, rv: &Rvalue) -> Result<(), CompileError> {
        match rv {
            Rvalue::Use(o) => self.put(d, o)?,
            Rvalue::Read(p) => {
                if p.proj.is_empty() {
                    let src = reg(p.base.index())?;
                    if src != d {
                        self.emit(Op::Copy { dst: d, src });
                    }
                } else if let [Proj::Field(i)] = &p.proj[..] {
                    self.emit(Op::GetField {
                        dst: d,
                        src: reg(p.base.index())?,
                        i: *i as u16,
                    });
                } else if let [Proj::VariantField { field, .. }] = &p.proj[..] {
                    self.emit(Op::GetField {
                        dst: d,
                        src: reg(p.base.index())?,
                        i: *field as u16,
                    });
                } else if let [Proj::Index(ix)] = &p.proj[..] {
                    let idx = self.read_reg(ix)?;
                    self.emit(Op::GetIndex {
                        dst: d,
                        list: reg(p.base.index())?,
                        idx,
                    });
                } else {
                    let place = self.place(p)?;
                    self.emit(Op::ReadPlace { dst: d, place });
                }
            }
            Rvalue::Unary(op, a) => {
                let a = self.read_reg(a)?;
                self.emit(match op {
                    UnOp::NegInt => Op::NegI { dst: d, a },
                    UnOp::NegFloat => Op::NegF { dst: d, a },
                    UnOp::Not => Op::Not { dst: d, a },
                    UnOp::BitNot => Op::BitNot { dst: d, a },
                });
            }
            Rvalue::Binary(op, a, b) => self.binary(d, *op, a, b)?,
            Rvalue::Tuple(items) | Rvalue::Struct(_, items) => {
                let base = self.put_args(0, items.iter())?;
                self.emit(Op::MakeRecord {
                    dst: d,
                    base,
                    n: items.len() as u16,
                });
            }
            Rvalue::Variant(_, tag, items) => {
                let base = self.put_args(0, items.iter())?;
                let tag =
                    u16::try_from(*tag).map_err(|_| CompileError("too many variants".into()))?;
                self.emit(Op::MakeVariant {
                    dst: d,
                    tag,
                    base,
                    n: items.len() as u16,
                });
            }
            Rvalue::List(_, items) => {
                let base = self.put_args(0, items.iter())?;
                self.emit(Op::MakeList {
                    dst: d,
                    base,
                    n: items.len() as u16,
                });
            }
            Rvalue::Map(_, entries) => {
                let flat: Vec<&Operand> = entries.iter().flat_map(|(k, v)| [k, v]).collect();
                let base = self.put_args(0, flat)?;
                self.emit(Op::MakeMap {
                    dst: d,
                    base,
                    n: entries.len() as u16,
                });
            }
            Rvalue::Closure(f, caps) => {
                let base = self.put_args(0, caps.iter())?;
                self.emit(Op::MakeClosure {
                    dst: d,
                    func: f.0,
                    base,
                    n: caps.len() as u16,
                });
            }
            Rvalue::Call(f, args) => {
                let base = self.put_args(0, args.iter())?;
                self.emit(Op::Call {
                    dst: d,
                    func: f.0,
                    base,
                });
            }
            Rvalue::CallClosure(c, args) => {
                let f = self.read_reg(c)?;
                let base = self.put_args(0, args.iter())?;
                self.emit(Op::CallClosure {
                    dst: d,
                    f,
                    base,
                    n: args.len() as u16,
                });
            }
            Rvalue::Intrinsic(i, args) => match (i, &args[..]) {
                (Intrinsic::TaskJoin, [t]) => {
                    let task = self.read_reg(t)?;
                    self.emit(Op::Join { dst: d, task });
                }
                (Intrinsic::ListLen, [l]) => {
                    let src = self.read_reg(l)?;
                    self.emit(Op::ListLen { dst: d, src });
                }
                _ => {
                    let arg_tys = args.iter().map(|a| self.op_ty(a)).collect();
                    let base = self.put_args(0, args.iter())?;
                    self.proto.intr_sites.push(IntrSite {
                        intr: *i,
                        base,
                        n: args.len() as u16,
                        arg_tys,
                        ret: dty,
                    });
                    let site = self.proto.intr_sites.len() as u32 - 1;
                    self.emit(Op::Intr { dst: d, site });
                }
            },
            Rvalue::Chain(c) => self.chain(d, dty, c)?,
            Rvalue::Interp(parts) => {
                let ops: Vec<&Operand> = parts
                    .iter()
                    .filter_map(|p| match p {
                        InterpPart::Show(o) => Some(o),
                        InterpPart::Lit(_) => None,
                    })
                    .collect();
                let base = self.put_args(0, ops.iter().copied())? as usize;
                let mut k = 0;
                let mut cparts = Vec::new();
                for p in parts {
                    cparts.push(match p {
                        InterpPart::Lit(s) => CPart::Lit(s.clone()),
                        InterpPart::Show(o) => {
                            k += 1;
                            CPart::Show(reg(base + k - 1)?, self.op_ty(o))
                        }
                    });
                }
                self.proto.interp_sites.push(cparts);
                let site = self.proto.interp_sites.len() as u32 - 1;
                self.emit(Op::Interp { dst: d, site });
            }
            Rvalue::Tag(o) => {
                let src = self.read_reg(o)?;
                self.emit(Op::GetTag { dst: d, src });
            }
            Rvalue::Spawn { scope, body } => {
                let scope = self.read_reg(scope)?;
                let body = self.read_reg(body)?;
                self.emit(Op::Spawn {
                    dst: d,
                    scope,
                    body,
                });
            }
            Rvalue::Dbg(o, text) => {
                let src = self.read_reg(o)?;
                self.proto.dbg_sites.push(DbgSite {
                    text: text.clone(),
                    ty: self.op_ty(o),
                });
                let site = self.proto.dbg_sites.len() as u32 - 1;
                self.emit(Op::Dbg { dst: d, src, site });
            }
        }
        Ok(())
    }

    fn chain(&mut self, d: R, dty: TypeId, c: &Chain) -> Result<(), CompileError> {
        let mut ops: Vec<&Operand> = Vec::new();
        match &c.source {
            ChainSource::List(o) => ops.push(o),
            ChainSource::Range { start, end, .. } => {
                ops.push(start);
                ops.push(end);
            }
        }
        for s in &c.stages {
            match s {
                ChainStage::Map(o)
                | ChainStage::Filter(o)
                | ChainStage::FlatMap(o)
                | ChainStage::Zip(o)
                | ChainStage::Take(o)
                | ChainStage::Skip(o) => ops.push(o),
                ChainStage::Enumerate => {}
            }
        }
        match &c.sink {
            ChainSink::Any(o) | ChainSink::All(o) | ChainSink::Find(o) => ops.push(o),
            ChainSink::Fold { init, f } => {
                ops.push(init);
                ops.push(f);
            }
            _ => {}
        }
        let base = self.put_args(0, ops.iter().copied())? as usize;
        let mut k = base;
        let mut next = || {
            k += 1;
            reg(k - 1)
        };
        let source = match &c.source {
            ChainSource::List(_) => CSource::List(next()?),
            ChainSource::Range { inclusive, .. } => CSource::Range {
                start: next()?,
                end: next()?,
                inclusive: *inclusive,
            },
        };
        let mut stages = Vec::new();
        for s in &c.stages {
            stages.push(match s {
                ChainStage::Map(_) => CStage::Map(next()?),
                ChainStage::Filter(_) => CStage::Filter(next()?),
                ChainStage::FlatMap(_) => CStage::FlatMap(next()?),
                ChainStage::Zip(_) => CStage::Zip(next()?),
                ChainStage::Take(_) => CStage::Take(next()?),
                ChainStage::Skip(_) => CStage::Skip(next()?),
                ChainStage::Enumerate => CStage::Enumerate,
            });
        }
        let sink = match &c.sink {
            ChainSink::ToList => CSink::ToList,
            ChainSink::Any(_) => CSink::Any(next()?),
            ChainSink::All(_) => CSink::All(next()?),
            ChainSink::Find(_) => CSink::Find(next()?),
            ChainSink::First => CSink::First,
            ChainSink::Fold { .. } => CSink::Fold {
                init: next()?,
                f: next()?,
            },
            ChainSink::Sum => {
                if dty == TypeId::FLOAT {
                    CSink::SumFloat
                } else {
                    CSink::SumInt
                }
            }
            ChainSink::Len => CSink::Len,
        };
        self.proto.chain_sites.push(ChainSite {
            source,
            stages,
            sink,
        });
        let site = self.proto.chain_sites.len() as u32 - 1;
        self.emit(Op::Chain { dst: d, site });
        let _ = self.nlocals;
        Ok(())
    }
}

fn int_cmp(op: BinOp) -> Option<Cmp> {
    Some(match op {
        BinOp::LtInt => Cmp::Lt,
        BinOp::LeInt => Cmp::Le,
        BinOp::GtInt => Cmp::Gt,
        BinOp::GeInt => Cmp::Ge,
        BinOp::EqInt => Cmp::Eq,
        BinOp::NeInt => Cmp::Ne,
        _ => return None,
    })
}

/// `a op b` == `b swap(op) a`.
fn swap(c: Cmp) -> Cmp {
    match c {
        Cmp::Lt => Cmp::Gt,
        Cmp::Le => Cmp::Ge,
        Cmp::Gt => Cmp::Lt,
        Cmp::Ge => Cmp::Le,
        Cmp::Eq => Cmp::Eq,
        Cmp::Ne => Cmp::Ne,
    }
}
