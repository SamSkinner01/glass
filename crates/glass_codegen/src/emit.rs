//! Glass IR to LLVM IR text: the module, its constants, and function bodies.
//!
//! Every IR local lives in an `alloca` (SROA and mem2reg turn them into registers), so the
//! non-SSA IR maps directly. Reference counting follows the [`ownership`] plan: an operand
//! *consumed* by an instruction is duplicated unless its owner dies there (then the
//! reference moves), and owned locals are released right after their last use or on the
//! control-flow edge that leaves their live range.

use crate::layout::Layouts;
use crate::ownership::{self, BitSet, Class, Conventions, FnPlan, Mode};
use glass_diag::Span;
use glass_ir::*;
use std::collections::HashMap;
use std::fmt::Write as _;

/// Why a program can't be compiled natively: the IR feature and where it's used.
#[derive(Clone, Debug)]
pub struct Unsupported {
    pub feature: String,
    pub file: Option<FileId>,
    pub span: Span,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct CgOptions {
    /// A release build. Contracts are already filtered by the lowering (`ensures` dropped);
    /// dev builds don't inline Glass functions, so panic stack traces are complete.
    pub release: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Helper {
    VDup,
    VDrop,
    PDup,
    PDrop,
    PEq,
    PHash,
    PCmp,
    PCmpTotal,
    PShow,
    TypeInfo,
    /// Makes the box of variant `k` unique: `(ptr payload_slot) -> ptr box`.
    BoxUnique(u32),
    /// Compares two elements by the key function `g` (a projection: see
    /// `Cg::projection_key`): `(ptr a, ptr b) -> i32`.
    SortBy(u32),
}

pub struct Cg<'m> {
    pub m: &'m Module,
    pub lay: Layouts,
    pub conv: Conventions,
    pub plans: Vec<FnPlan>,
    /// Functions taking a hidden call-site argument (they check `requires` clauses, which
    /// blame the caller).
    pub needs_site: Vec<bool>,
    pub names: Vec<String>,
    pub opts: CgOptions,
    /// Whether tasks may run Glass code on several threads at once, so reference counts
    /// check `@glass_rt_mt` and change atomically when it's set (ADR-236). False for a
    /// program that never starts a task (no `scope`, `par_map` or server) and for test
    /// executables (one worker): their counts are plain arithmetic.
    pub mt: bool,
    globals: String,
    fns: String,
    pub body: String,
    pub entry: String,
    /// Edge blocks and other out-of-line code for the current function.
    pub tail: String,
    pub n: u32,
    strs: HashMap<Vec<u8>, String>,
    strobjs: HashMap<String, String>,
    sites: HashMap<(u32, u32, u32), String>,
    pub helpers: HashMap<(Helper, TypeId), String>,
    /// The call site a [`Helper::SortBy`] comparator passes its key function.
    pub sort_sites: HashMap<u32, String>,
    queue: Vec<(Helper, TypeId)>,
    thunks: HashMap<FuncId, String>,
    thunk_queue: Vec<FuncId>,
    pub cur: Option<FuncId>,
    pub cur_file: Option<FileId>,
    pub cur_span: Span,
    /// Locals whose reference moves into the current instruction.
    pub transfer: Vec<u32>,
    /// Set before a `Map.get` that starts `m[k] = m.get(k).unwrap_or(d) ...` (see
    /// [`Cg::fusable_get`]): the store's place, `d`, and where the store is.
    pub fuse_get: Option<(Place, Operand, usize, usize)>,
    /// The slot that fused `get` found, and the store (block, instruction) that writes it.
    pub fused_store: Option<(usize, usize, String)>,
    /// The slot the current `Store` writes, without looking its key up again.
    pub store_into: Option<String>,
    /// "Assigned" flags of `assert` part locals.
    pub part_flags: HashMap<u32, String>,
    pub error: Option<Unsupported>,
    /// The current function's `%site` parameter, if it has one.
    pub has_site_param: bool,
    /// Glass functions emitted so far, for the stack-trace table.
    emitted: Vec<FuncId>,
    /// What the entry function stands for in a stack trace (`main`, or nothing for tests).
    entry_name: String,
    /// Types the runtime converts to and from `glass_vm` values (reflect.rs).
    pub reflect_roots: Vec<TypeId>,
    /// Functions the runtime calls with reflected values.
    pub reflect_calls: std::collections::BTreeSet<FuncId>,
    /// `@"gtys.N"` constants by content.
    pub tys_consts: HashMap<Vec<u32>, String>,
    /// `gclo.T` thunks (calling a function value of type `T` from the runtime).
    pub clo_thunks: HashMap<TypeId, String>,
    /// The configuration baked into the executable (JSON: grants, seed).
    pub config: String,
}

/// LLVM's spelling of a string's bytes: `c"..."`.
pub fn llvm_bytes(b: &[u8]) -> String {
    let mut s = String::with_capacity(b.len() + 3);
    s.push_str("c\"");
    for &c in b {
        if (0x20..0x7f).contains(&c) && c != b'"' && c != b'\\' {
            s.push(c as char);
        } else {
            let _ = write!(s, "\\{c:02X}");
        }
    }
    s.push('"');
    s
}

fn sanitize(name: &str) -> String {
    name.chars().map(|c| if c == '"' || c == '\\' || c.is_control() { '_' } else { c }).collect()
}

pub fn float_lit(f: f64) -> String {
    format!("0x{:016X}", f.to_bits())
}

pub const IMMORTAL: i64 = 1 << 60;

/// Type-based alias analysis: list headers (count, length, capacity) and Glass values
/// (locals, fields, items, map entries) never share memory, so a store to an item doesn't
/// force reloading a list's length or count. Only accesses known to be one or the other
/// are tagged; untagged accesses may alias anything.
pub const TBAA_HDR: &str = ", !tbaa !4";

/// The fields of a heap string's `StrObj` (lengths, data pointer, cursor), and the bytes it
/// points to. Neither is ever a list header or a Glass value.
pub const TBAA_STR_HDR: &str = ", !tbaa !10";
pub const TBAA_STR_BYTES: &str = ", !tbaa !12";

/// The tag for a scalar Glass value in memory (aggregate accesses stay untagged).
pub fn tbaa_val(ty: &str) -> &'static str {
    match ty {
        "i1" | "i8" | "i32" | "i64" | "double" | "ptr" => ", !tbaa !6",
        _ => "",
    }
}

/// Whether `m` can start a task: a `scope` (every `spawn` is inside one), `par_map`, or a
/// server (a task per request or connection).
fn starts_tasks(m: &Module) -> bool {
    let spawns = |r: &Rvalue| matches!(r, Rvalue::Intrinsic(Intrinsic::ListParMap | Intrinsic::ServerServe | Intrinsic::ListenerServe, _));
    m.functions.iter().any(|f| {
        f.blocks.iter().any(|b| {
            b.insts.iter().any(|i| match &i.kind {
                InstKind::ScopeEnter(_) => true,
                InstKind::Assign(_, r) | InstKind::Eval(r) => spawns(r),
                _ => false,
            })
        })
    })
}

impl<'m> Cg<'m> {
    pub fn new(m: &'m Module, opts: CgOptions) -> Cg<'m> {
        let mut lay = Layouts::new(m.types.clone());
        let (conv, plans) = ownership::conventions(m, &mut lay);
        let needs_site = m
            .functions
            .iter()
            .map(|f| {
                f.blocks.iter().any(|b| b.insts.iter().any(|i| matches!(&i.kind, InstKind::Check(_, CheckKind::Requires { .. }))))
            })
            .collect();
        let mut seen: HashMap<String, u32> = HashMap::new();
        let names = m
            .functions
            .iter()
            .map(|f| {
                let base = sanitize(&f.name);
                let k = seen.entry(base.clone()).or_insert(0);
                *k += 1;
                if *k == 1 {
                    format!("@\"glass.{base}\"")
                } else {
                    format!("@\"glass.{base}#{k}\"")
                }
            })
            .collect();
        Cg {
            m,
            lay,
            conv,
            plans,
            needs_site,
            names,
            opts,
            mt: starts_tasks(m),
            globals: String::new(),
            fns: String::new(),
            body: String::new(),
            entry: String::new(),
            tail: String::new(),
            n: 0,
            strs: HashMap::new(),
            strobjs: HashMap::new(),
            sites: HashMap::new(),
            helpers: HashMap::new(),
            sort_sites: HashMap::new(),
            queue: Vec::new(),
            thunks: HashMap::new(),
            thunk_queue: Vec::new(),
            cur: None,
            cur_file: None,
            cur_span: Span::default(),
            transfer: Vec::new(),
            fuse_get: None,
            fused_store: None,
            store_into: None,
            part_flags: HashMap::new(),
            error: None,
            has_site_param: false,
            emitted: Vec::new(),
            entry_name: String::new(),
            reflect_roots: Vec::new(),
            reflect_calls: std::collections::BTreeSet::new(),
            tys_consts: HashMap::new(),
            clo_thunks: HashMap::new(),
            config: String::new(),
        }
    }

    /// Bakes `config` (JSON `{"grants": [...], "seed": N|null}`) into the executable.
    pub fn with_config(mut self, config: String) -> Self {
        self.config = config;
        self
    }

    // ---- errors ----

    pub fn unsupported(&mut self, feature: impl Into<String>) {
        if self.error.is_none() {
            self.error = Some(Unsupported { feature: feature.into(), file: self.cur_file, span: self.cur_span });
        }
    }

    // ---- text building ----

    pub fn fresh(&mut self) -> String {
        self.n += 1;
        format!("%v{}", self.n)
    }

    pub fn label(&mut self) -> String {
        self.n += 1;
        format!("L{}", self.n)
    }

    pub fn emit(&mut self, s: impl AsRef<str>) {
        self.body.push_str("  ");
        self.body.push_str(s.as_ref());
        self.body.push('\n');
    }

    /// Emits `%vN = rhs` and returns `%vN`.
    pub fn val(&mut self, rhs: impl AsRef<str>) -> String {
        let v = self.fresh();
        self.body.push_str("  ");
        self.body.push_str(&v);
        self.body.push_str(" = ");
        self.body.push_str(rhs.as_ref());
        self.body.push('\n');
        v
    }

    pub fn start(&mut self, label: &str) {
        self.body.push_str(label);
        self.body.push_str(":\n");
    }

    /// A stack slot in the entry block.
    pub fn alloca(&mut self, ty: &str) -> String {
        let v = self.fresh();
        let _ = writeln!(self.entry, "  {v} = alloca {ty}");
        v
    }

    /// A stack slot holding `v`.
    pub fn spill(&mut self, ty: &str, v: &str) -> String {
        let p = self.alloca(ty);
        self.emit(format!("store {ty} {v}, ptr {p}"));
        p
    }

    pub fn ty(&mut self, t: TypeId) -> String {
        self.lay.ty(t)
    }

    pub fn managed(&mut self, t: TypeId) -> bool {
        self.lay.managed(t)
    }

    pub fn global(&mut self, s: impl AsRef<str>) {
        self.globals.push_str(s.as_ref());
        self.globals.push('\n');
    }

    /// Starts a nested function body (helpers); returns the saved state.
    pub fn begin_fn(&mut self) -> (String, String, String) {
        (std::mem::take(&mut self.body), std::mem::take(&mut self.entry), std::mem::take(&mut self.tail))
    }

    /// Finishes a function started with [`Cg::begin_fn`]: `header` is the `define` line.
    pub fn end_fn(&mut self, header: &str, saved: (String, String, String)) {
        let body = std::mem::replace(&mut self.body, saved.0);
        let entry = std::mem::replace(&mut self.entry, saved.1);
        let tail = std::mem::replace(&mut self.tail, saved.2);
        let _ = write!(self.fns, "{header} {{\nentry:\n{entry}  br label %start\nstart:\n{body}{tail}}}\n\n");
    }

    // ---- constants ----

    /// A private byte array; returns its name.
    pub fn bytes_global(&mut self, b: &[u8]) -> String {
        if let Some(g) = self.strs.get(b) {
            return g.clone();
        }
        let g = format!("@str.{}", self.strs.len());
        let _ = writeln!(self.globals, "{g} = private unnamed_addr constant [{} x i8] {}", b.len(), llvm_bytes(b));
        self.strs.insert(b.to_vec(), g.clone());
        g
    }

    /// A `String` constant (`{i64, i64}` value text).
    pub fn str_const(&mut self, s: &str) -> String {
        let b = s.as_bytes();
        let ascii = s.is_ascii();
        if b.len() <= 15 {
            let mut buf = [0u8; 16];
            buf[..b.len()].copy_from_slice(b);
            buf[15] = b.len() as u8 | if ascii { 0 } else { 0x40 };
            let w0 = i64::from_le_bytes(buf[..8].try_into().expect("8 bytes"));
            let w1 = i64::from_le_bytes(buf[8..].try_into().expect("8 bytes"));
            return format!("{{i64 {w0}, i64 {w1}}}");
        }
        let obj = match self.strobjs.get(s) {
            Some(o) => o.clone(),
            None => {
                let data = self.bytes_global(b);
                let o = format!("@so.{}", self.strobjs.len());
                let chars = s.chars().count();
                // glass_rt_native's `StrObj`: rc, byte_len, char_len, data, parent, cap,
                // index, cur_char, cur_byte.
                let _ = writeln!(
                    self.globals,
                    "{o} = private global {{i64, i64, i64, ptr, ptr, i64, ptr, i64, i64}} {{i64 {IMMORTAL}, i64 {}, i64 {chars}, ptr {data}, ptr null, i64 0, ptr null, i64 0, i64 0}}",
                    b.len()
                );
                self.strobjs.insert(s.to_string(), o.clone());
                o
            }
        };
        let w1 = ((1u64 << 63) | b.len() as u64) as i64;
        format!("{{i64 ptrtoint (ptr {obj} to i64), i64 {w1}}}")
    }

    /// The `Site` constant for `span` in the current file.
    pub fn site_at(&mut self, file: Option<FileId>, span: Span) -> String {
        let Some(f) = file else { return "null".into() };
        let key = (f.0, span.start, span.end);
        if let Some(s) = self.sites.get(&key) {
            return s.clone();
        }
        let s = format!("@site.{}", self.sites.len());
        let _ = writeln!(self.globals, "{s} = private unnamed_addr constant {{i32, i32, i32}} {{i32 {}, i32 {}, i32 {}}}", f.0, span.start, span.end);
        self.sites.insert(key, s.clone());
        s
    }

    pub fn site(&mut self) -> String {
        self.site_at(self.cur_file, self.cur_span)
    }

    /// A zero/empty value of type `t` (text).
    pub fn zero(&mut self, t: TypeId) -> String {
        match self.lay.types.get(t) {
            Type::List(_) => "@glass_rt_empty_list".into(),
            Type::Unit => "0".into(),
            Type::Bool => "false".into(),
            Type::Int | Type::Char => "0".into(),
            Type::Float => "0.0".into(),
            Type::Map(..) | Type::Set(_) => "null".into(),
            _ => "zeroinitializer".into(),
        }
    }

    pub fn const_val(&mut self, c: &Const, t: TypeId) -> String {
        match c {
            Const::Unit => "0".into(),
            Const::Bool(b) => b.to_string(),
            Const::Int(i) => i.to_string(),
            Const::Float(f) => float_lit(*f),
            Const::Char(c) => (*c as u32).to_string(),
            Const::Str(s) => self.str_const(s),
            Const::EmptyList => "@glass_rt_empty_list".into(),
            Const::EmptyMap | Const::EmptySet => "null".into(),
            Const::None => {
                let _ = self.ty(t);
                "zeroinitializer".into()
            }
        }
    }

    // ---- requests for generated helpers ----

    pub fn helper(&mut self, h: Helper, t: TypeId) -> String {
        if let Some(n) = self.helpers.get(&(h, t)) {
            return n.clone();
        }
        let name = match h {
            Helper::VDup => format!("@\"gh.vdup.{}\"", t.0),
            Helper::VDrop => format!("@\"gh.vdrop.{}\"", t.0),
            Helper::PDup => format!("@\"gh.pdup.{}\"", t.0),
            Helper::PDrop => format!("@\"gh.pdrop.{}\"", t.0),
            Helper::PEq => format!("@\"gh.peq.{}\"", t.0),
            Helper::PHash => format!("@\"gh.phash.{}\"", t.0),
            Helper::PCmp => format!("@\"gh.pcmp.{}\"", t.0),
            Helper::PCmpTotal => format!("@\"gh.pcmpt.{}\"", t.0),
            Helper::PShow => format!("@\"gh.pshow.{}\"", t.0),
            Helper::TypeInfo => format!("@\"ti.{}\"", t.0),
            Helper::BoxUnique(k) => format!("@\"gh.bunique.{}.{k}\"", t.0),
            Helper::SortBy(g) => format!("@\"gh.sortby.{}.{g}\"", t.0),
        };
        self.helpers.insert((h, t), name.clone());
        self.queue.push((h, t));
        name
    }

    pub fn ti(&mut self, t: TypeId) -> String {
        self.helper(Helper::TypeInfo, t)
    }

    pub fn thunk(&mut self, f: FuncId) -> String {
        if let Some(n) = self.thunks.get(&f) {
            return n.clone();
        }
        let n = format!("@\"gthunk.{}\"", f.0);
        self.thunks.insert(f, n.clone());
        self.thunk_queue.push(f);
        n
    }

    // ---- reference counting of values ----

    pub fn dup_val(&mut self, t: TypeId, v: &str) {
        if !self.managed(t) {
            return;
        }
        let ty = self.ty(t);
        match self.lay.types.get(t) {
            Type::String | Type::List(_) | Type::Map(..) | Type::Set(_) | Type::Fn { .. } | Type::Bytes | Type::Handle(_) | Type::Atom(_) => {
                let h = self.helper(Helper::VDup, t);
                self.emit(format!("call void {h}({ty} {v})"));
            }
            _ => {
                let p = self.spill(&ty, v);
                let h = self.helper(Helper::PDup, t);
                self.emit(format!("call void {h}(ptr {p})"));
            }
        }
    }

    pub fn drop_val(&mut self, t: TypeId, v: &str) {
        if !self.managed(t) {
            return;
        }
        let ty = self.ty(t);
        match self.lay.types.get(t) {
            Type::String | Type::List(_) | Type::Map(..) | Type::Set(_) | Type::Fn { .. } | Type::Bytes | Type::Handle(_) | Type::Atom(_) => {
                let h = self.helper(Helper::VDrop, t);
                self.emit(format!("call void {h}({ty} {v})"));
            }
            _ => {
                let p = self.spill(&ty, v);
                let h = self.helper(Helper::PDrop, t);
                self.emit(format!("call void {h}(ptr {p})"));
            }
        }
    }

    /// Releases the value stored at `p`.
    pub fn drop_at(&mut self, t: TypeId, p: &str) {
        if !self.managed(t) {
            return;
        }
        let h = self.helper(Helper::PDrop, t);
        self.emit(format!("call void {h}(ptr {p})"));
    }

    // ---- the module ----

    /// Functions reachable from `entry`.
    fn reachable(&self, roots: &[FuncId]) -> Vec<bool> {
        let m = self.m;
        let mut seen = vec![false; m.functions.len()];
        let mut stack: Vec<FuncId> = roots.to_vec();
        while let Some(f) = stack.pop() {
            if seen[f.index()] {
                continue;
            }
            seen[f.index()] = true;
            let func = m.func(f);
            let mut push = |g: FuncId| stack.push(g);
            for b in &func.blocks {
                for i in &b.insts {
                    match &i.kind {
                        InstKind::Assign(_, rv) | InstKind::Eval(rv) => match rv {
                            Rvalue::Call(g, _) | Rvalue::Closure(g, _) => push(*g),
                            _ => {}
                        },
                        InstKind::CallMut { callee: MutCallee::Func(g), .. } => push(*g),
                        InstKind::CheckInvariant(p) => {
                            let t = place_type(&self.lay.types, func, p);
                            if self.lay.types.struct_id(t).is_some() {
                                for inv in &self.lay.types.struct_def(t).invariants {
                                    push(inv.func);
                                }
                            }
                        }
                        _ => {}
                    }
                }
            }
        }
        seen
    }

    /// Compiles the program (its `main`) to LLVM IR text.
    pub fn program(self) -> Result<String, Unsupported> {
        let Some(main) = self.m.main else {
            return Err(Unsupported { feature: "a program without `main`".into(), file: None, span: Span::default() });
        };
        self.compile(&[main], None)
    }

    /// Compiles a test executable: `exe K SEED` runs test `tests[K]` of the module through
    /// the runtime's test runner (testrun.rs in glass_rt_native).
    pub fn tests_program(mut self, tests: &[usize]) -> Result<String, Unsupported> {
        // A test executable runs its tasks on one worker (the deterministic scheduler).
        self.mt = false;
        let defs: Vec<TestDef> = tests.iter().map(|&i| self.m.tests[i].clone()).collect();
        let mut roots: Vec<FuncId> = Vec::new();
        for t in &defs {
            roots.push(t.func);
            roots.extend(t.requires);
        }
        self.compile(&roots, Some(&defs))
    }

    fn compile(mut self, roots: &[FuncId], tests: Option<&[TestDef]>) -> Result<String, Unsupported> {
        let m = self.m;
        let main = roots.first().copied().unwrap_or(FuncId(0));
        let mut done = vec![false; m.functions.len()];
        let mut roots = roots.to_vec();
        if let Some(t) = tests {
            for d in t {
                self.reflect_calls.insert(d.func);
                self.reflect_calls.extend(d.requires);
                for i in &d.inputs {
                    self.reflect(i.ty);
                }
            }
        }
        // Compile what's reachable; the runtime may need more functions (invariants of
        // reflected types, which may reflect more types): repeat until nothing changes.
        loop {
            let reach = self.reachable(&roots);
            for (i, r) in reach.iter().enumerate() {
                if *r && !done[i] {
                    done[i] = true;
                    self.function(FuncId(i as u32));
                    if self.error.is_some() {
                        break;
                    }
                }
            }
            if self.error.is_some() {
                break;
            }
            // The runtime converts the arguments and results of the functions it calls.
            loop {
                let before = self.reflect_calls.len();
                let calls: Vec<FuncId> = self.reflect_calls.iter().copied().collect();
                for f in &calls {
                    let func = m.func(*f);
                    for i in 0..func.nparams as usize {
                        self.reflect(func.locals[i].ty);
                    }
                    self.reflect(func.ret);
                }
                self.reflect_closure();
                if self.reflect_calls.len() == before {
                    break;
                }
            }
            let missing: Vec<FuncId> = self.reflect_calls.iter().copied().filter(|f| !done[f.index()]).collect();
            if missing.is_empty() {
                break;
            }
            roots.extend(missing);
        }
        if self.error.is_none() {
            match tests {
                None => self.entry_point(main),
                Some(_) => self.test_entry_point(),
            }
        }
        let reflect = if self.error.is_none() && (tests.is_some() || !self.reflect_roots.is_empty() || !self.reflect_calls.is_empty()) {
            self.emit_reflection(tests.unwrap_or(&[]));
            "@glass.reflect"
        } else {
            "null"
        };
        self.drain_queues();
        if let Some(e) = self.error.take() {
            return Err(e);
        }
        if let Some(e) = self.lay.error.take() {
            return Err(Unsupported { feature: e, file: m.func(main).file, span: m.func(main).span });
        }
        Ok(self.assemble(reflect, tests.is_some()))
    }

    pub fn drain_queues(&mut self) {
        loop {
            if let Some(f) = self.thunk_queue.pop() {
                self.emit_thunk(f);
                continue;
            }
            if let Some((h, t)) = self.queue.pop() {
                self.gen_helper(h, t);
                continue;
            }
            break;
        }
    }

    fn assemble(&mut self, reflect: &str, test: bool) -> String {
        let mut out = String::new();
        out.push_str("; generated by glass_codegen\n\n");
        let defs = std::mem::take(&mut self.lay.defs);
        let mut seen = std::collections::HashSet::new();
        for d in defs {
            let name = d.split(' ').next().unwrap_or_default().to_string();
            if seen.insert(name) {
                out.push_str(&d);
                out.push('\n');
            }
        }
        out.push('\n');
        // Nothing unwinds: panics exit the process (§9.1 item 11).
        for line in crate::runtime::DECLS.lines().chain(crate::stdlib::STDLIB_DECLS.lines()) {
            out.push_str(line);
            if line.starts_with("declare ") && !line.contains("nounwind") {
                out.push_str(" nounwind");
            }
            out.push('\n');
        }
        out.push('\n');
        // Source files for panic reports.
        let mut entries = Vec::new();
        for f in &self.m.files {
            let name = self.bytes_global(f.name.as_bytes());
            let text = self.bytes_global(f.text.as_bytes());
            entries.push(format!("{{ptr, i64, ptr, i64}} {{ptr {name}, i64 {}, ptr {text}, i64 {}}}", f.name.len(), f.text.len()));
        }
        let _ = writeln!(
            self.globals,
            "@glass.sources = private constant [{} x {{ptr, i64, ptr, i64}}] [{}]",
            entries.len(),
            entries.join(", ")
        );
        // Function table for stack traces: address, name, flags (1 = the entry function).
        let mut fns = Vec::new();
        for fid in std::mem::take(&mut self.emitted) {
            let name = self.m.func(fid).name.clone();
            let g = self.bytes_global(name.as_bytes());
            fns.push(format!("{{ptr, ptr, i64, i64}} {{ptr {}, ptr {g}, i64 {}, i64 0}}", self.names[fid.index()], name.len()));
        }
        let en = self.entry_name.clone();
        let g = self.bytes_global(en.as_bytes());
        fns.push(format!("{{ptr, ptr, i64, i64}} {{ptr @glass.entry, ptr {g}, i64 {}, i64 1}}", en.len()));
        let _ = writeln!(
            self.globals,
            "@glass.fntab = private constant [{} x {{ptr, ptr, i64, i64}}] [{}]",
            fns.len(),
            fns.join(", ")
        );
        let _ = writeln!(self.globals, "@__start_glass_text = external hidden global i8");
        let _ = writeln!(self.globals, "@__stop_glass_text = external hidden global i8");
        let config = std::mem::take(&mut self.config);
        let cfg = self.bytes_global(config.as_bytes());
        let _ = writeln!(
            self.globals,
            "@glass.info = private constant {{ptr, i64, ptr, i64, ptr, ptr, ptr, ptr, i64, i64}} {{ptr @glass.sources, i64 {}, ptr @glass.fntab, i64 {}, ptr @__start_glass_text, ptr @__stop_glass_text, ptr {reflect}, ptr {cfg}, i64 {}, i64 {}}}",
            entries.len(),
            fns.len(),
            config.len(),
            test as u8
        );
        out.push_str(&self.globals);
        out.push('\n');
        out.push_str(&self.fns);
        out.push_str("!0 = !{!\"branch_weights\", i32 1, i32 2000}\n!1 = !{!\"branch_weights\", i32 2000, i32 1}\n");
        out.push_str("!2 = !{!\"glass\"}\n!3 = !{!\"list header\", !2, i64 0}\n!4 = !{!3, !3, i64 0}\n");
        out.push_str("!5 = !{!\"value\", !2, i64 0}\n!6 = !{!5, !5, i64 0}\n");
        out.push_str("!7 = !{!\"runtime flag\", !2, i64 0}\n!8 = !{!7, !7, i64 0}\n");
        out.push_str("!9 = !{!\"string header\", !2, i64 0}\n!10 = !{!9, !9, i64 0}\n");
        out.push_str("!11 = !{!\"string bytes\", !2, i64 0}\n!12 = !{!11, !11, i64 0}\n");
        out
    }

    /// The C `main` and the entry function that runs Glass `main` and maps its result to
    /// an exit status.
    fn entry_point(&mut self, main: FuncId) {
        let m = self.m;
        let f = m.func(main);
        self.entry_name = f.name.clone();
        self.cur = Some(main);
        self.cur_file = f.file;
        self.cur_span = f.span;
        self.has_site_param = false;
        let saved = self.begin_fn();
        let mut args = Vec::new();
        if f.nparams == 1 {
            let t = f.locals[0].ty;
            let ty = self.ty(t);
            args.push(format!("{ty} %args"));
        }
        if self.needs_site[main.index()] {
            args.push("ptr null".into());
        }
        let ret = self.ty(f.ret);
        let name = self.names[main.index()].clone();
        let r = self.val(format!("call {ret} {name}({})", args.join(", ")));
        if f.nparams == 1 && !self.conv.param_owned(main, 0) {
            let t = f.locals[0].ty;
            self.drop_val(t, "%args");
        }
        if let Some((_, err_t)) = self.lay.types.result_parts(f.ret) {
            let p = self.spill(&ret, &r);
            let tagp = self.val(format!("getelementptr inbounds {ret}, ptr {p}, i32 0, i32 0"));
            let tag = self.val(format!("load i32, ptr {tagp}"));
            let is_err = self.val(format!("icmp eq i32 {tag}, 1"));
            let (le, lo) = (self.label(), self.label());
            self.emit(format!("br i1 {is_err}, label %{le}, label %{lo}"));
            self.start(&le);
            let fp = self.variant_field_ptr(f.ret, &p, 1, 0, false);
            let sb = self.new_sb();
            self.show_at(err_t, &sb, &fp, true);
            self.emit(format!("call void @glass_rt_main_error(ptr {sb})"));
            self.emit("ret i32 1");
            self.start(&lo);
        }
        self.emit("ret i32 0");
        self.end_fn("define internal i32 @glass.entry(ptr %args) section \"glass_text\"", saved);
        let _ = write!(
            self.fns,
            "define i32 @main(i32 %argc, ptr %argv) {{\n  %r = call i32 @glass_rt_start(i32 %argc, ptr %argv, ptr @glass.entry, ptr @glass.info)\n  ret i32 %r\n}}\n\n"
        );
    }

    /// The entry of a test executable: the runtime runs the tests itself (`@glass.reflect`
    /// lists them), so the entry function is never called. Only test executables start
    /// through `glass_rt_start_tests`, so only they link the runtime's test runner.
    fn test_entry_point(&mut self) {
        self.has_site_param = false;
        let saved = self.begin_fn();
        self.emit("ret i32 2");
        self.end_fn("define internal i32 @glass.entry(ptr %args) section \"glass_text\"", saved);
        let _ = write!(
            self.fns,
            "define i32 @main(i32 %argc, ptr %argv) {{\n  %r = call i32 @glass_rt_start_tests(i32 %argc, ptr %argv, ptr @glass.entry, ptr @glass.info)\n  ret i32 %r\n}}\n\n"
        );
    }

    // ---- functions ----

    fn function(&mut self, fid: FuncId) {
        let m = self.m;
        let f = m.func(fid);
        self.cur = Some(fid);
        self.cur_file = f.file;
        self.cur_span = f.span;
        if !f.defined {
            self.unsupported(format!("the function `{}` has no body", f.name));
            return;
        }
        let plan = std::mem::replace(&mut self.plans[fid.index()], FnPlan::empty());
        self.has_site_param = self.needs_site[fid.index()];
        self.part_flags.clear();
        (self.fuse_get, self.fused_store, self.store_into) = (None, None, None);
        let saved = self.begin_fn();
        let np = f.nparams as usize;
        let nc = f.ncaptures as usize;
        let mut params = Vec::new();
        for (i, d) in f.locals.iter().enumerate() {
            let ty = self.ty(d.ty);
            if i < np + nc {
                if plan.class[i] == Class::InOut {
                    params.push("ptr %l0".to_string());
                    continue;
                }
                params.push(format!("{ty} %a{i}"));
                let _ = writeln!(self.entry, "  %l{i} = alloca {ty}");
                self.emit(format!("store {ty} %a{i}, ptr %l{i}"));
            } else {
                let _ = writeln!(self.entry, "  %l{i} = alloca {ty}");
                if self.managed(d.ty) {
                    let z = self.zero(d.ty);
                    self.emit(format!("store {ty} {z}, ptr %l{i}"));
                }
            }
        }
        // `assert` parts that may stay unassigned get a flag.
        for b in &f.blocks {
            for inst in &b.insts {
                if let InstKind::Check(_, CheckKind::Assert(info)) = &inst.kind {
                    for p in &info.parts {
                        if !self.part_flags.contains_key(&p.value.0) {
                            let flag = self.alloca("i1");
                            self.emit(format!("store i1 false, ptr {flag}"));
                            self.part_flags.insert(p.value.0, flag);
                        }
                    }
                }
            }
        }
        if self.has_site_param {
            params.push("ptr %site".into());
        }
        self.emit("br label %b0");
        for bi in 0..f.blocks.len() {
            self.start(&format!("b{bi}"));
            for ii in 0..f.blocks[bi].insts.len() {
                self.inst(&plan, f, bi, ii);
            }
            self.term(&plan, f, bi);
            let tail = std::mem::take(&mut self.tail);
            self.body.push_str(&tail);
        }
        let ret = self.ty(f.ret);
        let name = self.names[fid.index()].clone();
        // Dev builds keep every Glass frame (no inlining, frame pointers) so panic stack
        // traces are complete; release builds inline freely.
        let attrs = if self.opts.release { "nounwind uwtable" } else { "noinline nounwind uwtable \"frame-pointer\"=\"all\"" };
        // Every Glass function lives in `glass_text`, so a stack walk can tell them apart.
        let header = format!("define internal {ret} {name}({}) {attrs} section \"glass_text\"", params.join(", "));
        self.emitted.push(fid);
        let body = std::mem::replace(&mut self.body, saved.0);
        let entry = std::mem::replace(&mut self.entry, saved.1);
        self.tail = saved.2;
        let _ = write!(self.fns, "{header} {{\nentry:\n{entry}{body}}}\n\n");
        self.plans[fid.index()] = plan;
    }

    pub fn local_ty(&self, l: Local) -> TypeId {
        let f = self.m.func(self.cur.expect("in a function"));
        f.locals[l.index()].ty
    }

    pub fn load_local(&mut self, l: Local) -> String {
        let t = self.local_ty(l);
        let ty = self.ty(t);
        self.val(format!("load {ty}, ptr %l{}", l.0))
    }

    pub fn op_ty(&self, o: &Operand) -> Option<TypeId> {
        match o {
            Operand::Copy(l) | Operand::Move(l) => Some(self.local_ty(*l)),
            Operand::Const(c) => c.prim_type(),
        }
    }

    /// The value of `o` (of type `t` when it is a constant). Consumed operands come back
    /// owned (duplicated unless the reference moves here); borrowed ones are not counted.
    pub fn operand(&mut self, plan: &FnPlan, o: &Operand, t: TypeId, mode: Mode) -> String {
        match o {
            Operand::Const(c) => self.const_val(c, t),
            Operand::Copy(l) | Operand::Move(l) => {
                let v = self.load_local(*l);
                if mode == Mode::Consume && plan.class[l.index()] != Class::Unmanaged && !self.transfer.contains(&l.0) {
                    let lt = self.local_ty(*l);
                    self.dup_val(lt, &v);
                }
                v
            }
        }
    }

    fn drop_local(&mut self, l: usize) {
        let t = self.local_ty(Local(l as u32));
        if !self.managed(t) {
            return;
        }
        self.drop_at(t, &format!("%l{l}"));
    }

    /// `m[k] = m.get(k).unwrap_or(d)`, optionally with one arithmetic step before the store,
    /// on a map with `Int`, `Float` or `Bool` values (word counts, histograms): the `get` at
    /// `ii` finds the slot, inserting `k` with `d` when it's missing, and the store writes
    /// that slot, so the key is looked up once. Only the `unwrap_or` and the arithmetic run
    /// between them, and neither can see the map; if the arithmetic panics, nothing observes
    /// the inserted `d`. Returns the store's place, `d`, and the store's index.
    fn fusable_get(&self, f: &Function, bi: usize, ii: usize) -> Option<(Place, Operand, usize)> {
        let insts = &f.blocks[bi].insts;
        let InstKind::Assign(a, Rvalue::Intrinsic(Intrinsic::MapGet, args)) = &insts[ii].kind else {
            return None;
        };
        let Operand::Copy(m) = args.first()? else { return None };
        let local = |o: &Operand| match o {
            Operand::Copy(l) | Operand::Move(l) => Some(*l),
            Operand::Const(_) => None,
        };
        let k = args.get(1)?;
        let (_, vt) = self.lay.types.map_parts(f.locals[m.index()].ty)?;
        if !matches!(self.lay.types.get(vt), Type::Int | Type::Float | Type::Bool) {
            return None;
        }
        let next = |mut j: usize| {
            while j < insts.len() && matches!(insts[j].kind, InstKind::Dup(_) | InstKind::Drop(_) | InstKind::Nop) {
                j += 1;
            }
            j
        };
        let mut j = next(ii + 1);
        let InstKind::Assign(b, Rvalue::Intrinsic(Intrinsic::OptionUnwrapOr, ua)) = &insts.get(j)?.kind else {
            return None;
        };
        if ua.len() != 2 || ua[0] != Operand::Move(*a) || !matches!(ua[1], Operand::Const(_)) {
            return None;
        }
        let mut val = *b;
        j = next(j + 1);
        if let InstKind::Assign(c, Rvalue::Binary(_, x, y)) = &insts.get(j)?.kind {
            let reads_val = *x == Operand::Move(val) || *y == Operand::Move(val);
            if reads_val && local(x) != Some(*m) && local(y) != Some(*m) && *c != *m && Some(*c) != local(k) {
                val = *c;
                j = next(j + 1);
            }
        }
        let InstKind::Store(p, Operand::Move(v)) = &insts.get(j)?.kind else { return None };
        let [Proj::Key(pk)] = &p.proj[..] else { return None };
        let same_key = match (local(pk), local(k)) {
            (Some(x), Some(y)) => x == y,
            (None, None) => pk == k,
            _ => false,
        };
        let clobbered = [*a, *b].iter().any(|d| *d == *m || Some(*d) == local(k));
        if *v != val || p.base != *m || !same_key || clobbered {
            return None;
        }
        Some((p.clone(), ua[1].clone(), j))
    }

    fn inst(&mut self, plan: &FnPlan, f: &Function, bi: usize, ii: usize) {
        let inst = &f.blocks[bi].insts[ii];
        self.cur_span = inst.span;
        if let Some((p, d, j)) = self.fusable_get(f, bi, ii) {
            self.fuse_get = Some((p, d, bi, j));
        }
        if matches!(&self.fused_store, Some((b, i, _)) if *b == bi && *i == ii) {
            self.store_into = self.fused_store.take().map(|(_, _, ptr)| ptr);
        }
        let occ = ownership::occurrences(&inst.kind, &self.conv, self.m);
        let defs = ownership::defs(&inst.kind);
        let after = &plan.live_after[bi][ii];
        let dying = |l: usize| !after.contains(l) || defs.iter().any(|d| d.index() == l);
        self.transfer.clear();
        let mut distinct: Vec<usize> = Vec::new();
        for (l, _) in &occ {
            if !distinct.contains(&l.index()) {
                distinct.push(l.index());
            }
        }
        for &l in &distinct {
            let mine: Vec<&(Local, Mode)> = occ.iter().filter(|(x, _)| x.index() == l).collect();
            if plan.class[l].releases() && dying(l) && mine.len() == 1 && mine[0].1 == Mode::Consume {
                self.transfer.push(l as u32);
            }
        }
        // A borrowed destination aliases its source: nothing moves.
        if let InstKind::Assign(d, Rvalue::Use(_) | Rvalue::Read(_)) = &inst.kind {
            if plan.class[d.index()] == Class::Borrowed {
                self.transfer.clear();
            }
        }
        let def = self.inst_kind(plan, &inst.kind);
        // A `get` emitted another way leaves its store to look the key up itself.
        self.fuse_get = None;
        // Release what dies here: operands, and roots whose last borrower was used here.
        let before = if ii > 0 { &plan.live_after[bi][ii - 1] } else { &plan.live_in[bi] };
        for l in 0..plan.class.len() {
            if !(distinct.contains(&l) || before.contains(l)) {
                continue;
            }
            if plan.class[l].releases() && dying(l) && !self.transfer.contains(&(l as u32)) {
                self.drop_local(l);
            }
        }
        if let Some((d, v)) = def {
            let t = self.local_ty(d);
            let ty = self.ty(t);
            if plan.class[d.index()] == Class::InOut {
                let old = self.val(format!("load {ty}, ptr %l0"));
                self.emit(format!("store {ty} {v}, ptr %l0"));
                self.drop_val(t, &old);
            } else {
                self.emit(format!("store {ty} {v}, ptr %l{}", d.0));
            }
            if let Some(flag) = self.part_flags.get(&d.0).cloned() {
                self.emit(format!("store i1 true, ptr {flag}"));
            }
            if plan.class[d.index()].releases() && !after.contains(d.index()) {
                self.drop_local(d.index());
            }
        }
        self.transfer.clear();
    }

    /// Emits one instruction; returns the local it defines and the new value (stored by
    /// the caller after releasing dying operands).
    fn inst_kind(&mut self, plan: &FnPlan, k: &InstKind) -> Option<(Local, String)> {
        match k {
            InstKind::Assign(d, rv) => {
                let t = self.local_ty(*d);
                let borrowed = plan.class[d.index()] == Class::Borrowed;
                let v = self.rvalue(plan, rv, t, borrowed);
                Some((*d, v))
            }
            InstKind::Eval(rv) => {
                let t = self.rvalue_type(rv);
                if let Rvalue::Read(p) = rv {
                    self.place_ptr(plan, p, false, None);
                    return None;
                }
                let v = self.rvalue(plan, rv, t, false);
                self.drop_val(t, &v);
                None
            }
            InstKind::Store(p, v) => {
                if p.proj.is_empty() {
                    let t = self.local_ty(p.base);
                    let val = self.operand(plan, v, t, Mode::Consume);
                    return Some((p.base, val));
                }
                let t = place_type(&self.lay.types, self.m.func(self.cur.expect("fn")), p);
                let val = self.operand(plan, v, t, Mode::Consume);
                let ty = self.ty(t);
                if let Some(ptr) = self.store_into.take() {
                    // The slot a fused `get` found (`fusable_get`); the value is a scalar.
                    self.emit(format!("store {ty} {val}, ptr {ptr}"));
                } else if matches!(p.proj.last(), Some(Proj::Key(_))) {
                    let flag = self.alloca("i8");
                    let ptr = self.place_ptr(plan, p, true, Some(&flag));
                    if self.managed(t) {
                        let ins = self.val(format!("load i8, ptr {flag}"));
                        let ins1 = self.val(format!("icmp ne i8 {ins}, 0"));
                        let (lold, lnew) = (self.label(), self.label());
                        self.emit(format!("br i1 {ins1}, label %{lnew}, label %{lold}"));
                        self.start(&lold);
                        self.drop_at(t, &ptr);
                        self.emit(format!("br label %{lnew}"));
                        self.start(&lnew);
                    }
                    self.emit(format!("store {ty} {val}, ptr {ptr}"));
                } else {
                    let ptr = self.place_ptr(plan, p, true, None);
                    let tag = tbaa_val(&ty);
                    if self.managed(t) {
                        let old = self.val(format!("load {ty}, ptr {ptr}{tag}"));
                        self.emit(format!("store {ty} {val}, ptr {ptr}{tag}"));
                        self.drop_val(t, &old);
                    } else {
                        self.emit(format!("store {ty} {val}, ptr {ptr}{tag}"));
                    }
                }
                None
            }
            InstKind::Modify(p, op, v) => {
                let t = place_type(&self.lay.types, self.m.func(self.cur.expect("fn")), p);
                let ty = self.ty(t);
                let vt = if matches!(op, BinOp::Shl | BinOp::Shr) { TypeId::INT } else { t };
                let rhs = self.operand(plan, v, vt, Mode::Borrow);
                let ptr = self.place_ptr(plan, p, true, None);
                let tag = tbaa_val(&ty);
                let old = self.val(format!("load {ty}, ptr {ptr}{tag}"));
                let new = self.binary(*op, t, &old, &rhs);
                if *op == BinOp::ConcatBytes {
                    // `binary` borrowed the old value (strings and lists consume it).
                    self.drop_val(t, &old);
                }
                self.emit(format!("store {ty} {new}, ptr {ptr}{tag}"));
                None
            }
            InstKind::CallMut { place, callee, args, dst } => {
                let r = match callee {
                    MutCallee::Func(g) => {
                        let ptr = self.place_ptr(plan, place, true, None);
                        let v = self.call_direct(plan, *g, args, Some(ptr));
                        let rt = self.m.func(*g).ret;
                        (v, rt)
                    }
                    MutCallee::Intrinsic(i) => {
                        let rt = match dst {
                            Some(d) => self.local_ty(*d),
                            None => TypeId::UNIT,
                        };
                        let v = self.call_mut_intrinsic(plan, *i, place, args, rt);
                        (v, rt)
                    }
                };
                match dst {
                    Some(d) => Some((*d, r.0)),
                    None => {
                        self.drop_val(r.1, &r.0);
                        None
                    }
                }
            }
            InstKind::Check(c, kind) => {
                let cv = self.operand(plan, c, TypeId::BOOL, Mode::Borrow);
                let (lfail, lok) = (self.label(), self.label());
                self.emit(format!("br i1 {cv}, label %{lok}, label %{lfail}, !prof !1"));
                self.start(&lfail);
                self.check_failure(plan, kind);
                self.start(&lok);
                None
            }
            InstKind::CheckInvariant(p) => {
                let t = place_type(&self.lay.types, self.m.func(self.cur.expect("fn")), p);
                self.lay.types.struct_id(t)?;
                let d = self.lay.types.struct_def(t).clone();
                if d.invariants.is_empty() {
                    return None;
                }
                let ptr = self.place_ptr(plan, p, false, None);
                let ty = self.ty(t);
                for inv in &d.invariants {
                    let v = self.val(format!("load {ty}, ptr {ptr}"));
                    let owned = self.conv.param_owned(inv.func, 0);
                    if owned {
                        self.dup_val(t, &v);
                    }
                    let mut args = vec![format!("{ty} {v}")];
                    if self.needs_site[inv.func.index()] {
                        args.push("ptr null".into());
                    }
                    let name = self.names[inv.func.index()].clone();
                    let ok = self.val(format!("call i1 {name}({})", args.join(", ")));
                    let (lfail, lok) = (self.label(), self.label());
                    self.emit(format!("br i1 {ok}, label %{lok}, label %{lfail}, !prof !1"));
                    self.start(&lfail);
                    let msg = format!("contract violated: invariant `{}` of `{}`", inv.clause, d.name);
                    self.panic_text(6, &msg, Some("the value was built or changed here"), None);
                    self.start(&lok);
                }
                None
            }
            InstKind::ScopeEnter(d) => {
                let v = self.val("call ptr @glass_rt_scope_enter()");
                Some((*d, v))
            }
            InstKind::ScopeExit { scope, cancel } => {
                let sc = self.load_local(*scope);
                self.emit(format!("call void @glass_rt_scope_exit(ptr {sc}, i1 {cancel})"));
                None
            }
            InstKind::Dup(_) | InstKind::Drop(_) | InstKind::Nop => None,
        }
    }

    /// A panic with a constant message (no return).
    pub fn panic_text(&mut self, code: u32, msg: &str, note: Option<&str>, site: Option<String>) {
        let mp = self.bytes_global(msg.as_bytes());
        let (np, nl) = match note {
            Some(n) => (self.bytes_global(n.as_bytes()), n.len()),
            None => ("null".to_string(), 0),
        };
        let site = site.unwrap_or_else(|| self.site());
        self.emit(format!(
            "call void @glass_rt_panic_text(i32 {code}, ptr {mp}, i64 {}, ptr {np}, i64 {nl}, ptr {site}) noreturn cold",
            msg.len()
        ));
        self.emit("unreachable");
    }

    fn check_failure(&mut self, plan: &FnPlan, kind: &CheckKind) {
        let fname = self.m.func(self.cur.expect("fn")).name.clone();
        match kind {
            CheckKind::Requires { clause } => {
                let msg = format!("contract violated: `{fname}` requires `{clause}`");
                let note = format!("the caller of `{fname}` passed arguments that break its precondition");
                let site = if self.has_site_param { "%site".to_string() } else { self.site() };
                self.panic_text(6, &msg, Some(&note), Some(site));
            }
            CheckKind::Ensures { clause } => {
                let msg = format!("contract violated: `{fname}` ensures `{clause}`");
                let note = format!("`{fname}` returned a result that breaks its postcondition");
                self.panic_text(6, &msg, Some(&note), None);
            }
            CheckKind::Invariant { type_name, clause } => {
                let msg = format!("contract violated: invariant `{clause}` of `{type_name}`");
                self.panic_text(6, &msg, Some("the value was built or changed here"), None);
            }
            CheckKind::Assert(info) => {
                // Notes: "`part` = value" for each part, separated by NUL.
                let sb = self.new_sb();
                for (k, part) in info.parts.iter().enumerate() {
                    if k > 0 {
                        let z = self.bytes_global(b"\0");
                        self.emit(format!("call void @glass_rt_sb_lit(ptr {sb}, ptr {z}, i64 1)"));
                    }
                    let head = format!("`{}` = ", part.text);
                    let hp = self.bytes_global(head.as_bytes());
                    self.emit(format!("call void @glass_rt_sb_lit(ptr {sb}, ptr {hp}, i64 {})", head.len()));
                    let t = self.local_ty(part.value);
                    let flag = self.part_flags.get(&part.value.0).cloned();
                    let (lyes, lno, lend) = (self.label(), self.label(), self.label());
                    match flag {
                        Some(fl) => {
                            let set = self.val(format!("load i1, ptr {fl}"));
                            self.emit(format!("br i1 {set}, label %{lyes}, label %{lno}"));
                        }
                        None => self.emit(format!("br label %{lyes}")),
                    }
                    self.start(&lyes);
                    self.show_at(t, &sb, &format!("%l{}", part.value.0), false);
                    self.emit(format!("br label %{lend}"));
                    self.start(&lno);
                    let ne = self.bytes_global(b"not evaluated");
                    self.emit(format!("call void @glass_rt_sb_lit(ptr {sb}, ptr {ne}, i64 13)"));
                    self.emit(format!("br label %{lend}"));
                    self.start(&lend);
                }
                // `assert(a == b)`: both sides and where they first differ, as the VM shows
                // them (`glass_vm::native::eq_diff`), when both were evaluated.
                if let Some((l, r)) = info.eq_sides {
                    if let (Some(lp), Some(rp)) = (info.parts.get(l), info.parts.get(r)) {
                        let (lv, rv) = (lp.value, rp.value);
                        let (lt, rt) = (self.local_ty(lv), self.local_ty(rv));
                        self.reflect(lt);
                        self.reflect(rt);
                        let mut both = "true".to_string();
                        for v in [lv, rv] {
                            if let Some(fl) = self.part_flags.get(&v.0).cloned() {
                                let set = self.val(format!("load i1, ptr {fl}"));
                                both = self.val(format!("and i1 {both}, {set}"));
                            }
                        }
                        let (ldiff, lafter) = (self.label(), self.label());
                        self.emit(format!("br i1 {both}, label %{ldiff}, label %{lafter}"));
                        self.start(&ldiff);
                        self.emit(format!(
                            "call void @glass_rt_assert_eq_diff(ptr {sb}, ptr %l{}, i32 {}, ptr %l{}, i32 {})",
                            lv.0, lt.0, rv.0, rt.0
                        ));
                        self.emit(format!("br label %{lafter}"));
                        self.start(&lafter);
                    }
                }
                let _ = plan;
                let msg = format!("assertion failed: `{}`", info.text);
                let mp = self.bytes_global(msg.as_bytes());
                let site = self.site();
                self.emit(format!(
                    "call void @glass_rt_panic_notes(i32 11, ptr {mp}, i64 {}, ptr {sb}, ptr {site}) noreturn cold",
                    msg.len()
                ));
                self.emit("unreachable");
            }
        }
    }

    /// A zeroed string builder on the stack.
    pub fn new_sb(&mut self) -> String {
        let sb = self.alloca("{ptr, i64, i64}");
        self.emit(format!("store {{ptr, i64, i64}} zeroinitializer, ptr {sb}"));
        sb
    }

    // ---- terminators ----

    fn term(&mut self, plan: &FnPlan, f: &Function, bi: usize) {
        let b = &f.blocks[bi];
        self.cur_span = b.term_span;
        let k = b.insts.len();
        let before = if k > 0 { plan.live_after[bi][k - 1].clone() } else { plan.live_in[bi].clone() };
        let out = plan.live_out[bi].clone();
        let dying_here = |plan: &FnPlan, skip: Option<usize>| -> Vec<usize> {
            before.iter().filter(|&l| !out.contains(l) && plan.class[l].releases() && Some(l) != skip).collect()
        };
        match &b.term {
            Terminator::Goto(s) => {
                for l in dying_here(plan, None) {
                    self.drop_local(l);
                }
                self.emit(format!("br label %b{}", s.0));
            }
            Terminator::Branch { cond, then_bb, else_bb } => {
                let c = self.operand(plan, cond, TypeId::BOOL, Mode::Borrow);
                for l in dying_here(plan, None) {
                    self.drop_local(l);
                }
                let t = self.edge(plan, bi, *then_bb);
                let e = self.edge(plan, bi, *else_bb);
                self.emit(format!("br i1 {c}, label %{t}, label %{e}"));
            }
            Terminator::Switch { value, cases, default } => {
                let tag = match value {
                    Operand::Copy(l) | Operand::Move(l) => {
                        let t = self.local_ty(*l);
                        let ty = self.ty(t);
                        let p = self.val(format!("getelementptr inbounds {ty}, ptr %l{}, i32 0, i32 0", l.0));
                        self.val(format!("load i32, ptr {p}"))
                    }
                    Operand::Const(_) => "0".to_string(),
                };
                for l in dying_here(plan, None) {
                    self.drop_local(l);
                }
                let mut arms = Vec::new();
                for (v, s) in cases {
                    let e = self.edge(plan, bi, *s);
                    arms.push(format!("i32 {v}, label %{e}"));
                }
                let d = match default {
                    Some(s) => self.edge(plan, bi, *s),
                    None => {
                        let l = self.label();
                        let _ = write!(self.tail, "{l}:\n  unreachable\n");
                        l
                    }
                };
                self.emit(format!("switch i32 {tag}, label %{d} [{}]", arms.join(" ")));
            }
            Terminator::SwitchInt { value, cases, default } => {
                let t = self.op_ty(value).unwrap_or(TypeId::INT);
                let ty = self.ty(t);
                let v = self.operand(plan, value, t, Mode::Borrow);
                for l in dying_here(plan, None) {
                    self.drop_local(l);
                }
                let mut arms = Vec::new();
                for (c, s) in cases {
                    let e = self.edge(plan, bi, *s);
                    let cv = if ty == "i1" { (*c != 0).to_string() } else { c.to_string() };
                    arms.push(format!("{ty} {cv}, label %{e}"));
                }
                let d = self.edge(plan, bi, *default);
                self.emit(format!("switch {ty} {v}, label %{d} [{}]", arms.join(" ")));
            }
            Terminator::Return(o) => {
                let ret_t = f.ret;
                let skip = match o {
                    Operand::Copy(l) | Operand::Move(l) if plan.class[l.index()].releases() => {
                        self.transfer.push(l.0);
                        Some(l.index())
                    }
                    _ => None,
                };
                let v = self.operand(plan, o, ret_t, Mode::Consume);
                self.transfer.clear();
                for l in dying_here(plan, skip) {
                    self.drop_local(l);
                }
                let ty = self.ty(ret_t);
                self.emit(format!("ret {ty} {v}"));
            }
            Terminator::Panic(kind, msg) => {
                let v = self.operand(plan, msg, TypeId::STRING, Mode::Borrow);
                let code = if *kind == PanicKind::Todo { 7 } else { 1 };
                let site = self.site();
                self.emit(format!("call void @glass_rt_panic(i32 {code}, {{i64, i64}} {v}, ptr {site}) noreturn cold"));
                self.emit("unreachable");
            }
            Terminator::Unreachable => self.emit("unreachable"),
            Terminator::Missing => {
                self.unsupported("an unterminated block");
                self.emit("unreachable");
            }
        }
    }

    /// The label to jump to for the edge `bi -> s`: an edge block releasing what dies on
    /// it, or the successor itself.
    fn edge(&mut self, plan: &FnPlan, bi: usize, s: BlockId) -> String {
        let out = &plan.live_out[bi];
        let inn = &plan.live_in[s.index()];
        let deaths: Vec<usize> = out.iter().filter(|&l| !inn.contains(l) && plan.class[l].releases()).collect();
        if deaths.is_empty() {
            return format!("b{}", s.0);
        }
        let l = self.label();
        let saved = std::mem::take(&mut self.body);
        self.start(&l);
        for d in deaths {
            self.drop_local(d);
        }
        self.emit(format!("br label %b{}", s.0));
        let code = std::mem::replace(&mut self.body, saved);
        self.tail.push_str(&code);
        l
    }

    // ---- calls ----

    /// A direct call; `recv` is the receiver pointer of a `var self` method.
    pub fn call_direct(&mut self, plan: &FnPlan, g: FuncId, args: &[Operand], recv: Option<String>) -> String {
        let m = self.m;
        let gf = m.func(g);
        let mut list = Vec::new();
        let mut temp_recv: Option<(TypeId, String)> = None;
        let mut k0 = 0;
        if gf.var_self {
            match recv {
                Some(p) => list.push(format!("ptr {p}")),
                None => {
                    let t = gf.locals[0].ty;
                    let ty = self.ty(t);
                    let v = self.operand(plan, &args[0], t, Mode::Consume);
                    let p = self.spill(&ty, &v);
                    list.push(format!("ptr {p}"));
                    temp_recv = Some((t, p));
                    k0 = 1;
                }
            }
        }
        let first_param = if gf.var_self { 1 } else { 0 };
        for (k, a) in args.iter().enumerate().skip(k0) {
            let pi = k + first_param - k0;
            let t = gf.locals[pi].ty;
            let ty = self.ty(t);
            let mode = if self.conv.param_owned(g, pi) { Mode::Consume } else { Mode::Borrow };
            let v = self.operand(plan, a, t, mode);
            list.push(format!("{ty} {v}"));
        }
        if self.needs_site[g.index()] {
            let s = self.site();
            list.push(format!("ptr {s}"));
        }
        let ret = self.ty(gf.ret);
        let name = self.names[g.index()].clone();
        let r = self.val(format!("call {ret} {name}({})", list.join(", ")));
        if let Some((t, p)) = temp_recv {
            self.drop_at(t, &p);
        }
        r
    }

    /// Calls the function value `fv` (type `ft`) with borrowed arguments `(type, value)`.
    pub fn call_fn_value(&mut self, ft: TypeId, fv: &str, args: &[(String, String)]) -> String {
        let ret_t = match self.lay.types.get(ft) {
            Type::Fn { ret, .. } => *ret,
            _ => TypeId::UNIT,
        };
        let ret = self.ty(ret_t);
        let code = self.val(format!("extractvalue {{ptr, ptr}} {fv}, 0"));
        let env = self.val(format!("extractvalue {{ptr, ptr}} {fv}, 1"));
        let mut tys = vec!["ptr".to_string()];
        let mut vals = vec![format!("ptr {env}")];
        for (t, v) in args {
            tys.push(t.clone());
            vals.push(format!("{t} {v}"));
        }
        tys.push("ptr".into());
        let s = self.site();
        vals.push(format!("ptr {s}"));
        self.val(format!("call {ret} ({}) {code}({})", tys.join(", "), vals.join(", ")))
    }

    fn env_type(&mut self, g: FuncId) -> (String, u64) {
        let gf = self.m.func(g);
        let mut tys = vec!["i64".to_string(), "ptr".to_string()];
        let mut off = 16u64;
        for t in gf.capture_types().collect::<Vec<_>>() {
            let l = self.lay.get(t);
            off = off.div_ceil(l.align) * l.align + l.size;
            tys.push(l.ty);
        }
        (format!("{{{}}}", tys.join(", ")), off.div_ceil(8) * 8)
    }

    fn closure(&mut self, plan: &FnPlan, g: FuncId, caps: &[Operand]) -> String {
        let gf = self.m.func(g);
        if gf.var_self {
            self.unsupported("a `var self` method used as a function value");
        }
        let thunk = self.thunk(g);
        if caps.is_empty() {
            return format!("{{ptr {thunk}, ptr null}}");
        }
        let (ety, size) = self.env_type(g);
        let env = self.val(format!("call ptr @glass_rt_alloc(i64 {size})"));
        self.emit(format!("store i64 1, ptr {env}"));
        let dp = self.val(format!("getelementptr inbounds {ety}, ptr {env}, i32 0, i32 1"));
        self.emit(format!("store ptr @\"genvdrop.{}\", ptr {dp}", g.0));
        let ctys: Vec<TypeId> = gf.capture_types().collect();
        for (i, (c, t)) in caps.iter().zip(ctys).enumerate() {
            let v = self.operand(plan, c, t, Mode::Consume);
            let ty = self.ty(t);
            let p = self.val(format!("getelementptr inbounds {ety}, ptr {env}, i32 0, i32 {}", i + 2));
            self.emit(format!("store {ty} {v}, ptr {p}"));
        }
        let a = self.val(format!("insertvalue {{ptr, ptr}} {{ptr {thunk}, ptr null}}, ptr {env}, 1"));
        a
    }

    /// `gthunk.G(env, params..., site)`: the code pointer of `G`'s function values.
    fn emit_thunk(&mut self, g: FuncId) {
        let m = self.m;
        let gf = m.func(g);
        let saved = self.begin_fn();
        let prev = (self.cur, self.cur_file, self.cur_span);
        self.cur = Some(g);
        let np = gf.nparams as usize;
        let mut params = vec!["ptr %env".to_string()];
        let mut args = Vec::new();
        for i in 0..np {
            let t = gf.locals[i].ty;
            let ty = self.ty(t);
            params.push(format!("{ty} %p{i}"));
            if self.conv.param_owned(g, i) {
                self.dup_val(t, &format!("%p{i}"));
            }
            args.push(format!("{ty} %p{i}"));
        }
        params.push("ptr %site".into());
        if gf.ncaptures > 0 {
            let (ety, size) = self.env_type(g);
            for (i, t) in gf.capture_types().collect::<Vec<_>>().into_iter().enumerate() {
                let ty = self.ty(t);
                let p = self.val(format!("getelementptr inbounds {ety}, ptr %env, i32 0, i32 {}", i + 2));
                let v = self.val(format!("load {ty}, ptr {p}"));
                args.push(format!("{ty} {v}"));
            }
            // The capture block's destructor.
            let saved2 = self.begin_fn();
            for (i, t) in gf.capture_types().collect::<Vec<_>>().into_iter().enumerate() {
                if self.managed(t) {
                    let p = self.val(format!("getelementptr inbounds {ety}, ptr %env, i32 0, i32 {}", i + 2));
                    self.drop_at(t, &p);
                }
            }
            self.emit(format!("call void @glass_rt_free(ptr %env, i64 {size})"));
            self.emit("ret void");
            self.end_fn(&format!("define internal void @\"genvdrop.{}\"(ptr %env)", g.0), saved2);
        }
        if self.needs_site[g.index()] {
            args.push("ptr %site".into());
        }
        let ret = self.ty(gf.ret);
        let name = self.names[g.index()].clone();
        let r = self.val(format!("call {ret} {name}({})", args.join(", ")));
        self.emit(format!("ret {ret} {r}"));
        self.end_fn(&format!("define internal {ret} @\"gthunk.{}\"({})", g.0, params.join(", ")), saved);
        (self.cur, self.cur_file, self.cur_span) = prev;
    }

    // ---- rvalues ----

    /// The type an rvalue produces (for `Eval`).
    pub fn rvalue_type(&mut self, rv: &Rvalue) -> TypeId {
        match rv {
            Rvalue::Call(g, _) => self.m.func(*g).ret,
            Rvalue::CallClosure(c, _) => match self.op_ty(c).map(|t| self.lay.types.get(t).clone()) {
                Some(Type::Fn { ret, .. }) => ret,
                _ => TypeId::UNIT,
            },
            Rvalue::Intrinsic(i, args) => {
                let tys: Vec<TypeId> = args.iter().map(|a| self.op_ty(a).unwrap_or(TypeId::UNIT)).collect();
                match i.signature(&mut self.lay.types, &tys) {
                    Ok(Some(t)) => t,
                    _ => TypeId::UNIT,
                }
            }
            Rvalue::Use(o) | Rvalue::Dbg(o, _) => self.op_ty(o).unwrap_or(TypeId::UNIT),
            Rvalue::Read(p) => place_type(&self.lay.types, self.m.func(self.cur.expect("fn")), p),
            Rvalue::Interp(_) => TypeId::STRING,
            Rvalue::Tag(_) => TypeId::INT,
            Rvalue::Struct(t, _) | Rvalue::Variant(t, _, _) | Rvalue::List(t, _) | Rvalue::Map(t, _) => *t,
            Rvalue::Chain(c) => crate::chain::chain_result_type(self, c),
            _ => TypeId::UNIT,
        }
    }

    /// Evaluates `rv` (of type `t`). The result is owned, except that `Use` and `Read` into
    /// a `borrowed` destination alias their source.
    fn rvalue(&mut self, plan: &FnPlan, rv: &Rvalue, t: TypeId, borrowed: bool) -> String {
        match rv {
            Rvalue::Use(o) => self.operand(plan, o, t, if borrowed { Mode::Borrow } else { Mode::Consume }),
            Rvalue::Read(p) => {
                let ptr = self.place_ptr(plan, p, false, None);
                let ty = self.ty(t);
                let v = self.val(format!("load {ty}, ptr {ptr}{}", tbaa_val(&ty)));
                if !borrowed {
                    self.dup_val(t, &v);
                }
                v
            }
            Rvalue::Unary(op, a) => {
                let at = self.op_ty(a).unwrap_or(t);
                let v = self.operand(plan, a, at, Mode::Borrow);
                match op {
                    UnOp::NegInt => {
                        let r = self.val(format!("call {{i64, i1}} @llvm.ssub.with.overflow.i64(i64 0, i64 {v})"));
                        self.overflow_check(&r, 7, &v, "0")
                    }
                    UnOp::NegFloat => self.val(format!("fneg double {v}")),
                    UnOp::Not => self.val(format!("xor i1 {v}, true")),
                    UnOp::BitNot => self.val(format!("xor i64 {v}, -1")),
                }
            }
            Rvalue::Binary(op, a, b) => {
                let at = self.op_ty(a).or_else(|| self.op_ty(b)).unwrap_or(t);
                let at = if matches!(op, BinOp::ConcatStr) { TypeId::STRING } else { at };
                let bt = if matches!(op, BinOp::Shl | BinOp::Shr) { TypeId::INT } else { at };
                let lmode = if matches!(op, BinOp::ConcatStr | BinOp::ConcatList) { Mode::Consume } else { Mode::Borrow };
                let x = self.operand(plan, a, at, lmode);
                let y = self.operand(plan, b, bt, Mode::Borrow);
                self.binary(*op, at, &x, &y)
            }
            Rvalue::Tuple(xs) | Rvalue::Struct(_, xs) => {
                let fields: Vec<TypeId> = match self.lay.types.get(t).clone() {
                    Type::Tuple(fs) => fs,
                    Type::Struct(_) => self.lay.types.struct_def(t).fields.iter().map(|f| f.ty).collect(),
                    _ => Vec::new(),
                };
                let ty = self.ty(t);
                let mut acc = "poison".to_string();
                for (i, (x, ft)) in xs.iter().zip(fields).enumerate() {
                    let v = self.operand(plan, x, ft, Mode::Consume);
                    let fty = self.ty(ft);
                    acc = self.val(format!("insertvalue {ty} {acc}, {fty} {v}, {i}"));
                }
                if xs.is_empty() {
                    return "zeroinitializer".into();
                }
                acc
            }
            Rvalue::Variant(et, k, xs) => {
                let fields: Vec<TypeId> = self.lay.types.enum_def(*et).variants[*k as usize].fields.iter().map(|f| f.ty).collect();
                let mut vals = Vec::new();
                for (x, ft) in xs.iter().zip(fields) {
                    vals.push((ft, self.operand(plan, x, ft, Mode::Consume)));
                }
                self.build_variant(*et, *k, &vals)
            }
            Rvalue::List(lt, xs) => {
                let et = self.lay.types.list_elem(*lt).unwrap_or(TypeId::UNIT);
                let mut vals = Vec::new();
                for x in xs {
                    vals.push(self.operand(plan, x, et, Mode::Consume));
                }
                self.build_list(et, &vals)
            }
            Rvalue::Map(mt, kvs) => {
                let (kt, vt) = self.lay.types.map_parts(*mt).unwrap_or((TypeId::UNIT, TypeId::UNIT));
                let slot = self.alloca("ptr");
                self.emit(format!("store ptr null, ptr {slot}"));
                let (kty, vty) = (self.ty(kt), self.ty(vt));
                let (kti, vti) = (self.ti(kt), self.ti(vt));
                let flag = self.alloca("i8");
                for (k, v) in kvs {
                    let kv = self.operand(plan, k, kt, Mode::Borrow);
                    let vv = self.operand(plan, v, vt, Mode::Consume);
                    let kp = self.spill(&kty, &kv);
                    let p = self.val(format!(
                        "call ptr @glass_rt_map_slot(ptr {slot}, ptr {kp}, i1 true, ptr {flag}, ptr {kti}, ptr {vti}, ptr null)"
                    ));
                    if self.managed(vt) {
                        let ins = self.val(format!("load i8, ptr {flag}"));
                        let ins1 = self.val(format!("icmp ne i8 {ins}, 0"));
                        let (lold, lnew) = (self.label(), self.label());
                        self.emit(format!("br i1 {ins1}, label %{lnew}, label %{lold}"));
                        self.start(&lold);
                        self.drop_at(vt, &p);
                        self.emit(format!("br label %{lnew}"));
                        self.start(&lnew);
                    }
                    self.emit(format!("store {vty} {vv}, ptr {p}"));
                }
                self.val(format!("load ptr, ptr {slot}"))
            }
            Rvalue::Closure(g, caps) => self.closure(plan, *g, caps),
            Rvalue::Call(g, args) => self.call_direct(plan, *g, args, None),
            Rvalue::CallClosure(c, args) => {
                let ft = self.op_ty(c).unwrap_or(TypeId::UNIT);
                let ptys: Vec<TypeId> = match self.lay.types.get(ft) {
                    Type::Fn { params, .. } => params.clone(),
                    _ => Vec::new(),
                };
                let fv = self.operand(plan, c, ft, Mode::Borrow);
                let mut vals = Vec::new();
                for (a, pt) in args.iter().zip(ptys) {
                    let v = self.operand(plan, a, pt, Mode::Borrow);
                    let ty = self.ty(pt);
                    vals.push((ty, v));
                }
                self.call_fn_value(ft, &fv, &vals)
            }
            Rvalue::Intrinsic(i, args) => self.intrinsic(plan, *i, args, t),
            Rvalue::Chain(c) => crate::chain::emit_chain(self, plan, c, t),
            Rvalue::Interp(parts) => {
                let sb = self.new_sb();
                for p in parts {
                    match p {
                        InterpPart::Lit(s) => {
                            let g = self.bytes_global(s.as_bytes());
                            self.emit(format!("call void @glass_rt_sb_lit(ptr {sb}, ptr {g}, i64 {})", s.len()));
                        }
                        InterpPart::Show(o) => {
                            let ot = self.op_ty(o).unwrap_or(TypeId::STRING);
                            let v = self.operand(plan, o, ot, Mode::Borrow);
                            self.show_val(ot, &sb, &v, true);
                        }
                    }
                }
                self.val(format!("call {{i64, i64}} @glass_rt_sb_finish(ptr {sb})"))
            }
            Rvalue::Tag(o) => {
                let ot = self.op_ty(o).unwrap_or(t);
                let v = self.operand(plan, o, ot, Mode::Borrow);
                let ty = self.ty(ot);
                let tag = self.val(format!("extractvalue {ty} {v}, 0"));
                self.val(format!("zext i32 {tag} to i64"))
            }
            Rvalue::Spawn { scope, body } => self.spawn(plan, scope, body, t),
            Rvalue::Dbg(o, text) => {
                let v = self.operand(plan, o, t, Mode::Consume);
                let sb = self.new_sb();
                let f = self.cur_file.map(|f| self.m.file(f).clone());
                let loc = match f {
                    Some(file) => format!("{}:{}", file.name, file.position(self.cur_span.start).line),
                    None => self.m.func(self.cur.expect("fn")).name.clone(),
                };
                let head = format!("{loc}: {text} = ");
                let g = self.bytes_global(head.as_bytes());
                self.emit(format!("call void @glass_rt_sb_lit(ptr {sb}, ptr {g}, i64 {})", head.len()));
                self.show_val(t, &sb, &v, false);
                self.emit(format!("call void @glass_rt_sb_eprint(ptr {sb})"));
                v
            }
        }
    }

    /// Panics with `op`'s message when the `{i64, i1}` result `r` overflowed; returns the
    /// value.
    pub fn overflow_check(&mut self, r: &str, op: u32, a: &str, b: &str) -> String {
        let o = self.val(format!("extractvalue {{i64, i1}} {r}, 1"));
        let (lp, lc) = (self.label(), self.label());
        self.emit(format!("br i1 {o}, label %{lp}, label %{lc}, !prof !0"));
        self.start(&lp);
        let site = self.site();
        self.emit(format!("call void @glass_rt_panic_int(i32 {op}, i64 {a}, i64 {b}, ptr {site}) noreturn cold"));
        self.emit("unreachable");
        self.start(&lc);
        self.val(format!("extractvalue {{i64, i1}} {r}, 0"))
    }

    /// Panics with `op` on `a`, `b` when `bad` holds.
    pub fn int_guard(&mut self, bad: &str, op: u32, a: &str, b: &str) {
        let (lp, lc) = (self.label(), self.label());
        self.emit(format!("br i1 {bad}, label %{lp}, label %{lc}, !prof !0"));
        self.start(&lp);
        let site = self.site();
        self.emit(format!("call void @glass_rt_panic_int(i32 {op}, i64 {a}, i64 {b}, ptr {site}) noreturn cold"));
        self.emit("unreachable");
        self.start(&lc);
    }

    /// `x op y` where both have type `t` (the left of a shift; the right is an Int).
    pub fn binary(&mut self, op: BinOp, t: TypeId, x: &str, y: &str) -> String {
        use BinOp::*;
        match op {
            AddInt => {
                let r = self.val(format!("call {{i64, i1}} @llvm.sadd.with.overflow.i64(i64 {x}, i64 {y})"));
                self.overflow_check(&r, 0, x, y)
            }
            SubInt => {
                let r = self.val(format!("call {{i64, i1}} @llvm.ssub.with.overflow.i64(i64 {x}, i64 {y})"));
                self.overflow_check(&r, 1, x, y)
            }
            MulInt => {
                let r = self.val(format!("call {{i64, i1}} @llvm.smul.with.overflow.i64(i64 {x}, i64 {y})"));
                self.overflow_check(&r, 2, x, y)
            }
            DivInt => {
                let z = self.val(format!("icmp eq i64 {y}, 0"));
                let m1 = self.val(format!("icmp eq i64 {y}, -1"));
                let mn = self.val(format!("icmp eq i64 {x}, -9223372036854775808"));
                let ov = self.val(format!("and i1 {m1}, {mn}"));
                let bad = self.val(format!("or i1 {z}, {ov}"));
                self.int_guard(&bad, 3, x, y);
                self.val(format!("sdiv i64 {x}, {y}"))
            }
            RemInt => {
                let z = self.val(format!("icmp eq i64 {y}, 0"));
                self.int_guard(&z, 4, x, y);
                let m1 = self.val(format!("icmp eq i64 {y}, -1"));
                let d = self.val(format!("select i1 {m1}, i64 1, i64 {y}"));
                self.val(format!("srem i64 {x}, {d}"))
            }
            Shl | Shr => {
                let bad = self.val(format!("icmp ugt i64 {y}, 63"));
                self.int_guard(&bad, if op == Shl { 5 } else { 6 }, x, y);
                self.val(format!("{} i64 {x}, {y}", if op == Shl { "shl" } else { "ashr" }))
            }
            BitAnd => self.val(format!("and i64 {x}, {y}")),
            BitOr => self.val(format!("or i64 {x}, {y}")),
            BitXor => self.val(format!("xor i64 {x}, {y}")),
            EqInt | NeInt | LtInt | LeInt | GtInt | GeInt => {
                let c = match op {
                    EqInt => "eq",
                    NeInt => "ne",
                    LtInt => "slt",
                    LeInt => "sle",
                    GtInt => "sgt",
                    _ => "sge",
                };
                self.val(format!("icmp {c} i64 {x}, {y}"))
            }
            AddFloat => self.val(format!("fadd double {x}, {y}")),
            SubFloat => self.val(format!("fsub double {x}, {y}")),
            MulFloat => self.val(format!("fmul double {x}, {y}")),
            DivFloat => self.val(format!("fdiv double {x}, {y}")),
            RemFloat => self.val(format!("frem double {x}, {y}")),
            EqFloat | NeFloat | LtFloat | LeFloat | GtFloat | GeFloat => {
                let c = match op {
                    EqFloat => "oeq",
                    NeFloat => "une",
                    LtFloat => "olt",
                    LeFloat => "ole",
                    GtFloat => "ogt",
                    _ => "oge",
                };
                self.val(format!("fcmp {c} double {x}, {y}"))
            }
            Eq => self.eq_val(t, x, y),
            Ne => {
                let e = self.eq_val(t, x, y);
                self.val(format!("xor i1 {e}, true"))
            }
            Lt | Le | Gt | Ge => {
                let c = self.cmp_val(t, x, y, false);
                match op {
                    Lt => self.val(format!("icmp eq i32 {c}, -1")),
                    Gt => self.val(format!("icmp eq i32 {c}, 1")),
                    Le => {
                        let a = self.val(format!("icmp eq i32 {c}, -1"));
                        let b = self.val(format!("icmp eq i32 {c}, 0"));
                        self.val(format!("or i1 {a}, {b}"))
                    }
                    _ => {
                        let a = self.val(format!("icmp eq i32 {c}, 1"));
                        let b = self.val(format!("icmp eq i32 {c}, 0"));
                        self.val(format!("or i1 {a}, {b}"))
                    }
                }
            }
            ConcatStr => self.val(format!("call {{i64, i64}} @glass_rt_str_concat({{i64, i64}} {x}, {{i64, i64}} {y})")),
            ConcatList => {
                let et = self.lay.types.list_elem(t).unwrap_or(TypeId::UNIT);
                let ti = self.ti(et);
                self.val(format!("call ptr @glass_rt_list_concat(ptr {x}, ptr {y}, ptr {ti})"))
            }
            // Both operands borrowed: a fresh value.
            ConcatBytes => self.val(format!("call ptr @glass_rt_bytes_concat(ptr {x}, ptr {y})")),
        }
    }

    // ---- aggregates ----

    /// An enum value of variant `k` with owned field values.
    pub fn build_variant(&mut self, et: TypeId, k: u32, vals: &[(TypeId, String)]) -> String {
        let ty = self.ty(et);
        let el = self.lay.enum_layout(et);
        let v = &el.variants[k as usize];
        let tmp = self.alloca(&ty);
        self.emit(format!("store {ty} zeroinitializer, ptr {tmp}"));
        let tagp = self.val(format!("getelementptr inbounds {ty}, ptr {tmp}, i32 0, i32 0"));
        self.emit(format!("store i32 {k}, ptr {tagp}"));
        let pay = self.val(format!("getelementptr inbounds {ty}, ptr {tmp}, i32 0, i32 1"));
        if v.boxed {
            let size = self.lay.box_size(et, k as usize);
            let b = self.val(format!("call ptr @glass_rt_alloc(i64 {size})"));
            self.emit(format!("store i64 1, ptr {b}"));
            for (i, (ft, fv)) in vals.iter().enumerate() {
                let fty = self.ty(*ft);
                let p = self.val(format!("getelementptr inbounds {}, ptr {b}, i32 0, i32 1, i32 {i}", v.box_ty));
                self.emit(format!("store {fty} {fv}, ptr {p}"));
            }
            self.emit(format!("store ptr {b}, ptr {pay}"));
        } else {
            for (i, (ft, fv)) in vals.iter().enumerate() {
                let fty = self.ty(*ft);
                let p = self.val(format!("getelementptr inbounds {}, ptr {pay}, i32 0, i32 {i}", v.ty));
                self.emit(format!("store {fty} {fv}, ptr {p}"));
            }
        }
        self.val(format!("load {ty}, ptr {tmp}"))
    }

    /// `Option[T]` values.
    pub fn some(&mut self, ot: TypeId, inner: TypeId, v: &str) -> String {
        self.build_variant(ot, 1, &[(inner, v.to_string())])
    }

    /// A list of owned values.
    pub fn build_list(&mut self, et: TypeId, vals: &[String]) -> String {
        if vals.is_empty() {
            return "@glass_rt_empty_list".into();
        }
        let ti = self.ti(et);
        let ety = self.ty(et);
        let l = self.val(format!("call ptr @glass_rt_list_alloc(i64 {}, ptr {ti})", vals.len()));
        for (i, v) in vals.iter().enumerate() {
            let p = self.val(format!("getelementptr inbounds {{i64, i64, i64, [0 x {ety}]}}, ptr {l}, i64 0, i32 3, i64 {i}"));
            self.emit(format!("store {ety} {v}, ptr {p}{}", tbaa_val(&ety)));
        }
        let lp = self.val(format!("getelementptr inbounds i64, ptr {l}, i64 1"));
        self.emit(format!("store i64 {}, ptr {lp}{TBAA_HDR}", vals.len()));
        l
    }

    /// Pointer to field `fi` of variant `k` of the enum stored at `p` (making a boxed
    /// payload unique first when `mutate`).
    pub fn variant_field_ptr(&mut self, et: TypeId, p: &str, k: u32, fi: u32, mutate: bool) -> String {
        let ty = self.ty(et);
        let el = self.lay.enum_layout(et);
        let v = el.variants[k as usize].clone();
        let pay = self.val(format!("getelementptr inbounds {ty}, ptr {p}, i32 0, i32 1"));
        if v.boxed {
            let b = if mutate {
                let h = self.helper(Helper::BoxUnique(k), et);
                self.val(format!("call ptr {h}(ptr {pay})"))
            } else {
                self.val(format!("load ptr, ptr {pay}"))
            };
            self.val(format!("getelementptr inbounds {}, ptr {b}, i32 0, i32 1, i32 {fi}", v.box_ty))
        } else {
            self.val(format!("getelementptr inbounds {}, ptr {pay}, i32 0, i32 {fi}", v.ty))
        }
    }

    /// Pointer to item `i` of the list `l` (no bounds check).
    pub fn item_ptr(&mut self, et: TypeId, l: &str, i: &str) -> String {
        let ety = self.ty(et);
        self.val(format!("getelementptr inbounds {{i64, i64, i64, [0 x {ety}]}}, ptr {l}, i64 0, i32 3, i64 {i}"))
    }

    pub fn list_len(&mut self, l: &str) -> String {
        let lp = self.val(format!("getelementptr inbounds i64, ptr {l}, i64 1"));
        self.val(format!("load i64, ptr {lp}{TBAA_HDR}"))
    }

    /// Copies the collection pointer in `slot` to a fresh temporary slot for a runtime call
    /// that may replace it; [`Cg::slot_back`] stores the result back. The local holding
    /// the collection never has its address taken, so LLVM keeps it in a register.
    pub fn tmp_slot(&mut self, slot: &str) -> String {
        let tmp = self.alloca("ptr");
        let v = self.val(format!("load ptr, ptr {slot}"));
        self.emit(format!("store ptr {v}, ptr {tmp}"));
        tmp
    }

    pub fn slot_back(&mut self, tmp: &str, slot: &str) {
        let v = self.val(format!("load ptr, ptr {tmp}"));
        self.emit(format!("store ptr {v}, ptr {slot}"));
    }

    /// Makes the list in `slot` unique (copy-on-write).
    pub fn list_make_unique(&mut self, et: TypeId, slot: &str) {
        let l = self.val(format!("load ptr, ptr {slot}{}", tbaa_val("ptr")));
        let rc = self.val(format!("load i64, ptr {l}{TBAA_HDR}"));
        let shared = self.val(format!("icmp ne i64 {rc}, 1"));
        let (ls, ld) = (self.label(), self.label());
        self.emit(format!("br i1 {shared}, label %{ls}, label %{ld}, !prof !0"));
        self.start(&ls);
        let ti = self.ti(et);
        let n = self.list_len(&l);
        let tmp = self.tmp_slot(slot);
        self.emit(format!("call void @glass_rt_list_unique(ptr {tmp}, ptr {ti})"));
        self.slot_back(&tmp, slot);
        // Tell LLVM what the copy looks like (count 1, same length): these stores change
        // nothing, but later checks of the same list then fold away.
        let nl = self.val(format!("load ptr, ptr {tmp}"));
        self.emit(format!("store i64 1, ptr {nl}{TBAA_HDR}"));
        let lp = self.val(format!("getelementptr inbounds i64, ptr {nl}, i64 1"));
        self.emit(format!("store i64 {n}, ptr {lp}{TBAA_HDR}"));
        self.emit(format!("br label %{ld}"));
        self.start(&ld);
    }

    /// Bounds check of `i` against the list `l`; returns the item pointer.
    pub fn checked_item_ptr(&mut self, et: TypeId, l: &str, i: &str) -> String {
        let len = self.list_len(l);
        let bad = self.val(format!("icmp uge i64 {i}, {len}"));
        let (lp, lc) = (self.label(), self.label());
        self.emit(format!("br i1 {bad}, label %{lp}, label %{lc}, !prof !0"));
        self.start(&lp);
        let site = self.site();
        self.emit(format!("call void @glass_rt_panic_list_index(i64 {i}, i64 {len}, ptr {site}) noreturn cold"));
        self.emit("unreachable");
        self.start(&lc);
        self.item_ptr(et, l, i)
    }

    /// The address of a place. With `mutate`, every container on the path is made unique
    /// first; a final `Key` then inserts when `inserted` is given (the flag is set to 1 for
    /// a new entry) and panics on a missing key otherwise.
    pub fn place_ptr(&mut self, plan: &FnPlan, p: &Place, mutate: bool, inserted: Option<&str>) -> String {
        let mut ptr = format!("%l{}", p.base.0);
        let mut t = self.local_ty(p.base);
        let n = p.proj.len();
        for (j, pr) in p.proj.iter().enumerate() {
            let last = j + 1 == n;
            match pr {
                Proj::Field(i) => {
                    let ty = self.ty(t);
                    ptr = self.val(format!("getelementptr inbounds {ty}, ptr {ptr}, i32 0, i32 {i}"));
                    t = field_type(&self.lay.types, t, *i);
                }
                Proj::VariantField { variant, field } => {
                    ptr = self.variant_field_ptr(t, &ptr, *variant, *field, mutate);
                    t = self.lay.types.enum_def(t).variants[*variant as usize].fields[*field as usize].ty;
                }
                Proj::Index(o) => {
                    let et = self.lay.types.list_elem(t).unwrap_or(TypeId::UNIT);
                    let i = self.operand(plan, o, TypeId::INT, Mode::Borrow);
                    if mutate {
                        self.list_make_unique(et, &ptr);
                    }
                    let l = self.val(format!("load ptr, ptr {ptr}"));
                    ptr = self.checked_item_ptr(et, &l, &i);
                    t = et;
                }
                Proj::Key(o) => {
                    let (kt, vt) = self.lay.types.map_parts(t).unwrap_or((TypeId::UNIT, TypeId::UNIT));
                    let kv = self.operand(plan, o, kt, Mode::Borrow);
                    let kty = self.ty(kt);
                    let kp = self.spill(&kty, &kv);
                    let (kti, vti) = (self.ti(kt), self.ti(vt));
                    let site = self.site();
                    if mutate {
                        let (ins, flag) = match (last, inserted) {
                            (true, Some(f)) => ("true", f.to_string()),
                            _ => ("false", "null".to_string()),
                        };
                        let tmp = self.tmp_slot(&ptr);
                        let vp = self.val(format!(
                            "call ptr @glass_rt_map_slot(ptr {tmp}, ptr {kp}, i1 {ins}, ptr {flag}, ptr {kti}, ptr {vti}, ptr {site})"
                        ));
                        self.slot_back(&tmp, &ptr);
                        ptr = vp;
                    } else {
                        let m = self.val(format!("load ptr, ptr {ptr}"));
                        let r = self.val(format!("call ptr @glass_rt_map_find(ptr {m}, ptr {kp})"));
                        let miss = self.val(format!("icmp eq ptr {r}, null"));
                        let (lp, lc) = (self.label(), self.label());
                        self.emit(format!("br i1 {miss}, label %{lp}, label %{lc}, !prof !0"));
                        self.start(&lp);
                        self.emit(format!("call void @glass_rt_panic_missing_key(ptr {kp}, ptr {kti}, ptr {site}) noreturn cold"));
                        self.emit("unreachable");
                        self.start(&lc);
                        ptr = r;
                    }
                    t = vt;
                }
            }
        }
        ptr
    }
}

/// The type of field `i` of a struct or tuple.
pub fn field_type(types: &TypeTable, t: TypeId, i: u32) -> TypeId {
    match types.get(t) {
        Type::Tuple(fs) => fs[i as usize],
        Type::Struct(_) => types.struct_def(t).fields[i as usize].ty,
        _ => TypeId::UNIT,
    }
}

/// The type of the value at a place.
pub fn place_type(types: &TypeTable, f: &Function, p: &Place) -> TypeId {
    let mut t = f.locals[p.base.index()].ty;
    for pr in &p.proj {
        t = match pr {
            Proj::Field(i) => field_type(types, t, *i),
            Proj::VariantField { variant, field } => types.enum_def(t).variants[*variant as usize].fields[*field as usize].ty,
            Proj::Index(_) => types.list_elem(t).unwrap_or(TypeId::UNIT),
            Proj::Key(_) => types.map_parts(t).map(|(_, v)| v).unwrap_or(TypeId::UNIT),
        };
    }
    t
}

impl FnPlan {
    pub fn empty() -> FnPlan {
        FnPlan { class: Vec::new(), live_in: Vec::new(), live_out: Vec::new(), live_after: Vec::new() }
    }
}

#[allow(dead_code)]
fn _unused(_: BitSet) {}
