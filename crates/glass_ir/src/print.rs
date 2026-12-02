//! A textual form of the IR for debugging and snapshot tests.
//!
//! ```text
//! fn fib(%0 n: Int) -> Int {
//!   %1: Bool
//!   %2: Int
//! bb0:
//!   %1 = lt_int %0, 2
//!   branch %1, bb1, bb2
//! bb1:
//!   return %0
//! ...
//! }
//! ```

use crate::ir::*;
use crate::types::{Type, TypeId, TypeTable};
use std::fmt::Write as _;

/// Printing options.
#[derive(Clone, Copy, Debug, Default)]
pub struct PrintOptions {
    /// Append `@line:col` to instructions whose function has a source file.
    pub spans: bool,
}

/// Prints a whole module: struct and enum definitions, then every function, then tests.
pub fn print_module(m: &Module) -> String {
    print_module_with(m, PrintOptions::default())
}

pub fn print_module_with(m: &Module, opts: PrintOptions) -> String {
    let mut out = String::new();
    let t = &m.types;
    for (i, s) in t.structs.iter().enumerate() {
        if s.builtin.is_some() {
            continue;
        }
        let ty = t.lookup(&Type::Struct(crate::types::StructId(i as u32))).expect("struct is interned");
        let _ = write!(out, "struct {} {{", t.display(ty));
        for (k, f) in s.fields.iter().enumerate() {
            out.push_str(if k == 0 { " " } else { ", " });
            write_field(&mut out, t, f);
        }
        out.push_str(if s.fields.is_empty() { "}" } else { " }" });
        for inv in &s.invariants {
            let _ = write!(out, " requires {} (f{})", inv.clause, inv.func.0);
        }
        out.push('\n');
    }
    for (i, e) in t.enums.iter().enumerate() {
        if e.builtin.is_some() {
            continue;
        }
        let ty = t.lookup(&Type::Enum(crate::types::EnumId(i as u32))).expect("enum is interned");
        let _ = write!(out, "enum {} {{", t.display(ty));
        for (k, v) in e.variants.iter().enumerate() {
            out.push_str(if k == 0 { " " } else { ", " });
            out.push_str(&v.name);
            if !v.fields.is_empty() {
                out.push('(');
                for (j, f) in v.fields.iter().enumerate() {
                    if j > 0 {
                        out.push_str(", ");
                    }
                    write_field(&mut out, t, f);
                }
                out.push(')');
            }
            if let Some(w) = &v.wire {
                let _ = write!(out, " as {w:?}");
            }
        }
        out.push_str(if e.variants.is_empty() { "}\n" } else { " }\n" });
    }
    for (i, f) in m.functions.iter().enumerate() {
        if !out.is_empty() {
            out.push('\n');
        }
        print_function_into(&mut out, m, FuncId(i as u32), f, opts);
    }
    for test in &m.tests {
        let _ = write!(out, "\ntest {:?} = f{}", test.name, test.func.0);
        for (k, inp) in test.inputs.iter().enumerate() {
            out.push_str(if k == 0 { " for " } else { ", " });
            let _ = write!(out, "{}: {}", inp.name, t.display(inp.ty));
            match &inp.range {
                Some(PropRange::Int { lo, hi, inclusive }) => {
                    let _ = write!(out, " in {lo}{}{hi}", if *inclusive { "..=" } else { ".." });
                }
                Some(PropRange::Float { lo, hi, inclusive }) => {
                    let _ = write!(out, " in {lo:?}{}{hi:?}", if *inclusive { "..=" } else { ".." });
                }
                None => {}
            }
        }
        if let Some(r) = test.requires {
            let _ = write!(out, " requires f{}", r.0);
        }
        out.push('\n');
    }
    if let Some(main) = m.main {
        let _ = writeln!(out, "\nmain = f{}", main.0);
    }
    out
}

fn write_field(out: &mut String, t: &TypeTable, f: &crate::types::FieldDef) {
    let _ = write!(out, "{}: {}", f.name, t.display(f.ty));
    if let Some(w) = &f.wire {
        let _ = write!(out, " as {w:?}");
    }
    if let Some(d) = &f.default {
        out.push_str(" = ");
        write_const(out, d);
    }
}

/// Prints one function.
pub fn print_function(m: &Module, f: FuncId) -> String {
    let mut out = String::new();
    print_function_into(&mut out, m, f, m.func(f), PrintOptions::default());
    out
}

fn print_function_into(out: &mut String, m: &Module, id: FuncId, f: &Function, opts: PrintOptions) {
    let t = &m.types;
    let p = Printer { m, f };
    let _ = write!(out, "fn f{} {}(", id.0, f.name);
    for i in 0..f.nparams as usize {
        if i > 0 {
            out.push_str(", ");
        }
        if i == 0 && f.var_self {
            out.push_str("var ");
        }
        p.local_decl(out, i);
    }
    if f.ncaptures > 0 {
        out.push_str(" | captures ");
        for i in f.nparams as usize..(f.nparams + f.ncaptures) as usize {
            if i > f.nparams as usize {
                out.push_str(", ");
            }
            p.local_decl(out, i);
        }
    }
    let _ = write!(out, ") -> {}", t.display(f.ret));
    if !f.defined {
        out.push_str(" (declared)\n");
        return;
    }
    out.push_str(" {\n");
    for i in (f.nparams + f.ncaptures) as usize..f.locals.len() {
        out.push_str("  ");
        p.local_decl(out, i);
        out.push('\n');
    }
    for (bi, b) in f.blocks.iter().enumerate() {
        let _ = writeln!(out, "bb{bi}:");
        for inst in &b.insts {
            out.push_str("  ");
            p.inst(out, &inst.kind);
            if opts.spans {
                p.span(out, inst.span);
            }
            out.push('\n');
        }
        out.push_str("  ");
        p.term(out, &b.term);
        if opts.spans {
            p.span(out, b.term_span);
        }
        out.push('\n');
    }
    out.push_str("}\n");
}

/// Writes a constant as a Glass literal.
pub fn write_const(out: &mut String, c: &Const) {
    match c {
        Const::Unit => out.push_str("()"),
        Const::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        Const::Int(i) => {
            let _ = write!(out, "{i}");
        }
        Const::Float(x) => {
            if x.is_finite() && x.fract() == 0.0 && x.abs() < 1e16 {
                let _ = write!(out, "{x:.1}");
            } else {
                let _ = write!(out, "{x:?}");
            }
        }
        Const::Char(ch) => {
            let _ = write!(out, "{ch:?}");
        }
        Const::Str(s) => {
            let _ = write!(out, "{s:?}");
        }
        Const::EmptyList => out.push_str("[]"),
        Const::EmptyMap => out.push_str("[:]"),
        Const::EmptySet => out.push_str("Set.new()"),
        Const::None => out.push_str("None"),
    }
}

struct Printer<'a> {
    m: &'a Module,
    f: &'a Function,
}

impl Printer<'_> {
    fn t(&self) -> &TypeTable {
        &self.m.types
    }

    fn local_decl(&self, out: &mut String, i: usize) {
        let l = &self.f.locals[i];
        match &l.name {
            Some(n) => {
                let _ = write!(out, "%{i} {n}: {}", self.t().display(l.ty));
            }
            None => {
                let _ = write!(out, "%{i}: {}", self.t().display(l.ty));
            }
        }
    }

    fn span(&self, out: &mut String, span: glass_diag::Span) {
        if let Some(file) = self.f.file {
            let pos = self.m.file(file).position(span.start);
            let _ = write!(out, "  @{}:{}", pos.line, pos.col);
        }
    }

    fn op(&self, out: &mut String, op: &Operand) {
        match op {
            Operand::Copy(l) => {
                let _ = write!(out, "%{}", l.0);
            }
            Operand::Move(l) => {
                let _ = write!(out, "move %{}", l.0);
            }
            Operand::Const(c) => write_const(out, c),
        }
    }

    fn ops(&self, out: &mut String, ops: &[Operand]) {
        for (i, o) in ops.iter().enumerate() {
            if i > 0 {
                out.push_str(", ");
            }
            self.op(out, o);
        }
    }

    fn place(&self, out: &mut String, p: &Place) {
        let _ = write!(out, "%{}", p.base.0);
        for (k, proj) in p.proj.iter().enumerate() {
            let prefix = Place { base: p.base, proj: p.proj[..k].to_vec() };
            let ty = crate::builder::place_type(self.t(), self.f, &prefix).ok();
            match proj {
                Proj::Field(i) => {
                    let name = ty.and_then(|t| match self.t().get(t) {
                        Type::Struct(_) => self.t().struct_def(t).fields.get(*i as usize).map(|f| f.name.clone()),
                        _ => None,
                    });
                    match name {
                        Some(n) => {
                            let _ = write!(out, ".{n}");
                        }
                        None => {
                            let _ = write!(out, ".{i}");
                        }
                    }
                }
                Proj::VariantField { variant, field } => {
                    let names = ty.and_then(|t| match self.t().get(t) {
                        Type::Enum(_) => {
                            let d = self.t().enum_def(t);
                            d.variants.get(*variant as usize).and_then(|v| {
                                v.fields.get(*field as usize).map(|f| (v.name.clone(), f.name.clone()))
                            })
                        }
                        _ => None,
                    });
                    match names {
                        Some((v, fname)) => {
                            let _ = write!(out, ".({v}).{fname}");
                        }
                        None => {
                            let _ = write!(out, ".({variant}).{field}");
                        }
                    }
                }
                Proj::Index(o) => {
                    out.push('[');
                    self.op(out, o);
                    out.push(']');
                }
                Proj::Key(o) => {
                    out.push_str("[key ");
                    self.op(out, o);
                    out.push(']');
                }
            }
        }
    }

    fn rvalue(&self, out: &mut String, rv: &Rvalue) {
        let t = self.t();
        match rv {
            Rvalue::Use(o) => self.op(out, o),
            Rvalue::Read(p) => {
                out.push_str("read ");
                self.place(out, p);
            }
            Rvalue::Unary(op, a) => {
                let _ = write!(out, "{} ", op.name());
                self.op(out, a);
            }
            Rvalue::Binary(op, a, b) => {
                let _ = write!(out, "{} ", op.name());
                self.op(out, a);
                out.push_str(", ");
                self.op(out, b);
            }
            Rvalue::Tuple(items) => {
                out.push_str("tuple(");
                self.ops(out, items);
                out.push(')');
            }
            Rvalue::Struct(ty, fields) => {
                let _ = write!(out, "struct {} {{ ", t.display(*ty));
                let def = t.struct_id(*ty).map(|_| t.struct_def(*ty));
                for (i, f) in fields.iter().enumerate() {
                    if i > 0 {
                        out.push_str(", ");
                    }
                    if let Some(name) = def.and_then(|d| d.fields.get(i)).map(|f| &f.name) {
                        let _ = write!(out, "{name}: ");
                    }
                    self.op(out, f);
                }
                out.push_str(" }");
            }
            Rvalue::Variant(ty, v, fields) => {
                let vname = t
                    .enum_id(*ty)
                    .and_then(|_| t.enum_def(*ty).variants.get(*v as usize).map(|v| v.name.clone()))
                    .unwrap_or_else(|| format!("#{v}"));
                let _ = write!(out, "variant {}.{}", t.display(*ty), vname);
                if !fields.is_empty() {
                    out.push('(');
                    self.ops(out, fields);
                    out.push(')');
                }
            }
            Rvalue::List(ty, items) => {
                let _ = write!(out, "list {} [", t.display(*ty));
                self.ops(out, items);
                out.push(']');
            }
            Rvalue::Map(ty, entries) => {
                let _ = write!(out, "map {} [", t.display(*ty));
                if entries.is_empty() {
                    out.push(':');
                }
                for (i, (k, v)) in entries.iter().enumerate() {
                    if i > 0 {
                        out.push_str(", ");
                    }
                    self.op(out, k);
                    out.push_str(": ");
                    self.op(out, v);
                }
                out.push(']');
            }
            Rvalue::Closure(f, caps) => {
                let _ = write!(out, "closure f{}<{}>(", f.0, self.m.func(*f).name);
                self.ops(out, caps);
                out.push(')');
            }
            Rvalue::Call(f, args) => {
                let _ = write!(out, "call f{}<{}>(", f.0, self.m.func(*f).name);
                self.ops(out, args);
                out.push(')');
            }
            Rvalue::CallClosure(c, args) => {
                out.push_str("call_closure ");
                self.op(out, c);
                out.push('(');
                self.ops(out, args);
                out.push(')');
            }
            Rvalue::Intrinsic(i, args) => {
                let _ = write!(out, "intrinsic {}(", i.name());
                self.ops(out, args);
                out.push(')');
            }
            Rvalue::Chain(c) => {
                out.push_str("chain ");
                match &c.source {
                    ChainSource::List(o) => self.op(out, o),
                    ChainSource::Range { start, end, inclusive } => {
                        out.push('(');
                        self.op(out, start);
                        out.push_str(if *inclusive { "..=" } else { ".." });
                        self.op(out, end);
                        out.push(')');
                    }
                }
                for s in &c.stages {
                    match s {
                        ChainStage::Map(f) => self.call_part(out, ".map", Some(f)),
                        ChainStage::Filter(f) => self.call_part(out, ".filter", Some(f)),
                        ChainStage::FlatMap(f) => self.call_part(out, ".flat_map", Some(f)),
                        ChainStage::Enumerate => self.call_part(out, ".enumerate", None),
                        ChainStage::Zip(o) => self.call_part(out, ".zip", Some(o)),
                        ChainStage::Take(o) => self.call_part(out, ".take", Some(o)),
                        ChainStage::Skip(o) => self.call_part(out, ".skip", Some(o)),
                    }
                }
                match &c.sink {
                    ChainSink::ToList => out.push_str(" => list"),
                    ChainSink::Any(f) => self.call_part(out, " => any", Some(f)),
                    ChainSink::All(f) => self.call_part(out, " => all", Some(f)),
                    ChainSink::Find(f) => self.call_part(out, " => find", Some(f)),
                    ChainSink::First => out.push_str(" => first"),
                    ChainSink::Fold { init, f } => {
                        out.push_str(" => fold(");
                        self.op(out, init);
                        out.push_str(", ");
                        self.op(out, f);
                        out.push(')');
                    }
                    ChainSink::Sum => out.push_str(" => sum"),
                    ChainSink::Len => out.push_str(" => len"),
                }
            }
            Rvalue::Interp(parts) => {
                out.push_str("interp \"");
                for p in parts {
                    match p {
                        InterpPart::Lit(s) => {
                            let q = format!("{s:?}");
                            out.push_str(&q[1..q.len() - 1]);
                        }
                        InterpPart::Show(o) => {
                            out.push_str("${");
                            self.op(out, o);
                            out.push('}');
                        }
                    }
                }
                out.push('"');
            }
            Rvalue::Tag(o) => {
                out.push_str("tag ");
                self.op(out, o);
            }
            Rvalue::Spawn { scope, body } => {
                out.push_str("spawn ");
                self.op(out, scope);
                out.push_str(", ");
                self.op(out, body);
            }
            Rvalue::Dbg(o, text) => {
                out.push_str("dbg ");
                self.op(out, o);
                let _ = write!(out, ", {text:?}");
            }
        }
    }

    fn call_part(&self, out: &mut String, name: &str, arg: Option<&Operand>) {
        out.push_str(name);
        out.push('(');
        if let Some(a) = arg {
            self.op(out, a);
        }
        out.push(')');
    }

    fn inst(&self, out: &mut String, k: &InstKind) {
        match k {
            InstKind::Assign(l, rv) => {
                let _ = write!(out, "%{} = ", l.0);
                self.rvalue(out, rv);
            }
            InstKind::Eval(rv) => {
                out.push_str("eval ");
                self.rvalue(out, rv);
            }
            InstKind::Store(p, v) => {
                out.push_str("store ");
                self.place(out, p);
                out.push_str(" = ");
                self.op(out, v);
            }
            InstKind::Modify(p, op, v) => {
                out.push_str("modify ");
                self.place(out, p);
                let _ = write!(out, " {}= ", op.name());
                self.op(out, v);
            }
            InstKind::CallMut { place, callee, args, dst } => {
                if let Some(d) = dst {
                    let _ = write!(out, "%{} = ", d.0);
                }
                out.push_str("call_mut ");
                self.place(out, place);
                match callee {
                    MutCallee::Func(f) => {
                        let _ = write!(out, " f{}<{}>(", f.0, self.m.func(*f).name);
                    }
                    MutCallee::Intrinsic(i) => {
                        let _ = write!(out, " {}(", i.name());
                    }
                }
                self.ops(out, args);
                out.push(')');
            }
            InstKind::Check(c, kind) => {
                out.push_str("check ");
                self.op(out, c);
                match kind {
                    CheckKind::Requires { clause } => {
                        let _ = write!(out, ", requires {clause:?}");
                    }
                    CheckKind::Ensures { clause } => {
                        let _ = write!(out, ", ensures {clause:?}");
                    }
                    CheckKind::Invariant { type_name, clause } => {
                        let _ = write!(out, ", invariant {type_name} {clause:?}");
                    }
                    CheckKind::Assert(info) => {
                        let _ = write!(out, ", assert {:?}", info.text);
                        for p in &info.parts {
                            let _ = write!(out, " [{:?} = %{}]", p.text, p.value.0);
                        }
                    }
                }
            }
            InstKind::CheckInvariant(p) => {
                out.push_str("check_invariant ");
                self.place(out, p);
            }
            InstKind::ScopeEnter(l) => {
                let _ = write!(out, "%{} = scope_enter", l.0);
            }
            InstKind::ScopeExit { scope, cancel } => {
                let _ = write!(out, "scope_exit %{}{}", scope.0, if *cancel { " cancel" } else { "" });
            }
            InstKind::Dup(l) => {
                let _ = write!(out, "dup %{}", l.0);
            }
            InstKind::Drop(l) => {
                let _ = write!(out, "drop %{}", l.0);
            }
            InstKind::Nop => out.push_str("nop"),
        }
    }

    fn term(&self, out: &mut String, t: &Terminator) {
        match t {
            Terminator::Goto(b) => {
                let _ = write!(out, "goto bb{}", b.0);
            }
            Terminator::Branch { cond, then_bb, else_bb } => {
                out.push_str("branch ");
                self.op(out, cond);
                let _ = write!(out, ", bb{}, bb{}", then_bb.0, else_bb.0);
            }
            Terminator::Switch { value, cases, default } => {
                out.push_str("switch ");
                self.op(out, value);
                let ty = match value {
                    Operand::Copy(l) | Operand::Move(l) => Some(self.f.locals[l.index()].ty),
                    _ => None,
                };
                out.push_str(" [");
                for (i, (tag, bb)) in cases.iter().enumerate() {
                    if i > 0 {
                        out.push_str(", ");
                    }
                    let name = ty
                        .filter(|t| self.t().enum_id(*t).is_some())
                        .and_then(|t| self.t().enum_def(t).variants.get(*tag as usize).map(|v| v.name.clone()));
                    match name {
                        Some(n) => {
                            let _ = write!(out, "{n} => bb{}", bb.0);
                        }
                        None => {
                            let _ = write!(out, "#{tag} => bb{}", bb.0);
                        }
                    }
                }
                if let Some(d) = default {
                    let _ = write!(out, ", _ => bb{}", d.0);
                }
                out.push(']');
            }
            Terminator::SwitchInt { value, cases, default } => {
                out.push_str("switch_int ");
                self.op(out, value);
                out.push_str(" [");
                for (v, bb) in cases {
                    let _ = write!(out, "{v} => bb{}, ", bb.0);
                }
                let _ = write!(out, "_ => bb{}]", default.0);
            }
            Terminator::Return(o) => {
                out.push_str("return ");
                self.op(out, o);
            }
            Terminator::Panic(kind, msg) => {
                out.push_str(match kind {
                    PanicKind::Explicit => "panic ",
                    PanicKind::Todo => "todo ",
                });
                self.op(out, msg);
            }
            Terminator::Unreachable => out.push_str("unreachable"),
            Terminator::Missing => out.push_str("<missing terminator>"),
        }
    }
}

impl std::fmt::Display for Module {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&print_module(self))
    }
}

/// `t.display(ty)` for callers that only have the module.
pub fn type_name(m: &Module, ty: TypeId) -> String {
    m.types.display(ty)
}
