//! What a build does with dependencies, offline: load the package graph from
//! glass.lock and the cache (E0902/E0903), then check effect limits (E0604).
//!
//! `cargo run -p glass_pkg --example deps_check` inside a package.

use glass_diag::render_human;

fn main() {
    let result = glass_pkg::current_package_root().map_err(|d| vec![d]).and_then(|root| {
        let cache = glass_pkg::Cache::from_env().map_err(|d| vec![d])?;
        glass_pkg::load(&root, &cache)
    });
    let diags = match result {
        Ok(graph) => {
            for p in &graph.packages[1..] {
                let limit = p.effects_limit.map_or("unlimited".to_string(), |l| format!("{:?}", l));
                println!("{} -> {} (limit {limit})", p.name, p.dir.display());
            }
            graph.check_effect_limits()
        }
        Err(d) => d,
    };
    for d in &diags {
        eprintln!("{}", render_human(d, false));
    }
    std::process::exit(if diags.is_empty() { 0 } else { 1 });
}
