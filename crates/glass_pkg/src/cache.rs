//! The global dependency cache (ADR-086).
//!
//! ```text
//! $GLASS_HOME/                 default: ~/.glass
//!   cache/sha256-<hex>/        one dependency's source tree, named by its hash
//!   tmp/                       downloads in progress (same filesystem, so a
//!                              finished tree moves into cache/ atomically)
//! ```
//!
//! An entry holds exactly the files of one commit, without `.git`. Its name
//! is its tree hash ([`crate::hash`]), so identical trees share an entry.
//! Files are made read-only to discourage accidental edits (say, after an
//! editor's go-to-definition); a changed entry is still caught, because every
//! build re-hashes the entries it uses.

use crate::hash::{hash_tree, is_tree_hash};
use glass_diag::Diagnostic;
use std::path::{Path, PathBuf};

/// The state of one cache entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EntryState {
    /// Present, and its files hash to its name.
    Valid(PathBuf),
    /// Not in the cache.
    Missing,
    /// Present, but its files hash to `actual` (or can't be read).
    Corrupt { actual: String },
}

/// A cache rooted at a Glass home directory.
#[derive(Debug, Clone)]
pub struct Cache {
    home: PathBuf,
}

impl Cache {
    /// The cache at `$GLASS_HOME`, or `~/.glass` when it's unset or empty.
    pub fn from_env() -> Result<Cache, Diagnostic> {
        if let Some(h) = std::env::var_os("GLASS_HOME").filter(|h| !h.is_empty()) {
            return Ok(Cache::new(PathBuf::from(h)));
        }
        match std::env::var_os("HOME").filter(|h| !h.is_empty()) {
            Some(home) => Ok(Cache::new(PathBuf::from(home).join(".glass"))),
            None => Err(Diagnostic::new("E0911", "can't find the Glass home directory: neither GLASS_HOME nor HOME is set")
                .note("set GLASS_HOME to the directory that should hold the dependency cache")),
        }
    }

    pub fn new(home: PathBuf) -> Cache {
        Cache { home }
    }

    /// The Glass home directory.
    pub fn home(&self) -> &Path {
        &self.home
    }

    /// Where the entry for `hash` lives (whether or not it exists).
    pub fn entry_dir(&self, hash: &str) -> PathBuf {
        self.home.join("cache").join(hash)
    }

    /// Checks the entry for `hash` by re-hashing its files.
    pub fn check(&self, hash: &str) -> EntryState {
        if !is_tree_hash(hash) {
            return EntryState::Missing;
        }
        let dir = self.entry_dir(hash);
        match std::fs::symlink_metadata(&dir) {
            Err(_) => return EntryState::Missing,
            Ok(m) if !m.is_dir() => return EntryState::Corrupt { actual: "not a directory".into() },
            Ok(_) => {}
        }
        match hash_tree(&dir) {
            Ok(actual) if actual == hash => EntryState::Valid(dir),
            Ok(actual) => EntryState::Corrupt { actual },
            Err(e) => EntryState::Corrupt { actual: format!("unreadable: {e}") },
        }
    }

    /// A fresh directory for a download, removed when dropped.
    pub fn staging(&self) -> std::io::Result<tempfile::TempDir> {
        let tmp = self.home.join("tmp");
        std::fs::create_dir_all(&tmp)?;
        tempfile::Builder::new().prefix("fetch-").tempdir_in(tmp)
    }

    /// Moves the tree at `tree` (inside a [`Cache::staging`] directory) into
    /// the cache as the entry for `hash`, which the caller computed from it.
    /// An existing valid entry is kept; a corrupt one is replaced.
    pub fn store(&self, tree: &Path, hash: &str) -> std::io::Result<PathBuf> {
        let dest = self.entry_dir(hash);
        std::fs::create_dir_all(dest.parent().expect("cache dir has a parent"))?;
        crate::fsutil::make_files_read_only(tree)?;
        match self.check(hash) {
            EntryState::Valid(dir) => return Ok(dir),
            EntryState::Corrupt { .. } => {
                // Move the bad entry aside first, so the swap is atomic for readers.
                let trash = self.staging()?;
                std::fs::rename(&dest, trash.path().join("old"))?;
            }
            EntryState::Missing => {}
        }
        match std::fs::rename(tree, &dest) {
            Ok(()) => Ok(dest),
            // Another process stored the same tree first.
            Err(_) if matches!(self.check(hash), EntryState::Valid(_)) => Ok(dest),
            Err(e) => Err(e),
        }
    }
}
