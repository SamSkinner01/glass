//! ADR-222: the examples in the std docs run on the VM and their asserts hold.

mod common;

use glass_check::stdlib::{examples, scratch_program, ExampleKind};

#[test]
fn doc_examples_run() {
    let mut failures = Vec::new();
    let mut ran = 0;
    for ex in examples() {
        if ex.kind != ExampleKind::Run {
            continue;
        }
        let src = scratch_program(&ex);
        let reports = common::tests(&src, 7);
        assert!(!reports.is_empty(), "{} {}: the example has no test\n{src}", ex.module, ex.item);
        for r in &reports {
            ran += 1;
            if !r.passed {
                failures.push(format!("{} {} #{}:\n{src}\n  {}", ex.module, ex.item, ex.index + 1, r.panic.as_ref().map(|p| p.render()).unwrap_or_default()));
            }
        }
    }
    assert!(ran >= 150, "only {ran} examples ran");
    assert!(failures.is_empty(), "{} examples fail:\n{}", failures.len(), failures.join("\n\n"));
    eprintln!("ran {ran} doc examples");
}
