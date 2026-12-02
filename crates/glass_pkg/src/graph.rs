//! The package graph: the root package and every package it depends on,
//! directly or transitively, resolved to directories on disk.
//!
//! [`load`] builds it offline from `glass.lock` and the cache (every command
//! except `add` and `fetch`); [`fetch`] builds it online and writes the lock.
//! Both use one resolver, so they agree on the graph.
//!
//! # Resolution rules
//!
//! - **One commit per repository** (ADR-088). Git dependencies are identified
//!   by [`repo_key`]. If the root package declares a repository, its `rev`
//!   is used for every package that depends on that repository. Otherwise
//!   every declaration in the graph must agree, or the build fails with
//!   E0905 naming both.
//! - **Transitive dependencies** come from each dependency's own
//!   `glass.toml`. Only the root's `glass.lock` is read; it lists every git
//!   package in the graph.
//! - **Path dependencies** are resolved relative to the declaring package's
//!   directory. A git dependency can't have path dependencies (E0909).
//! - **Effect limits.** A package's limit is the root's `effects` for it when
//!   the root declares it; otherwise the intersection of every `effects` that
//!   any package in the graph declares for it. No limit means unlimited (the
//!   root package, and path dependencies declared without `effects`). Because
//!   a caller must declare the effects of what it calls, a limit on a
//!   package also bounds everything it reaches through its own dependencies.

use crate::cache::{Cache, EntryState};
use crate::effects::{Effect, EffectSet};
use crate::lockfile::{LockedPackage, Lockfile};
use crate::manifest::{repo_key, DepSource, Dependency, Manifest, MANIFEST};
use crate::scan::{scan_package_effects, source_files};
use glass_diag::{Diagnostic, Edit, Fix, SourceFile, Span};
use std::collections::{BTreeMap, HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// Index into [`PackageGraph::packages`].
pub type PackageId = usize;

/// The root package's id.
pub const ROOT: PackageId = 0;

/// A resolved package graph.
#[derive(Debug, Clone)]
pub struct PackageGraph {
    /// Every package; `packages[ROOT]` is the root.
    pub packages: Vec<Package>,
}

/// One package in the graph.
#[derive(Debug, Clone)]
pub struct Package {
    pub id: PackageId,
    /// Its own `[package] name`.
    pub name: String,
    /// The directory holding its `glass.toml`; modules are under `dir/src`.
    pub dir: PathBuf,
    pub manifest: Manifest,
    pub source: PackageSource,
    /// Its dependencies: import name (the `[dependencies]` key) to package.
    pub deps: BTreeMap<String, PackageId>,
    /// What its own code may do; `None` means unlimited. Enforced with E0604.
    pub effects_limit: Option<EffectSet>,
    /// Every `effects` declared for this package anywhere in the graph.
    pub limit_origins: Vec<LimitOrigin>,
}

/// Where a package's files come from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PackageSource {
    Root,
    Path,
    /// A cache entry: `dir` is `$GLASS_HOME/cache/<hash>`.
    Git { url: String, rev: String, hash: String },
}

/// One `effects = [...]` declaration for a package.
#[derive(Debug, Clone)]
pub struct LimitOrigin {
    /// The package whose `glass.toml` declares it.
    pub declared_by: PackageId,
    /// The dependency key in that manifest.
    pub key: String,
    pub effects: EffectSet,
    /// That manifest, and the span of the `effects` array in it.
    pub manifest: Arc<SourceFile>,
    pub span: Span,
    /// False when the root's own declaration overrides this one.
    pub effective: bool,
}

/// A module found by [`PackageGraph::resolve_module`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModuleRef {
    pub package: PackageId,
    /// The module's name inside its package: `reader`, `net.client`.
    pub module: String,
    /// The `.gls` file.
    pub file: PathBuf,
}

/// The answer to "which file is `use a.b.c`?".
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ModuleLookup {
    /// The path starts with `std`; the standard library isn't a package.
    Std,
    Found(ModuleRef),
    /// The path names a dependency but no module in it (`use textkit`).
    PackageOnly { package: PackageId },
    /// No such module; `expected` is where its file would be.
    NotFound { package: PackageId, module: String, expected: PathBuf },
}

impl PackageGraph {
    pub fn root(&self) -> &Package {
        &self.packages[ROOT]
    }

    pub fn package(&self, id: PackageId) -> &Package {
        &self.packages[id]
    }

    /// Resolves a module path as written in a `use` line of a file in package
    /// `from`, without the braced item list: `use csvx.reader.{parse}` is
    /// `["csvx", "reader"]`.
    ///
    /// - `std.…` is [`ModuleLookup::Std`].
    /// - If the first segment is one of `from`'s dependency keys, the rest is
    ///   a module of that dependency: `csvx.reader` is `<csvx dir>/src/reader.gls`.
    /// - Otherwise it's a module of `from` itself: `export.csv` is
    ///   `<from dir>/src/export/csv.gls`.
    ///
    /// Only regular files count; a symlink is never a module.
    pub fn resolve_module(&self, from: PackageId, path: &[&str]) -> ModuleLookup {
        let Some(first) = path.first() else {
            return ModuleLookup::NotFound { package: from, module: String::new(), expected: self.packages[from].dir.join("src") };
        };
        if *first == "std" {
            return ModuleLookup::Std;
        }
        let (package, rest) = match self.packages[from].deps.get(*first) {
            Some(&dep) if path.len() == 1 => return ModuleLookup::PackageOnly { package: dep },
            Some(&dep) => (dep, &path[1..]),
            None => (from, path),
        };
        let module = rest.join(".");
        let mut file = self.packages[package].dir.join("src");
        for (i, seg) in rest.iter().enumerate() {
            if i + 1 == rest.len() {
                file.push(format!("{seg}.gls"));
            } else {
                file.push(seg);
            }
        }
        let is_file = std::fs::symlink_metadata(&file).is_ok_and(|m| m.is_file());
        if is_file {
            ModuleLookup::Found(ModuleRef { package, module, file })
        } else {
            ModuleLookup::NotFound { package, module, expected: file }
        }
    }

    /// Every module of a package, sorted by name.
    pub fn modules(&self, id: PackageId) -> std::io::Result<Vec<ModuleRef>> {
        let dir = &self.packages[id].dir;
        Ok(source_files(dir)?
            .into_iter()
            .map(|(rel, file)| ModuleRef { package: id, module: module_name(&rel), file })
            .collect())
    }

    /// The package and module a `.gls` file belongs to.
    pub fn module_of_file(&self, file: &Path) -> Option<ModuleRef> {
        let file = std::fs::canonicalize(file).unwrap_or_else(|_| file.to_path_buf());
        self.packages.iter().find_map(|p| {
            let src = std::fs::canonicalize(p.dir.join("src")).unwrap_or_else(|_| p.dir.join("src"));
            let rel = file.strip_prefix(&src).ok()?;
            let rel = format!("src/{}", rel.to_string_lossy().replace('\\', "/"));
            rel.ends_with(".gls").then(|| ModuleRef { package: p.id, module: module_name(&rel), file: file.clone() })
        })
    }

    /// The limit E0604 enforces on package `id`; `None` means unlimited.
    pub fn effects_limit(&self, id: PackageId) -> Option<EffectSet> {
        self.packages[id].effects_limit
    }

    /// Checks every limited package's declared effects (see [`crate::scan`])
    /// against its limit. One E0604 per limit declaration that's exceeded,
    /// located on that `effects = [...]` in the declaring `glass.toml`, with
    /// the functions that use each extra effect in the notes and a
    /// (non-certain) fix that widens the list.
    ///
    /// The checker can call this as is, or do the same comparison per
    /// function with its own effect inference.
    pub fn check_effect_limits(&self) -> Vec<Diagnostic> {
        let mut out = Vec::new();
        for p in &self.packages {
            let Some(limit) = p.effects_limit else { continue };
            let scan = match scan_package_effects(&p.dir) {
                Ok(s) => s,
                Err(e) => {
                    out.push(Diagnostic::new("E0911", format!("can't read the sources of `{}` in {}: {e}", p.name, p.dir.display())));
                    continue;
                }
            };
            let excess = scan.effects.difference(limit);
            if excess.is_empty() {
                continue;
            }
            for o in p.limit_origins.iter().filter(|o| o.effective) {
                let extra = scan.effects.difference(o.effects);
                if extra.is_empty() {
                    continue;
                }
                let names: Vec<String> = extra.iter().map(|e| format!("`{e}`")).collect();
                let allowed = if o.effects.is_empty() { "`effects = []`".to_string() } else { format!("`effects = {}`", o.effects.to_toml_array()) };
                let mut d = Diagnostic::new(
                    "E0604",
                    format!("dependency `{}` uses {}, which its limit {allowed} doesn't allow", o.key, join_and(&names)),
                )
                .at(&o.manifest, o.span);
                for e in extra.iter() {
                    for src in scan.sources(e).take(3) {
                        d = d.note(format!("`fn {}` declares `uses {e}` ({}/{})", src.function, p.name, src.location()));
                    }
                }
                d = d.note(widen_note(extra));
                d = d.fix(Fix::maybe(
                    format!("allow {} after reviewing why `{}` needs it", join_and(&names), o.key),
                    vec![Edit { span: o.span, replacement: o.effects.union(extra).to_toml_array() }],
                ));
                out.push(d);
            }
        }
        out
    }

    /// The lock entries for every git package in the graph.
    pub fn lock_entries(&self) -> Lockfile {
        let packages = self
            .packages
            .iter()
            .filter_map(|p| match &p.source {
                PackageSource::Git { url, rev, hash } => {
                    Some(LockedPackage { name: p.name.clone(), git: url.clone(), rev: rev.clone(), hash: hash.clone() })
                }
                _ => None,
            })
            .collect();
        Lockfile { packages }
    }
}

fn widen_note(extra: EffectSet) -> String {
    let risky: Vec<&str> = extra.iter().filter(|e| matches!(e, Effect::Fs | Effect::Net | Effect::Env | Effect::Proc)).map(|e| e.as_str()).collect();
    if risky.is_empty() {
        "widening the limit is a reviewed change to glass.toml; pinning an older `rev` is the alternative".into()
    } else {
        format!(
            "{} can read or change data outside the program: have a human review the dependency before widening the limit",
            risky.join(", ")
        )
    }
}

fn join_and(items: &[String]) -> String {
    match items.len() {
        0 => String::new(),
        1 => items[0].clone(),
        n => format!("{} and {}", items[..n - 1].join(", "), items[n - 1]),
    }
}

/// `src/net/client.gls` → `net.client`.
fn module_name(rel: &str) -> String {
    let s = rel.strip_prefix("src/").unwrap_or(rel);
    let s = s.strip_suffix(".gls").unwrap_or(s);
    s.replace('/', ".")
}

/// The direct dependencies' limits, by import name, for a manifest on its
/// own. Dependencies without a limit (path dependencies declared without
/// `effects`) are absent. [`Package::effects_limit`] is the resolved limit,
/// which also covers transitive dependencies and root overrides.
pub fn dependency_limits(manifest: &Manifest) -> BTreeMap<String, EffectSet> {
    manifest.dependencies.iter().filter_map(|d| d.effects.map(|e| (d.name.clone(), e))).collect()
}

// ---------------------------------------------------------------------------
// Resolution
// ---------------------------------------------------------------------------

/// Supplies the directory holding commit `rev` of `url`, and its tree hash.
pub(crate) trait Provider {
    fn provide(&mut self, url: &str, rev: &str, dep: &Dependency, manifest: &Arc<SourceFile>) -> Result<(PathBuf, String), Diagnostic>;
}

#[derive(PartialEq, Eq, Hash)]
enum NodeKey {
    Git(String),
    Path(PathBuf),
}

struct Pin {
    rev: String,
    url: String,
    by_root: bool,
    declarer: String,
    file: Arc<SourceFile>,
}

fn canonical(p: &Path) -> PathBuf {
    std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf())
}

pub(crate) fn resolve(root: Manifest, provider: &mut dyn Provider) -> Result<PackageGraph, Vec<Diagnostic>> {
    let mut diags = Vec::new();
    let root_dir = canonical(&root.dir);
    let mut pins: HashMap<String, Pin> = HashMap::new();
    for d in &root.dependencies {
        if let DepSource::Git { url, rev } = &d.source {
            pins.entry(repo_key(url)).or_insert(Pin {
                rev: rev.clone(),
                url: url.clone(),
                by_root: true,
                declarer: root.name.clone(),
                file: root.file.clone(),
            });
        }
    }
    let mut packages = vec![Package {
        id: ROOT,
        name: root.name.clone(),
        dir: root.dir.clone(),
        manifest: root,
        source: PackageSource::Root,
        deps: BTreeMap::new(),
        effects_limit: None,
        limit_origins: Vec::new(),
    }];
    let mut nodes: HashMap<NodeKey, PackageId> = HashMap::new();
    nodes.insert(NodeKey::Path(root_dir), ROOT);
    let mut root_limits: HashMap<PackageId, Option<EffectSet>> = HashMap::new();
    let mut queue = VecDeque::from([ROOT]);

    while let Some(pid) = queue.pop_front() {
        let deps = packages[pid].manifest.dependencies.clone();
        let mfile = packages[pid].manifest.file.clone();
        let pdir = packages[pid].dir.clone();
        let pname = packages[pid].name.clone();
        let from_git = matches!(packages[pid].source, PackageSource::Git { .. });
        for dep in deps {
            let target = match &dep.source {
                DepSource::Path { path } => {
                    if from_git {
                        diags.push(
                            Diagnostic::new("E0909", format!("git dependency `{pname}` has a path dependency `{}`", dep.name))
                                .at(&mfile, dep.key_span)
                                .note("a git dependency can only depend on other git dependencies: its local paths don't exist on your machine"),
                        );
                        continue;
                    }
                    let joined = pdir.join(path);
                    let Ok(canon) = std::fs::canonicalize(&joined) else {
                        diags.push(
                            Diagnostic::new("E0909", format!("path dependency `{}` not found: {} doesn't exist", dep.name, joined.display()))
                                .at(&mfile, dep.key_span)
                                .note("`path` is relative to the directory holding this glass.toml"),
                        );
                        continue;
                    };
                    if let Some(&id) = nodes.get(&NodeKey::Path(canon.clone())) {
                        id
                    } else {
                        if !canon.join(MANIFEST).is_file() {
                            diags.push(
                                Diagnostic::new("E0909", format!("path dependency `{}` isn't a Glass package: {} has no glass.toml", dep.name, joined.display()))
                                    .at(&mfile, dep.key_span),
                            );
                            continue;
                        }
                        match Manifest::load(&canon) {
                            Ok(m) => {
                                let id = packages.len();
                                packages.push(new_package(id, m, canon.clone(), PackageSource::Path));
                                nodes.insert(NodeKey::Path(canon), id);
                                queue.push_back(id);
                                id
                            }
                            Err(ds) => {
                                diags.extend(ds);
                                continue;
                            }
                        }
                    }
                }
                DepSource::Git { url, rev } => {
                    let key = repo_key(url);
                    let (fetch_url, fetch_rev) = match pins.get(&key) {
                        Some(pin) if pin.by_root => (pin.url.clone(), pin.rev.clone()),
                        Some(pin) => {
                            if pin.rev != *rev {
                                diags.push(
                                    Diagnostic::new("E0905", format!("two packages pin different commits of {key}"))
                                        .at(&mfile, dep.key_span)
                                        .note(format!("`{}` pins {} ({})", pin.declarer, pin.rev, pin.file.name))
                                        .note(format!("`{pname}` pins {rev} ({})", mfile.name))
                                        .note(format!(
                                            "choose one by declaring the repository in your own glass.toml: {} = {{ git = \"{url}\", rev = \"<the commit you choose>\", effects = [...] }}",
                                            dep.name
                                        )),
                                );
                                continue;
                            }
                            (pin.url.clone(), pin.rev.clone())
                        }
                        None => {
                            pins.insert(
                                key.clone(),
                                Pin { rev: rev.clone(), url: url.clone(), by_root: false, declarer: pname.clone(), file: mfile.clone() },
                            );
                            (url.clone(), rev.clone())
                        }
                    };
                    if let Some(&id) = nodes.get(&NodeKey::Git(key.clone())) {
                        id
                    } else {
                        let (dir, hash) = match provider.provide(&fetch_url, &fetch_rev, &dep, &mfile) {
                            Ok(x) => x,
                            Err(d) => {
                                diags.push(d);
                                continue;
                            }
                        };
                        if !dir.join(MANIFEST).is_file() {
                            diags.push(
                                Diagnostic::new("E0909", format!("dependency `{}` isn't a Glass package: {fetch_url} has no glass.toml at commit {}", dep.name, short(&fetch_rev)))
                                    .at(&mfile, dep.key_span),
                            );
                            continue;
                        }
                        match Manifest::load(&dir) {
                            Ok(m) => {
                                let id = packages.len();
                                packages.push(new_package(id, m, dir, PackageSource::Git { url: fetch_url, rev: fetch_rev, hash }));
                                nodes.insert(NodeKey::Git(key), id);
                                queue.push_back(id);
                                id
                            }
                            Err(ds) => {
                                diags.extend(ds);
                                continue;
                            }
                        }
                    }
                }
            };
            packages[pid].deps.insert(dep.name.clone(), target);
            if pid == ROOT {
                // Declared twice by the root (two import names): both limits apply.
                let merged = match (root_limits.get(&target).copied().flatten(), dep.effects) {
                    (Some(a), Some(b)) => Some(a.intersection(b)),
                    (a, b) => a.or(b),
                };
                root_limits.insert(target, merged);
            }
            if let (Some(effects), Some(span)) = (dep.effects, dep.effects_span) {
                packages[target].limit_origins.push(LimitOrigin {
                    declared_by: pid,
                    key: dep.name.clone(),
                    effects,
                    manifest: mfile.clone(),
                    span,
                    effective: true,
                });
            }
        }
    }

    for p in packages.iter_mut().skip(1) {
        if let Some(root_limit) = root_limits.get(&p.id) {
            p.effects_limit = *root_limit;
            for o in &mut p.limit_origins {
                o.effective = o.declared_by == ROOT;
            }
        } else {
            p.effects_limit = p.limit_origins.iter().map(|o| o.effects).reduce(EffectSet::intersection);
        }
    }

    if diags.is_empty() {
        Ok(PackageGraph { packages })
    } else {
        Err(diags)
    }
}

fn new_package(id: PackageId, manifest: Manifest, dir: PathBuf, source: PackageSource) -> Package {
    Package {
        id,
        name: manifest.name.clone(),
        dir,
        manifest,
        source,
        deps: BTreeMap::new(),
        effects_limit: None,
        limit_origins: Vec::new(),
    }
}

pub(crate) fn short(rev: &str) -> &str {
    &rev[..rev.len().min(12)]
}

// ---------------------------------------------------------------------------
// Offline: every command except `add` and `fetch`
// ---------------------------------------------------------------------------

struct Offline<'a> {
    cache: &'a Cache,
    lock: Option<&'a Lockfile>,
}

impl Provider for Offline<'_> {
    fn provide(&mut self, url: &str, rev: &str, dep: &Dependency, manifest: &Arc<SourceFile>) -> Result<(PathBuf, String), Diagnostic> {
        let name = &dep.name;
        let Some(lock) = self.lock else {
            return Err(Diagnostic::new("E0903", format!("dependency `{name}` isn't fetched: there's no glass.lock"))
                .at(manifest, dep.key_span)
                .note("run `glass fetch` to download dependencies and write glass.lock"));
        };
        let Some(entry) = lock.find(url, rev) else {
            return Err(Diagnostic::new("E0903", format!("dependency `{name}` isn't fetched: glass.lock has no entry for {url} at {}", short(rev)))
                .at(manifest, dep.key_span)
                .note("run `glass fetch` to download it and record its hash"));
        };
        match self.cache.check(&entry.hash) {
            EntryState::Valid(dir) => Ok((dir, entry.hash.clone())),
            EntryState::Missing => Err(Diagnostic::new("E0903", format!("dependency `{name}` isn't in the cache"))
                .at(manifest, dep.key_span)
                .note(format!("expected {}", self.cache.entry_dir(&entry.hash).display()))
                .note("run `glass fetch` to download it")),
            EntryState::Corrupt { actual } => Err(Diagnostic::new("E0902", format!("dependency `{name}` doesn't match its hash in glass.lock"))
                .at(manifest, dep.key_span)
                .note(format!("glass.lock records {}", entry.hash))
                .note(format!("the files in {} hash to {actual}", self.cache.entry_dir(&entry.hash).display()))
                .note("the cached copy was changed after it was fetched; `glass fetch` replaces it with a fresh copy that matches the lock")),
        }
    }
}

/// Loads the package in `root_dir` and every dependency, offline: from
/// `glass.lock` and the cache, re-hashing each cached dependency (E0902 on a
/// mismatch, E0903 when one isn't fetched). Never touches the network.
pub fn load(root_dir: &Path, cache: &Cache) -> Result<PackageGraph, Vec<Diagnostic>> {
    let manifest = Manifest::load(root_dir)?;
    load_manifest(manifest, cache)
}

/// [`load`] with a manifest already in memory (for example an editor buffer).
pub fn load_manifest(manifest: Manifest, cache: &Cache) -> Result<PackageGraph, Vec<Diagnostic>> {
    let lock = Lockfile::load(&manifest.dir)?;
    resolve(manifest, &mut Offline { cache, lock: lock.as_ref() })
}

// ---------------------------------------------------------------------------
// Online: `glass fetch` and `glass add`
// ---------------------------------------------------------------------------

/// What `fetch` did for one package.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FetchStatus {
    /// Already in the cache and matching the lock: no network used.
    Cached,
    /// Downloaded now.
    Downloaded,
    /// The cache entry had been changed; downloaded again and replaced.
    Repaired,
}

impl FetchStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            FetchStatus::Cached => "cached",
            FetchStatus::Downloaded => "downloaded",
            FetchStatus::Repaired => "repaired",
        }
    }
}

/// One git package handled by `fetch`.
#[derive(Debug, Clone)]
pub struct FetchedPackage {
    /// The import name it was first reached by.
    pub key: String,
    pub url: String,
    pub rev: String,
    pub hash: String,
    pub status: FetchStatus,
}

/// The result of [`fetch`].
#[derive(Debug, Clone)]
pub struct FetchReport {
    pub graph: PackageGraph,
    pub fetched: Vec<FetchedPackage>,
    pub lock: Lockfile,
    /// True when glass.lock was written.
    pub lock_changed: bool,
}

pub(crate) struct Online<'a> {
    pub cache: &'a Cache,
    pub lock: Option<&'a Lockfile>,
    pub fetched: Vec<FetchedPackage>,
}

impl Provider for Online<'_> {
    fn provide(&mut self, url: &str, rev: &str, dep: &Dependency, manifest: &Arc<SourceFile>) -> Result<(PathBuf, String), Diagnostic> {
        let (dir, hash, status) = obtain(self.cache, self.lock, url, rev).map_err(|d| d.at(manifest, dep.key_span))?;
        self.fetched.push(FetchedPackage { key: dep.name.clone(), url: url.into(), rev: rev.into(), hash: hash.clone(), status });
        Ok((dir, hash))
    }
}

/// Gets commit `rev` of `url` into the cache: from the cache when glass.lock
/// has an entry whose cache entry is intact, otherwise by downloading it and,
/// when the lock has an entry, checking the download against it (E0902).
/// Errors have no location; callers add one.
pub(crate) fn obtain(cache: &Cache, lock: Option<&Lockfile>, url: &str, rev: &str) -> Result<(PathBuf, String, FetchStatus), Diagnostic> {
    let locked = lock.and_then(|l| l.find(url, rev));
    let mut status = FetchStatus::Downloaded;
    if let Some(l) = locked {
        match cache.check(&l.hash) {
            EntryState::Valid(dir) => return Ok((dir, l.hash.clone(), FetchStatus::Cached)),
            EntryState::Corrupt { .. } => status = FetchStatus::Repaired,
            EntryState::Missing => {}
        }
    }
    let (dir, hash) = download(cache, url, rev)?;
    if let Some(l) = locked {
        if l.hash != hash {
            return Err(Diagnostic::new("E0902", format!("{url} at {} doesn't match its hash in glass.lock", short(rev)))
                .note(format!("glass.lock records {}", l.hash))
                .note(format!("the files downloaded now hash to {hash}"))
                .note("the server sent different files for the same commit, or glass.lock was edited: find out which before trusting either")
                .note("if you trust the new files, delete this entry from glass.lock and run `glass fetch` again"));
        }
    }
    Ok((dir, hash, status))
}

/// Downloads commit `rev` of `url` into the cache. Returns its directory and hash.
/// Errors have no location; callers add one.
pub(crate) fn download(cache: &Cache, url: &str, rev: &str) -> Result<(PathBuf, String), Diagnostic> {
    let io = |e: std::io::Error| Diagnostic::new("E0911", format!("can't write to the cache in {}: {e}", cache.home().display()));
    let staging = cache.staging().map_err(io)?;
    let gitdir = staging.path().join("repo.git");
    let tree = staging.path().join("tree");
    let git_err = |e: crate::git::GitError| {
        let mut d = Diagnostic::new("E0906", e.message);
        d.notes = e.notes;
        d
    };
    crate::git::fetch_commit(url, rev, &gitdir).map_err(git_err)?;
    crate::git::export_tree(&gitdir, rev, &tree).map_err(git_err)?;
    let hash = crate::hash::hash_tree(&tree).map_err(io)?;
    let dir = cache.store(&tree, &hash).map_err(io)?;
    Ok((dir, hash))
}

/// `glass fetch`: resolves the package in `root_dir` and its dependencies,
/// downloading every git package that isn't already cached with the hash
/// glass.lock records, verifying downloads against the lock, and writing
/// glass.lock with exactly the git packages in the graph.
pub fn fetch(root_dir: &Path, cache: &Cache) -> Result<FetchReport, Vec<Diagnostic>> {
    let manifest = Manifest::load(root_dir)?;
    let lock = Lockfile::load(root_dir)?;
    fetch_manifest(manifest, cache, lock, true)
}

/// Resolves `manifest` online, with `lock` as the known hashes, and writes
/// glass.lock when `write_lock` is set.
pub(crate) fn fetch_manifest(manifest: Manifest, cache: &Cache, lock: Option<Lockfile>, write_lock: bool) -> Result<FetchReport, Vec<Diagnostic>> {
    let dir = manifest.dir.clone();
    let mut online = Online { cache, lock: lock.as_ref(), fetched: Vec::new() };
    let graph = resolve(manifest, &mut online)?;
    let fetched = online.fetched;
    let lock = graph.lock_entries();
    let lock_changed = if write_lock { write_lock_file(&lock, &dir)? } else { false };
    Ok(FetchReport { graph, fetched, lock, lock_changed })
}

pub(crate) fn write_lock_file(lock: &Lockfile, dir: &Path) -> Result<bool, Vec<Diagnostic>> {
    lock.write(dir).map_err(|e| vec![Diagnostic::new("E0911", format!("can't write {}: {e}", dir.join(crate::lockfile::LOCKFILE).display()))])
}
