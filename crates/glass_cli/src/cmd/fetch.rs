//! `glass fetch`: download git dependencies into the cache and write
//! glass.lock (PROMPT.md §4.11, ADR-086). With `glass add`, the only command
//! that uses the network.
//!
//! `--json` prints one object:
//! `{"packages": [{"name", "git", "rev", "hash", "status"}], "lock_changed": bool}`,
//! where `status` is `cached`, `downloaded` or `repaired`.

use crate::output::Ctx;
use glass_pkg::{Cache, FetchStatus};

#[derive(clap::Args)]
pub struct Args {}

pub fn run(ctx: &Ctx, _args: Args) -> u8 {
    let (cache, root) = match (Cache::from_env(), glass_pkg::current_package_root()) {
        (Ok(c), Ok(r)) => (c, r),
        (Err(d), _) | (_, Err(d)) => {
            ctx.report(&[d]);
            return 1;
        }
    };
    let report = match glass_pkg::fetch(&root, &cache) {
        Ok(r) => r,
        Err(diags) => {
            ctx.report(&diags);
            return 1;
        }
    };
    if ctx.json {
        let packages: Vec<_> = report
            .fetched
            .iter()
            .map(|p| serde_json::json!({"name": p.key, "git": p.url, "rev": p.rev, "hash": p.hash, "status": p.status.as_str()}))
            .collect();
        println!("{}", serde_json::json!({"packages": packages, "lock_changed": report.lock_changed}));
        return 0;
    }
    if report.fetched.is_empty() {
        println!("No git dependencies to fetch.");
    }
    for p in &report.fetched {
        println!("{:>10} {} {} at {}  {}", p.status.as_str(), p.key, p.url, short(&p.rev), short_hash(&p.hash));
    }
    let count = |s: FetchStatus| report.fetched.iter().filter(|p| p.status == s).count();
    if !report.fetched.is_empty() {
        let mut parts = vec![format!("{} downloaded", count(FetchStatus::Downloaded)), format!("{} cached", count(FetchStatus::Cached))];
        let repaired = count(FetchStatus::Repaired);
        if repaired > 0 {
            parts.push(format!("{repaired} repaired (the cached copy had been changed)"));
        }
        println!("{}: {}.", plural(report.fetched.len(), "dependency", "dependencies"), parts.join(", "));
    }
    println!("{}", if report.lock_changed { "Wrote glass.lock. Commit it." } else { "glass.lock is up to date." });
    0
}

fn short(rev: &str) -> &str {
    &rev[..rev.len().min(12)]
}

fn short_hash(hash: &str) -> &str {
    &hash[..hash.len().min("sha256-".len() + 12)]
}

fn plural(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}
