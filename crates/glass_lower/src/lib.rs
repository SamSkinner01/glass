//! Lowering from the checked syntax tree ([`glass_check::Checked`]) to [`glass_ir`].
//!
//! # Architecture
//!
//! * **Demand-driven monomorphization.** Lowering starts from the roots (`main` for
//!   `glass run`, every test for `glass test`) and declares a function instance the first
//!   time a call or function value needs it. An instance is keyed by the item and its
//!   lowered type arguments (impl generics first), so `biggest[Int]` and `biggest[String]`
//!   are two IR functions. Bodies are built later from a worklist ([`Job`]), with the
//!   checker's types substituted by the instance's type arguments.
//! * **Types** are lowered on demand too: a generic struct or enum gets one IR type per
//!   instantiation, std types reuse [`glass_ir::TypeTable::std`] (so the runtime recognizes
//!   them), `Range` values are `(Int, Int, Bool)` tuples, and `Never` and unresolved types
//!   become `()`.
//! * **Lambdas** become IR functions with captures (the checker's capture list, plus the
//!   innermost `scope` handle when the lambda spawns). `spawn e` becomes a zero-parameter
//!   lambda over the bindings `e` mentions.
//! * **Contracts**: `requires` is checked at the callee's entry (the VM blames the caller),
//!   `ensures` at a shared exit block (with `old(...)` values saved on entry), and struct
//!   invariants after literals, field writes and `var self` methods.
//! * **Chains** of pure collection calls fuse into one [`glass_ir::Chain`] (PROMPT.md §6).
//!
//! In debug builds every module is checked with [`glass_ir::verify`].

mod calls;
mod chain;
mod expr;
mod func;
mod pat;
mod types;

use glass_check::{Checked, ItemId, ItemKind, ModId, Ty};
use glass_diag::{SourceFile, Span};
use glass_ir::{FileId, FuncId, Module, TypeId};
use rustc_hash::FxHashMap;
use std::collections::VecDeque;
use std::sync::Arc;

/// What the module is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    /// `glass run`: `main` and what it reaches; tests are left out.
    Run,
    /// `glass test`: every test of the root package (and what they reach).
    Test,
}

#[derive(Clone, Debug)]
pub struct LowerOptions {
    pub target: Target,
    /// Check `ensures` clauses (dev and test builds; release builds skip them).
    pub check_ensures: bool,
    /// Check `requires` clauses and struct invariants (off only with `--contracts=none`).
    /// A test's own `requires`, which filters generated inputs, is always kept.
    pub check_requires: bool,
}

impl LowerOptions {
    pub fn run() -> LowerOptions {
        LowerOptions { target: Target::Run, check_ensures: true, check_requires: true }
    }

    pub fn test() -> LowerOptions {
        LowerOptions { target: Target::Test, check_ensures: true, check_requires: true }
    }
}

/// A construct the lowering can't handle (an internal limitation, not a user error).
#[derive(Clone, Debug)]
pub struct LowerError {
    pub message: String,
    pub file: Option<Arc<SourceFile>>,
    pub span: Span,
}

impl std::fmt::Display for LowerError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match &self.file {
            Some(file) => {
                let p = file.position(self.span.start);
                write!(f, "{}:{}:{}: {}", file.name, p.line, p.col, self.message)
            }
            None => write!(f, "{}", self.message),
        }
    }
}

/// Lowers a checked program without errors.
pub fn lower(checked: &Checked, opts: &LowerOptions) -> Result<Module, LowerError> {
    if checked.error_count() > 0 {
        return Err(LowerError { message: "the program has errors".into(), file: None, span: Span::default() });
    }
    let mut st = State::new(checked, opts.clone());
    let mut m = Module::new();
    match opts.target {
        Target::Run => {
            let Some(entry) = find_main(checked) else {
                return Err(LowerError { message: "the program has no `fn main`".into(), file: None, span: Span::default() });
            };
            let f = st.fn_instance(&mut m, entry, &[]);
            m.main = Some(f);
        }
        Target::Test => {
            let prog = &checked.program;
            for item in &prog.items[prog.std_items..] {
                if let ItemKind::Test(_) = item.kind {
                    if prog.module(item.module).report && !prog.module(item.module).is_std {
                        st.declare_test(&mut m, item.id);
                    }
                }
            }
        }
    }
    st.drain(&mut m)?;
    if let Some(e) = st.error.take() {
        return Err(e);
    }
    if cfg!(debug_assertions) {
        if let Err(errs) = glass_ir::verify(&m) {
            let msgs: Vec<String> = errs.iter().take(20).map(|e| format!("{}: {}", e.func_name, e.message)).collect();
            return Err(LowerError {
                message: format!("internal error: the lowered IR doesn't verify:\n{}", msgs.join("\n")),
                file: None,
                span: Span::default(),
            });
        }
    }
    Ok(m)
}

/// The program's `fn main` (in the root package).
pub fn find_main(c: &Checked) -> Option<ItemId> {
    let prog = &c.program;
    prog.items[prog.std_items..]
        .iter()
        .find(|it| {
            let m = prog.module(it.module);
            m.report && !m.is_std && matches!(&it.kind, ItemKind::Fn(f) if f.is_main)
        })
        .map(|it| it.id)
}

/// Work left to do: bodies of declared functions.
pub(crate) enum Job<'c> {
    /// A function or method instance.
    Fn { item: ItemId, subst: Vec<Ty>, func: FuncId },
    /// A lambda (or a `spawn` body) inside `item`'s body.
    Lambda(Box<func::LambdaJob<'c>>),
    /// A wrapper for a std function used as a value.
    StdValue { item: ItemId, func: FuncId },
    /// One invariant clause of a struct instance: `fn(T) -> Bool`.
    Invariant { item: ItemId, subst: Vec<Ty>, clause: usize, func: FuncId },
    /// A test body, and its `requires` filter.
    Test { item: ItemId, func: FuncId, requires: Option<FuncId> },
}

/// Lowering state shared by all function bodies.
pub(crate) struct State<'c> {
    pub c: &'c Checked,
    pub opts: LowerOptions,
    pub files: FxHashMap<ModId, FileId>,
    /// ADT instances: (item, lowered type args) → IR type.
    pub adts: FxHashMap<(ItemId, Vec<TypeId>), TypeId>,
    /// Function instances.
    pub fns: FxHashMap<(ItemId, Vec<TypeId>), FuncId>,
    /// Wrappers for std functions used as values.
    pub std_values: FxHashMap<(ItemId, Vec<TypeId>), FuncId>,
    /// The `Range` tuple type.
    pub range_ty: Option<TypeId>,
    pub queue: VecDeque<Job<'c>>,
    /// Lambda counters per enclosing function name.
    pub lambda_names: FxHashMap<String, u32>,
    /// The module whose items are named without their module prefix.
    pub main_module: Option<ModId>,
    pub error: Option<LowerError>,
}

impl<'c> State<'c> {
    fn new(c: &'c Checked, opts: LowerOptions) -> State<'c> {
        let prog = &c.program;
        let main_module = find_main(c)
            .map(|e| prog.item(e).module)
            .or_else(|| prog.modules.iter().find(|m| m.report && !m.is_std).map(|m| m.id));
        State {
            c,
            opts,
            files: FxHashMap::default(),
            adts: FxHashMap::default(),
            fns: FxHashMap::default(),
            std_values: FxHashMap::default(),
            range_ty: None,
            queue: VecDeque::new(),
            lambda_names: FxHashMap::default(),
            main_module,
            error: None,
        }
    }

    pub fn fail(&mut self, message: impl Into<String>, module: Option<ModId>, span: Span) {
        if self.error.is_none() {
            let file = module.map(|m| self.c.program.module(m).file.clone());
            self.error = Some(LowerError { message: message.into(), file, span });
        }
    }

    pub fn file_of(&mut self, m: &mut Module, module: ModId) -> FileId {
        if let Some(f) = self.files.get(&module) {
            return *f;
        }
        let f = m.add_file(self.c.program.module(module).file.clone());
        self.files.insert(module, f);
        f
    }

    /// The display name of an item: unqualified in the main module.
    pub fn item_name(&self, item: ItemId) -> String {
        let prog = &self.c.program;
        let it = prog.item(item);
        if Some(it.module) == self.main_module {
            let mname = &prog.module(it.module).name;
            if let Some(rest) = it.qualified.strip_prefix(mname.as_str()).and_then(|r| r.strip_prefix('.')) {
                return rest.to_string();
            }
        }
        it.qualified.clone()
    }

    fn drain(&mut self, m: &mut Module) -> Result<(), LowerError> {
        while let Some(job) = self.queue.pop_front() {
            if self.error.is_some() {
                break;
            }
            match job {
                Job::Fn { item, subst, func } => func::build_fn(self, m, item, &subst, func),
                Job::Lambda(j) => func::build_lambda(self, m, *j),
                Job::Invariant { item, subst, clause, func } => func::build_invariant(self, m, item, &subst, clause, func),
                Job::Test { item, func, requires } => func::build_test(self, m, item, func, requires),
                Job::StdValue { item, func } => func::build_std_value(self, m, item, func),
            }
        }
        match self.error.take() {
            Some(e) => Err(e),
            None => Ok(()),
        }
    }
}
