//! Every program in `examples/` checks, runs, and passes its tests.

mod common;
use common::*;
use std::path::Path;

fn example(name: &str) -> String {
    let p = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples").join(name);
    std::fs::read_to_string(p).unwrap()
}

#[test]
fn shapes_runs() {
    let out = output(&example("shapes.gls"));
    eprintln!("{out}");
}

#[test]
fn traffic_light_runs() {
    let out = output(&example("traffic_light.gls"));
    eprintln!("{out}");
}

#[test]
fn example_tests_pass() {
    let names = [
        "word_count.gls",
        "shapes.gls",
        "traffic_light.gls",
        "csv_report.gls",
        "repos.gls",
        "cli_flags.gls",
        "dir_walk.gls",
        "interval_set.gls",
        "parallel_fetch.gls",
        "bank_ledger.gls",
    ];
    for name in names {
        for r in tests(&example(name), 0) {
            eprintln!("{name}: {} passed={} cases={}", r.name, r.passed, r.cases);
            assert!(r.passed, "{name}: {}: {:?}", r.name, r.failure.map(|d| (d.message, d.notes)));
        }
    }
}
