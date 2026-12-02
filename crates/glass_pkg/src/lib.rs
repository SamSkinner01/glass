//! The Glass package manager (PROMPT.md §4.11; ADR-084 to ADR-088).
//!
//! # For the checker (and `build`, `run`, `test`, `lsp`)
//!
//! ```ignore
//! let cache = glass_pkg::Cache::from_env()?;              // $GLASS_HOME or ~/.glass
//! let root = glass_pkg::find_package_root(&cwd);          // dir holding glass.toml
//! let graph = glass_pkg::load(&root, &cache)?;            // offline; Err(Vec<Diagnostic>)
//! ```
//!
//! [`load`] never touches the network. It reads `glass.toml`, `glass.lock` and
//! the cache, re-hashes every cached dependency it uses, and fails with E0903
//! (not fetched) or E0902 (hash mismatch) located on the dependency's entry
//! in `glass.toml`. Manifest problems are E0901/E0602/E0907/E0910 with spans.
//!
//! With a [`PackageGraph`]:
//! - [`PackageGraph::resolve_module`]`(from, &["csvx", "reader"])` maps a
//!   `use` path written in package `from` to a file: a dependency's module
//!   (`<csvx dir>/src/reader.gls`), one of `from`'s own modules, or
//!   [`ModuleLookup::Std`]. `NotFound` carries the expected path for E0104.
//! - [`PackageGraph::module_of_file`] maps a file back to (package, module);
//!   [`PackageGraph::modules`] lists a package's modules.
//! - [`Package::effects_limit`] (`None` = unlimited) is the set E0604
//!   enforces on every function of that package. [`Package::limit_origins`]
//!   locates each `effects = [...]` declaration for diagnostics.
//!   [`dependency_limits`] gives the direct dependencies' limits of a lone
//!   manifest, by import name.
//! - [`PackageGraph::check_effect_limits`] is a working E0604 check at the
//!   package level: it compares the union of each limited package's `uses`
//!   clauses ([`scan`]) with its limit, and reports on the `effects` array
//!   with the offending functions in the notes. Sound for packages that
//!   type-check, since bodies can only perform declared effects. Call it
//!   after type-checking dependencies, or replace it with per-function data.
//!
//! # For the CLI
//!
//! - [`new_package`] for `glass new`, [`add()`] for `glass add`, [`fetch()`]
//!   for `glass fetch`. Each returns a report struct or diagnostics.
//!
//! # Files
//!
//! - `glass.toml`: [`manifest`]. `glass.lock`: [`lockfile`]. Tree hash: [`hash`].
//!   Cache layout: [`cache`]. Graph rules (transitive dependencies, one commit
//!   per repository, limit composition): [`graph`].

// Errors are `Diagnostic`s, the project's one problem shape; they're built
// on the failure path only, so their size doesn't matter.
#![allow(clippy::result_large_err)]

pub mod add;
pub mod cache;
pub mod effects;
mod fsutil;
pub mod git;
pub mod graph;
pub mod hash;
pub mod lockfile;
pub mod manifest;
pub mod names;
pub mod new;
pub mod scan;

pub use add::{add, AddOptions, AddReport};
pub use cache::{Cache, EntryState};
pub use effects::{Effect, EffectSet};
pub use graph::{
    dependency_limits, fetch, load, load_manifest, FetchReport, FetchStatus, FetchedPackage, LimitOrigin, ModuleLookup,
    ModuleRef, Package, PackageGraph, PackageId, PackageSource, ROOT,
};
pub use hash::hash_tree;
pub use lockfile::{LockedPackage, Lockfile, LOCKFILE};
pub use manifest::{current_package_root, find_package_root, DepSource, Dependency, Manifest, MANIFEST};
pub use new::{new_package, NewReport};
