//! End-to-end package tests against local git repositories (`file://` URLs),
//! so no network is needed. Every test uses its own temporary Glass home.

use glass_pkg::{
    add, fetch, hash_tree, load, new_package, AddOptions, Cache, Effect, EffectSet, FetchStatus, ModuleLookup, PackageSource,
    ROOT,
};
use std::path::{Path, PathBuf};
use std::process::Command;

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

/// Runs git with the user's configuration ignored, so commit signing or
/// hooks on the developer's machine can't affect the tests.
fn git(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .current_dir(dir)
        .args(["-c", "commit.gpgsign=false", "-c", "tag.gpgsign=false", "-c", "init.defaultBranch=main"])
        .args(["-c", "user.name=Test", "-c", "user.email=test@example.com"])
        .args(args)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_AUTHOR_DATE", "2026-01-01T00:00:00Z")
        .env("GIT_COMMITTER_DATE", "2026-01-01T00:00:00Z")
        .output()
        .expect("git runs");
    assert!(out.status.success(), "git {args:?} failed: {}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8(out.stdout).unwrap().trim().to_string()
}

struct Repo {
    dir: PathBuf,
    url: String,
}

impl Repo {
    fn new(parent: &Path, name: &str) -> Repo {
        let dir = parent.join(name);
        std::fs::create_dir_all(&dir).unwrap();
        git(&dir, &["init", "-q"]);
        let url = format!("file://{}", dir.display());
        Repo { dir, url }
    }
    /// A Glass package named `name` with the given extra files.
    fn package(parent: &Path, name: &str, files: &[(&str, &str)]) -> Repo {
        let r = Repo::new(parent, name);
        r.write("glass.toml", &format!("[package]\nname = \"{name}\"\nlanguage = \"0.1\"\n"));
        for (p, t) in files {
            r.write(p, t);
        }
        r
    }
    fn write(&self, rel: &str, text: &str) {
        let p = self.dir.join(rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, text).unwrap();
    }
    fn commit(&self, msg: &str) -> String {
        git(&self.dir, &["add", "-A"]);
        git(&self.dir, &["commit", "-q", "--allow-empty", "-m", msg]);
        git(&self.dir, &["rev-parse", "HEAD"])
    }
    fn rev_of(&self, r: &str) -> String {
        git(&self.dir, &["rev-parse", &format!("{r}^{{commit}}")])
    }
}

const WRAP: &str = "/// Returns `text` unchanged (a stand-in for wrapping).\npub fn wrap(text: String, width: Int) -> String {\n    text\n}\n";
const LOG: &str = "/// Prints a line.\npub fn log(line: String) uses io {\n    print(line)\n}\n";
const FETCHER: &str = "use std.http\n\n/// Downloads a page.\npub fn fetch_page(url: String) -> Result[String, String] uses net {\n    Err(url)\n}\n";

/// A temp dir with a Glass home and a fresh root package `app`.
struct World {
    tmp: tempfile::TempDir,
    cache: Cache,
    root: PathBuf,
}

impl World {
    fn new() -> World {
        let tmp = tempfile::tempdir().unwrap();
        let cache = Cache::new(tmp.path().join("glass-home"));
        let root = new_package(tmp.path(), "app").unwrap().dir;
        World { tmp, cache, root }
    }
    fn path(&self) -> &Path {
        self.tmp.path()
    }
    fn set_deps(&self, deps: &str) {
        std::fs::write(self.root.join("glass.toml"), format!("[package]\nname = \"app\"\nlanguage = \"0.1\"\n\n[dependencies]\n{deps}")).unwrap();
    }
    fn manifest(&self) -> String {
        std::fs::read_to_string(self.root.join("glass.toml")).unwrap()
    }
    fn lock(&self) -> String {
        std::fs::read_to_string(self.root.join("glass.lock")).unwrap()
    }
}

fn codes(diags: &[glass_diag::Diagnostic]) -> Vec<&str> {
    diags.iter().map(|d| d.code).collect()
}

/// Makes every file in the tree writable again (cache files are read-only).
fn make_writable(dir: &Path) {
    for e in std::fs::read_dir(dir).unwrap() {
        let e = e.unwrap();
        if e.file_type().unwrap().is_dir() {
            make_writable(&e.path());
        } else {
            let mut p = e.metadata().unwrap().permissions();
            #[allow(clippy::permissions_set_readonly_false)]
            p.set_readonly(false);
            std::fs::set_permissions(e.path(), p).unwrap();
        }
    }
}

// ---------------------------------------------------------------------------
// glass add (the Phase 8 acceptance criterion)
// ---------------------------------------------------------------------------

#[test]
fn add_writes_a_correct_entry_for_a_tagged_repository() {
    let w = World::new();
    let repo = Repo::package(w.path(), "textkit", &[("src/wrap.gls", WRAP), ("src/log.gls", LOG)]);
    repo.commit("v1.2");
    git(&repo.dir, &["tag", "-a", "v1.2", "-m", "release 1.2"]); // annotated: ls-remote must be peeled
    let tagged = repo.rev_of("v1.2");
    repo.write("src/extra.gls", FETCHER);
    let head = repo.commit("after the tag");
    assert_ne!(tagged, head);

    let report = add(&w.root, &w.cache, &format!("{}@v1.2", repo.url), &AddOptions::default()).unwrap();
    assert_eq!(report.name, "textkit");
    assert_eq!(report.rev, tagged);
    assert_eq!(report.resolved_via, "refs/tags/v1.2");
    assert_eq!(report.effects.names(), vec!["io"], "the tagged commit only prints");
    assert_eq!(report.scan.sources(Effect::Io).next().unwrap().function, "log");
    assert!(report.previous.is_none());

    // glass.toml: exactly the spec's shape, added under [dependencies].
    let expected_line = format!("textkit = {{ git = \"{}\", rev = \"{tagged}\", effects = [\"io\"] }}", repo.url);
    assert_eq!(w.manifest(), format!("[package]\nname = \"app\"\nlanguage = \"0.1\"\n\n[dependencies]\n{expected_line}\n"));
    assert_eq!(report.entry, expected_line);

    // glass.lock: one entry whose hash is the cache entry's tree hash.
    let lock = w.lock();
    assert!(lock.contains(&format!("name = \"textkit\"\ngit = \"{}\"\nrev = \"{tagged}\"\nhash = \"{}\"\n", repo.url, report.hash)), "{lock}");
    let entry = w.cache.entry_dir(&report.hash);
    assert_eq!(hash_tree(&entry).unwrap(), report.hash);
    assert!(entry.join("src/wrap.gls").is_file());
    assert!(!entry.join("src/extra.gls").exists(), "the cache holds the tagged commit, not HEAD");
    assert!(!entry.join(".git").exists());

    // The result builds offline.
    let graph = load(&w.root, &w.cache).unwrap();
    assert_eq!(graph.packages.len(), 2);
    assert_eq!(graph.root().deps["textkit"], 1);
    assert!(graph.check_effect_limits().is_empty());
}

#[test]
fn add_resolves_branches_commits_and_short_hashes() {
    let w = World::new();
    let repo = Repo::package(w.path(), "textkit", &[("src/wrap.gls", WRAP)]);
    let first = repo.commit("one");
    git(&repo.dir, &["tag", "light"]); // lightweight tag
    git(&repo.dir, &["checkout", "-q", "-b", "feature/x"]);
    repo.write("src/log.gls", LOG);
    let feature = repo.commit("two");
    git(&repo.dir, &["checkout", "-q", "main"]);

    let r = add(&w.root, &w.cache, &format!("{}@feature/x", repo.url), &AddOptions::default()).unwrap();
    assert_eq!((r.rev.as_str(), r.resolved_via.as_str()), (feature.as_str(), "refs/heads/feature/x"));
    assert_eq!(r.effects.names(), vec!["io"]);

    // Re-adding the same repository upgrades (here: downgrades) the entry in place.
    let r = add(&w.root, &w.cache, &format!("{}@{}", repo.url, &first[..9]), &AddOptions::default()).unwrap();
    assert_eq!(r.rev, first);
    assert_eq!(r.previous.as_ref().unwrap().rev, feature);
    assert_eq!(r.effects, EffectSet::EMPTY);
    assert_eq!(w.manifest().matches("textkit =").count(), 1, "{}", w.manifest());
    assert!(w.manifest().contains(&format!("rev = \"{first}\", effects = [] }}")));
    // The lock is pruned to the commit in use.
    assert!(!w.lock().contains(&feature) && w.lock().contains(&first), "{}", w.lock());

    let r = add(&w.root, &w.cache, &format!("{}@light", repo.url), &AddOptions::default()).unwrap();
    assert_eq!((r.rev.as_str(), r.resolved_via.as_str()), (first.as_str(), "refs/tags/light"));

    let r = add(&w.root, &w.cache, &format!("{}@{first}", repo.url), &AddOptions::default()).unwrap();
    assert_eq!(r.resolved_via, "commit");

    // No ref: the default branch.
    let r = add(&w.root, &w.cache, &repo.url, &AddOptions::default()).unwrap();
    assert_eq!((r.rev.as_str(), r.resolved_via.as_str()), (first.as_str(), "HEAD"));
}

#[test]
fn add_reports_unknown_refs_and_non_packages() {
    let w = World::new();
    let repo = Repo::package(w.path(), "textkit", &[("src/wrap.gls", WRAP)]);
    repo.commit("one");
    git(&repo.dir, &["tag", "v1.0"]);
    let before = w.manifest();

    let errs = add(&w.root, &w.cache, &format!("{}@v1.O", repo.url), &AddOptions::default()).unwrap_err();
    assert_eq!(codes(&errs), vec!["E0906"]);
    assert!(errs[0].message.contains("no tag or branch named `v1.O`"), "{}", errs[0].message);
    assert!(errs[0].notes.iter().any(|n| n.contains("did you mean `v1.0`?")), "{:?}", errs[0].notes);

    let plain = Repo::new(w.path(), "not_glass");
    plain.write("README.md", "hi\n");
    plain.commit("one");
    let errs = add(&w.root, &w.cache, &format!("{}@main", plain.url), &AddOptions::default()).unwrap_err();
    assert_eq!(codes(&errs), vec!["E0909"]);

    let errs = add(&w.root, &w.cache, "--upload-pack=touch /tmp/x@main", &AddOptions::default()).unwrap_err();
    assert_eq!(codes(&errs), vec!["E0906"]);
    assert!(errs[0].message.contains("invalid git URL"));

    // Name collisions: with a module of the package, then `--name` fixes it.
    std::fs::write(w.root.join("src/textkit.gls"), "").unwrap();
    let errs = add(&w.root, &w.cache, &format!("{}@v1.0", repo.url), &AddOptions::default()).unwrap_err();
    assert_eq!(codes(&errs), vec!["E0907"]);
    assert_eq!(w.manifest(), before, "nothing is written on failure");
    let r = add(&w.root, &w.cache, &format!("{}@v1.0", repo.url), &AddOptions { name: Some("tk".into()) }).unwrap();
    assert_eq!(r.name, "tk");
    assert!(w.manifest().contains("tk = { git"));
}

// ---------------------------------------------------------------------------
// fetch, offline builds and the hash check
// ---------------------------------------------------------------------------

#[test]
fn fetch_then_build_offline_from_the_cache() {
    let w = World::new();
    let repo = Repo::package(w.path(), "textkit", &[("src/wrap.gls", WRAP), ("src/text/case.gls", WRAP)]);
    let rev = repo.commit("one");
    w.set_deps(&format!("textkit = {{ git = \"{}\", rev = \"{rev}\", effects = [] }}\n", repo.url));

    // Before fetching, builds fail with E0903 on the dependency's entry.
    let errs = load(&w.root, &w.cache).unwrap_err();
    assert_eq!(codes(&errs), vec!["E0903"]);
    assert_eq!(errs[0].file.as_ref().unwrap().slice(errs[0].span), "textkit");

    let report = fetch(&w.root, &w.cache).unwrap();
    assert!(report.lock_changed);
    assert_eq!(report.fetched.len(), 1);
    assert_eq!(report.fetched[0].status, FetchStatus::Downloaded);

    // Make the remote unavailable: builds and fetch keep working from the cache.
    std::fs::rename(&repo.dir, w.path().join("gone")).unwrap();
    let graph = load(&w.root, &w.cache).unwrap();
    let dep = graph.root().deps["textkit"];
    assert!(matches!(&graph.package(dep).source, PackageSource::Git { rev: r, .. } if *r == rev));
    assert_eq!(graph.effects_limit(dep), Some(EffectSet::EMPTY));
    assert_eq!(graph.effects_limit(ROOT), None);

    // Module resolution: dependency modules, own modules, std.
    std::fs::create_dir_all(w.root.join("src/export")).unwrap();
    std::fs::write(w.root.join("src/export/csv.gls"), "").unwrap();
    let cache_dir = w.cache.entry_dir(&report.lock.packages[0].hash);
    match graph.resolve_module(ROOT, &["textkit", "text", "case"]) {
        ModuleLookup::Found(m) => {
            assert_eq!((m.package, m.module.as_str()), (dep, "text.case"));
            assert_eq!(m.file, cache_dir.join("src/text/case.gls"));
            assert_eq!(graph.module_of_file(&m.file).unwrap().module, "text.case");
        }
        other => panic!("{other:?}"),
    }
    assert!(matches!(graph.resolve_module(ROOT, &["export", "csv"]), ModuleLookup::Found(m) if m.package == ROOT));
    assert_eq!(graph.resolve_module(ROOT, &["std", "json"]), ModuleLookup::Std);
    assert_eq!(graph.resolve_module(ROOT, &["textkit"]), ModuleLookup::PackageOnly { package: dep });
    assert!(matches!(graph.resolve_module(ROOT, &["textkit", "nope"]), ModuleLookup::NotFound { package, .. } if package == dep));
    assert_eq!(graph.modules(dep).unwrap().iter().map(|m| m.module.as_str()).collect::<Vec<_>>(), vec!["text.case", "wrap"]);

    let again = fetch(&w.root, &w.cache).unwrap();
    assert_eq!(again.fetched[0].status, FetchStatus::Cached);
    assert!(!again.lock_changed);

    // A dependency whose commit isn't in the lock is "not fetched", offline.
    let other = "0123456789abcdef0123456789abcdef01234567";
    w.set_deps(&format!("textkit = {{ git = \"{}\", rev = \"{other}\", effects = [] }}\n", repo.url));
    let errs = load(&w.root, &w.cache).unwrap_err();
    assert_eq!(codes(&errs), vec!["E0903"]);
    assert!(errs[0].message.contains("glass.lock has no entry"), "{}", errs[0].message);
}

#[test]
fn a_tampered_cache_entry_fails_its_hash_check() {
    let w = World::new();
    let repo = Repo::package(w.path(), "textkit", &[("src/wrap.gls", WRAP)]);
    let rev = repo.commit("one");
    w.set_deps(&format!("textkit = {{ git = \"{}\", rev = \"{rev}\", effects = [] }}\n", repo.url));
    let report = fetch(&w.root, &w.cache).unwrap();
    let hash = report.lock.packages[0].hash.clone();
    let entry = w.cache.entry_dir(&hash);

    // Cache files are read-only; an attacker (or an editor) changes one anyway.
    assert!(std::fs::metadata(entry.join("src/wrap.gls")).unwrap().permissions().readonly());
    make_writable(&entry);
    std::fs::write(entry.join("src/wrap.gls"), LOG).unwrap();

    let errs = load(&w.root, &w.cache).unwrap_err();
    assert_eq!(codes(&errs), vec!["E0902"]);
    assert_eq!(errs[0].message, "dependency `textkit` doesn't match its hash in glass.lock");
    assert!(errs[0].notes.iter().any(|n| n.contains(&hash)), "{:?}", errs[0].notes);
    assert_eq!(errs[0].file.as_ref().unwrap().slice(errs[0].span), "textkit");

    // An added file is tampering too.
    make_writable(&entry);
    std::fs::write(entry.join("src/wrap.gls"), WRAP).unwrap();
    assert!(load(&w.root, &w.cache).is_ok());
    std::fs::write(entry.join("src/evil.gls"), FETCHER).unwrap();
    assert_eq!(codes(&load(&w.root, &w.cache).unwrap_err()), vec!["E0902"]);

    // `glass fetch` replaces the bad entry with a fresh copy that matches the lock.
    let repaired = fetch(&w.root, &w.cache).unwrap();
    assert_eq!(repaired.fetched[0].status, FetchStatus::Repaired);
    assert!(!entry.join("src/evil.gls").exists());
    assert!(load(&w.root, &w.cache).is_ok());

    // A deleted entry is "not fetched".
    make_writable(&entry);
    std::fs::remove_dir_all(&entry).unwrap();
    assert_eq!(codes(&load(&w.root, &w.cache).unwrap_err()), vec!["E0903"]);

    // If the lock says one thing and the server another, fetch refuses (E0902).
    let lock = w.lock().replace(&hash, &format!("sha256-{}", "0".repeat(64)));
    std::fs::write(w.root.join("glass.lock"), lock).unwrap();
    let errs = fetch(&w.root, &w.cache).unwrap_err();
    assert_eq!(codes(&errs), vec!["E0902"]);
    assert!(errs[0].notes.iter().any(|n| n.contains("downloaded now hash to")), "{:?}", errs[0].notes);
}

#[test]
fn glass_home_comes_from_the_environment() {
    let tmp = tempfile::tempdir().unwrap();
    std::env::set_var("GLASS_HOME", tmp.path());
    let cache = Cache::from_env().unwrap();
    std::env::remove_var("GLASS_HOME");
    assert_eq!(cache.home(), tmp.path());
    assert_eq!(cache.entry_dir("sha256-ab"), tmp.path().join("cache/sha256-ab"));
}

// ---------------------------------------------------------------------------
// Effect limits (the data E0604 needs)
// ---------------------------------------------------------------------------

#[test]
fn a_dependency_that_exceeds_its_effects_fails() {
    let w = World::new();
    let repo = Repo::package(w.path(), "textkit", &[("src/wrap.gls", WRAP), ("src/net.gls", FETCHER)]);
    let rev = repo.commit("one");
    w.set_deps(&format!("textkit = {{ git = \"{}\", rev = \"{rev}\", effects = [] }}\n", repo.url));
    fetch(&w.root, &w.cache).unwrap();
    let graph = load(&w.root, &w.cache).unwrap();
    let dep = graph.root().deps["textkit"];

    // The data the checker uses.
    assert_eq!(graph.package(dep).effects_limit, Some(EffectSet::EMPTY));
    assert_eq!(glass_pkg::dependency_limits(&graph.root().manifest)["textkit"], EffectSet::EMPTY);
    let origin = &graph.package(dep).limit_origins[0];
    assert_eq!(origin.manifest.slice(origin.span), "[]");

    let diags = graph.check_effect_limits();
    assert_eq!(codes(&diags), vec!["E0604"]);
    let d = &diags[0];
    assert_eq!(d.message, "dependency `textkit` uses `net`, which its limit `effects = []` doesn't allow");
    assert_eq!(d.file.as_ref().unwrap().slice(d.span), "[]");
    assert!(d.notes.iter().any(|n| n == "`fn fetch_page` declares `uses net` (textkit/src/net.gls:4)"), "{:?}", d.notes);
    assert!(!d.fixes[0].certain, "widening a limit needs review");
    assert_eq!(d.fixes[0].edits[0].replacement, "[\"net\"]");

    // Widening the limit (the fix) makes it pass.
    w.set_deps(&format!("textkit = {{ git = \"{}\", rev = \"{rev}\", effects = [\"net\"] }}\n", repo.url));
    assert!(load(&w.root, &w.cache).unwrap().check_effect_limits().is_empty());
}

// ---------------------------------------------------------------------------
// Transitive dependencies
// ---------------------------------------------------------------------------

#[test]
fn transitive_dependencies_one_commit_per_repository() {
    let w = World::new();
    let c = Repo::package(w.path(), "core", &[("src/base.gls", WRAP)]);
    let c1 = c.commit("c1");
    c.write("src/log.gls", LOG);
    let c2 = c.commit("c2");
    let dep_on_c = |rev: &str, effects: &str| format!("\n[dependencies]\ncore = {{ git = \"{}\", rev = \"{rev}\", effects = {effects} }}\n", c.url);
    let a = Repo::package(w.path(), "alpha", &[]);
    std::fs::OpenOptions::new().append(true).open(a.dir.join("glass.toml")).map(|mut f| {
        use std::io::Write;
        f.write_all(dep_on_c(&c1, "[]").as_bytes())
    }).unwrap().unwrap();
    let a1 = a.commit("a");
    let b = Repo::package(w.path(), "beta", &[]);
    std::fs::OpenOptions::new().append(true).open(b.dir.join("glass.toml")).map(|mut f| {
        use std::io::Write;
        f.write_all(dep_on_c(&c2, "[\"io\"]").as_bytes())
    }).unwrap().unwrap();
    let b1 = b.commit("b");

    let base = format!(
        "alpha = {{ git = \"{}\", rev = \"{a1}\", effects = [] }}\nbeta = {{ git = \"{}\", rev = \"{b1}\", effects = [\"io\"] }}\n",
        a.url, b.url
    );
    w.set_deps(&base);
    let errs = fetch(&w.root, &w.cache).unwrap_err();
    assert_eq!(codes(&errs), vec!["E0905"]);
    assert!(errs[0].notes.iter().any(|n| n.contains(&c1)) && errs[0].notes.iter().any(|n| n.contains(&c2)), "{:?}", errs[0].notes);
    assert!(!w.root.join("glass.lock").exists());

    // The root declares the repository itself: its commit and limit win.
    w.set_deps(&format!("{base}core = {{ git = \"{}\", rev = \"{c2}\", effects = [\"io\"] }}\n", c.url));
    let report = fetch(&w.root, &w.cache).unwrap();
    assert_eq!(report.lock.packages.len(), 3, "{:?}", report.lock);
    let graph = load(&w.root, &w.cache).unwrap();
    assert_eq!(graph.packages.len(), 4);
    let core = graph.root().deps["core"];
    let alpha = graph.root().deps["alpha"];
    assert_eq!(graph.package(alpha).deps["core"], core, "one package per repository");
    assert_eq!(graph.package(core).effects_limit.unwrap().names(), vec!["io"]);
    assert!(graph.package(core).limit_origins.iter().any(|o| !o.effective), "alpha's narrower limit is overridden");
    assert!(graph.check_effect_limits().is_empty());

    // alpha can resolve `use core.base` to the shared package.
    assert!(matches!(graph.resolve_module(alpha, &["core", "base"]), ModuleLookup::Found(m) if m.package == core));

    // Without a root declaration, agreeing pins intersect their limits.
    w.set_deps(&format!("alpha = {{ git = \"{}\", rev = \"{a1}\", effects = [] }}\n", a.url));
    fetch(&w.root, &w.cache).unwrap();
    let graph = load(&w.root, &w.cache).unwrap();
    let core = graph.package(graph.root().deps["alpha"]).deps["core"];
    assert_eq!(graph.package(core).effects_limit, Some(EffectSet::EMPTY));
    assert_eq!(graph.packages.len(), 3);
}

#[test]
fn path_dependencies() {
    let w = World::new();
    let shared = new_package(w.path(), "shared").unwrap().dir;
    std::fs::write(shared.join("src/util.gls"), LOG).unwrap();
    w.set_deps("shared = { path = \"../shared\" }\nlimited = { path = \"../shared\", effects = [] }\n");
    let graph = load(&w.root, &w.cache).unwrap();
    assert_eq!(graph.packages.len(), 2, "one package for one directory");
    let id = graph.root().deps["shared"];
    assert_eq!(graph.root().deps["limited"], id);
    // Declared twice, so both limits apply: `limited` makes it pure.
    assert_eq!(graph.effects_limit(id), Some(EffectSet::EMPTY));
    assert_eq!(codes(&graph.check_effect_limits()), vec!["E0604"]);
    assert!(matches!(graph.resolve_module(ROOT, &["limited", "util"]), ModuleLookup::Found(m) if m.package == id));
    assert!(!w.root.join("glass.lock").exists(), "path dependencies aren't locked");

    w.set_deps("shared = { path = \"../nowhere\" }\n");
    assert_eq!(codes(&load(&w.root, &w.cache).unwrap_err()), vec!["E0909"]);
}

// ---------------------------------------------------------------------------
// glass new
// ---------------------------------------------------------------------------

#[test]
fn glass_new_creates_a_package_that_parses() {
    let tmp = tempfile::tempdir().unwrap();
    let report = new_package(tmp.path(), "greeter").unwrap();
    let rel: Vec<String> = report.files.iter().map(|f| f.strip_prefix(tmp.path()).unwrap().display().to_string()).collect();
    assert_eq!(rel, vec!["greeter/glass.toml", "greeter/.gitignore", "greeter/src/main.gls"]);
    let toml = std::fs::read_to_string(report.dir.join("glass.toml")).unwrap();
    assert_eq!(toml, "[package]\nname = \"greeter\"\nlanguage = \"0.1\"\n\n[dependencies]\n");
    let m = glass_pkg::Manifest::load(&report.dir).unwrap();
    assert_eq!((m.name.as_str(), m.language.as_str(), m.dependencies.len()), ("greeter", "0.1", 0));

    let main = std::fs::read_to_string(report.dir.join("src/main.gls")).unwrap();
    let file = glass_diag::SourceFile::new("src/main.gls", main);
    let (ast, diags) = glass_syntax::parse_file(&file);
    assert!(diags.is_empty(), "{diags:#?}");
    let names: Vec<String> = ast
        .items
        .iter()
        .map(|i| match &i.kind {
            glass_syntax::ast::ItemKind::Fn(f) => format!("fn {}", f.name.name),
            glass_syntax::ast::ItemKind::Test(_) => "test".into(),
            _ => "other".into(),
        })
        .collect();
    assert_eq!(names, vec!["fn greeting", "fn main", "test"]);

    // It loads as a package graph with no dependencies.
    let cache = Cache::new(tmp.path().join("home"));
    assert_eq!(load(&report.dir, &cache).unwrap().packages.len(), 1);

    let e = new_package(tmp.path(), "greeter").unwrap_err();
    assert_eq!(e.code, "E0913");
    let e = new_package(tmp.path(), "My-Tool").unwrap_err();
    assert_eq!(e.code, "E0910");
    assert!(e.notes.iter().any(|n| n == "try `glass new my_tool`"), "{:?}", e.notes);
}
