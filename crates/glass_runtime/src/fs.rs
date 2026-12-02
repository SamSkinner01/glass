//! `std.fs` (STDLIB.md), behind capability checks.
//!
//! Every function checks the `fs` capability first ([`Capabilities::check_fs`]); a denial is
//! the outer `Err(Panic)` (R0009). The operation then runs on the *resolved* path, so the
//! path that was checked is the path that is used. Errors carry the path as the program
//! wrote it.
//!
//! The functions that can block for long (reads, writes, `copy`, `list_dir`, `walk`) also
//! come split in two (`read_text_op`, ...): the check runs on the caller's thread and the
//! returned `Send` closure does the I/O on the checked path, so the VM can run it on a helper
//! thread while other tasks continue (ADR-211).
//!
//! | Function | Access | Notes |
//! |---|---|---|
//! | `read_text`, `read_bytes` | read | invalid UTF-8 is `Other(detail: "not valid UTF-8")` |
//! | `write_text`, `write_bytes` | write | create or truncate; a missing parent is `NotFound` |
//! | `append_text` | write | creates the file if needed |
//! | `exists`, `is_dir` | read | follow symlinks; errors mean `false` |
//! | `list_dir` | read | entry names, sorted by code point |
//! | `walk` | read | every file below, as `path/rel/name`, sorted; doesn't follow directory symlinks |
//! | `make_dir` | write | creates parents; an existing directory is fine |
//! | `copy` | read `from`, write `to` | files only; replaces `to` |
//! | `rename` | write both | acts on the entries themselves (doesn't follow a final symlink) |
//! | `remove` | write | a file, a symlink, or an empty directory |

use crate::caps::{Capabilities, FsAccess};
use crate::panic::RtResult;
use crate::show;
use std::fmt;
use std::io::{self, ErrorKind, Write};
use std::path::Path;

/// Mirrors Glass `fs.FsError`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FsError {
    NotFound { path: String },
    PermissionDenied { path: String },
    AlreadyExists { path: String },
    Other { path: String, detail: String },
}

impl fmt::Display for FsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        use show::Field::Str;
        match self {
            FsError::NotFound { path } => show::fmt_variant(f, "FsError", "NotFound", &[("path", Str(path))]),
            FsError::PermissionDenied { path } => {
                show::fmt_variant(f, "FsError", "PermissionDenied", &[("path", Str(path))])
            }
            FsError::AlreadyExists { path } => show::fmt_variant(f, "FsError", "AlreadyExists", &[("path", Str(path))]),
            FsError::Other { path, detail } => {
                show::fmt_variant(f, "FsError", "Other", &[("path", Str(path)), ("detail", Str(detail))])
            }
        }
    }
}

impl std::error::Error for FsError {}

/// A short, lowercase description of an OS error, without "(os error N)".
pub(crate) fn describe_io(e: &io::Error) -> String {
    let fixed = match e.kind() {
        ErrorKind::IsADirectory => Some("is a directory"),
        ErrorKind::NotADirectory => Some("not a directory"),
        ErrorKind::DirectoryNotEmpty => Some("directory not empty"),
        ErrorKind::InvalidData => Some("not valid UTF-8"),
        ErrorKind::StorageFull => Some("no space left on device"),
        ErrorKind::ReadOnlyFilesystem => Some("read-only file system"),
        ErrorKind::InvalidFilename => Some("invalid file name"),
        _ => None,
    };
    if let Some(s) = fixed {
        return s.to_owned();
    }
    let text = e.to_string();
    let text = match text.find(" (os error") {
        Some(i) => &text[..i],
        None => &text,
    };
    let mut chars = text.chars();
    match chars.next() {
        Some(c) => c.to_lowercase().chain(chars).collect(),
        None => "unknown error".to_owned(),
    }
}

/// Maps an OS error on `path` to an [`FsError`].
pub fn map_io_error(path: &str, e: &io::Error) -> FsError {
    let path = path.to_owned();
    match e.kind() {
        ErrorKind::NotFound => FsError::NotFound { path },
        ErrorKind::PermissionDenied => FsError::PermissionDenied { path },
        ErrorKind::AlreadyExists => FsError::AlreadyExists { path },
        _ => FsError::Other { path, detail: describe_io(e) },
    }
}

fn wrap<T>(path: &str, r: io::Result<T>) -> Result<T, FsError> {
    r.map_err(|e| map_io_error(path, &e))
}

/// `fs.read_text(path)`.
pub fn read_text(caps: &Capabilities, path: &str) -> RtResult<Result<String, FsError>> {
    let p = caps.check_fs_read(path)?;
    Ok(read_text_at(path, &p))
}

fn read_text_at(path: &str, p: &Path) -> Result<String, FsError> {
    wrap(path, std::fs::read(p)).and_then(|bytes| {
        String::from_utf8(bytes).map_err(|_| FsError::Other { path: path.to_owned(), detail: "not valid UTF-8".into() })
    })
}

/// `fs.read_bytes(path)`.
pub fn read_bytes(caps: &Capabilities, path: &str) -> RtResult<Result<Vec<u8>, FsError>> {
    let p = caps.check_fs_read(path)?;
    Ok(wrap(path, std::fs::read(&p)))
}

/// `fs.write_text(path, text)`: creates or replaces.
pub fn write_text(caps: &Capabilities, path: &str, text: &str) -> RtResult<Result<(), FsError>> {
    write_bytes(caps, path, text.as_bytes())
}

/// `fs.write_bytes(path, data)`: creates or replaces.
pub fn write_bytes(caps: &Capabilities, path: &str, data: &[u8]) -> RtResult<Result<(), FsError>> {
    let p = caps.check_fs_write(path)?;
    Ok(wrap(path, std::fs::write(&p, data)))
}

/// `fs.append_text(path, text)`: creates the file if it doesn't exist.
pub fn append_text(caps: &Capabilities, path: &str, text: &str) -> RtResult<Result<(), FsError>> {
    let p = caps.check_fs_write(path)?;
    Ok(append_at(path, &p, text))
}

fn append_at(path: &str, p: &Path, text: &str) -> Result<(), FsError> {
    let r = std::fs::OpenOptions::new().append(true).create(true).open(p).and_then(|mut f| f.write_all(text.as_bytes()));
    wrap(path, r)
}

// ---- Split operations, for a scheduler that runs blocking calls on helper threads ----
//
// Each `*_op` function checks the capability *now*, on the calling thread (a denial is the
// usual R0009 panic), and returns a `Send` closure that does the I/O on the path that was
// checked, on whatever thread runs it. It owns copies of its arguments.

/// [`read_text`], split: check now, read later.
pub fn read_text_op(caps: &Capabilities, path: &str) -> RtResult<impl FnOnce() -> Result<String, FsError> + Send + 'static> {
    let p = caps.check_fs_read(path)?;
    let path = path.to_owned();
    Ok(move || read_text_at(&path, &p))
}

/// [`read_bytes`], split: check now, read later.
pub fn read_bytes_op(caps: &Capabilities, path: &str) -> RtResult<impl FnOnce() -> Result<Vec<u8>, FsError> + Send + 'static> {
    let p = caps.check_fs_read(path)?;
    let path = path.to_owned();
    Ok(move || wrap(&path, std::fs::read(&p)))
}

/// [`write_bytes`] (and [`write_text`]), split: check now, write later.
pub fn write_bytes_op(
    caps: &Capabilities,
    path: &str,
    data: Vec<u8>,
) -> RtResult<impl FnOnce() -> Result<(), FsError> + Send + 'static> {
    let p = caps.check_fs_write(path)?;
    let path = path.to_owned();
    Ok(move || wrap(&path, std::fs::write(&p, data)))
}

/// [`append_text`], split: check now, append later.
pub fn append_text_op(
    caps: &Capabilities,
    path: &str,
    text: String,
) -> RtResult<impl FnOnce() -> Result<(), FsError> + Send + 'static> {
    let p = caps.check_fs_write(path)?;
    let path = path.to_owned();
    Ok(move || append_at(&path, &p, &text))
}

/// [`list_dir`], split: check now, list later.
pub fn list_dir_op(caps: &Capabilities, path: &str) -> RtResult<impl FnOnce() -> Result<Vec<String>, FsError> + Send + 'static> {
    let p = caps.check_fs_read(path)?;
    let path = path.to_owned();
    Ok(move || wrap(&path, sorted_names(&p)))
}

/// [`walk`], split: check now, walk later.
pub fn walk_op(caps: &Capabilities, path: &str) -> RtResult<impl FnOnce() -> Result<Vec<String>, FsError> + Send + 'static> {
    let root = caps.check_fs_read(path)?;
    let path = path.to_owned();
    Ok(move || walk_at(&path, &root))
}

/// [`copy`], split: check both paths now, copy later.
pub fn copy_op(caps: &Capabilities, from: &str, to: &str) -> RtResult<impl FnOnce() -> Result<(), FsError> + Send + 'static> {
    let src = caps.check_fs_read(from)?;
    let dst = caps.check_fs_write(to)?;
    let (from, to) = (from.to_owned(), to.to_owned());
    Ok(move || copy_at(&from, &to, &src, &dst))
}

/// `fs.size(path)`, split: check now, stat later. A directory is an `Other` error.
pub fn size_op(caps: &Capabilities, path: &str) -> RtResult<impl FnOnce() -> Result<i64, FsError> + Send + 'static> {
    let p = caps.check_fs_read(path)?;
    let path = path.to_owned();
    Ok(move || {
        let m = wrap(&path, std::fs::metadata(&p))?;
        if m.is_dir() {
            return Err(FsError::Other { path, detail: "is a directory".into() });
        }
        Ok(m.len() as i64)
    })
}

/// `fs.exists(path)`: follows symlinks, so a dangling link doesn't exist.
pub fn exists(caps: &Capabilities, path: &str) -> RtResult<bool> {
    let p = caps.check_fs_read(path)?;
    Ok(p.exists())
}

/// `fs.is_dir(path)`.
pub fn is_dir(caps: &Capabilities, path: &str) -> RtResult<bool> {
    let p = caps.check_fs_read(path)?;
    Ok(p.is_dir())
}

fn sorted_names(dir: &Path) -> io::Result<Vec<String>> {
    let mut names = std::fs::read_dir(dir)?
        .map(|e| e.map(|e| e.file_name().to_string_lossy().into_owned()))
        .collect::<io::Result<Vec<_>>>()?;
    names.sort();
    Ok(names)
}

/// `fs.list_dir(path)`: the names (not paths) of the entries, sorted.
pub fn list_dir(caps: &Capabilities, path: &str) -> RtResult<Result<Vec<String>, FsError>> {
    let p = caps.check_fs_read(path)?;
    Ok(wrap(path, sorted_names(&p)))
}

/// `fs.walk(path)`: every file below `path` (not directories), each as `path` joined with
/// its relative path by `/`, so each can be passed to `read_text`. Sorted. Symlinks to
/// directories aren't followed (no cycles); symlinks to files are listed.
pub fn walk(caps: &Capabilities, path: &str) -> RtResult<Result<Vec<String>, FsError>> {
    let root = caps.check_fs_read(path)?;
    Ok(walk_at(path, &root))
}

fn walk_at(path: &str, root: &Path) -> Result<Vec<String>, FsError> {
    let prefix = if path.ends_with('/') { path.to_owned() } else { format!("{path}/") };
    let run = || -> io::Result<Vec<String>> {
        if !std::fs::metadata(root)?.is_dir() {
            return Err(io::Error::from(ErrorKind::NotADirectory));
        }
        let mut files = Vec::new();
        let mut stack = vec![(root.to_path_buf(), String::new())];
        while let Some((dir, rel)) = stack.pop() {
            for entry in std::fs::read_dir(&dir)? {
                let entry = entry?;
                let name = entry.file_name().to_string_lossy().into_owned();
                let rel_name = if rel.is_empty() { name } else { format!("{rel}/{name}") };
                let ft = entry.file_type()?;
                if ft.is_dir() {
                    stack.push((entry.path(), rel_name));
                } else if ft.is_symlink() {
                    if !entry.path().is_dir() {
                        files.push(format!("{prefix}{rel_name}"));
                    }
                } else {
                    files.push(format!("{prefix}{rel_name}"));
                }
            }
        }
        files.sort();
        Ok(files)
    };
    wrap(path, run())
}

/// `fs.make_dir(path)`: creates parents too. Fine if the directory exists; `AlreadyExists`
/// if a file is in the way.
pub fn make_dir(caps: &Capabilities, path: &str) -> RtResult<Result<(), FsError>> {
    let p = caps.check_fs_write(path)?;
    if p.is_dir() {
        return Ok(Ok(()));
    }
    if p.exists() {
        return Ok(Err(FsError::AlreadyExists { path: path.to_owned() }));
    }
    Ok(wrap(path, std::fs::create_dir_all(&p)))
}

/// `fs.copy(from:, to:)`: copies a file, replacing `to`. Errors name `from` when the source
/// is the problem, `to` otherwise.
pub fn copy(caps: &Capabilities, from: &str, to: &str) -> RtResult<Result<(), FsError>> {
    let src = caps.check_fs_read(from)?;
    let dst = caps.check_fs_write(to)?;
    Ok(copy_at(from, to, &src, &dst))
}

fn copy_at(from: &str, to: &str, src: &Path, dst: &Path) -> Result<(), FsError> {
    match std::fs::metadata(src) {
        Err(e) => return Err(map_io_error(from, &e)),
        Ok(m) if m.is_dir() => return Err(FsError::Other { path: from.to_owned(), detail: "is a directory".into() }),
        Ok(_) => {}
    }
    wrap(to, std::fs::copy(src, dst).map(|_| ()))
}

/// `fs.rename(from:, to:)`: moves an entry (a symlink itself, not its target), replacing a
/// file at `to`.
pub fn rename(caps: &Capabilities, from: &str, to: &str) -> RtResult<Result<(), FsError>> {
    let src = caps.check_fs(from, FsAccess::Write, false)?;
    let dst = caps.check_fs(to, FsAccess::Write, false)?;
    if let Err(e) = std::fs::symlink_metadata(&src) {
        return Ok(Err(map_io_error(from, &e)));
    }
    Ok(wrap(to, std::fs::rename(&src, &dst)))
}

/// `fs.remove(path)`: a file, a symlink (not its target), or an empty directory. A non-empty
/// directory is `Other(detail: "directory not empty")`.
pub fn remove(caps: &Capabilities, path: &str) -> RtResult<Result<(), FsError>> {
    let p = caps.check_fs(path, FsAccess::Write, false)?;
    let r = std::fs::symlink_metadata(&p).and_then(|m| {
        if m.is_dir() {
            std::fs::remove_dir(&p)
        } else {
            std::fs::remove_file(&p)
        }
    });
    Ok(wrap(path, r))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runtime::TempRoot;

    fn setup(flags: &[&str]) -> (TempRoot, Capabilities) {
        let t = TempRoot::new("fs").unwrap();
        let mut c = Capabilities::with_base(t.path().to_path_buf());
        for f in flags {
            c.allow(f).unwrap();
        }
        (t, c)
    }

    #[test]
    fn everything_is_denied_without_a_grant() {
        let (_t, c) = setup(&[]);
        assert_eq!(read_text(&c, "a").unwrap_err().code, "R0009");
        assert_eq!(read_bytes(&c, "a").unwrap_err().code, "R0009");
        assert_eq!(write_text(&c, "a", "x").unwrap_err().code, "R0009");
        assert_eq!(write_bytes(&c, "a", b"x").unwrap_err().code, "R0009");
        assert_eq!(append_text(&c, "a", "x").unwrap_err().code, "R0009");
        assert_eq!(exists(&c, "a").unwrap_err().code, "R0009");
        assert_eq!(is_dir(&c, "a").unwrap_err().code, "R0009");
        assert_eq!(list_dir(&c, ".").unwrap_err().code, "R0009");
        assert_eq!(walk(&c, ".").unwrap_err().code, "R0009");
        assert_eq!(make_dir(&c, "d").unwrap_err().code, "R0009");
        assert_eq!(copy(&c, "a", "b").unwrap_err().code, "R0009");
        assert_eq!(rename(&c, "a", "b").unwrap_err().code, "R0009");
        assert_eq!(remove(&c, "a").unwrap_err().code, "R0009");
    }

    #[test]
    fn read_grant_reads_but_never_writes() {
        let (t, c) = setup(&["fs=data:read"]);
        std::fs::create_dir(t.path().join("data")).unwrap();
        std::fs::write(t.path().join("data/a.txt"), "hello").unwrap();
        assert_eq!(read_text(&c, "data/a.txt").unwrap().unwrap(), "hello");
        assert!(exists(&c, "data/a.txt").unwrap());
        assert_eq!(list_dir(&c, "data").unwrap().unwrap(), ["a.txt"]);
        for denied in [
            write_text(&c, "data/a.txt", "x"),
            append_text(&c, "data/a.txt", "x"),
            make_dir(&c, "data/sub"),
            remove(&c, "data/a.txt"),
            rename(&c, "data/a.txt", "data/b.txt"),
            copy(&c, "data/a.txt", "data/b.txt"),
        ] {
            assert_eq!(denied.unwrap_err().code, "R0009");
        }
        assert_eq!(std::fs::read_to_string(t.path().join("data/a.txt")).unwrap(), "hello");
        // Outside the granted path, even reading is denied.
        std::fs::write(t.path().join("other.txt"), "x").unwrap();
        assert_eq!(read_text(&c, "other.txt").unwrap_err().code, "R0009");
        assert_eq!(read_text(&c, "data/../other.txt").unwrap_err().code, "R0009");
    }

    #[test]
    fn write_grant_round_trip() {
        let (t, c) = setup(&["fs=out:write"]);
        assert_eq!(make_dir(&c, "out/a/b").unwrap(), Ok(()));
        assert_eq!(make_dir(&c, "out/a/b").unwrap(), Ok(()));
        assert_eq!(write_text(&c, "out/a/b/f.txt", "one\n").unwrap(), Ok(()));
        assert_eq!(append_text(&c, "out/a/b/f.txt", "two\n").unwrap(), Ok(()));
        assert_eq!(append_text(&c, "out/new.txt", "x").unwrap(), Ok(()));
        assert_eq!(read_text(&c, "out/a/b/f.txt").unwrap().unwrap(), "one\ntwo\n");
        assert_eq!(write_bytes(&c, "out/bin", &[0, 255]).unwrap(), Ok(()));
        assert_eq!(read_bytes(&c, "out/bin").unwrap().unwrap(), vec![0, 255]);
        assert_eq!(
            read_text(&c, "out/bin").unwrap(),
            Err(FsError::Other { path: "out/bin".into(), detail: "not valid UTF-8".into() })
        );
        assert_eq!(copy(&c, "out/a/b/f.txt", "out/copy.txt").unwrap(), Ok(()));
        assert_eq!(rename(&c, "out/copy.txt", "out/moved.txt").unwrap(), Ok(()));
        assert!(!exists(&c, "out/copy.txt").unwrap());
        assert!(is_dir(&c, "out/a").unwrap());
        assert!(!is_dir(&c, "out/moved.txt").unwrap());
        assert_eq!(list_dir(&c, "out").unwrap().unwrap(), ["a", "bin", "moved.txt", "new.txt"]);
        assert_eq!(
            walk(&c, "out").unwrap().unwrap(),
            ["out/a/b/f.txt", "out/bin", "out/moved.txt", "out/new.txt"]
        );
        assert_eq!(walk(&c, "out/").unwrap().unwrap()[0], "out/a/b/f.txt");
        assert_eq!(remove(&c, "out/moved.txt").unwrap(), Ok(()));
        assert_eq!(
            remove(&c, "out/a").unwrap(),
            Err(FsError::Other { path: "out/a".into(), detail: "directory not empty".into() })
        );
        assert!(t.path().join("out/a/b/f.txt").exists());
    }

    #[test]
    fn errors_map_to_fs_error() {
        let (t, c) = setup(&["fs=.:write"]);
        assert_eq!(read_text(&c, "missing.txt").unwrap(), Err(FsError::NotFound { path: "missing.txt".into() }));
        assert_eq!(
            write_text(&c, "no/such/dir/f", "x").unwrap(),
            Err(FsError::NotFound { path: "no/such/dir/f".into() })
        );
        std::fs::write(t.path().join("file"), "x").unwrap();
        assert_eq!(make_dir(&c, "file").unwrap(), Err(FsError::AlreadyExists { path: "file".into() }));
        assert_eq!(
            list_dir(&c, "file").unwrap(),
            Err(FsError::Other { path: "file".into(), detail: "not a directory".into() })
        );
        assert_eq!(walk(&c, "file").unwrap(), Err(FsError::Other { path: "file".into(), detail: "not a directory".into() }));
        assert_eq!(copy(&c, "nope", "x").unwrap(), Err(FsError::NotFound { path: "nope".into() }));
        std::fs::create_dir(t.path().join("dir")).unwrap();
        assert_eq!(copy(&c, "dir", "x").unwrap(), Err(FsError::Other { path: "dir".into(), detail: "is a directory".into() }));
        assert_eq!(rename(&c, "nope", "x").unwrap(), Err(FsError::NotFound { path: "nope".into() }));
        assert_eq!(remove(&c, "nope").unwrap(), Err(FsError::NotFound { path: "nope".into() }));
        assert_eq!(
            FsError::NotFound { path: "a.csv".into() }.to_string(),
            r#"FsError.NotFound(path: "a.csv")"#
        );
        assert_eq!(
            FsError::Other { path: "p".into(), detail: "is a directory".into() }.to_string(),
            r#"FsError.Other(path: "p", detail: "is a directory")"#
        );
    }

    #[cfg(unix)]
    #[test]
    fn permission_denied_maps() {
        use std::os::unix::fs::PermissionsExt;
        let (t, c) = setup(&["fs=.:write"]);
        let f = t.path().join("locked");
        std::fs::write(&f, "x").unwrap();
        std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0o000)).unwrap();
        // Root ignores permissions; only check when the OS actually refuses.
        if std::fs::read(&f).is_err() {
            assert_eq!(read_text(&c, "locked").unwrap(), Err(FsError::PermissionDenied { path: "locked".into() }));
        }
        std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0o644)).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn symlinks_are_checked_and_handled() {
        use std::os::unix::fs::symlink;
        let (t, c) = setup(&["fs=box:write"]);
        let root = t.path();
        std::fs::create_dir(root.join("box")).unwrap();
        std::fs::create_dir(root.join("outside")).unwrap();
        std::fs::write(root.join("outside/secret"), "s").unwrap();
        symlink(root.join("outside"), root.join("box/door")).unwrap();
        symlink(root.join("outside/secret"), root.join("box/s")).unwrap();
        // Reading or writing through the link is denied...
        assert_eq!(read_text(&c, "box/door/secret").unwrap_err().code, "R0009");
        assert_eq!(read_text(&c, "box/s").unwrap_err().code, "R0009");
        assert_eq!(write_text(&c, "box/s", "pwned").unwrap_err().code, "R0009");
        // ...but the link itself lives in the box: removing it is fine, and leaves the target.
        assert_eq!(remove(&c, "box/s").unwrap(), Ok(()));
        assert_eq!(std::fs::read_to_string(root.join("outside/secret")).unwrap(), "s");
        // walk lists file links but doesn't descend into directory links.
        std::fs::write(root.join("box/f"), "x").unwrap();
        assert_eq!(walk(&c, "box").unwrap().unwrap(), ["box/f"]);
    }
}
