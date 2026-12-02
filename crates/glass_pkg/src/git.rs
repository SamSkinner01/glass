//! Git operations, through the system `git` binary.
//!
//! Only plumbing is used: `ls-remote`, `fetch` into a private bare
//! repository, `ls-tree` and `cat-file`. Files are written from raw blob
//! contents, so no checkout, smudge filter, line-ending conversion or hook
//! from the dependency ever runs (P9: fetching is safe). URLs are validated by
//! [`crate::manifest::check_git_url`] before they reach this module, and
//! commands that take a URL also pass `--end-of-options` before it. Commit
//! hashes are checked to be hexadecimal before they reach git.

use std::io::{Read, Write};
use std::path::Path;
use std::process::{Command, Stdio};

/// A failed git operation, reported as E0906.
#[derive(Debug, Clone)]
pub struct GitError {
    pub message: String,
    pub notes: Vec<String>,
}

impl GitError {
    fn new(message: impl Into<String>) -> GitError {
        GitError { message: message.into(), notes: Vec::new() }
    }
    fn note(mut self, n: impl Into<String>) -> GitError {
        self.notes.push(n.into());
        self
    }
}

fn git() -> Command {
    let mut c = Command::new("git");
    // Never prompt (an agent would hang), and ignore any repository the
    // caller's environment points at.
    c.env("GIT_TERMINAL_PROMPT", "0");
    for v in ["GIT_DIR", "GIT_WORK_TREE", "GIT_INDEX_FILE", "GIT_OBJECT_DIRECTORY", "GIT_ALTERNATE_OBJECT_DIRECTORIES", "GIT_NAMESPACE"] {
        c.env_remove(v);
    }
    c.args(["-c", "protocol.ext.allow=never", "-c", "protocol.fd.allow=never", "-c", "core.fsmonitor=false"]);
    c.stdin(Stdio::null());
    c
}

fn run(mut cmd: Command, what: &str) -> Result<Vec<u8>, GitError> {
    let out = cmd.output().map_err(|e| {
        if e.kind() == std::io::ErrorKind::NotFound {
            GitError::new("`git` isn't installed or isn't on PATH").note("`glass add` and `glass fetch` use the system `git` command")
        } else {
            GitError::new(format!("couldn't run git: {e}"))
        }
    })?;
    if out.status.success() {
        Ok(out.stdout)
    } else {
        let stderr = String::from_utf8_lossy(&out.stderr);
        let msg = stderr.lines().map(str::trim).filter(|l| !l.is_empty()).collect::<Vec<_>>().join("; ");
        Err(GitError::new(format!("{what} failed: {}", if msg.is_empty() { "git exited with an error" } else { &msg })))
    }
}

/// One line of `git ls-remote`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoteRef {
    pub oid: String,
    pub name: String,
}

/// Lists a remote's refs.
pub fn ls_remote(url: &str) -> Result<Vec<RemoteRef>, GitError> {
    let mut c = git();
    c.args(["ls-remote", "--end-of-options", url]);
    let out = run(c, &format!("git ls-remote {url}"))?;
    let text = String::from_utf8_lossy(&out);
    Ok(text
        .lines()
        .filter_map(|l| l.split_once('\t'))
        .map(|(oid, name)| RemoteRef { oid: oid.trim().to_string(), name: name.trim().to_string() })
        .collect())
}

/// How a ref was resolved.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Resolved {
    /// The full commit hash.
    pub commit: String,
    /// What it was resolved from: `refs/tags/v1.2`, `refs/heads/main`,
    /// `HEAD`, or `commit` for a hash.
    pub via: String,
}

fn is_hex(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_hexdigit())
}

/// Resolves a tag, branch, `HEAD` or (possibly abbreviated) commit hash to a
/// full commit hash. Tags win over branches with the same name, as in git.
/// A full hash is returned as is; [`fetch_commit`] checks that it exists.
pub fn resolve_ref(url: &str, r: &str) -> Result<Resolved, GitError> {
    if r.len() == 40 && is_hex(r) {
        return Ok(Resolved { commit: r.to_ascii_lowercase(), via: "commit".into() });
    }
    let refs = ls_remote(url)?;
    let find = |name: &str| -> Option<String> {
        let peeled = format!("{name}^{{}}");
        refs.iter().find(|x| x.name == peeled).or_else(|| refs.iter().find(|x| x.name == name)).map(|x| x.oid.clone())
    };
    let candidates: Vec<String> = if r == "HEAD" || r.starts_with("refs/") {
        vec![r.to_string()]
    } else {
        vec![format!("refs/tags/{r}"), format!("refs/heads/{r}")]
    };
    for c in &candidates {
        if let Some(oid) = find(c) {
            if oid.len() != 40 {
                return Err(GitError::new(format!("{url} uses {}-character object names", oid.len()))
                    .note("Glass pins dependencies to 40-character SHA-1 commit hashes"));
            }
            return Ok(Resolved { commit: oid, via: c.clone() });
        }
    }
    if is_hex(r) && r.len() >= 4 {
        // An abbreviated hash: fetch everything and let git expand it.
        let tmp = tempfile::tempdir().map_err(|e| GitError::new(format!("can't create a temporary directory: {e}")))?;
        let gitdir = tmp.path().join("repo.git");
        init_bare(&gitdir)?;
        fetch_all(url, &gitdir)?;
        let mut c = git();
        c.arg("-C").arg(&gitdir).args(["rev-parse", "--verify", "--quiet", &format!("{r}^{{commit}}")]);
        if let Ok(out) = run(c, "git rev-parse") {
            let commit = String::from_utf8_lossy(&out).trim().to_string();
            if commit.len() == 40 {
                return Ok(Resolved { commit, via: "commit".into() });
            }
        }
        return Err(GitError::new(format!("no commit starting with `{r}` in {url}, or it's ambiguous")));
    }
    let mut names: Vec<&str> = refs
        .iter()
        .filter_map(|x| x.name.strip_prefix("refs/tags/").or_else(|| x.name.strip_prefix("refs/heads/")))
        .filter(|n| !n.ends_with("^{}"))
        .collect();
    names.sort();
    names.dedup();
    let mut err = GitError::new(format!("no tag or branch named `{r}` in {url}"));
    if let Some(c) = crate::names::closest(r, names.iter().copied()) {
        err = err.note(format!("did you mean `{c}`?"));
    }
    if !names.is_empty() {
        let shown: Vec<&str> = names.iter().take(10).copied().collect();
        err = err.note(format!("available: {}", shown.join(", ")));
    }
    Err(err)
}

fn init_bare(gitdir: &Path) -> Result<(), GitError> {
    let mut c = git();
    c.args(["init", "--bare", "--quiet"]).arg(gitdir);
    run(c, "git init").map(|_| ())
}

fn fetch_all(url: &str, gitdir: &Path) -> Result<(), GitError> {
    let mut c = git();
    c.arg("-C").arg(gitdir).args([
        "fetch",
        "--quiet",
        "--no-tags",
        "--end-of-options",
        url,
        "+refs/heads/*:refs/glass/heads/*",
        "+refs/tags/*:refs/glass/tags/*",
    ]);
    run(c, &format!("git fetch {url}")).map(|_| ())
}

/// Fetches commit `rev` of `url` into a new bare repository at `gitdir`.
/// Tries a shallow fetch of just that commit first, then all branches and tags.
pub fn fetch_commit(url: &str, rev: &str, gitdir: &Path) -> Result<(), GitError> {
    init_bare(gitdir)?;
    let mut c = git();
    c.arg("-C").arg(gitdir).args(["fetch", "--quiet", "--no-tags", "--depth=1", "--end-of-options", url, rev]);
    if run(c, "git fetch").is_err() {
        fetch_all(url, gitdir)?;
    }
    let mut c = git();
    c.arg("-C").arg(gitdir).args(["cat-file", "-t", rev]);
    match run(c, "git cat-file") {
        Ok(out) if String::from_utf8_lossy(&out).trim() == "commit" => Ok(()),
        _ => Err(GitError::new(format!("commit {rev} isn't in {url}"))
            .note("it may have been removed by a force-push; pick another commit with `glass add URL@REF`")),
    }
}

/// Writes the tree of commit `rev` from the bare repository `gitdir` into
/// `dest`, from raw blob contents. Symlinks and submodules are skipped:
/// a dependency's modules are regular files. Paths that could escape `dest`
/// are rejected.
pub fn export_tree(gitdir: &Path, rev: &str, dest: &Path) -> Result<(), GitError> {
    let mut c = git();
    c.arg("-C").arg(gitdir).args(["ls-tree", "-r", "-z", "--full-tree", rev]);
    let listing = run(c, "git ls-tree")?;
    let mut blobs: Vec<(String, Vec<u8>)> = Vec::new();
    for rec in listing.split(|b| *b == 0).filter(|r| !r.is_empty()) {
        let tab = rec.iter().position(|b| *b == b'\t').ok_or_else(|| GitError::new("unexpected `git ls-tree` output"))?;
        let meta = String::from_utf8_lossy(&rec[..tab]).to_string();
        let path = rec[tab + 1..].to_vec();
        let mut parts = meta.split(' ');
        let (mode, kind, oid) = (parts.next().unwrap_or(""), parts.next().unwrap_or(""), parts.next().unwrap_or(""));
        if kind != "blob" || !(mode == "100644" || mode == "100755") {
            continue; // symlinks (120000) and submodules (commit) aren't copied
        }
        check_path(&path)?;
        blobs.push((oid.to_string(), path));
    }

    std::fs::create_dir_all(dest).map_err(|e| GitError::new(format!("can't create {}: {e}", dest.display())))?;
    if blobs.is_empty() {
        return Ok(());
    }
    let mut child = git()
        .arg("-C")
        .arg(gitdir)
        .args(["cat-file", "--batch"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| GitError::new(format!("couldn't run git cat-file: {e}")))?;
    let mut stdin = child.stdin.take().expect("piped");
    let oids: Vec<String> = blobs.iter().map(|(o, _)| o.clone()).collect();
    let writer = std::thread::spawn(move || {
        for o in oids {
            if writeln!(stdin, "{o}").is_err() {
                break;
            }
        }
    });
    let mut out = std::io::BufReader::new(child.stdout.take().expect("piped"));
    let result = (|| -> Result<(), GitError> {
        for (oid, path) in &blobs {
            let mut header = Vec::new();
            loop {
                let mut b = [0u8; 1];
                let n = out.read(&mut b).map_err(|e| GitError::new(format!("reading git cat-file: {e}")))?;
                if n == 0 || b[0] == b'\n' {
                    break;
                }
                header.push(b[0]);
            }
            let header = String::from_utf8_lossy(&header).to_string();
            let mut h = header.split(' ');
            let (got, kind, size) = (h.next().unwrap_or(""), h.next().unwrap_or(""), h.next().unwrap_or(""));
            if got != oid || kind != "blob" {
                return Err(GitError::new(format!("unexpected `git cat-file` output for {oid}: {header}")));
            }
            let size: usize = size.parse().map_err(|_| GitError::new("bad size from git cat-file"))?;
            let mut content = vec![0u8; size + 1];
            out.read_exact(&mut content).map_err(|e| GitError::new(format!("reading git cat-file: {e}")))?;
            content.pop(); // the trailing newline
            let rel = bytes_to_path(path);
            let full = dest.join(&rel);
            if let Some(parent) = full.parent() {
                std::fs::create_dir_all(parent).map_err(|e| GitError::new(format!("can't create {}: {e}", parent.display())))?;
            }
            std::fs::write(&full, &content).map_err(|e| GitError::new(format!("can't write {}: {e}", full.display())))?;
        }
        Ok(())
    })();
    let _ = writer.join();
    let status = child.wait().map_err(|e| GitError::new(format!("git cat-file: {e}")))?;
    result?;
    if !status.success() {
        return Err(GitError::new("git cat-file failed"));
    }
    Ok(())
}

/// Rejects paths that are absolute, contain `.`/`..`/empty components, or
/// write into a `.git` directory.
fn check_path(path: &[u8]) -> Result<(), GitError> {
    let shown = String::from_utf8_lossy(path).to_string();
    if path.first() == Some(&b'/') {
        return Err(GitError::new(format!("the repository contains an absolute path `{shown}`")));
    }
    for comp in path.split(|b| *b == b'/') {
        let lower = comp.to_ascii_lowercase();
        if comp.is_empty() || comp == b"." || comp == b".." || lower == b".git" || comp.contains(&b'\\') {
            return Err(GitError::new(format!("the repository contains an unsafe path `{shown}`")));
        }
    }
    Ok(())
}

#[cfg(unix)]
fn bytes_to_path(b: &[u8]) -> std::path::PathBuf {
    use std::os::unix::ffi::OsStrExt;
    std::path::PathBuf::from(std::ffi::OsStr::from_bytes(b))
}

#[cfg(not(unix))]
fn bytes_to_path(b: &[u8]) -> std::path::PathBuf {
    std::path::PathBuf::from(String::from_utf8_lossy(b).to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unsafe_paths() {
        assert!(check_path(b"src/a.gls").is_ok());
        assert!(check_path(b"../x").is_err());
        assert!(check_path(b"a/../../x").is_err());
        assert!(check_path(b"/etc/passwd").is_err());
        assert!(check_path(b"a/.GIT/hooks/x").is_err());
        assert!(check_path(b"a//b").is_err());
    }
}
