//! `glass.lock`: the content hash of every git package in the build (ADR-086).
//!
//! Written by `glass fetch` and `glass add`, committed, never edited by hand.
//! Only the root package's lock is read; a dependency's own `glass.lock` is
//! ignored. Entries are sorted by URL, then commit, so diffs stay small:
//!
//! ```toml
//! # glass.lock: written by `glass fetch` and `glass add`. Commit it; don't edit it.
//! version = 1
//!
//! [[package]]
//! name = "textkit"
//! git = "https://github.com/example/textkit"
//! rev = "9fceb02d0ae598e95dc970b74767f19372d61af8"
//! hash = "sha256-4f9c…"
//! ```
//!
//! `name` is the dependency's own `[package] name`, for human readers; the
//! lookup key is the repository (`git`, compared with [`repo_key`]) plus `rev`.
//! `hash` is defined in [`crate::hash`]. Path dependencies aren't locked:
//! they're local code that changes as you edit it.

use crate::hash::is_tree_hash;
use crate::manifest::{display_path, is_full_hash, repo_key};
use glass_diag::{Diagnostic, SourceFile, Span};
use std::path::Path;
use std::sync::Arc;
use toml_edit::ImDocument;

/// The lock file name.
pub const LOCKFILE: &str = "glass.lock";

/// The format version this toolchain reads and writes.
pub const LOCK_VERSION: i64 = 1;

/// A parsed `glass.lock`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Lockfile {
    pub packages: Vec<LockedPackage>,
}

/// One locked git package.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LockedPackage {
    pub name: String,
    pub git: String,
    pub rev: String,
    pub hash: String,
}

impl Lockfile {
    /// Reads `dir/glass.lock`; `Ok(None)` when there isn't one.
    pub fn load(dir: &Path) -> Result<Option<Lockfile>, Vec<Diagnostic>> {
        let path = dir.join(LOCKFILE);
        let text = match std::fs::read_to_string(&path) {
            Ok(t) => t,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(vec![Diagnostic::new("E0911", format!("can't read {}: {e}", path.display()))]),
        };
        let file = SourceFile::new(display_path(&path), text);
        Lockfile::parse(&file).map(Some)
    }

    /// Parses lock file text.
    pub fn parse(file: &Arc<SourceFile>) -> Result<Lockfile, Vec<Diagnostic>> {
        let span_of = |r: Option<std::ops::Range<usize>>| r.map(|r| Span::new(r.start, r.end)).unwrap_or_default();
        let mut diags = Vec::new();
        let mut err = |span: Span, msg: String| {
            diags.push(
                Diagnostic::new("E0908", msg)
                    .at(file, span)
                    .note("glass.lock is written by `glass fetch`; delete it and run `glass fetch` to write it again"),
            );
        };
        let doc = match ImDocument::parse(file.text.clone()) {
            Ok(d) => d,
            Err(e) => {
                err(span_of(e.span()), format!("glass.lock isn't valid TOML: {}", e.message().trim().lines().map(str::trim).collect::<Vec<_>>().join("; ")));
                return Err(diags);
            }
        };
        let root = doc.as_table();
        match root.get("version").and_then(|v| v.as_integer()) {
            Some(LOCK_VERSION) => {}
            Some(v) => err(span_of(root.get("version").and_then(|i| i.span())), format!("unsupported glass.lock version {v}; this toolchain reads version {LOCK_VERSION}")),
            None => err(Span::empty(0), "glass.lock has no `version`".into()),
        }
        let mut packages = Vec::new();
        if let Some(item) = root.get("package") {
            match item.as_array_of_tables() {
                None => err(span_of(item.span()), "`package` must be an array of tables: `[[package]]`".into()),
                Some(arr) => {
                    for t in arr.iter() {
                        let tspan = span_of(t.span());
                        let get = |k: &str| t.get(k).and_then(|v| v.as_str()).map(str::to_string);
                        let (Some(name), Some(git), Some(rev), Some(hash)) = (get("name"), get("git"), get("rev"), get("hash")) else {
                            err(tspan, "a `[[package]]` entry needs the strings `name`, `git`, `rev` and `hash`".into());
                            continue;
                        };
                        if !is_full_hash(&rev) {
                            err(span_of(t.get("rev").and_then(|i| i.span())), format!("`rev` must be a full commit hash, not `{rev}`"));
                            continue;
                        }
                        if !is_tree_hash(&hash) {
                            err(span_of(t.get("hash").and_then(|i| i.span())), format!("`hash` must be `sha256-` and 64 hex digits, not `{hash}`"));
                            continue;
                        }
                        packages.push(LockedPackage { name, git, rev, hash });
                    }
                }
            }
        }
        for (key, item) in root.iter() {
            if !matches!(key, "version" | "package") {
                err(span_of(root.key(key).and_then(|k| k.span()).or_else(|| item.span())), format!("unknown key `{key}` in glass.lock"));
            }
        }
        if diags.is_empty() {
            Ok(Lockfile { packages })
        } else {
            Err(diags)
        }
    }

    /// The entry for this repository and commit.
    pub fn find(&self, url: &str, rev: &str) -> Option<&LockedPackage> {
        let key = repo_key(url);
        self.packages.iter().find(|p| p.rev == rev && repo_key(&p.git) == key)
    }

    /// The canonical text: sorted entries, one format.
    pub fn to_toml(&self) -> String {
        let mut pkgs = self.packages.clone();
        pkgs.sort_by(|a, b| (repo_key(&a.git), &a.rev).cmp(&(repo_key(&b.git), &b.rev)));
        pkgs.dedup_by(|a, b| repo_key(&a.git) == repo_key(&b.git) && a.rev == b.rev);
        let mut out = String::from("# glass.lock: written by `glass fetch` and `glass add`. Commit it; don't edit it.\n");
        out.push_str(&format!("version = {LOCK_VERSION}\n"));
        for p in pkgs {
            out.push_str("\n[[package]]\n");
            out.push_str(&format!("name = {}\n", toml_string(&p.name)));
            out.push_str(&format!("git = {}\n", toml_string(&p.git)));
            out.push_str(&format!("rev = {}\n", toml_string(&p.rev)));
            out.push_str(&format!("hash = {}\n", toml_string(&p.hash)));
        }
        out
    }

    /// Writes `dir/glass.lock` if its content would change. Returns whether it did.
    pub fn write(&self, dir: &Path) -> std::io::Result<bool> {
        let path = dir.join(LOCKFILE);
        let text = self.to_toml();
        if std::fs::read_to_string(&path).is_ok_and(|old| old == text) {
            return Ok(false);
        }
        crate::fsutil::write_atomic(&path, text.as_bytes())?;
        Ok(true)
    }
}

/// A TOML basic string.
pub(crate) fn toml_string(s: &str) -> String {
    toml_edit::Value::from(s).to_string().trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip() {
        let lock = Lockfile {
            packages: vec![
                LockedPackage {
                    name: "zeta".into(),
                    git: "https://x.org/zeta".into(),
                    rev: "b".repeat(40),
                    hash: format!("sha256-{}", "1".repeat(64)),
                },
                LockedPackage {
                    name: "alpha".into(),
                    git: "https://x.org/alpha".into(),
                    rev: "a".repeat(40),
                    hash: format!("sha256-{}", "2".repeat(64)),
                },
            ],
        };
        let text = lock.to_toml();
        assert!(text.find("alpha").unwrap() < text.find("zeta").unwrap(), "sorted:\n{text}");
        let back = Lockfile::parse(&SourceFile::new("glass.lock", text.clone())).unwrap();
        assert_eq!(back.packages.len(), 2);
        assert_eq!(back.to_toml(), text);
        assert!(back.find("https://x.org/alpha.git", &"a".repeat(40)).is_some());
        assert!(back.find("https://x.org/alpha", &"c".repeat(40)).is_none());
    }

    #[test]
    fn bad_lock_is_e0908() {
        let f = SourceFile::new("glass.lock", "version = 1\n[[package]]\nname = \"x\"\ngit = \"g\"\nrev = \"main\"\nhash = \"h\"\n");
        let errs = Lockfile::parse(&f).unwrap_err();
        assert_eq!(errs[0].code, "E0908");
        assert!(errs[0].message.contains("full commit hash"), "{}", errs[0].message);
    }
}
