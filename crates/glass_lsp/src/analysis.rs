//! The analysis state of one project and how it is kept up to date
//! (PROMPT.md §5.2, "Architecture: incremental, thanks to P3").
//!
//! A project is a package (the directory holding `glass.toml`, with its
//! dependencies) or a lone file. It keeps every module's syntax tree and
//! the package's [`Checked`] state. On an edit:
//!
//! 1. the edited file is re-parsed and its [`signature_fingerprint`] computed;
//! 2. if the fingerprint is unchanged, the signature tables are still
//!    valid: spans in them are moved to the new text, and only the bodies at
//!    or after the edited region are re-checked with
//!    [`Checked::recheck_item`] (earlier bodies keep their expression ids
//!    and offsets, so their results stay valid);
//! 3. otherwise the whole package is re-checked, reusing the syntax trees
//!    of the files that didn't change.
//!
//! `recheck_item` doesn't re-run the package-level passes (effect
//! propagation, unused imports, naming lints), so after a fast re-check the
//! project is marked [`Project::globals_stale`]; the server *settles* it with
//! a full check when that is cheap or when the user pauses. Until then,
//! diagnostics only those passes produce are carried over, moved to the new
//! offsets.

use crate::text::{path_to_uri, LineIndex};
use glass_check::{
    check_modules, signature_fingerprint, CheckOptions, Checked, EffectSet, ItemId, ItemKind, ModId, Program, SourceModule,
    UseResolution,
};
use glass_diag::{Diagnostic, SourceFile, Span};
use glass_pkg::PackageGraph;
use glass_syntax::ast;
use rustc_hash::FxHashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Codes only the package-level passes report: they survive a fast re-check.
pub const GLOBAL_ONLY: &[&str] = &["E0601", "E0604", "E0115", "E0116", "E0109", "W0104"];

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ProjectKind {
    /// A package: the directory holding `glass.toml`.
    Package { root: PathBuf },
    /// A file outside any package (only `std` can be imported).
    Single { uri: String },
}

/// Where a module comes from.
#[derive(Clone, Debug)]
pub struct FileMeta {
    /// The import path (`main`, `net.client`, `dep.reader`).
    pub name: String,
    /// The module's name inside its package (`net.client`, `reader`).
    pub pkg_module: String,
    /// The name diagnostics and notes use (`src/main.gls`).
    pub display: String,
    pub path: Option<PathBuf>,
    pub uri: String,
    pub package: usize,
    /// A file of the root package (its diagnostics are shown).
    pub report: bool,
}

/// One module of a project.
#[derive(Debug)]
pub struct ModFile {
    pub meta: FileMeta,
    pub mod_id: ModId,
    pub parse_diags: Vec<Diagnostic>,
    /// The checker's diagnostics for this file.
    pub check_diags: Vec<Diagnostic>,
    pub fingerprint: u64,
    pub lines: LineIndex,
}

/// Counters, for tests and `glass/status`.
#[derive(Clone, Copy, Debug, Default)]
pub struct Stats {
    pub full_checks: u64,
    pub fast_rechecks: u64,
    pub items_rechecked: u64,
    pub last_full: Duration,
    pub last_fast: Duration,
}

pub struct Project {
    pub kind: ProjectKind,
    pub files: Vec<ModFile>,
    pub checked: Checked,
    pub graph: Option<PackageGraph>,
    /// Diagnostics outside modules (glass.toml), by URI.
    pub extra: Vec<(String, Arc<SourceFile>, Vec<Diagnostic>)>,
    /// A fast re-check happened since the last full check.
    pub globals_stale: bool,
    pub stats: Stats,
}

/// One module's input to a full check.
struct Input {
    meta: FileMeta,
    file: Arc<SourceFile>,
    ast: Arc<ast::File>,
    parse_diags: Vec<Diagnostic>,
}

fn parse(meta: FileMeta, text: String) -> Input {
    let file = SourceFile::new(meta.display.clone(), text);
    let (ast, parse_diags) = glass_syntax::parse_file(&file);
    Input { meta, file, ast: Arc::new(ast), parse_diags }
}

/// The module name for a lone file: its stem, made into an identifier
/// (as `glass check FILE` names it).
pub fn stem_name(name: &str) -> String {
    let stem = Path::new(name).file_stem().and_then(|s| s.to_str()).unwrap_or("main");
    let s: String = stem.chars().map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { '_' }).collect();
    if s.is_empty() || s.starts_with(|c: char| c.is_ascii_digit()) {
        format!("m_{s}")
    } else {
        s
    }
}

impl Project {
    /// A lone file.
    pub fn single(uri: &str, path: Option<PathBuf>, text: String) -> Project {
        let display = match &path {
            Some(p) => p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "main.gls".into()),
            None => uri.rsplit(['/', ':']).next().unwrap_or("untitled").to_string(),
        };
        let meta = FileMeta {
            name: stem_name(&display),
            pkg_module: stem_name(&display),
            display,
            path,
            uri: uri.to_string(),
            package: 0,
            report: true,
        };
        let input = parse(meta, text);
        run_full(ProjectKind::Single { uri: uri.to_string() }, None, vec![input], Stats::default())
    }

    /// A package and its dependencies. `text_of` supplies the editor's text
    /// for open files.
    pub fn package(root: &Path, text_of: &dyn Fn(&Path) -> Option<String>) -> Result<Project, Vec<Diagnostic>> {
        let cache = glass_pkg::Cache::from_env().map_err(|d| vec![d])?;
        let graph = glass_pkg::load(root, &cache)?;
        let mut inputs = Vec::new();
        for p in &graph.packages {
            let mods = graph.modules(p.id).map_err(|e| {
                vec![Diagnostic::new("E0911", format!("can't read the modules of `{}` in {}: {e}", p.name, p.dir.display()))]
            })?;
            let is_root = p.id == glass_pkg::ROOT;
            for mr in mods {
                let path = std::fs::canonicalize(&mr.file).unwrap_or_else(|_| mr.file.clone());
                let text = text_of(&path).or_else(|| std::fs::read_to_string(&mr.file).ok()).unwrap_or_default();
                let display = if is_root {
                    path.strip_prefix(root).map(|r| r.to_string_lossy().replace('\\', "/")).unwrap_or_else(|_| path.to_string_lossy().into_owned())
                } else {
                    path.to_string_lossy().into_owned()
                };
                let name = if is_root { mr.module.clone() } else { format!("{}.{}", p.name, mr.module) };
                let meta = FileMeta {
                    name,
                    pkg_module: mr.module.clone(),
                    display,
                    uri: path_to_uri(&path),
                    path: Some(path),
                    package: p.id,
                    report: is_root,
                };
                inputs.push(parse(meta, text));
            }
        }
        let kind = ProjectKind::Package { root: root.to_path_buf() };
        Ok(run_full(kind, Some(graph), inputs, Stats::default()))
    }

    pub fn root(&self) -> Option<&Path> {
        match &self.kind {
            ProjectKind::Package { root } => Some(root),
            ProjectKind::Single { .. } => None,
        }
    }

    pub fn program(&self) -> &Program {
        &self.checked.program
    }

    pub fn file_index(&self, uri: &str) -> Option<usize> {
        self.files.iter().position(|f| f.meta.uri == uri)
    }

    pub fn file_of_module(&self, m: ModId) -> Option<&ModFile> {
        self.files.iter().find(|f| f.mod_id == m)
    }

    /// The analyzed text of a file.
    pub fn source(&self, idx: usize) -> &Arc<SourceFile> {
        &self.checked.program.module(self.files[idx].mod_id).file
    }

    pub fn ast(&self, idx: usize) -> &Arc<ast::File> {
        &self.checked.program.module(self.files[idx].mod_id).ast
    }

    /// Every diagnostic for a file: syntax, then checker.
    pub fn diagnostics(&self, idx: usize) -> Vec<&Diagnostic> {
        let f = &self.files[idx];
        let mut v: Vec<&Diagnostic> = f.parse_diags.iter().chain(f.check_diags.iter()).collect();
        v.sort_by_key(|d| (d.span.start, d.span.end));
        v
    }

    /// Applies new texts for some files. Returns true when anything changed.
    pub fn update(&mut self, changes: Vec<(usize, String)>) -> bool {
        let mut parsed: Vec<(usize, Input, u64)> = Vec::new();
        for (idx, text) in changes {
            if self.source(idx).text == text {
                continue;
            }
            let input = parse(self.files[idx].meta.clone(), text);
            let fp = signature_fingerprint(&input.file, &input.ast);
            parsed.push((idx, input, fp));
        }
        if parsed.is_empty() {
            return false;
        }
        let same_sigs = parsed.iter().all(|(idx, _, fp)| *fp == self.files[*idx].fingerprint);
        if same_sigs {
            let t0 = Instant::now();
            let mut pending: Vec<(usize, Input, u64)> = Vec::new();
            let mut ok = true;
            for (idx, input, fp) in parsed {
                if ok && self.fast_update(idx, &input) {
                    continue;
                }
                ok = false;
                pending.push((idx, input, fp));
            }
            if pending.is_empty() {
                self.globals_stale = true;
                self.stats.fast_rechecks += 1;
                self.stats.last_fast = t0.elapsed();
                return true;
            }
            parsed = pending;
        }
        // The signature tables changed: check the package again, reusing the
        // syntax trees of unchanged files.
        let mut replaced: FxHashMap<usize, Input> = parsed.into_iter().map(|(i, inp, _)| (i, inp)).collect();
        let inputs: Vec<Input> = (0..self.files.len())
            .map(|i| match replaced.remove(&i) {
                Some(inp) => inp,
                None => self.current_input(i),
            })
            .collect();
        self.rebuild(inputs);
        true
    }

    /// A full check of the current texts, to settle what the fast path
    /// leaves stale.
    pub fn settle(&mut self) {
        let inputs: Vec<Input> = (0..self.files.len()).map(|i| self.current_input(i)).collect();
        self.rebuild(inputs);
    }

    fn current_input(&self, i: usize) -> Input {
        let m = self.checked.program.module(self.files[i].mod_id);
        Input { meta: self.files[i].meta.clone(), file: m.file.clone(), ast: m.ast.clone(), parse_diags: self.files[i].parse_diags.clone() }
    }

    fn rebuild(&mut self, inputs: Vec<Input>) {
        let graph = self.graph.take();
        let kind = self.kind.clone();
        let fresh = run_full(kind, graph, inputs, self.stats);
        *self = fresh;
    }

    /// The fast path for one file whose signature fingerprint is unchanged.
    /// Returns false when the edit can't be handled this way.
    fn fast_update(&mut self, idx: usize, input: &Input) -> bool {
        let mid = self.files[idx].mod_id;
        let old_file = self.checked.program.module(mid).file.clone();
        let old = old_file.text.as_bytes();
        let new = input.file.text.as_bytes();
        let max = old.len().min(new.len());
        let mut p = 0;
        while p < max && old[p] == new[p] {
            p += 1;
        }
        let mut s = 0;
        while s < max - p && old[old.len() - 1 - s] == new[new.len() - 1 - s] {
            s += 1;
        }
        let map = OffsetMap { prefix: p, old_tail: old.len() - s, delta: new.len() as i64 - old.len() as i64 };
        let prog = &self.checked.program;
        let items: Vec<ItemId> =
            (prog.std_items..prog.items.len()).map(|i| ItemId(i as u32)).filter(|id| prog.item(*id).module == mid).collect();
        // Bodies ending after the start of the edit are re-checked: their
        // text, expression ids or offsets may have changed.
        let redo: Vec<(ItemId, Span)> = items
            .iter()
            .filter(|id| prog.item(**id).span.end as usize > p && has_body(prog, **id))
            .map(|id| (*id, prog.item(*id).span))
            .collect();
        if !shift_module(&mut self.checked.program, mid, &map) {
            return false;
        }
        {
            let m = &mut self.checked.program.modules[mid.index()];
            m.file = input.file.clone();
            m.ast = input.ast.clone();
        }
        let mut fresh = Vec::new();
        for (id, _) in &redo {
            fresh.extend(self.checked.recheck_item(mid, input.file.clone(), input.ast.clone(), *id));
        }
        self.stats.items_rechecked += redo.len() as u64;
        let old_diags = std::mem::take(&mut self.files[idx].check_diags);
        let mut kept = Vec::new();
        for mut d in old_diags {
            let inside = redo.iter().any(|(_, sp)| sp.start <= d.span.start && d.span.end <= sp.end);
            if inside && !GLOBAL_ONLY.contains(&d.code) {
                continue;
            }
            if map_diag(&mut d, &map) {
                d.file = Some(input.file.clone());
                kept.push(d);
            }
        }
        kept.extend(fresh);
        kept.sort_by_key(|d| (d.span.start, d.span.end));
        let f = &mut self.files[idx];
        f.check_diags = kept;
        f.parse_diags = input.parse_diags.clone();
        f.lines = LineIndex::new(&input.file.text);
        true
    }
}

fn has_body(prog: &Program, id: ItemId) -> bool {
    match &prog.item(id).kind {
        ItemKind::Fn(f) => f.has_body,
        ItemKind::Test(_) => true,
        ItemKind::Struct(s) => s.has_invariants,
        _ => false,
    }
}

/// Maps offsets of the old text to the new one around one edited region.
struct OffsetMap {
    /// Bytes before the edit (unchanged).
    prefix: usize,
    /// Where the unchanged tail starts in the old text.
    old_tail: usize,
    delta: i64,
}

impl OffsetMap {
    fn start(&self, o: u32) -> Option<u32> {
        let o = o as usize;
        if o >= self.old_tail {
            Some((o as i64 + self.delta) as u32)
        } else if o <= self.prefix {
            Some(o as u32)
        } else {
            None
        }
    }
    fn end(&self, o: u32) -> Option<u32> {
        let o = o as usize;
        if o <= self.prefix {
            Some(o as u32)
        } else if o >= self.old_tail {
            Some((o as i64 + self.delta) as u32)
        } else {
            None
        }
    }
    fn span(&self, s: Span) -> Option<Span> {
        if s.is_empty() {
            let x = self.start(s.start)?;
            return Some(Span { start: x, end: x });
        }
        Some(Span { start: self.start(s.start)?, end: self.end(s.end)? })
    }
}

fn map_diag(d: &mut Diagnostic, map: &OffsetMap) -> bool {
    let Some(s) = map.span(d.span) else { return false };
    d.span = s;
    d.labels.retain_mut(|(sp, _)| match map.span(*sp) {
        Some(n) => {
            *sp = n;
            true
        }
        None => false,
    });
    d.fixes.retain_mut(|f| {
        f.edits.iter_mut().all(|e| match map.span(e.span) {
            Some(n) => {
                e.span = n;
                true
            }
            None => false,
        })
    });
    true
}

/// Moves every span of a module's signature tables to the new text.
fn shift_module(prog: &mut Program, mid: ModId, map: &OffsetMap) -> bool {
    let mut ok = true;
    let mut sh = |s: &mut Span| match map.span(*s) {
        Some(n) => *s = n,
        None => ok = false,
    };
    let std_items = prog.std_items;
    for item in prog.items[std_items..].iter_mut().filter(|i| i.module == mid) {
        sh(&mut item.name_span);
        sh(&mut item.span);
        match &mut item.kind {
            ItemKind::Fn(f) => {
                for p in &mut f.params {
                    sh(&mut p.span);
                }
                for g in &mut f.generics {
                    sh(&mut g.span);
                }
                sh(&mut f.uses_insert_at);
                if let Some(u) = &mut f.uses_last {
                    sh(u);
                }
            }
            ItemKind::Struct(s) => {
                for g in &mut s.generics {
                    sh(&mut g.span);
                }
                for f in &mut s.fields {
                    sh(&mut f.span);
                }
            }
            ItemKind::Enum(e) => {
                for g in &mut e.generics {
                    sh(&mut g.span);
                }
                for v in &mut e.variants {
                    sh(&mut v.span);
                    for f in v.fields.iter_mut().flatten() {
                        sh(&mut f.span);
                    }
                }
            }
            ItemKind::Opaque(o) => {
                for g in &mut o.generics {
                    sh(&mut g.span);
                }
            }
            ItemKind::Const(_) | ItemKind::Test(_) => {}
        }
    }
    for imp in &mut prog.modules[mid.index()].imports {
        sh(&mut imp.span);
        sh(&mut imp.remove_span);
    }
    ok
}

/// Checks every module and distributes the diagnostics by file.
fn run_full(kind: ProjectKind, graph: Option<PackageGraph>, inputs: Vec<Input>, mut stats: Stats) -> Project {
    let t0 = Instant::now();
    let sources: Vec<SourceModule> = inputs
        .iter()
        .map(|i| SourceModule { name: i.meta.name.clone(), package: i.meta.package, file: i.file.clone(), ast: i.ast.clone(), report: i.meta.report })
        .collect();
    let opts = CheckOptions::default();
    let mut extra: Vec<(String, Arc<SourceFile>, Vec<Diagnostic>)> = Vec::new();
    let checked = match &graph {
        Some(g) => {
            let pkg_of: Vec<usize> = inputs.iter().map(|i| i.meta.package).collect();
            let index: FxHashMap<(usize, String), usize> =
                inputs.iter().enumerate().map(|(i, inp)| ((inp.meta.package, inp.meta.pkg_module.clone()), i)).collect();
            let resolve = |i: usize, path: &[String]| -> UseResolution {
                let segs: Vec<&str> = path.iter().map(|s| s.as_str()).collect();
                match g.resolve_module(pkg_of[i], &segs) {
                    glass_pkg::ModuleLookup::Std => UseResolution::Std,
                    glass_pkg::ModuleLookup::Found(mr) => match index.get(&(mr.package, mr.module.clone())) {
                        Some(j) => UseResolution::Module(*j),
                        None => UseResolution::NotFound(format!("expected the file {}", mr.file.display())),
                    },
                    glass_pkg::ModuleLookup::PackageOnly { .. } => UseResolution::PackageOnly,
                    glass_pkg::ModuleLookup::NotFound { expected, .. } => {
                        UseResolution::NotFound(format!("expected the file {}", expected.display()))
                    }
                }
            };
            let limits: Vec<Option<EffectSet>> = g.packages.iter().map(|p| p.effects_limit.map(EffectSet::from_pkg)).collect();
            let editable: Vec<bool> = g.packages.iter().map(|p| p.id == glass_pkg::ROOT).collect();
            let c = check_modules(sources, &resolve, &limits, &editable, opts);
            for d in g.check_effect_limits() {
                push_extra(&mut extra, d, g.root().dir.as_path());
            }
            c
        }
        None => {
            let resolve = |_: usize, path: &[String]| -> UseResolution {
                if path.first().map(|s| s.as_str()) == Some("std") {
                    UseResolution::Std
                } else {
                    UseResolution::NotFound(
                        "a lone file can only import `std` modules; put it in a package (`glass new NAME`) to import other modules".into(),
                    )
                }
            };
            check_modules(sources, &resolve, &[None], &[true], opts)
        }
    };
    let std_mods = checked.program.modules.iter().take_while(|m| m.is_std).count();
    let mut files: Vec<ModFile> = inputs
        .into_iter()
        .enumerate()
        .map(|(i, inp)| {
            let fingerprint = signature_fingerprint(&inp.file, &inp.ast);
            let parse_diags = if inp.meta.report { inp.parse_diags } else { Vec::new() };
            ModFile {
                lines: LineIndex::new(&inp.file.text),
                meta: inp.meta,
                mod_id: ModId((std_mods + i) as u32),
                parse_diags,
                check_diags: Vec::new(),
                fingerprint,
            }
        })
        .collect();
    let mut checked = checked;
    let diags = std::mem::take(&mut checked.diagnostics);
    for d in diags {
        let target = d.file.as_ref().and_then(|f| {
            files.iter().position(|mf| Arc::ptr_eq(&checked.program.module(mf.mod_id).file, f) || mf.meta.display == f.name)
        });
        match target {
            Some(i) => files[i].check_diags.push(d),
            None => {
                if let ProjectKind::Package { root } = &kind {
                    push_extra(&mut extra, d, root);
                }
            }
        }
    }
    stats.full_checks += 1;
    stats.last_full = t0.elapsed();
    Project { kind, files, checked, graph, extra, globals_stale: false, stats }
}

/// A diagnostic in a file that isn't a module (`glass.toml`).
fn push_extra(extra: &mut Vec<(String, Arc<SourceFile>, Vec<Diagnostic>)>, d: Diagnostic, root: &Path) {
    let Some(f) = d.file.clone() else { return };
    let p = Path::new(&f.name);
    let path = if p.is_absolute() { p.to_path_buf() } else { root.join(p) };
    let path = std::fs::canonicalize(&path).unwrap_or(path);
    let uri = path_to_uri(&path);
    match extra.iter_mut().find(|(u, _, _)| *u == uri) {
        Some(e) => e.2.push(d),
        None => extra.push((uri, f, vec![d])),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SRC: &str = "fn a(x: Int) -> Int {\n    x + 1\n}\n\nfn b(y: Int) -> Int {\n    let z = y * 2\n    z\n}\n\ntest \"t\" {\n    assert(b(1) == 2)\n}\n";

    #[test]
    fn body_edit_takes_the_fast_path() {
        let mut p = Project::single("file:///t.gls", None, SRC.to_string());
        assert_eq!(p.stats.full_checks, 1);
        assert!(p.files[0].check_diags.is_empty(), "{:?}", p.files[0].check_diags);
        let edited = SRC.replace("y * 2", "y * 2 + \"s\"");
        assert!(p.update(vec![(0, edited.clone())]));
        assert_eq!(p.stats.full_checks, 1);
        assert_eq!(p.stats.fast_rechecks, 1);
        // `b` and the test are re-checked; `a` (before the edit) is not.
        assert_eq!(p.stats.items_rechecked, 2);
        let d = &p.files[0].check_diags;
        assert!(d.iter().any(|d| d.code == "E0305"), "{d:?}");
        // Spans in the signature tables moved with the edit.
        let t = p.checked.program.items.iter().find(|i| matches!(i.kind, ItemKind::Test(_))).unwrap();
        assert_eq!(&edited[t.span.start as usize..t.span.start as usize + 4], "test");
        // A full check agrees.
        p.settle();
        assert_eq!(p.stats.full_checks, 2);
        assert!(p.files[0].check_diags.iter().any(|d| d.code == "E0305"));
    }

    #[test]
    fn signature_edit_rechecks_everything() {
        let mut p = Project::single("file:///t.gls", None, SRC.to_string());
        assert!(p.update(vec![(0, SRC.replace("fn b(y: Int)", "fn b(y: Float)"))]));
        assert_eq!(p.stats.full_checks, 2);
        assert_eq!(p.stats.fast_rechecks, 0);
        assert!(!p.files[0].check_diags.is_empty());
    }

    #[test]
    fn global_diagnostics_survive_the_fast_path() {
        let src = "fn noisy() {\n    print(\"hi\")\n}\n\nfn main() uses io {\n    noisy()\n}\n";
        let mut p = Project::single("file:///t.gls", None, src.to_string());
        assert!(p.files[0].check_diags.iter().any(|d| d.code == "E0601"));
        let edited = src.replace("noisy()\n}", "noisy()\n    noisy()\n}");
        p.update(vec![(0, edited.clone())]);
        assert_eq!(p.stats.fast_rechecks, 1);
        let d = p.files[0].check_diags.iter().find(|d| d.code == "E0601").expect("kept");
        assert_eq!(&edited[d.span.start as usize..d.span.end as usize], "print(\"hi\")");
    }
}
