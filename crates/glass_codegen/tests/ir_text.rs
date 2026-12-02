//! The LLVM IR text generator, without LLVM: what it emits for small programs, and that
//! unsupported IR is reported (with its location) instead of compiled.

use glass_check::{check_source, CheckOptions};
use glass_codegen::{to_llvm_ir, CgOptions};
use glass_lower::{lower, LowerOptions, Target};

fn module(src: &str, target: Target) -> glass_ir::Module {
    let checked = check_source("t.gls", src, CheckOptions::default());
    let errors: Vec<String> = checked.diagnostics.iter().filter(|d| d.is_error()).map(|d| d.message.clone()).collect();
    assert!(errors.is_empty(), "{errors:?}");
    lower(&checked, &LowerOptions { target, check_ensures: true, check_requires: true }).expect("lower")
}

fn ir(src: &str) -> String {
    to_llvm_ir(&module(src, Target::Run), CgOptions::default()).expect("supported")
}

#[test]
fn scalars_get_overflow_checks_and_a_c_main() {
    let t = ir("fn add(a: Int, b: Int) -> Int {\n    a + b\n}\n\nfn main() uses io {\n    print(add(a: 1, b: 2))\n}\n");
    assert!(t.contains("define i32 @main(i32 %argc, ptr %argv)"), "{t}");
    assert!(t.contains("@llvm.sadd.with.overflow.i64"), "{t}");
    assert!(t.contains("@glass_rt_panic_int"), "{t}");
    assert!(t.contains("section \"glass_text\""), "{t}");
    // Every Glass function is in the stack-trace table.
    assert!(t.contains("@glass.fntab = private constant [3 x"), "{t}");
}

#[test]
fn dev_builds_keep_frames_and_release_builds_inline() {
    let m = module("fn main() uses io {\n    print(1)\n}\n", Target::Run);
    let dev = to_llvm_ir(&m, CgOptions { release: false }).unwrap();
    let rel = to_llvm_ir(&m, CgOptions { release: true }).unwrap();
    assert!(dev.contains("noinline nounwind uwtable \"frame-pointer\"=\"all\""));
    assert!(!rel.contains("noinline nounwind"));
}

#[test]
fn list_headers_and_values_have_separate_alias_classes() {
    let t = ir("fn main() uses io {\n    var xs = [1, 2]\n    xs[0] = 5\n    xs.push(3)\n    print(xs)\n}\n");
    assert!(t.contains("!tbaa !4") && t.contains("!tbaa !6"), "{t}");
    assert!(t.contains("!4 = !{!3, !3, i64 0}"), "{t}");
}

#[test]
fn effects_go_through_the_bridge_with_their_types() {
    let src = "use std.fs\n\nfn main() uses io, fs {\n    print(fs.exists(\"x\"))\n}\n";
    let t = ir(src);
    assert!(t.contains("call void @glass_rt_intrinsic("), "{t}");
    assert!(t.contains("@glass.reflect = private constant"), "{t}");
    assert!(t.contains("@\"gtys.0\" = private unnamed_addr constant [1 x i32] [i32 5]"), "{t}");
}

#[test]
fn a_program_needs_main() {
    let m = module("fn f() -> Int {\n    1\n}\n\ntest \"t\" {\n    assert(f() == 1)\n}\n", Target::Test);
    assert!(to_llvm_ir(&m, CgOptions::default()).is_err());
    let all: Vec<usize> = (0..m.tests.len()).collect();
    let t = glass_codegen::tests_to_llvm_ir(&m, &all, CgOptions::default(), String::new()).expect("test executable");
    // The runtime runs the tests: they're listed (with call thunks) in the reflection data.
    assert!(t.contains("@\"gcall.") && t.contains("@glass.reflect.calls"), "{t}");
}
