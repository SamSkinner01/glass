//! The IR verifier: a type checker for IR modules.
//!
//! It checks that every block is terminated and every jump target exists, that locals are in
//! range, that operands, places, aggregates, calls, intrinsics, chains and terminators are
//! well typed, and that `var self` calls go to `var self` functions. Run it after lowering
//! (and in tests); the VM assumes verified IR.

use crate::builder::place_type;
use crate::intrinsic::Intrinsic;
use crate::ir::*;
use crate::types::{Type, TypeId, TypeTable};
use std::fmt;

#[derive(Clone, Debug, PartialEq)]
pub struct VerifyError {
    pub func: Option<FuncId>,
    pub func_name: String,
    pub block: Option<BlockId>,
    pub message: String,
}

impl fmt::Display for VerifyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match (self.func, self.block) {
            (Some(id), Some(b)) => write!(f, "f{} {} bb{}: {}", id.0, self.func_name, b.0, self.message),
            (Some(id), None) => write!(f, "f{} {}: {}", id.0, self.func_name, self.message),
            _ => f.write_str(&self.message),
        }
    }
}

/// Verifies `m`, returning every problem found.
pub fn verify(m: &Module) -> Result<(), Vec<VerifyError>> {
    let mut types = m.types.clone();
    let mut errors = Vec::new();
    for (i, f) in m.functions.iter().enumerate() {
        let id = FuncId(i as u32);
        if !f.defined {
            // Declared but never built: an error only if something can reach it; the
            // lowering builds everything it declares, so report it.
            errors.push(VerifyError {
                func: Some(id),
                func_name: f.name.clone(),
                block: None,
                message: "declared but never built".into(),
            });
            continue;
        }
        let mut v = FnVerifier { m, types: &mut types, f, id, errors: &mut errors, block: None };
        v.run();
    }
    for t in &m.tests {
        let func = m.functions.get(t.func.index());
        match func {
            None => errors.push(global(format!("test {:?} refers to a missing function", t.name))),
            Some(f) => {
                let params: Vec<TypeId> = f.param_types().collect();
                let inputs: Vec<TypeId> = t.inputs.iter().map(|i| i.ty).collect();
                if params != inputs {
                    errors.push(global(format!("test {:?}: the function's parameters don't match the inputs", t.name)));
                }
                if let Some(r) = t.requires {
                    match m.functions.get(r.index()) {
                        Some(rf) if rf.param_types().collect::<Vec<_>>() == inputs && rf.ret == TypeId::BOOL => {}
                        _ => errors.push(global(format!(
                            "test {:?}: `requires` must be a fn(inputs) -> Bool",
                            t.name
                        ))),
                    }
                }
            }
        }
    }
    for (si, s) in m.types.structs.iter().enumerate() {
        for inv in &s.invariants {
            let ok = m.functions.get(inv.func.index()).is_some_and(|f| {
                f.nparams == 1
                    && f.ret == TypeId::BOOL
                    && matches!(m.types.get(f.locals[0].ty), Type::Struct(id) if id.0 as usize == si)
            });
            if !ok {
                errors.push(global(format!("invariant `{}` of {} must be a fn({}) -> Bool", inv.clause, s.name, s.name)));
            }
        }
    }
    if let Some(main) = m.main {
        if main.index() >= m.functions.len() {
            errors.push(global("main refers to a missing function".into()));
        }
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors)
    }
}

fn global(message: String) -> VerifyError {
    VerifyError { func: None, func_name: String::new(), block: None, message }
}

struct FnVerifier<'a> {
    m: &'a Module,
    types: &'a mut TypeTable,
    f: &'a Function,
    id: FuncId,
    errors: &'a mut Vec<VerifyError>,
    block: Option<BlockId>,
}

impl FnVerifier<'_> {
    fn err(&mut self, message: impl Into<String>) {
        self.errors.push(VerifyError {
            func: Some(self.id),
            func_name: self.f.name.clone(),
            block: self.block,
            message: message.into(),
        });
    }

    fn show(&self, t: TypeId) -> String {
        self.types.display(t)
    }

    fn run(&mut self) {
        let f = self.f;
        if f.blocks.is_empty() {
            self.err("no blocks");
            return;
        }
        if f.locals.len() < (f.nparams + f.ncaptures) as usize {
            self.err("fewer locals than parameters and captures");
            return;
        }
        if f.var_self && f.nparams == 0 {
            self.err("a var self method needs a receiver parameter");
        }
        for (bi, b) in f.blocks.iter().enumerate() {
            self.block = Some(BlockId(bi as u32));
            for inst in &b.insts {
                self.inst(&inst.kind);
            }
            self.term(&b.term);
        }
    }

    fn local_ty(&mut self, l: Local) -> Option<TypeId> {
        match self.f.locals.get(l.index()) {
            Some(d) => Some(d.ty),
            None => {
                self.err(format!("local %{} doesn't exist", l.0));
                None
            }
        }
    }

    /// The type of an operand; `None` for context-typed constants or bad locals.
    fn op_ty(&mut self, op: &Operand) -> Option<TypeId> {
        match op {
            Operand::Copy(l) | Operand::Move(l) => self.local_ty(*l),
            Operand::Const(c) => c.prim_type(),
        }
    }

    /// Whether `op` can be used where `expected` is wanted.
    fn op_fits(&mut self, op: &Operand, expected: TypeId) -> bool {
        match op {
            Operand::Const(Const::EmptyList) => matches!(self.types.get(expected), Type::List(_)),
            Operand::Const(Const::EmptyMap) => matches!(self.types.get(expected), Type::Map(..)),
            Operand::Const(Const::EmptySet) => matches!(self.types.get(expected), Type::Set(_)),
            Operand::Const(Const::None) => self.types.is_option(expected),
            _ => self.op_ty(op) == Some(expected),
        }
    }

    fn expect_op(&mut self, op: &Operand, expected: TypeId, what: &str) {
        if !self.op_fits(op, expected) {
            let found = self.op_ty(op).map(|t| self.show(t)).unwrap_or_else(|| format!("{op:?}"));
            let want = self.show(expected);
            self.err(format!("{what}: expected {want}, found {found}"));
        }
    }

    fn place_ty(&mut self, p: &Place) -> Option<TypeId> {
        for proj in &p.proj {
            match proj {
                Proj::Index(o) => self.expect_op(o, TypeId::INT, "list index"),
                Proj::Key(o) => {
                    // checked against the map key type below
                    let _ = self.op_ty(o);
                }
                _ => {}
            }
        }
        let mut prefix = Place::local(p.base);
        for proj in &p.proj {
            if let Proj::Key(k) = proj {
                if let Ok(mt) = place_type(self.types, self.f, &prefix) {
                    if let Some((kt, _)) = self.types.map_parts(mt) {
                        self.expect_op(k, kt, "map key");
                    }
                }
            }
            prefix.proj.push(proj.clone());
        }
        match place_type(self.types, self.f, p) {
            Ok(t) => Some(t),
            Err(e) => {
                self.err(e);
                None
            }
        }
    }

    fn inst(&mut self, k: &InstKind) {
        match k {
            InstKind::Assign(dst, rv) => {
                let Some(dt) = self.local_ty(*dst) else { return };
                if let Some(t) = self.rvalue(rv, Some(dt)) {
                    if t != dt {
                        let (a, b) = (self.show(dt), self.show(t));
                        self.err(format!("%{} has type {a} but is assigned a {b}", dst.0));
                    }
                }
            }
            InstKind::Eval(rv) => {
                let _ = self.rvalue(rv, None);
            }
            InstKind::Store(p, v) => {
                if let Some(t) = self.place_ty(p) {
                    self.expect_op(v, t, "store");
                }
            }
            InstKind::Modify(p, op, v) => {
                if let Some(t) = self.place_ty(p) {
                    if op.is_comparison() {
                        self.err("modify with a comparison operator");
                    }
                    let want = op.operand_type().unwrap_or(t);
                    if want != t {
                        let s = self.show(t);
                        self.err(format!("{} on a place of type {s}", op.name()));
                    }
                    if *op == BinOp::ConcatList && !matches!(self.types.get(t), Type::List(_)) {
                        self.err("concat_list on a non-list place");
                    }
                    self.expect_op(v, t, "modify operand");
                }
            }
            InstKind::CallMut { place, callee, args, dst } => {
                let Some(pt) = self.place_ty(place) else { return };
                let ret = match callee {
                    MutCallee::Func(fid) => {
                        let Some(cf) = self.m.functions.get(fid.index()) else {
                            self.err(format!("call_mut to missing f{}", fid.0));
                            return;
                        };
                        if !cf.var_self {
                            self.err(format!("call_mut to {}, which isn't a var self method", cf.name));
                        }
                        let params: Vec<TypeId> = cf.param_types().collect();
                        if params.first() != Some(&pt) {
                            self.err(format!("call_mut: the place doesn't have {}'s receiver type", cf.name));
                        }
                        if params.len() != args.len() + 1 {
                            self.err(format!("call_mut {}: {} arguments, expected {}", cf.name, args.len(), params.len() - 1));
                        } else {
                            for (a, p) in args.iter().zip(&params[1..]) {
                                self.expect_op(a, *p, "argument");
                            }
                        }
                        Some(cf.ret)
                    }
                    MutCallee::Intrinsic(i) => {
                        if !i.is_mutating() {
                            self.err(format!("{} isn't a mutating intrinsic", i.name()));
                        }
                        let mut tys = vec![pt];
                        for a in args {
                            match self.op_ty(a) {
                                Some(t) => tys.push(t),
                                None => {
                                    self.err(format!("{}: context-typed constant operand", i.name()));
                                    return;
                                }
                            }
                        }
                        match i.signature(self.types, &tys) {
                            Ok(r) => r,
                            Err(e) => {
                                self.err(e);
                                None
                            }
                        }
                    }
                };
                if let (Some(d), Some(r)) = (dst, ret) {
                    if let Some(dt) = self.local_ty(*d) {
                        if dt != r {
                            let (a, b) = (self.show(dt), self.show(r));
                            self.err(format!("call_mut result %{} has type {a}, the method returns {b}", d.0));
                        }
                    }
                }
            }
            InstKind::Check(c, kind) => {
                self.expect_op(c, TypeId::BOOL, "check condition");
                if let CheckKind::Assert(info) = kind {
                    for p in &info.parts {
                        let _ = self.local_ty(p.value);
                    }
                    if let Some((a, b)) = info.eq_sides {
                        if a >= info.parts.len() || b >= info.parts.len() {
                            self.err("assert eq_sides out of range");
                        }
                    }
                }
            }
            InstKind::CheckInvariant(p) => {
                if let Some(t) = self.place_ty(p) {
                    if self.types.struct_id(t).is_none() {
                        let s = self.show(t);
                        self.err(format!("check_invariant on {s}, not a struct"));
                    }
                }
            }
            InstKind::ScopeEnter(l) | InstKind::ScopeExit { scope: l, .. } => {
                if let Some(t) = self.local_ty(*l) {
                    if t != TypeId::SCOPE {
                        self.err("scope handle must have type Scope");
                    }
                }
            }
            InstKind::Dup(l) | InstKind::Drop(l) => {
                let _ = self.local_ty(*l);
            }
            InstKind::Nop => {}
        }
    }

    fn fields(&mut self, ops: &[Operand], tys: &[TypeId], what: &str) {
        if ops.len() != tys.len() {
            self.err(format!("{what}: {} values for {} fields", ops.len(), tys.len()));
            return;
        }
        for (o, t) in ops.iter().zip(tys) {
            self.expect_op(o, *t, what);
        }
    }

    /// The type of `rv`, or `None` when it can't be determined (an error was reported, or
    /// the type comes from `dst`).
    fn rvalue(&mut self, rv: &Rvalue, dst: Option<TypeId>) -> Option<TypeId> {
        match rv {
            Rvalue::Use(o) => match o {
                Operand::Const(Const::EmptyList | Const::EmptyMap | Const::EmptySet | Const::None) => {
                    if let Some(d) = dst {
                        self.expect_op(o, d, "constant");
                    }
                    dst
                }
                _ => self.op_ty(o),
            },
            Rvalue::Read(p) => self.place_ty(p),
            Rvalue::Unary(op, a) => {
                let t = match op {
                    UnOp::NegInt | UnOp::BitNot => TypeId::INT,
                    UnOp::NegFloat => TypeId::FLOAT,
                    UnOp::Not => TypeId::BOOL,
                };
                self.expect_op(a, t, op.name());
                Some(t)
            }
            Rvalue::Binary(op, a, b) => {
                let ta = self.op_ty(a);
                match op.operand_type() {
                    Some(t) => {
                        let shift = matches!(op, BinOp::Shl | BinOp::Shr);
                        self.expect_op(a, t, op.name());
                        self.expect_op(b, if shift { TypeId::INT } else { t }, op.name());
                    }
                    None => {
                        if let Some(ta) = ta {
                            self.expect_op(b, ta, op.name());
                            if *op == BinOp::ConcatList && !matches!(self.types.get(ta), Type::List(_)) {
                                self.err("concat_list on non-lists");
                            }
                        }
                    }
                }
                if op.is_comparison() {
                    Some(TypeId::BOOL)
                } else {
                    op.operand_type().or(ta)
                }
            }
            Rvalue::Tuple(items) => {
                let d = dst?;
                match self.types.get(d).clone() {
                    Type::Tuple(es) => self.fields(items, &es, "tuple"),
                    _ => {
                        let s = self.show(d);
                        self.err(format!("tuple assigned to {s}"));
                    }
                }
                dst
            }
            Rvalue::Struct(ty, fields) => {
                if self.types.struct_id(*ty).is_none() {
                    let s = self.show(*ty);
                    self.err(format!("struct literal of non-struct {s}"));
                    return None;
                }
                let tys: Vec<TypeId> = self.types.struct_def(*ty).fields.iter().map(|f| f.ty).collect();
                self.fields(fields, &tys, "struct literal");
                Some(*ty)
            }
            Rvalue::Variant(ty, v, fields) => {
                if self.types.enum_id(*ty).is_none() {
                    let s = self.show(*ty);
                    self.err(format!("variant of non-enum {s}"));
                    return None;
                }
                let tys: Option<Vec<TypeId>> =
                    self.types.enum_def(*ty).variants.get(*v as usize).map(|v| v.fields.iter().map(|f| f.ty).collect());
                match tys {
                    Some(tys) => self.fields(fields, &tys, "variant"),
                    None => self.err(format!("variant #{v} out of range")),
                }
                Some(*ty)
            }
            Rvalue::List(ty, items) => {
                match self.types.list_elem(*ty) {
                    Some(e) => {
                        for i in items {
                            self.expect_op(i, e, "list item");
                        }
                    }
                    None => self.err("list literal of a non-list type"),
                }
                Some(*ty)
            }
            Rvalue::Map(ty, entries) => {
                match self.types.map_parts(*ty) {
                    Some((k, v)) => {
                        for (a, b) in entries {
                            self.expect_op(a, k, "map key");
                            self.expect_op(b, v, "map value");
                        }
                    }
                    None => self.err("map literal of a non-map type"),
                }
                Some(*ty)
            }
            Rvalue::Closure(fid, caps) => {
                let Some(cf) = self.m.functions.get(fid.index()) else {
                    self.err(format!("closure of missing f{}", fid.0));
                    return None;
                };
                let ctys: Vec<TypeId> = cf.capture_types().collect();
                self.fields(caps, &ctys, "closure captures");
                let params: Vec<TypeId> = cf.param_types().collect();
                Some(self.types.func(params, cf.ret))
            }
            Rvalue::Call(fid, args) => {
                let Some(cf) = self.m.functions.get(fid.index()) else {
                    self.err(format!("call to missing f{}", fid.0));
                    return None;
                };
                if cf.ncaptures > 0 {
                    self.err(format!("direct call to lambda {} (call its closure)", cf.name));
                }
                if cf.var_self {
                    self.err(format!("direct call to var self method {} (use call_mut)", cf.name));
                }
                let params: Vec<TypeId> = cf.param_types().collect();
                let ret = cf.ret;
                self.fields(args, &params, "call arguments");
                Some(ret)
            }
            Rvalue::CallClosure(c, args) => {
                let ct = self.op_ty(c)?;
                let Some((params, ret)) = self.types.fn_parts(ct).map(|(p, r)| (p.to_vec(), r)) else {
                    let s = self.show(ct);
                    self.err(format!("call_closure on {s}"));
                    return None;
                };
                self.fields(args, &params, "closure call arguments");
                Some(ret)
            }
            Rvalue::Intrinsic(i, args) => {
                if i.is_mutating() {
                    self.err(format!("{} mutates its receiver: use call_mut", i.name()));
                }
                let mut tys = Vec::new();
                for a in args {
                    match self.op_ty(a) {
                        Some(t) => tys.push(t),
                        None => {
                            self.err(format!("{}: context-typed constant operand", i.name()));
                            return dst;
                        }
                    }
                }
                match i.signature(self.types, &tys) {
                    Ok(Some(t)) => Some(t),
                    Ok(None) => {
                        self.context_intrinsic(*i, dst);
                        dst
                    }
                    Err(e) => {
                        self.err(e);
                        None
                    }
                }
            }
            Rvalue::Chain(c) => self.chain(c, dst),
            Rvalue::Interp(parts) => {
                for p in parts {
                    if let InterpPart::Show(o) = p {
                        let _ = self.op_ty(o);
                    }
                }
                Some(TypeId::STRING)
            }
            Rvalue::Tag(o) => {
                if let Some(t) = self.op_ty(o) {
                    if self.types.enum_id(t).is_none() {
                        self.err("tag of a non-enum value");
                    }
                }
                Some(TypeId::INT)
            }
            Rvalue::Spawn { scope, body } => {
                self.expect_op(scope, TypeId::SCOPE, "spawn scope");
                let bt = self.op_ty(body)?;
                match self.types.fn_parts(bt).map(|(p, r)| (p.len(), r)) {
                    Some((0, r)) => Some(self.types.task(r)),
                    _ => {
                        self.err("spawn needs a fn() -> T");
                        None
                    }
                }
            }
            Rvalue::Dbg(o, _) => self.op_ty(o),
        }
    }

    fn context_intrinsic(&mut self, i: Intrinsic, dst: Option<TypeId>) {
        let Some(d) = dst else { return };
        let ok = match i {
            Intrinsic::JsonDecode | Intrinsic::CliParse => self.types.is_result(d),
            Intrinsic::CsvDecode => {
                self.types.result_parts(d).is_some_and(|(ok, _)| self.types.list_elem(ok).is_some())
            }
            Intrinsic::SetNew => matches!(self.types.get(d), Type::Set(_)),
            _ => true,
        };
        if !ok {
            let s = self.show(d);
            self.err(format!("{} can't produce a {s}", i.name()));
        }
    }

    fn chain(&mut self, c: &Chain, dst: Option<TypeId>) -> Option<TypeId> {
        let mut elem = match &c.source {
            ChainSource::List(o) => {
                let t = self.op_ty(o)?;
                match self.types.get(t) {
                    Type::List(e) | Type::Set(e) => *e,
                    _ => {
                        let s = self.show(t);
                        self.err(format!("chain source is {s}, not a List or Set"));
                        return None;
                    }
                }
            }
            ChainSource::Range { start, end, .. } => {
                self.expect_op(start, TypeId::INT, "range start");
                self.expect_op(end, TypeId::INT, "range end");
                TypeId::INT
            }
        };
        for s in &c.stages {
            elem = match s {
                ChainStage::Map(f) => self.chain_fn(f, &[elem], None)?,
                ChainStage::Filter(f) => {
                    self.chain_fn(f, &[elem], Some(TypeId::BOOL))?;
                    elem
                }
                ChainStage::FlatMap(f) => {
                    let r = self.chain_fn(f, &[elem], None)?;
                    match self.types.list_elem(r) {
                        Some(e) => e,
                        None => {
                            self.err("flat_map's function must return a List");
                            return None;
                        }
                    }
                }
                ChainStage::Enumerate => self.types.tuple(vec![TypeId::INT, elem]),
                ChainStage::Zip(o) => {
                    let t = self.op_ty(o)?;
                    match self.types.list_elem(t) {
                        Some(u) => self.types.tuple(vec![elem, u]),
                        None => {
                            self.err("zip needs a List");
                            return None;
                        }
                    }
                }
                ChainStage::Take(n) | ChainStage::Skip(n) => {
                    self.expect_op(n, TypeId::INT, "take/skip count");
                    elem
                }
            };
        }
        let result = match &c.sink {
            ChainSink::ToList => self.types.list(elem),
            ChainSink::Any(f) | ChainSink::All(f) => {
                self.chain_fn(f, &[elem], Some(TypeId::BOOL))?;
                TypeId::BOOL
            }
            ChainSink::Find(f) => {
                self.chain_fn(f, &[elem], Some(TypeId::BOOL))?;
                self.types.option(elem)
            }
            ChainSink::First => self.types.option(elem),
            ChainSink::Fold { init, f } => {
                let a = self.op_ty(init).or(dst)?;
                self.chain_fn(f, &[a, elem], Some(a))?;
                a
            }
            ChainSink::Sum => {
                if elem != TypeId::INT && elem != TypeId::FLOAT {
                    self.err("sum needs Int or Float elements");
                }
                elem
            }
            ChainSink::Len => TypeId::INT,
        };
        Some(result)
    }

    fn chain_fn(&mut self, f: &Operand, params: &[TypeId], ret: Option<TypeId>) -> Option<TypeId> {
        let t = self.op_ty(f)?;
        match self.types.fn_parts(t).map(|(p, r)| (p.to_vec(), r)) {
            Some((ps, r)) if ps == params => {
                if let Some(want) = ret {
                    if want != r {
                        let (a, b) = (self.show(want), self.show(r));
                        self.err(format!("chain function returns {b}, expected {a}"));
                    }
                }
                Some(r)
            }
            _ => {
                let s = self.show(t);
                self.err(format!("chain stage function has type {s}"));
                None
            }
        }
    }

    fn target(&mut self, b: BlockId) {
        if b.index() >= self.f.blocks.len() {
            self.err(format!("jump to missing bb{}", b.0));
        }
    }

    fn term(&mut self, t: &Terminator) {
        match t {
            Terminator::Goto(b) => self.target(*b),
            Terminator::Branch { cond, then_bb, else_bb } => {
                self.expect_op(cond, TypeId::BOOL, "branch condition");
                self.target(*then_bb);
                self.target(*else_bb);
            }
            Terminator::Switch { value, cases, default } => {
                let Some(ty) = self.op_ty(value) else { return };
                if self.types.enum_id(ty).is_none() {
                    let s = self.show(ty);
                    self.err(format!("switch on {s}, not an enum (use switch_int)"));
                    return;
                }
                let n = self.types.enum_def(ty).variants.len();
                let mut seen = vec![false; n];
                for (tag, bb) in cases {
                    self.target(*bb);
                    match seen.get_mut(*tag as usize) {
                        Some(s) if !*s => *s = true,
                        Some(_) => self.err(format!("switch lists tag {tag} twice")),
                        None => self.err(format!("switch tag {tag} out of range")),
                    }
                }
                match default {
                    Some(d) => self.target(*d),
                    None => {
                        if seen.iter().any(|s| !s) {
                            self.err("switch doesn't cover every variant and has no default");
                        }
                    }
                }
            }
            Terminator::SwitchInt { value, cases, default } => {
                if let Some(ty) = self.op_ty(value) {
                    if ![TypeId::INT, TypeId::CHAR, TypeId::BOOL].contains(&ty) {
                        let s = self.show(ty);
                        self.err(format!("switch_int on {s}"));
                    }
                }
                for (_, bb) in cases {
                    self.target(*bb);
                }
                self.target(*default);
            }
            Terminator::Return(o) => {
                let r = self.f.ret;
                self.expect_op(o, r, "return value");
            }
            Terminator::Panic(_, msg) => self.expect_op(msg, TypeId::STRING, "panic message"),
            Terminator::Unreachable => {}
            Terminator::Missing => self.err("block has no terminator"),
        }
    }
}
