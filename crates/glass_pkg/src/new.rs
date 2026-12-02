//! `glass new NAME`: a package skeleton.
//!
//! ```text
//! NAME/
//!   glass.toml       [package] name and language, an empty [dependencies]
//!   .gitignore       /build/
//!   src/
//!     main.gls       a hello-world `main` and one test
//! ```

use crate::manifest::{LANGUAGE_VERSIONS, MANIFEST};
use crate::names::{check_name, sanitize_name};
use glass_diag::Diagnostic;
use std::path::{Path, PathBuf};

/// `src/main.gls` in a new package.
pub const MAIN_TEMPLATE: &str = include_str!("templates/main.gls");

/// `.gitignore` in a new package.
pub const GITIGNORE_TEMPLATE: &str = include_str!("templates/gitignore");

/// The `glass.toml` of a new package.
pub fn manifest_template(name: &str) -> String {
    format!("[package]\nname = \"{name}\"\nlanguage = \"{}\"\n\n[dependencies]\n", LANGUAGE_VERSIONS[0])
}

/// What [`new_package`] created.
#[derive(Debug, Clone)]
pub struct NewReport {
    /// The package directory.
    pub dir: PathBuf,
    /// Every file created, in creation order.
    pub files: Vec<PathBuf>,
}

/// Creates the package `name` in `parent/name`. The directory must not exist.
pub fn new_package(parent: &Path, name: &str) -> Result<NewReport, Diagnostic> {
    if let Err(why) = check_name(name) {
        let mut d = Diagnostic::new("E0910", format!("invalid package name `{name}`: {why}"));
        if let Some(s) = sanitize_name(name) {
            d = d.note(format!("try `glass new {s}`"));
        }
        return Err(d);
    }
    let dir = parent.join(name);
    if std::fs::symlink_metadata(&dir).is_ok() {
        return Err(Diagnostic::new("E0913", format!("`{}` already exists", dir.display()))
            .note("`glass new NAME` creates the directory NAME; pick another name or remove it"));
    }
    let io = |p: &Path, e: std::io::Error| Diagnostic::new("E0911", format!("can't create {}: {e}", p.display()));
    let mut files = Vec::new();
    let mut write = |rel: &str, text: &str| -> Result<(), Diagnostic> {
        let p = dir.join(rel);
        if let Some(parent) = p.parent() {
            std::fs::create_dir_all(parent).map_err(|e| io(parent, e))?;
        }
        std::fs::write(&p, text).map_err(|e| io(&p, e))?;
        files.push(p);
        Ok(())
    };
    std::fs::create_dir(&dir).map_err(|e| io(&dir, e))?;
    write(MANIFEST, &manifest_template(name))?;
    write(".gitignore", GITIGNORE_TEMPLATE)?;
    write("src/main.gls", MAIN_TEMPLATE)?;
    Ok(NewReport { dir, files })
}
