//! The content hash of a dependency's source tree (ADR-086).
//!
//! # Canonical form, version 1
//!
//! The hash covers every file under the tree's root except anything inside a
//! directory entry named `.git` (at any depth). Each file is identified by its
//! path relative to the root, with `/` separators, as bytes. Entries are
//! sorted by that path, bytewise. The hash is SHA-256 over:
//!
//! ```text
//! "glass-tree-v1" NUL
//! for each entry, in order:
//!   regular file:  "file"    NUL path NUL decimal(byte length) NUL contents
//!   symbolic link: "symlink" NUL path NUL decimal(byte length) NUL target
//! ```
//!
//! and is written `sha256-` followed by 64 lowercase hex digits. The same
//! string names the cache directory (`$GLASS_HOME/cache/sha256-…`).
//!
//! Notes:
//! - File modes (the executable bit), timestamps and empty directories don't
//!   count; git doesn't track the latter two either.
//! - `glass fetch` never writes symlinks into the cache (it copies only git
//!   blobs with mode 100644/100755), so a symlink in a cache entry always
//!   changes the hash and fails verification. Other file types (FIFOs,
//!   sockets, devices) are an error.
//! - The length prefix makes the encoding unambiguous: no two different trees
//!   produce the same byte stream.

use sha2::{Digest, Sha256};
use std::io::Read;
use std::path::Path;

/// The prefix of every tree hash string.
pub const PREFIX: &str = "sha256-";

/// True for a well-formed hash string: `sha256-` and 64 lowercase hex digits.
pub fn is_tree_hash(s: &str) -> bool {
    s.strip_prefix(PREFIX)
        .is_some_and(|h| h.len() == 64 && h.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)))
}

enum Kind {
    File,
    Symlink,
}

/// Hashes the tree rooted at `root` in the canonical form above.
pub fn hash_tree(root: &Path) -> std::io::Result<String> {
    let mut entries: Vec<(Vec<u8>, std::path::PathBuf, Kind)> = Vec::new();
    collect(root, Vec::new(), &mut entries)?;
    entries.sort_by(|a, b| a.0.cmp(&b.0));
    let mut h = Sha256::new();
    h.update(b"glass-tree-v1\0");
    let mut buf = vec![0u8; 64 * 1024];
    for (rel, full, kind) in entries {
        match kind {
            Kind::File => {
                let mut f = std::fs::File::open(&full)?;
                let len = f.metadata()?.len();
                h.update(b"file\0");
                h.update(&rel);
                h.update(format!("\0{len}\0").as_bytes());
                let mut seen = 0u64;
                loop {
                    let n = f.read(&mut buf)?;
                    if n == 0 {
                        break;
                    }
                    seen += n as u64;
                    h.update(&buf[..n]);
                }
                if seen != len {
                    return Err(std::io::Error::other(format!("{} changed while it was being hashed", full.display())));
                }
            }
            Kind::Symlink => {
                let target = std::fs::read_link(&full)?;
                let t = os_bytes(target.as_os_str());
                h.update(b"symlink\0");
                h.update(&rel);
                h.update(format!("\0{}\0", t.len()).as_bytes());
                h.update(&t);
            }
        }
    }
    let digest = h.finalize();
    let mut out = String::with_capacity(PREFIX.len() + 64);
    out.push_str(PREFIX);
    for b in digest {
        out.push_str(&format!("{b:02x}"));
    }
    Ok(out)
}

fn collect(dir: &Path, prefix: Vec<u8>, out: &mut Vec<(Vec<u8>, std::path::PathBuf, Kind)>) -> std::io::Result<()> {
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        let name = entry.file_name();
        if name == ".git" {
            continue;
        }
        let mut rel = prefix.clone();
        if !rel.is_empty() {
            rel.push(b'/');
        }
        rel.extend_from_slice(&os_bytes(&name));
        let ft = entry.file_type()?;
        let path = entry.path();
        if ft.is_symlink() {
            out.push((rel, path, Kind::Symlink));
        } else if ft.is_dir() {
            collect(&path, rel, out)?;
        } else if ft.is_file() {
            out.push((rel, path, Kind::File));
        } else {
            return Err(std::io::Error::other(format!("{} isn't a regular file or directory", path.display())));
        }
    }
    Ok(())
}

#[cfg(unix)]
fn os_bytes(s: &std::ffi::OsStr) -> Vec<u8> {
    use std::os::unix::ffi::OsStrExt;
    s.as_bytes().to_vec()
}

#[cfg(not(unix))]
fn os_bytes(s: &std::ffi::OsStr) -> Vec<u8> {
    s.to_string_lossy().replace('\\', "/").into_bytes()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn hash_is_canonical() {
        let a = tempfile::tempdir().unwrap();
        let b = tempfile::tempdir().unwrap();
        // Same content, created in a different order, with a .git dir in one.
        fs::create_dir_all(a.path().join("src/x")).unwrap();
        fs::write(a.path().join("src/x/y.gls"), "fn y() {}\n").unwrap();
        fs::write(a.path().join("glass.toml"), "[package]\n").unwrap();
        fs::write(b.path().join("glass.toml"), "[package]\n").unwrap();
        fs::create_dir_all(b.path().join("src/x")).unwrap();
        fs::create_dir_all(b.path().join(".git/objects")).unwrap();
        fs::write(b.path().join(".git/HEAD"), "ref: x").unwrap();
        fs::create_dir_all(b.path().join("empty")).unwrap();
        fs::write(b.path().join("src/x/y.gls"), "fn y() {}\n").unwrap();
        let ha = hash_tree(a.path()).unwrap();
        assert!(is_tree_hash(&ha), "{ha}");
        assert_eq!(ha, hash_tree(b.path()).unwrap());

        // Any content change, rename or extra file changes it.
        fs::write(b.path().join("src/x/y.gls"), "fn y() { }\n").unwrap();
        assert_ne!(ha, hash_tree(b.path()).unwrap());
        fs::write(b.path().join("src/x/y.gls"), "fn y() {}\n").unwrap();
        fs::write(b.path().join("extra"), "").unwrap();
        assert_ne!(ha, hash_tree(b.path()).unwrap());
    }

    #[test]
    fn known_value() {
        // Pins the canonical form: changing it changes every lock file.
        let d = tempfile::tempdir().unwrap();
        fs::write(d.path().join("a.txt"), "hi\n").unwrap();
        let expected = {
            let mut h = Sha256::new();
            h.update(b"glass-tree-v1\0file\0a.txt\x003\0hi\n");
            let digest = h.finalize();
            format!("sha256-{}", digest.iter().map(|b| format!("{b:02x}")).collect::<String>())
        };
        assert_eq!(hash_tree(d.path()).unwrap(), expected);
    }
}
