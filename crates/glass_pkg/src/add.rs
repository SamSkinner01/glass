//! `glass add URL@REF` (ADR-085).

use crate::cache::Cache;
use crate::effects::EffectSet;
use crate::graph::{fetch_manifest, obtain, short, write_lock_file, FetchReport};
use crate::lockfile::{LockedPackage, Lockfile};
use crate::manifest::{check_git_url, is_top_level_module, repo_key, DepSource, Manifest, MANIFEST};
use crate::names::{check_name, sanitize_name};
use crate::scan::{scan_package_effects, EffectScan};
use glass_diag::{Diagnostic, SourceFile};
use std::path::Path;
use toml_edit::{Array, DocumentMut, InlineTable, Item, Value};

/// Options for [`add`].
#[derive(Debug, Clone, Default)]
pub struct AddOptions {
    /// The import name; by default the dependency's own `[package] name`.
    pub name: Option<String>,
}

/// What [`add`] wrote.
#[derive(Debug, Clone)]
pub struct AddReport {
    /// The `[dependencies]` key.
    pub name: String,
    pub url: String,
    /// The full commit hash written as `rev`.
    pub rev: String,
    /// The ref as given (`v1.2`), or `HEAD` when none was.
    pub requested: String,
    /// What it resolved through: `refs/tags/v1.2`, `refs/heads/main`, `HEAD`, `commit`.
    pub resolved_via: String,
    /// The tree hash recorded in glass.lock.
    pub hash: String,
    /// The `effects` written: what the dependency's own code declares.
    pub effects: EffectSet,
    /// Where each effect comes from.
    pub scan: EffectScan,
    /// The entry this replaced, if the repository was already a dependency.
    pub previous: Option<PreviousEntry>,
    /// The line as written to glass.toml.
    pub entry: String,
    /// The resolved graph and the lock that was written.
    pub fetch: FetchReport,
}

/// An entry `glass add` replaced.
#[derive(Debug, Clone)]
pub struct PreviousEntry {
    pub rev: String,
    pub effects: Option<EffectSet>,
}

/// Splits `URL@REF`. The ref is after the last `@`, unless that part contains
/// `:` (never valid in a ref name), as in `git@github.com:me/repo`. A missing
/// ref means the remote's default branch.
pub fn parse_spec(spec: &str) -> (String, Option<String>) {
    if let Some(i) = spec.rfind('@') {
        let (url, r) = (&spec[..i], &spec[i + 1..]);
        // An `@` before the host's end is user info (`https://me@host/...`).
        let in_authority = match url.find("://") {
            Some(i) => !url[i + 3..].contains('/'),
            None => !url.contains(':'),
        };
        if !r.contains(':') && !url.is_empty() && !in_authority {
            return (url.to_string(), (!r.is_empty()).then(|| r.to_string()));
        }
    }
    (spec.to_string(), None)
}

/// `glass add`: resolves the ref to a full commit, fetches it into the cache,
/// computes the effects its own code declares, then writes the
/// `[dependencies]` entry and glass.lock. Re-adding a repository that's
/// already a dependency updates that entry (an upgrade). Nothing is written
/// unless the whole graph, including the new dependency's own dependencies,
/// resolves.
pub fn add(root_dir: &Path, cache: &Cache, spec: &str, opts: &AddOptions) -> Result<AddReport, Vec<Diagnostic>> {
    let manifest = Manifest::load(root_dir)?;
    let (url, requested) = parse_spec(spec);
    if let Err(why) = check_git_url(&url) {
        return Err(vec![Diagnostic::new("E0906", format!("invalid git URL `{url}`: {why}"))
            .note("write `glass add URL@REF`, where REF is a tag, branch or commit, e.g. `glass add https://github.com/example/textkit@v1.2`")]);
    }
    let requested = requested.unwrap_or_else(|| "HEAD".to_string());
    let existing = manifest.dependencies.iter().find(|d| d.git_url().is_some_and(|u| repo_key(u) == repo_key(&url)));

    let git_err = |e: crate::git::GitError| {
        let mut d = Diagnostic::new("E0906", e.message);
        d.notes = e.notes;
        vec![d]
    };
    let resolved = crate::git::resolve_ref(&url, &requested).map_err(git_err)?;
    let rev = resolved.commit.clone();

    let old_lock = Lockfile::load(root_dir)?;
    let (dir, hash, _) = obtain(cache, old_lock.as_ref(), &url, &rev).map_err(|d| vec![d])?;
    if !dir.join(MANIFEST).is_file() {
        return Err(vec![Diagnostic::new("E0909", format!("{url} at {} isn't a Glass package: it has no glass.toml at its root", short(&rev)))]);
    }
    let dep_manifest = Manifest::load(&dir)?;

    // The import name.
    let name = match (&opts.name, existing) {
        (Some(n), Some(e)) if *n != e.name => {
            return Err(vec![Diagnostic::new("E0907", format!("{url} is already a dependency named `{}`", e.name))
                .at(&manifest.file, e.key_span)
                .note("each repository has one entry; to rename it, change this key")]);
        }
        (Some(n), _) => n.clone(),
        (None, Some(e)) => e.name.clone(),
        (None, None) => {
            if check_name(&dep_manifest.name).is_ok() {
                dep_manifest.name.clone()
            } else {
                let base = repo_key(&url).rsplit(['/', ':']).next().unwrap_or("").to_string();
                sanitize_name(&base).unwrap_or_else(|| "dependency".into())
            }
        }
    };
    if let Err(why) = check_name(&name) {
        return Err(vec![Diagnostic::new("E0910", format!("invalid dependency name `{name}`: {why}"))
            .note("pick a snake_case name with `--name`")]);
    }
    if existing.is_none() {
        if let Some(other) = manifest.dependency(&name) {
            let what = match &other.source {
                DepSource::Git { url, .. } => url.clone(),
                DepSource::Path { path } => path.clone(),
            };
            return Err(vec![Diagnostic::new("E0907", format!("there's already a dependency named `{name}` ({what})"))
                .at(&manifest.file, other.key_span)
                .note(format!("choose another import name: `glass add {spec} --name OTHER`"))]);
        }
        if is_top_level_module(root_dir, &name) {
            return Err(vec![Diagnostic::new("E0907", format!("dependency name `{name}` is also a module of this package (src/{name}.gls or src/{name}/)"))
                .note(format!("choose another import name: `glass add {spec} --name OTHER`"))]);
        }
    }

    let scan = scan_package_effects(&dir)
        .map_err(|e| vec![Diagnostic::new("E0911", format!("can't read the dependency's sources in {}: {e}", dir.display()))])?;
    let effects = scan.effects;
    let write_url = existing.and_then(|e| e.git_url()).unwrap_or(&url).to_string();
    let previous = existing.map(|e| PreviousEntry {
        rev: match &e.source {
            DepSource::Git { rev, .. } => rev.clone(),
            DepSource::Path { .. } => String::new(),
        },
        effects: e.effects,
    });

    let new_text = write_entry(&manifest.file.text, &name, &write_url, &rev, effects)
        .map_err(|m| vec![Diagnostic::new("E0901", format!("can't update glass.toml: {m}")).at(&manifest.file, Default::default())])?;
    let new_file = SourceFile::new(manifest.file.name.clone(), new_text.clone());
    let new_manifest = Manifest::parse(&new_file, root_dir)?;
    let entry = new_manifest
        .dependency(&name)
        .map(|d| format!("{name} = {}", new_file.slice(d.span).trim()))
        .unwrap_or_default();

    // Resolve everything (the new dependency's own dependencies included)
    // before writing anything.
    let mut lock = old_lock.unwrap_or_default();
    lock.packages.push(LockedPackage { name: dep_manifest.name.clone(), git: write_url.clone(), rev: rev.clone(), hash: hash.clone() });
    let mut fetch = fetch_manifest(new_manifest, cache, Some(lock), false)?;

    crate::fsutil::write_atomic(&root_dir.join(MANIFEST), new_text.as_bytes())
        .map_err(|e| vec![Diagnostic::new("E0911", format!("can't write {}: {e}", root_dir.join(MANIFEST).display()))])?;
    fetch.lock_changed = write_lock_file(&fetch.lock, root_dir)?;

    Ok(AddReport {
        name,
        url: write_url,
        rev,
        requested,
        resolved_via: resolved.via,
        hash,
        effects,
        scan,
        previous,
        entry,
        fetch,
    })
}

/// Sets `[dependencies].name` to `{ git, rev, effects }`, keeping the rest of
/// the file (comments, order, formatting) as it was.
pub fn write_entry(text: &str, name: &str, url: &str, rev: &str, effects: EffectSet) -> Result<String, String> {
    let mut doc: DocumentMut = text.parse().map_err(|e: toml_edit::TomlError| e.message().to_string())?;
    if !doc.contains_key("dependencies") {
        doc["dependencies"] = toml_edit::table();
    }
    let deps = doc["dependencies"].as_table_like_mut().ok_or("`dependencies` isn't a table")?;
    let arr: Array = effects.names().into_iter().collect();
    match deps.get_mut(name) {
        Some(item) if item.is_table() => {
            let t = item.as_table_mut().expect("checked");
            t["git"] = toml_edit::value(url);
            t["rev"] = toml_edit::value(rev);
            t["effects"] = toml_edit::value(arr);
        }
        Some(item) if item.is_inline_table() => {
            let t = item.as_inline_table_mut().expect("checked");
            t.insert("git", Value::from(url));
            t.insert("rev", Value::from(rev));
            t.insert("effects", Value::Array(arr));
            t.fmt();
        }
        _ => {
            let mut t = InlineTable::new();
            t.insert("git", Value::from(url));
            t.insert("rev", Value::from(rev));
            t.insert("effects", Value::Array(arr));
            t.fmt();
            deps.insert(name, Item::Value(Value::InlineTable(t)));
        }
    }
    Ok(doc.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn specs() {
        assert_eq!(parse_spec("https://x.org/a/b@v1.2"), ("https://x.org/a/b".into(), Some("v1.2".into())));
        assert_eq!(parse_spec("https://x.org/a/b@feature/x"), ("https://x.org/a/b".into(), Some("feature/x".into())));
        assert_eq!(parse_spec("https://x.org/a/b"), ("https://x.org/a/b".into(), None));
        assert_eq!(parse_spec("git@github.com:me/repo"), ("git@github.com:me/repo".into(), None));
        assert_eq!(parse_spec("git@github.com:me/repo@v2"), ("git@github.com:me/repo".into(), Some("v2".into())));
        assert_eq!(parse_spec("https://user@x.org/a/b"), ("https://user@x.org/a/b".into(), None));
        assert_eq!(parse_spec("file:///tmp/r@0123abc"), ("file:///tmp/r".into(), Some("0123abc".into())));
    }

    #[test]
    fn writes_entries_preserving_the_file() {
        let h = "9fceb02d0ae598e95dc970b74767f19372d61af8";
        let text = "# my tool\n[package]\nname = \"a\"   # the name\nlanguage = \"0.1\"\n";
        let out = write_entry(text, "textkit", "https://x.org/t", h, EffectSet::EMPTY).unwrap();
        assert_eq!(
            out,
            format!("# my tool\n[package]\nname = \"a\"   # the name\nlanguage = \"0.1\"\n\n[dependencies]\ntextkit = {{ git = \"https://x.org/t\", rev = \"{h}\", effects = [] }}\n")
        );
        // Updating keeps the key's place; effects are rewritten.
        let io: EffectSet = [crate::Effect::Io, crate::Effect::Net].into_iter().collect();
        let h2 = "1111111111111111111111111111111111111111";
        let out2 = write_entry(&out, "textkit", "https://x.org/t", h2, io).unwrap();
        assert!(out2.contains(&format!("textkit = {{ git = \"https://x.org/t\", rev = \"{h2}\", effects = [\"io\", \"net\"] }}")), "{out2}");
    }
}
