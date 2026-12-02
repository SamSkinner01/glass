//! `glass add URL@REF`: add or upgrade a git dependency, pinned to the full
//! commit hash, with the effects its own code declares (ADR-085).
//!
//! `--json` prints one object:
//! `{"added": {"name", "git", "rev", "ref", "resolved_via", "hash", "effects": [..]},
//!   "entry": "name = { ... }", "previous": {"rev", "effects"} | null,
//!   "effects_sources": [{"effect", "function", "location"}], "lock_changed": bool,
//!   "packages": [{"name", "git", "rev", "hash", "status"}]}`.

use crate::output::Ctx;
use glass_pkg::{AddOptions, Cache, Effect};

#[derive(clap::Args)]
pub struct Args {
    /// URL@REF, where REF is a tag, branch or commit, e.g. https://github.com/someone/csvx@v1.2.0.
    /// Without @REF, the remote's default branch.
    pub spec: String,
    /// The import name (the `[dependencies]` key). Default: the dependency's package name.
    #[arg(long)]
    pub name: Option<String>,
}

pub fn run(ctx: &Ctx, args: Args) -> u8 {
    let (cache, root) = match (Cache::from_env(), glass_pkg::current_package_root()) {
        (Ok(c), Ok(r)) => (c, r),
        (Err(d), _) | (_, Err(d)) => {
            ctx.report(&[d]);
            return 1;
        }
    };
    let r = match glass_pkg::add(&root, &cache, &args.spec, &AddOptions { name: args.name }) {
        Ok(r) => r,
        Err(diags) => {
            ctx.report(&diags);
            return 1;
        }
    };
    let others: Vec<_> = r.fetch.fetched.iter().filter(|p| p.rev != r.rev || p.key != r.name).collect();
    if ctx.json {
        let sources: Vec<_> = r
            .scan
            .declared
            .iter()
            .map(|d| serde_json::json!({"effect": d.effect.as_str(), "function": d.function, "location": d.location()}))
            .collect();
        let packages: Vec<_> = r
            .fetch
            .fetched
            .iter()
            .map(|p| serde_json::json!({"name": p.key, "git": p.url, "rev": p.rev, "hash": p.hash, "status": p.status.as_str()}))
            .collect();
        let previous = r.previous.as_ref().map(|p| serde_json::json!({"rev": p.rev, "effects": p.effects.map(|e| e.names())}));
        println!(
            "{}",
            serde_json::json!({
                "added": {"name": r.name, "git": r.url, "rev": r.rev, "ref": r.requested, "resolved_via": r.resolved_via,
                          "hash": r.hash, "effects": r.effects.names()},
                "entry": r.entry,
                "previous": previous,
                "effects_sources": sources,
                "lock_changed": r.fetch.lock_changed,
                "packages": packages,
            })
        );
        return 0;
    }

    let via = &r.resolved_via;
    match &r.previous {
        Some(p) if p.rev == r.rev => println!("`{}` stays at {} ({via})", r.name, short(&r.rev)),
        Some(p) => println!("Updated `{}`: {} -> {} ({via})", r.name, short(&p.rev), short(&r.rev)),
        None => println!("Added `{}` at {} ({via})", r.name, short(&r.rev)),
    }
    println!("\n  {}\n", r.entry);
    if r.effects.is_empty() {
        println!("effects = []: `{}`'s own code declares no effects, so it must stay pure. This is the strictest limit.", r.name);
    } else {
        println!("effects: `{}`'s own code declares these, so its limit allows exactly them:", r.name);
        for e in r.effects.iter() {
            let srcs: Vec<String> = r.scan.sources(e).take(3).map(|d| format!("`fn {}` ({})", d.function, d.location())).collect();
            let more = r.scan.sources(e).count().saturating_sub(3);
            let more = if more > 0 { format!(" and {more} more") } else { String::new() };
            println!("  {:<6} {}{more}{}", e.as_str(), srcs.join(", "), risk(e));
        }
    }
    if let Some(p) = &r.previous {
        if let Some(old) = p.effects {
            let added = r.effects.difference(old);
            let removed = old.difference(r.effects);
            if !added.is_empty() {
                println!("This widens the limit: + {}. Review why the new commit needs it.", added.names().join(", "));
            }
            if !removed.is_empty() {
                println!("This narrows the limit: - {}.", removed.names().join(", "));
            }
        }
    }
    if !r.scan.files_with_errors.is_empty() {
        println!(
            "note: {} of the dependency's files have syntax errors, so this list may be incomplete: {}",
            r.scan.files_with_errors.len(),
            r.scan.files_with_errors.join(", ")
        );
    }
    println!(
        "\nReview the effects list before committing: it's the dependency's permission slip. The build fails (E0604) if `{}`'s code uses anything else; to allow more, edit `effects` in glass.toml.",
        r.name
    );
    for p in &others {
        println!("{:>10} {} {} at {}", p.status.as_str(), p.key, p.url, short(&p.rev));
    }
    println!("Wrote glass.toml{}.", if r.fetch.lock_changed { " and glass.lock" } else { "" });
    0
}

fn short(rev: &str) -> &str {
    &rev[..rev.len().min(12)]
}

fn risk(e: Effect) -> &'static str {
    match e {
        Effect::Fs => "  (reads or writes files)",
        Effect::Net => "  (opens network connections)",
        Effect::Env => "  (reads environment variables)",
        Effect::Proc => "  (runs other programs)",
        _ => "",
    }
}
