//! The Glass checker (PROMPT.md §9, Phase 2): name resolution, signature
//! tables, bidirectional type checking, effects, exhaustiveness and the
//! other static rules, producing diagnostics and a fully typed program for
//! IR lowering.
//!
//! # Entry points
//!
//! - [`check_source`]: one file without a package (only `std` imports).
//! - [`check_package`]: a package directory, its dependencies through
//!   `glass_pkg` (offline).
//! - [`check_path`]: what `glass check PATH` does: a package directory, a
//!   file inside a package (the package is checked, diagnostics are kept for
//!   that file), or a lone file.
//! - [`check_modules`]: the core, for callers that bring their own modules
//!   and import resolution (the language server, tests).
//!
//! All of them return a [`Checked`]: the [`Program`] (signature tables),
//! one [`Body`] per checked item, and the diagnostics, sorted by file and
//! position.
//!
//! # Passes
//!
//! 1. `collect`: declares every item, resolves `use` lines and builds the
//!    signature tables from headers only (§5.2): function signatures,
//!    struct and enum definitions, constants (literal values only), impls.
//!    The standard library's tables come from the `glass-outline` blocks of
//!    `docs/STDLIB.md`, embedded with `include_str!`, plus a small table in
//!    `stdlib.rs` for what the listing can't express.
//! 2. `items` + `body`/`expr`/`calls`/`pats`: one body at a time, with
//!    unification variables scoped to the body. Signatures are never
//!    inferred.
//! 3. `effects`: undeclared effects with `--fix` propagation through callers.
//! 4. `lints`: naming case, unused imports, docs on `pub` items, import cycles.
//!
//! # Typed output for IR lowering
//!
//! Lowering runs only on a program without errors. Then:
//!
//! - **Declarations.** [`Program::items`] holds every function, struct, enum,
//!   constant, test and opaque std type, with a stable qualified name
//!   ([`Item::qualified`]: `shapes.area`, `shapes.Point.distance`,
//!   `std.json.decode`, `List.map`, `print`) and [`Item::intrinsic_name`]
//!   (`json.decode`, `List.map`, `Atom.new`) for std functions. Full struct
//!   and enum definitions are [`StructDef`] and [`EnumDef`] (field order is
//!   declaration order; the variant index is the tag; `Option` is
//!   `None` = 0, `Some` = 1 and `Result` is `Ok` = 0, `Err` = 1, see
//!   [`AdtRef`]). Parameter defaults and constant values are literal
//!   [`ConstValue`]s; constants have no body.
//! - **Bodies.** [`Checked::bodies`] has a [`Body`] for every function or
//!   method with a body, every test, and every struct with invariants
//!   (field names are bound as locals, [`BindingKind::Field`]). In a body:
//!   - [`Body::expr_ty`] and [`Body::pat_ty`]: the type of every
//!     [`glass_syntax::ast::ExprId`] and [`glass_syntax::ast::PatId`] of the
//!     item. Types contain no [`Ty::Var`].
//!   - [`Body::res`]: what each name or path resolves to ([`Res`]): a local
//!     binding, a function (with its instantiation), a constant, a
//!     payload-less variant, a struct field, or an intermediate module/type
//!     segment. Std functions are items like any other; use
//!     [`Item::intrinsic_name`].
//!     The callee name of a direct call (`f(x)`, `Some(x)`) has type `()`
//!     and resolves to the function or variant; the call's [`CallInfo`]
//!     holds the instantiation.
//!   - [`Body::calls`]: for every call and method call, the callee (function
//!     item, variant constructor, or function value), the generic
//!     instantiation (impl generics first), the argument for each declared
//!     parameter in declaration order (or `Default`), the receiver and, for
//!     `var self` methods, the place it mutates; and the call's effects.
//!   - [`Body::lambdas`]: parameters, captures (by value, in order of first
//!     use) and the function type of every lambda.
//!   - [`Body::places`]: the place ([`Place`]: a `var` root binding and
//!     field/tuple/index projections) of every assignment target.
//!   - [`Body::pat_res`]: bindings and variant patterns, with the payload
//!     field each sub-pattern matches.
//!   - [`Body::shorthand`]: the binding read by each `Point { x }` field.
//!   - [`Body::effects`]: the concrete effects the body performs.
//! - **Effects of every function:** [`Checked::fn_effects`] (the declared
//!   `uses`, which a clean program proves sufficient) and
//!   [`Checked::program_effects`] (the static effect set).
//!
//! # Language server
//!
//! [`signature_fingerprint`] hashes everything in a file except function
//! and test bodies: when it is unchanged after an edit, the signature tables
//! are still valid and [`Checked::recheck_item`] re-checks just the edited
//! body.

mod body;
mod calls;
pub mod collect;
mod effects;
mod exhaust;
mod expr;
pub mod find;
mod items;
mod lints;
pub mod outline;
mod output;
mod pats;
mod program;
pub mod stdlib;
pub mod suggest;
mod traits;
mod ty;

pub use body::{BodyOptions, EffectInfo};
pub use collect::{SourceModule, UseResolution};
pub use output::*;
pub use program::*;
pub use ty::*;

use glass_diag::{Diagnostic, Severity, SourceFile};
use glass_syntax::ast;
use rustc_hash::FxHashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// Options for a check.
#[derive(Clone, Copy, Debug, Default)]
pub struct CheckOptions {
    /// `--strict`: warnings become errors and `dbg` is rejected (E0605).
    pub strict: bool,
    /// A release build: `dbg` is rejected (E0605); other warnings stay warnings.
    pub release: bool,
}

/// The result of checking a program.
#[derive(Debug)]
pub struct Checked {
    pub program: Program,
    /// One body per function or method with a body, test, and struct with invariants.
    pub bodies: FxHashMap<ItemId, Body>,
    /// Diagnostics, sorted by file and position.
    pub diagnostics: Vec<Diagnostic>,
    /// Per function: the effects it needs (declared plus any it lacks).
    pub needed_effects: FxHashMap<ItemId, EffectSet>,
    /// The files of the package whose diagnostics are reported (for `--fix`).
    pub root_files: Vec<Arc<SourceFile>>,
    /// Where each root file lives on disk (`None` for in-memory sources).
    pub paths: Vec<Option<PathBuf>>,
    opts: CheckOptions,
}

impl Checked {
    pub fn body(&self, id: ItemId) -> Option<&Body> {
        self.bodies.get(&id)
    }

    /// The declared effects of a function (`uses`).
    pub fn fn_effects(&self, id: ItemId) -> EffectSet {
        self.program.fn_sig(id).map(|f| f.uses).unwrap_or_default()
    }

    /// The program's static effect set: what `main` declares, or the union
    /// of every reported function's effects when there is no `main`.
    pub fn program_effects(&self) -> EffectSet {
        let mut all = EffectSet::EMPTY;
        for item in &self.program.items[self.program.std_items..] {
            if !self.program.module(item.module).report {
                continue;
            }
            if let ItemKind::Fn(f) = &item.kind {
                if f.is_main {
                    return f.uses.user();
                }
                all = all.union(f.uses);
            }
        }
        all.user()
    }

    pub fn error_count(&self) -> usize {
        self.diagnostics.iter().filter(|d| d.severity == Severity::Error).count()
    }

    /// Language server: swaps in a module's new text and syntax tree after an
    /// edit that kept [`signature_fingerprint`], and re-checks one item's body.
    /// Returns that body's diagnostics (effects of other functions are not
    /// re-propagated). Item spans in the signature tables keep their old
    /// offsets until the next full check.
    pub fn recheck_item(&mut self, module: ModId, file: Arc<SourceFile>, ast: Arc<ast::File>, item: ItemId) -> Vec<Diagnostic> {
        {
            let m = &mut self.program.modules[module.index()];
            m.file = file;
            m.ast = ast;
        }
        let bopts = BodyOptions { strict: self.opts.strict, release: self.opts.release, dependency: !self.program.module(module).report };
        match items::check_item(&self.program, item, bopts) {
            Some(r) => {
                self.bodies.insert(item, r.body);
                finish_diags(&self.program, r.diags, self.opts)
            }
            None => Vec::new(),
        }
    }
}

/// A hash of a file's declarations without function and test bodies.
pub fn signature_fingerprint(file: &SourceFile, ast: &ast::File) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut cuts: Vec<(usize, usize)> = Vec::new();
    let mut body_of = |item: &ast::Item| match &item.kind {
        ast::ItemKind::Fn(f) => {
            if let Some(b) = &f.body {
                cuts.push((b.span.start as usize, b.span.end as usize));
            }
        }
        ast::ItemKind::Test(t) => cuts.push((t.body.span.start as usize, t.body.span.end as usize)),
        _ => {}
    };
    for item in &ast.items {
        body_of(item);
        if let ast::ItemKind::Impl(imp) = &item.kind {
            for m in &imp.members {
                body_of(m);
            }
        }
    }
    cuts.sort();
    let text = &file.text;
    let mut h = rustc_hash::FxHasher::default();
    let mut last = 0;
    for (s, e) in cuts {
        if s >= last {
            text[last..s].hash(&mut h);
            last = e;
        }
    }
    text[last..].hash(&mut h);
    h.finish()
}

/// Checks modules given by the caller. `resolve(i, path)` resolves a `use`
/// path written in `user[i]`. `limits[p]` and `editable[p]` describe
/// package `p` (indexes of [`SourceModule::package`]).
pub fn check_modules(
    user: Vec<SourceModule>,
    resolve: &collect::Resolver,
    limits: &[Option<EffectSet>],
    editable: &[bool],
    opts: CheckOptions,
) -> Checked {
    let mut diags = Vec::new();
    let root_files: Vec<Arc<SourceFile>> = user.iter().filter(|m| m.report).map(|m| m.file.clone()).collect();
    let prog = collect::build(user, resolve, &mut diags);
    let mut results: FxHashMap<ItemId, items::BodyResult> = FxHashMap::default();
    for i in prog.std_items..prog.items.len() {
        let id = ItemId(i as u32);
        let m = prog.module(prog.item(id).module);
        let bopts = BodyOptions { strict: opts.strict, release: opts.release, dependency: !m.report };
        if let Some(r) = items::check_item(&prog, id, bopts) {
            results.insert(id, r);
        }
    }
    let (ediags, need) = effects::run(&effects::EffectInput { prog: &prog, results: &results, limits, editable });
    diags.extend(ediags);
    diags.extend(lints::run(&lints::LintInput { prog: &prog, results: &results }, &|m| prog.module(m).report));
    let mut bodies = FxHashMap::default();
    let mut ids: Vec<ItemId> = results.keys().copied().collect();
    ids.sort();
    for id in ids {
        let r = results.remove(&id).unwrap();
        diags.extend(r.diags);
        bodies.insert(id, r.body);
    }
    let diagnostics = finish_diags(&prog, diags, opts);
    Checked { program: prog, bodies, diagnostics, needed_effects: need, root_files, paths: Vec::new(), opts }
}

/// Drops diagnostics in std, keeps only errors (without fixes) in
/// dependencies, applies `--strict`, and sorts.
fn finish_diags(prog: &Program, diags: Vec<Diagnostic>, opts: CheckOptions) -> Vec<Diagnostic> {
    let mut out: Vec<Diagnostic> = Vec::with_capacity(diags.len());
    for mut d in diags {
        if let Some(f) = &d.file {
            let m = prog.modules.iter().find(|m| Arc::ptr_eq(&m.file, f));
            if let Some(m) = m {
                if m.is_std {
                    continue;
                }
                if !m.report {
                    if d.severity != Severity::Error {
                        continue;
                    }
                    d.fixes.clear();
                }
            }
        }
        if opts.strict && d.severity == Severity::Warning {
            d.severity = Severity::Error;
        }
        out.push(d);
    }
    out.sort_by(|a, b| {
        let fa = a.file.as_ref().map(|f| f.name.as_str()).unwrap_or("");
        let fb = b.file.as_ref().map(|f| f.name.as_str()).unwrap_or("");
        (fa, a.span.start, a.code).cmp(&(fb, b.span.start, b.code))
    });
    out.dedup_by(|a, b| a.code == b.code && a.span == b.span && a.message == b.message && a.file.as_ref().map(|f| &f.name) == b.file.as_ref().map(|f| &f.name));
    out
}

/// The module name for a lone file: its stem, made into an identifier.
fn stem_name(name: &str) -> String {
    let stem = Path::new(name).file_stem().and_then(|s| s.to_str()).unwrap_or("main");
    let s: String = stem.chars().map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { '_' }).collect();
    if s.is_empty() || s.starts_with(|c: char| c.is_ascii_digit()) {
        format!("m_{s}")
    } else {
        s
    }
}

/// Checks one file on its own: only `std` modules can be imported.
pub fn check_source(name: &str, text: &str, opts: CheckOptions) -> Checked {
    check_lone(name, text, opts, false)
}

/// Checks a documentation snippet: like [`check_source`], but loose
/// statements form a synthetic function (`glass_syntax::parse_snippet`)
/// that may use any effect and whose top-level values and bindings may go
/// unused.
pub fn check_snippet(name: &str, text: &str, opts: CheckOptions) -> Checked {
    check_lone(name, text, opts, true)
}

fn check_lone(name: &str, text: &str, opts: CheckOptions, snippet: bool) -> Checked {
    let file = SourceFile::new(name, text);
    let (ast, parse_diags) = if snippet { glass_syntax::parse_snippet(&file) } else { glass_syntax::parse_file(&file) };
    let sm = SourceModule { name: stem_name(name), package: 0, file, ast: Arc::new(ast), report: true };
    let resolve = |_: usize, path: &[String]| -> UseResolution {
        if path.first().map(|s| s.as_str()) == Some("std") {
            UseResolution::Std
        } else {
            UseResolution::NotFound(
                "a lone file can only import `std` modules; put it in a package (`glass new NAME`) to import other modules".into(),
            )
        }
    };
    let mut c = check_modules(vec![sm], &resolve, &[None], &[true], opts);
    let mut all = parse_diags;
    if snippet {
        // Snippets often show `use` lines on their own.
        c.diagnostics.retain(|d| d.code != "E0115");
    }
    all.append(&mut c.diagnostics);
    c.diagnostics = finish_diags(&c.program, all, opts);
    c
}

/// Checks a package and its dependencies (offline).
pub fn check_package(root: &Path, opts: CheckOptions) -> Result<Checked, Vec<Diagnostic>> {
    let cache = glass_pkg::Cache::from_env().map_err(|d| vec![d])?;
    let graph = glass_pkg::load(root, &cache)?;
    let mut sources: Vec<SourceModule> = Vec::new();
    let mut paths: Vec<PathBuf> = Vec::new();
    let mut index: FxHashMap<(usize, String), usize> = FxHashMap::default();
    let mut parse_diags = Vec::new();
    for p in &graph.packages {
        let mods = graph.modules(p.id).map_err(|e| {
            vec![Diagnostic::new("E0911", format!("can't read the modules of `{}` in {}: {e}", p.name, p.dir.display()))]
        })?;
        for mr in mods {
            let text = std::fs::read_to_string(&mr.file)
                .map_err(|e| vec![Diagnostic::new("E0911", format!("can't read {}: {e}", mr.file.display()))])?;
            let display = display_path(&mr.file);
            let file = SourceFile::new(display, text);
            let (ast, pd) = glass_syntax::parse_file(&file);
            if p.id == glass_pkg::graph::ROOT {
                parse_diags.extend(pd);
            } else {
                parse_diags.extend(pd.into_iter().filter(|d| d.severity == Severity::Error));
            }
            let name = if p.id == glass_pkg::graph::ROOT { mr.module.clone() } else { format!("{}.{}", p.name, mr.module) };
            index.insert((p.id, mr.module.clone()), sources.len());
            sources.push(SourceModule { name, package: p.id, file, ast: Arc::new(ast), report: p.id == glass_pkg::graph::ROOT });
            paths.push(mr.file.clone());
        }
    }
    let pkg_of: Vec<usize> = sources.iter().map(|s| s.package).collect();
    let resolve = |i: usize, path: &[String]| -> UseResolution {
        let segs: Vec<&str> = path.iter().map(|s| s.as_str()).collect();
        match graph.resolve_module(pkg_of[i], &segs) {
            glass_pkg::graph::ModuleLookup::Std => UseResolution::Std,
            glass_pkg::graph::ModuleLookup::Found(mr) => match index.get(&(mr.package, mr.module.clone())) {
                Some(j) => UseResolution::Module(*j),
                None => UseResolution::NotFound(format!("expected the file {}", mr.file.display())),
            },
            glass_pkg::graph::ModuleLookup::PackageOnly { .. } => UseResolution::PackageOnly,
            glass_pkg::graph::ModuleLookup::NotFound { expected, .. } => {
                UseResolution::NotFound(format!("expected the file {}", display_path(&expected)))
            }
        }
    };
    let limits: Vec<Option<EffectSet>> = graph.packages.iter().map(|p| p.effects_limit.map(EffectSet::from_pkg)).collect();
    let editable: Vec<bool> = graph.packages.iter().map(|p| p.id == glass_pkg::graph::ROOT).collect();
    let mut c = check_modules(sources, &resolve, &limits, &editable, opts);
    let mut all = parse_diags;
    all.append(&mut c.diagnostics);
    all.extend(graph.check_effect_limits());
    c.diagnostics = finish_diags(&c.program, all, opts);
    c.paths = c.root_files.iter().map(|f| paths.iter().find(|p| display_path(p) == f.name).cloned()).collect();
    Ok(c)
}

/// A path as shown in diagnostics: relative to the current directory when possible.
fn display_path(p: &Path) -> String {
    let cwd = std::env::current_dir().ok();
    let canon = std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    if let Some(cwd) = cwd {
        let cwd = std::fs::canonicalize(&cwd).unwrap_or(cwd);
        if let Ok(rel) = canon.strip_prefix(&cwd) {
            return rel.to_string_lossy().replace('\\', "/");
        }
    }
    p.to_string_lossy().replace('\\', "/")
}

/// What `glass check PATH` checks: a package directory; a file in a
/// package's `src/` (the whole package is checked and only that file's
/// diagnostics are kept); or a lone file.
pub fn check_path(path: &Path, opts: CheckOptions) -> Result<Checked, Vec<Diagnostic>> {
    if path.is_dir() {
        return check_package(path, opts);
    }
    let text = std::fs::read_to_string(path).map_err(|e| vec![Diagnostic::new("E0911", format!("can't read {}: {e}", path.display()))])?;
    let dir = path.parent().map(|p| if p.as_os_str().is_empty() { Path::new(".") } else { p }).unwrap_or(Path::new("."));
    let abs_dir = std::fs::canonicalize(dir).unwrap_or_else(|_| dir.to_path_buf());
    if let Some(root) = glass_pkg::find_package_root(&abs_dir) {
        let src = std::fs::canonicalize(root.join("src")).unwrap_or_else(|_| root.join("src"));
        let canon = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        if canon.starts_with(&src) {
            let mut c = check_package(&root, opts)?;
            let shown = display_path(path);
            c.diagnostics.retain(|d| d.file.as_ref().map_or(true, |f| f.name == shown));
            return Ok(c);
        }
    }
    let mut c = check_source(&display_path(path), &text, opts);
    c.paths = vec![Some(path.to_path_buf())];
    Ok(c)
}
