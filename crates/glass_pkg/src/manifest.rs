//! `glass.toml`: parsing and validation (PROMPT.md §4.11, ADR-084, ADR-087).
//!
//! The schema is closed. Unknown keys are errors, because a silently ignored
//! `branch = "main"` or `version = "1.2"` would mean something different
//! from what its author expected:
//!
//! ```toml
//! [package]
//! name = "report_tool"          # snake_case; required
//! language = "0.1"              # the language version; required
//!
//! [dependencies]                # optional; the key is the import name
//! shared = { path = "../shared" }                       # effects optional
//! textkit = { git = "https://github.com/example/textkit",
//!             rev = "<full 40-character commit hash>",  # required
//!             effects = [] }                            # required for git
//! ```
//!
//! Every problem is a diagnostic with a span into the file. All of them are
//! reported in one pass.

use crate::effects::{Effect, EffectSet};
use crate::names::{check_name, closest};
use glass_diag::{Diagnostic, Edit, Fix, SourceFile, Span};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use toml_edit::{ImDocument, Item, TableLike};

/// The manifest file name.
pub const MANIFEST: &str = "glass.toml";

/// The language versions this toolchain implements.
pub const LANGUAGE_VERSIONS: &[&str] = &["0.1"];

/// A parsed, validated `glass.toml`.
#[derive(Clone, Debug)]
pub struct Manifest {
    /// The file's text, for spans in diagnostics.
    pub file: Arc<SourceFile>,
    /// The package directory (the one holding `glass.toml`).
    pub dir: PathBuf,
    /// `[package] name`.
    pub name: String,
    pub name_span: Span,
    /// `[package] language`.
    pub language: String,
    /// `[dependencies]`, in file order.
    pub dependencies: Vec<Dependency>,
}

/// One `[dependencies]` entry.
#[derive(Clone, Debug)]
pub struct Dependency {
    /// The key: the name the package imports it by (`use textkit.wrap`).
    pub name: String,
    pub key_span: Span,
    /// The whole entry value (the inline table or the sub-table).
    pub span: Span,
    pub source: DepSource,
    /// `effects`, or `None` when absent (only allowed for path dependencies,
    /// where it means no limit).
    pub effects: Option<EffectSet>,
    /// The span of the `effects` array, when present.
    pub effects_span: Option<Span>,
}

/// Where a dependency comes from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DepSource {
    /// A git repository pinned to a full commit hash.
    Git { url: String, rev: String },
    /// Another package on disk, relative to this package's directory.
    Path { path: String },
}

impl Dependency {
    pub fn git_url(&self) -> Option<&str> {
        match &self.source {
            DepSource::Git { url, .. } => Some(url),
            DepSource::Path { .. } => None,
        }
    }
}

impl Manifest {
    /// Reads and validates `dir/glass.toml`. The file is named in diagnostics
    /// by its path relative to the current directory when possible.
    pub fn load(dir: &Path) -> Result<Manifest, Vec<Diagnostic>> {
        let path = dir.join(MANIFEST);
        let text = match std::fs::read_to_string(&path) {
            Ok(t) => t,
            Err(e) => {
                return Err(vec![Diagnostic::new("E0911", format!("can't read {}: {e}", path.display()))]);
            }
        };
        let file = SourceFile::new(display_path(&path), text);
        Manifest::parse(&file, dir)
    }

    /// Validates manifest text. `dir` is the package directory: dependency
    /// keys are checked against the modules in `dir/src`, and relative `path`
    /// dependencies are resolved from it.
    pub fn parse(file: &Arc<SourceFile>, dir: &Path) -> Result<Manifest, Vec<Diagnostic>> {
        let mut p = Parser { file: file.clone(), diags: Vec::new() };
        let m = p.manifest(dir);
        match m {
            Some(m) if p.diags.is_empty() => Ok(m),
            _ => Err(p.diags),
        }
    }

    /// The dependency with this import name.
    pub fn dependency(&self, name: &str) -> Option<&Dependency> {
        self.dependencies.iter().find(|d| d.name == name)
    }
}

/// A path for diagnostics: relative to the current directory when it's inside it.
pub fn display_path(path: &Path) -> String {
    if let Ok(cwd) = std::env::current_dir() {
        if let Ok(rel) = path.strip_prefix(&cwd) {
            return rel.display().to_string();
        }
    }
    path.display().to_string()
}

/// Searches `start` and its parents for a directory holding `glass.toml`.
pub fn find_package_root(start: &Path) -> Option<PathBuf> {
    let mut dir = Some(start);
    while let Some(d) = dir {
        if d.join(MANIFEST).is_file() {
            return Some(d.to_path_buf());
        }
        dir = d.parent();
    }
    None
}

/// [`find_package_root`] from the current directory, or E0912.
pub fn current_package_root() -> Result<PathBuf, Diagnostic> {
    let cwd = std::env::current_dir().map_err(|e| Diagnostic::new("E0911", format!("can't read the current directory: {e}")))?;
    find_package_root(&cwd).ok_or_else(|| {
        Diagnostic::new("E0912", format!("no glass.toml in {} or any parent directory", cwd.display()))
            .note("run this inside a package, or create one with `glass new NAME`")
    })
}

/// True when `name` is a top-level module of the package in `dir`:
/// `src/NAME.gls` or a directory `src/NAME/`.
pub fn is_top_level_module(dir: &Path, name: &str) -> bool {
    let src = dir.join("src");
    src.join(format!("{name}.gls")).is_file() || src.join(name).is_dir()
}

/// Checks a git URL. Only `https://`, `http://`, `ssh://`, `git://`,
/// `file://` and scp-style `user@host:path` are accepted, so a manifest can't
/// smuggle a git option (`--upload-pack=...`) or a command transport
/// (`ext::...`) into the `git` command line.
pub fn check_git_url(url: &str) -> Result<(), String> {
    if url.is_empty() {
        return Err("the URL is empty".into());
    }
    if url.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err("URLs can't contain spaces or control characters".into());
    }
    if url.starts_with('-') {
        return Err("URLs can't start with `-`".into());
    }
    const SCHEMES: &[&str] = &["https://", "http://", "ssh://", "git://", "file://"];
    if SCHEMES.iter().any(|s| url.starts_with(s) && url.len() > s.len()) {
        return Ok(());
    }
    // scp-like: user@host:path, with no scheme
    if let Some((userhost, path)) = url.split_once(':') {
        if userhost.contains('@') && !userhost.contains('/') && !path.is_empty() && !path.starts_with("//") {
            return Ok(());
        }
    }
    Err("use an `https://`, `ssh://`, `git://`, `file://` or `user@host:path` URL; for a package on disk, use `path = \"...\"`".into())
}

/// The repository identity used for "one commit per repository" (ADR-088):
/// the URL without trailing slashes or a `.git` suffix.
pub fn repo_key(url: &str) -> String {
    let mut s = url.trim_end_matches('/');
    if let Some(stripped) = s.strip_suffix(".git") {
        s = stripped;
    }
    s.trim_end_matches('/').to_string()
}

/// True for a full, lowercase 40-character hexadecimal commit hash.
pub fn is_full_hash(rev: &str) -> bool {
    rev.len() == 40 && rev.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// Folk names for effects, mapped to the real one.
const EFFECT_ALIASES: &[(&str, &str)] = &[
    ("time", "clock"),
    ("stdio", "io"),
    ("stdout", "io"),
    ("console", "io"),
    ("print", "io"),
    ("network", "net"),
    ("http", "net"),
    ("file", "fs"),
    ("files", "fs"),
    ("filesystem", "fs"),
    ("disk", "fs"),
    ("process", "proc"),
    ("subprocess", "proc"),
    ("exec", "proc"),
    ("rand", "random"),
    ("rng", "random"),
    ("environment", "env"),
    ("atom", "state"),
];

struct Parser {
    file: Arc<SourceFile>,
    diags: Vec<Diagnostic>,
}

fn span_of(r: Option<std::ops::Range<usize>>) -> Span {
    r.map(|r| Span::new(r.start, r.end)).unwrap_or_default()
}

impl Parser {
    fn err(&mut self, code: &'static str, span: Span, msg: impl Into<String>) -> &mut Diagnostic {
        self.diags.push(Diagnostic::new(code, msg).at(&self.file, span));
        self.diags.last_mut().unwrap()
    }

    /// A certain fix that deletes the lines `span` occupies, when nothing else
    /// shares them.
    fn delete_lines_fix(&self, title: &str, span: Span) -> Option<Fix> {
        let text = &self.file.text;
        let (s, e) = (span.start as usize, span.end as usize);
        let line_start = text[..s].rfind('\n').map_or(0, |i| i + 1);
        if !text[line_start..s].trim().is_empty() {
            return None;
        }
        let line_end = text[e..].find('\n').map_or(text.len(), |i| e + i + 1);
        let rest = text[e..line_end].trim();
        if !(rest.is_empty() || rest.starts_with('#')) {
            return None;
        }
        Some(Fix::certain(title, vec![Edit { span: Span::new(line_start, line_end), replacement: String::new() }]))
    }

    fn manifest(&mut self, dir: &Path) -> Option<Manifest> {
        let doc = match ImDocument::parse(self.file.text.clone()) {
            Ok(d) => d,
            Err(e) => {
                let span = span_of(e.span());
                let msg = e.message().trim().lines().map(str::trim).collect::<Vec<_>>().join("; ");
                self.err("E0901", span, format!("glass.toml isn't valid TOML: {msg}"));
                return None;
            }
        };
        let root = doc.as_table();
        for (key, item) in root.iter() {
            let kspan = span_of(root.key(key).and_then(|k| k.span()));
            match key {
                "package" | "dependencies" => {
                    if item.as_table_like().is_none() {
                        self.err("E0901", kspan, format!("`{key}` must be a table: `[{key}]`"));
                    }
                }
                _ => {
                    let span = if kspan.is_empty() { span_of(item.span()) } else { kspan };
                    let mut notes = vec!["glass.toml has two sections: `[package]` and `[dependencies]`".to_string()];
                    if key.contains("dependencies") {
                        notes.push("there are no dev, build or target-specific dependencies: every dependency goes in `[dependencies]`".into());
                    }
                    let fix = closest(key, ["package", "dependencies"]).map(|c| (c, kspan));
                    let d = self.err("E0901", span, format!("unknown section `{key}`"));
                    d.notes.extend(notes);
                    if let Some((c, ks)) = fix {
                        if !ks.is_empty() {
                            d.fixes.push(Fix::maybe(format!("rename to `{c}`"), vec![Edit { span: ks, replacement: c.into() }]));
                        }
                    }
                }
            }
        }

        let (name, name_span, language) = match root.get("package").and_then(|i| i.as_table_like()) {
            Some(pkg) => self.package(pkg),
            None => {
                if root.get("package").is_none() {
                    let guess = dir.file_name().and_then(|n| n.to_str()).and_then(crate::names::sanitize_name);
                    let guess = guess.unwrap_or_else(|| "my_package".into());
                    let insert = format!("[package]\nname = \"{guess}\"\nlanguage = \"{}\"\n\n", LANGUAGE_VERSIONS[0]);
                    let d = self.err("E0901", Span::empty(0), "glass.toml has no `[package]` section");
                    d.notes.push("every package declares its name and language version".into());
                    d.fixes.push(Fix::maybe("add a `[package]` section", vec![Edit { span: Span::empty(0), replacement: insert }]));
                }
                (None, Span::default(), None)
            }
        };

        let mut deps = Vec::new();
        if let Some(table) = root.get("dependencies").and_then(|i| i.as_table_like()) {
            for (key, item) in table.iter() {
                let key_span = span_of(table.key(key).and_then(|k| k.span()));
                if let Some(d) = self.dependency(key, key_span, item, dir) {
                    deps.push(d);
                }
            }
            // One import name per entry is guaranteed by TOML; one commit per
            // repository within this manifest is checked here (ADR-088).
            for (i, a) in deps.iter().enumerate() {
                for b in &deps[..i] {
                    if let (DepSource::Git { url: ua, rev: ra }, DepSource::Git { url: ub, rev: rb }) = (&a.source, &b.source) {
                        if repo_key(ua) == repo_key(ub) && ra != rb {
                            let (aspan, bspan, an, bn) = (a.key_span, b.key_span, a.name.clone(), b.name.clone());
                            let d = Diagnostic::new("E0905", format!("`{an}` and `{bn}` pin different commits of {}", repo_key(ua)))
                                .at(&self.file, aspan)
                                .label(bspan, format!("`{bn}` pins {}", &rb[..rb.len().min(12)]))
                                .note(format!("`{an}` pins {ra}"))
                                .note(format!("`{bn}` pins {rb}"))
                                .note("each repository resolves to exactly one commit per build; keep one entry");
                            self.diags.push(d);
                        }
                    }
                }
            }
        }

        Some(Manifest {
            file: self.file.clone(),
            dir: dir.to_path_buf(),
            name: name?,
            name_span,
            language: language?,
            dependencies: deps,
        })
    }

    fn package(&mut self, pkg: &dyn TableLike) -> (Option<String>, Span, Option<String>) {
        let header = Span::empty(0);
        let mut name = None;
        let mut name_span = Span::default();
        let mut language = None;
        for (key, item) in pkg.iter() {
            let kspan = span_of(pkg.key(key).and_then(|k| k.span()));
            let vspan = span_of(item.span());
            match key {
                "name" => match item.as_str() {
                    Some(n) => {
                        name_span = vspan;
                        if let Err(why) = check_name(n) {
                            let d = self.err("E0910", vspan, format!("invalid package name `{n}`: {why}"));
                            if let Some(s) = crate::names::sanitize_name(n) {
                                d.fixes.push(Fix::maybe(format!("use `{s}`"), vec![Edit { span: vspan, replacement: format!("\"{s}\"") }]));
                            }
                        } else {
                            name = Some(n.to_string());
                        }
                    }
                    None => {
                        self.err("E0901", vspan, format!("`name` must be a string, not {}", item.type_name()));
                    }
                },
                "language" => match item.as_str() {
                    Some(v) if LANGUAGE_VERSIONS.contains(&v) => language = Some(v.to_string()),
                    Some(v) => {
                        let d = self.err("E0901", vspan, format!("unknown language version `{v}`"));
                        d.notes.push(format!("this toolchain implements language {}", LANGUAGE_VERSIONS.join(", ")));
                    }
                    None => {
                        self.err("E0901", vspan, format!("`language` must be a string such as \"{}\"", LANGUAGE_VERSIONS[0]));
                    }
                },
                _ => {
                    let span = kspan.to(vspan);
                    let fix = self.delete_lines_fix(&format!("remove `{key}`"), span);
                    let msg = if key == "version" {
                        "packages have no version".to_string()
                    } else {
                        format!("unknown key `{key}` in `[package]`")
                    };
                    let suggestion = closest(key, ["name", "language"]);
                    let d = self.err("E0901", kspan, msg);
                    if key == "version" {
                        d.notes.push("Glass has no registry: dependents pin a full commit hash, so a version number would never be read".into());
                    } else if key == "edition" {
                        d.notes.push("the language version is `language = \"0.1\"`".into());
                    }
                    if let Some(s) = suggestion {
                        d.notes.push(format!("did you mean `{s}`?"));
                    }
                    d.notes.push("`[package]` has exactly two keys: `name` and `language`".into());
                    if let Some(f) = fix {
                        d.fixes.push(f);
                    }
                }
            }
        }
        if pkg.get("name").is_none() {
            let at = self.package_header_span(header);
            let d = self.err("E0901", at, "`[package]` has no `name`");
            d.notes.push("add `name = \"my_package\"` (snake_case)".into());
        }
        if language.is_none() && pkg.get("language").is_none() {
            let at = self.package_header_span(header);
            let d = self.err("E0901", at, "`[package]` has no `language`");
            d.notes.push(format!("add `language = \"{}\"`, the language version this package is written in", LANGUAGE_VERSIONS[0]));
        }
        (name, name_span, language)
    }

    /// The `[package]` header, for "missing key" errors.
    fn package_header_span(&self, fallback: Span) -> Span {
        match self.file.text.find("[package]") {
            Some(i) => Span::new(i, i + "[package]".len()),
            None => fallback,
        }
    }

    fn dependency(&mut self, key: &str, key_span: Span, item: &Item, dir: &Path) -> Option<Dependency> {
        let span = span_of(item.span());
        let mut ok = true;
        if let Err(why) = check_name(key) {
            if key == "std" {
                self.err("E0907", key_span, "a dependency can't be named `std`")
                    .notes
                    .push("`std` is the standard library; pick another key".into());
            } else {
                let d = self.err("E0910", key_span, format!("invalid dependency name `{key}`: {why}"));
                d.notes.push("the key is the name you import (`use textkit.wrap`)".into());
                if let Some(s) = crate::names::sanitize_name(key) {
                    d.fixes.push(Fix::maybe(format!("use `{s}`"), vec![Edit { span: key_span, replacement: s }]));
                }
            }
            ok = false;
        } else if is_top_level_module(dir, key) {
            let d = self.err("E0907", key_span, format!("dependency `{key}` has the same name as the module `{key}` in this package"));
            d.notes.push(format!("`use {key}.x` would be ambiguous; rename the dependency key or the module"));
            ok = false;
        }

        let Some(t) = item.as_table_like() else {
            let what = if item.is_str() { "a version string".to_string() } else { item.type_name().to_string() };
            let d = self.err("E0901", span, format!("dependency `{key}` must be a table, not {what}"));
            if item.is_str() {
                d.notes.push("Glass has no registry and no version requirements: a git dependency is pinned to a commit".into());
            }
            d.notes.push("write `{ git = \"URL\", rev = \"<40-character commit hash>\", effects = [] }` or `{ path = \"../dir\" }`".into());
            d.notes.push("`glass add URL@REF` writes a git entry for you, with the hash and effects filled in".into());
            return None;
        };

        let mut git: Option<(String, Span)> = None;
        let mut rev: Option<(String, Span)> = None;
        let mut path: Option<(String, Span)> = None;
        let mut effects: Option<(EffectSet, Span)> = None;
        let has_effects = t.contains_key("effects");
        for (k, v) in t.iter() {
            let kspan = span_of(t.key(k).and_then(|kk| kk.span()));
            let vspan = span_of(v.span());
            match k {
                "git" | "rev" | "path" => {
                    let Some(s) = v.as_str() else {
                        self.err("E0901", vspan, format!("`{k}` must be a string, not {}", v.type_name()));
                        ok = false;
                        continue;
                    };
                    let slot = match k {
                        "git" => &mut git,
                        "rev" => &mut rev,
                        _ => &mut path,
                    };
                    *slot = Some((s.to_string(), vspan));
                }
                "effects" => match self.effects(v) {
                    Some(set) => effects = Some((set, vspan)),
                    None => ok = false,
                },
                "tag" | "branch" | "version" => {
                    let d = self.err("E0901", kspan, format!("dependencies can't use `{k}`"));
                    if k == "version" {
                        d.notes.push("there is no registry and there are no version ranges: a git dependency is pinned by `rev`, a full commit hash".into());
                    } else {
                        d.notes.push(format!("a {k} can move, so `rev` must be a full commit hash"));
                    }
                    let url = t.get("git").and_then(|g| g.as_str()).unwrap_or("URL");
                    let r = v.as_str().unwrap_or("REF");
                    d.notes.push(format!("run `glass add {url}@{r}` to look up the hash and rewrite this entry"));
                    ok = false;
                }
                _ => {
                    let d = self.err("E0901", kspan, format!("unknown key `{k}` in dependency `{key}`"));
                    if let Some(c) = closest(k, ["git", "rev", "effects", "path"]) {
                        d.fixes.push(Fix::maybe(format!("rename to `{c}`"), vec![Edit { span: kspan, replacement: c.into() }]));
                    }
                    d.notes.push("a dependency has `git`, `rev` and `effects`, or `path` and optionally `effects`".into());
                    ok = false;
                }
            }
        }

        let source = match (git, path) {
            (Some(_), Some((_, pspan))) => {
                self.err("E0901", pspan, format!("dependency `{key}` has both `git` and `path`"))
                    .notes
                    .push("use `git` for a published repository or `path` for a package on disk, not both".into());
                return None;
            }
            (None, None) => {
                let d = self.err("E0901", key_span, format!("dependency `{key}` has neither `git` nor `path`"));
                d.notes.push("write `{ git = \"URL\", rev = \"<40-character commit hash>\", effects = [] }` or `{ path = \"../dir\" }`".into());
                d.notes.push("`glass add URL@REF` writes a git entry for you".into());
                return None;
            }
            (None, Some((p, pspan))) => {
                if let Some((_, rspan)) = &rev {
                    self.err("E0901", *rspan, "`rev` only applies to git dependencies");
                    ok = false;
                }
                if p.is_empty() {
                    self.err("E0901", pspan, "`path` is empty");
                    ok = false;
                }
                DepSource::Path { path: p }
            }
            (Some((url, uspan)), None) => {
                if let Err(why) = check_git_url(&url) {
                    self.err("E0901", uspan, format!("invalid git URL `{url}`: {why}"));
                    ok = false;
                }
                let moving_ref = ["tag", "branch", "version"].iter().any(|k| t.contains_key(k));
                let rev = match rev {
                    // Already reported as "dependencies can't use `branch`".
                    None if moving_ref => String::new(),
                    None => {
                        let d = self.err("E0901", key_span, format!("git dependency `{key}` has no `rev`"));
                        d.notes.push("`rev` must be a full 40-character commit hash".into());
                        d.notes.push(format!("run `glass add {url}@TAG` (or a branch or commit) to look it up"));
                        ok = false;
                        String::new()
                    }
                    Some((r, rspan)) => {
                        if !is_full_hash(&r) {
                            ok = false;
                            self.bad_rev(&url, &r, rspan);
                        }
                        r
                    }
                };
                if !has_effects {
                    let fix = add_effects_fix(&self.file.text, span);
                    let d = self.err("E0901", key_span, format!("git dependency `{key}` has no `effects` limit"));
                    d.notes.push("`effects` lists what the dependency's own code may do; it's required for git dependencies".into());
                    d.notes.push("`effects = []` is the strictest: the dependency must be pure".into());
                    d.notes.push(format!("`glass add {url}@{rev}` computes the effects the dependency uses"));
                    if let Some(f) = fix {
                        d.fixes.push(f);
                    }
                    ok = false;
                }
                DepSource::Git { url, rev }
            }
        };

        if !ok {
            return None;
        }
        Some(Dependency {
            name: key.to_string(),
            key_span,
            span,
            source,
            effects: effects.map(|(s, _)| s),
            effects_span: effects.map(|(_, s)| s),
        })
    }

    fn bad_rev(&mut self, url: &str, r: &str, rspan: Span) {
        let is_hex = !r.is_empty() && r.bytes().all(|b| b.is_ascii_hexdigit());
        if is_hex && r.len() == 40 {
            let lower = r.to_ascii_lowercase();
            self.err("E0901", rspan, "commit hashes are written in lowercase")
                .fixes
                .push(Fix::certain("lowercase the hash", vec![Edit { span: rspan, replacement: format!("\"{lower}\"") }]));
        } else if is_hex && r.len() < 40 {
            let d = self.err("E0901", rspan, format!("`rev` is a short hash ({} characters)", r.len()));
            d.notes.push("short hashes can become ambiguous; `rev` must be the full 40-character commit hash".into());
            d.notes.push(format!("run `glass add {url}@{r}` to expand it"));
        } else {
            let d = self.err("E0901", rspan, format!("`rev` must be a full 40-character commit hash, not `{r}`"));
            d.notes.push("tags and branches can move, so they can't pin a dependency".into());
            d.notes.push(format!("run `glass add {url}@{r}` to look up the commit it points to now"));
        }
    }

    fn effects(&mut self, v: &Item) -> Option<EffectSet> {
        let vspan = span_of(v.span());
        let Some(arr) = v.as_array() else {
            let d = self.err("E0901", vspan, format!("`effects` must be an array of effect names, not {}", v.type_name()));
            d.notes.push("for example `effects = []` or `effects = [\"io\", \"net\"]`".into());
            return None;
        };
        let mut set = EffectSet::new();
        let mut ok = true;
        for el in arr.iter() {
            let espan = span_of(el.span());
            let Some(name) = el.as_str() else {
                self.err("E0901", espan, format!("effect names are strings, not {}", el.type_name()));
                ok = false;
                continue;
            };
            match Effect::from_name(name) {
                Some(e) if set.contains(e) => {
                    self.err("E0901", espan, format!("`{name}` is listed twice"));
                    ok = false;
                }
                Some(e) => set.insert(e),
                None => {
                    ok = false;
                    let alias = EFFECT_ALIASES.iter().find(|(a, _)| *a == name).map(|(_, r)| *r);
                    let near = closest(name, Effect::ALL.iter().map(|e| e.as_str()));
                    let d = self.err("E0602", espan, format!("unknown effect `{name}`"));
                    d.notes.push("the effects are io, fs, net, env, clock, random, proc and state".into());
                    if let Some(a) = alias {
                        d.fixes.push(Fix::certain(format!("use `{a}`"), vec![Edit { span: espan, replacement: format!("\"{a}\"") }]));
                    } else if let Some(n) = near {
                        d.fixes.push(Fix::maybe(format!("use `{n}`"), vec![Edit { span: espan, replacement: format!("\"{n}\"") }]));
                    }
                }
            }
        }
        ok.then_some(set)
    }
}

/// A fix inserting `, effects = []` before the closing `}` of an inline table.
fn add_effects_fix(text: &str, entry: Span) -> Option<Fix> {
    let s = text.get(entry.start as usize..entry.end as usize)?;
    if !s.trim_end().ends_with('}') {
        return None;
    }
    let close = entry.start as usize + s.rfind('}')?;
    let before = text[..close].trim_end();
    let at = before.len();
    let sep = if before.ends_with('{') || before.ends_with(',') { " " } else { ", " };
    Some(Fix::maybe(
        "add the strictest limit, `effects = []`",
        vec![Edit { span: Span::new(at, at), replacement: format!("{sep}effects = []") }],
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(text: &str) -> Result<Manifest, Vec<Diagnostic>> {
        let f = SourceFile::new("glass.toml", text);
        Manifest::parse(&f, Path::new("/nonexistent"))
    }

    const H: &str = "9fceb02d0ae598e95dc970b74767f19372d61af8";

    #[test]
    fn spec_example_parses() {
        let m = parse(&format!(
            "[package]\nname = \"report_tool\"\nlanguage = \"0.1\"\n\n[dependencies]\nshared = {{ path = \"../shared\" }}\ntextkit = {{ git = \"https://github.com/example/textkit\", rev = \"{H}\", effects = [] }}\n"
        ))
        .unwrap();
        assert_eq!(m.name, "report_tool");
        assert_eq!(m.language, "0.1");
        assert_eq!(m.dependencies.len(), 2);
        assert_eq!(m.dependencies[0].source, DepSource::Path { path: "../shared".into() });
        assert_eq!(m.dependencies[0].effects, None);
        assert_eq!(
            m.dependencies[1].source,
            DepSource::Git { url: "https://github.com/example/textkit".into(), rev: H.into() }
        );
        assert_eq!(m.dependencies[1].effects, Some(EffectSet::EMPTY));
        assert_eq!(m.file.slice(m.dependencies[1].key_span), "textkit");
        assert_eq!(m.file.slice(m.dependencies[1].effects_span.unwrap()).trim(), "[]");
    }

    #[test]
    fn subtable_form_parses() {
        let m = parse(&format!(
            "[package]\nname = \"a\"\nlanguage = \"0.1\"\n\n[dependencies.textkit]\ngit = \"https://x.org/t\"\nrev = \"{H}\"\neffects = [\"io\"]\n"
        ))
        .unwrap();
        assert_eq!(m.dependencies[0].effects.unwrap().names(), vec!["io"]);
    }

    #[test]
    fn urls() {
        assert!(check_git_url("https://github.com/a/b").is_ok());
        assert!(check_git_url("git@github.com:a/b.git").is_ok());
        assert!(check_git_url("file:///tmp/x").is_ok());
        assert!(check_git_url("--upload-pack=touch /tmp/x").is_err());
        assert!(check_git_url("ext::sh -c touch% /tmp/pwned").is_err());
        assert!(check_git_url("../local").is_err());
        assert_eq!(repo_key("https://x.org/a/b.git/"), "https://x.org/a/b");
    }
}
