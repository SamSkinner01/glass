//! Unique append (PROMPT.md §9.1 items 6 and 13): building a list or string by appending
//! in a loop grows one buffer in place, so it is linear, while a copy taken earlier keeps
//! its value.

mod common;
use common::*;
use glass_vm::vm::concat_copies;

/// Runs `src` and returns its output and how many times a concatenation copied its left
/// side because the value was shared.
fn run_counting(src: &str) -> (String, u64) {
    let before = concat_copies();
    let out = output(src);
    (out, concat_copies() - before)
}

#[test]
fn appending_keeps_value_semantics() {
    let src = r#"
fn extend(g: List[Int], x: Int) -> List[Int] {
    let h = g + [x]
    assert(g.len() + 1 == h.len())
    h
}

fn main() uses io {
    var xs = [1, 2]
    let ys = xs
    xs = xs + [3]
    xs += [4]
    print(ys)
    print(xs)
    xs = xs + xs
    print(xs)
    var snaps: List[List[Int]] = []
    var acc: List[Int] = []
    for i in 0..3 {
        snaps.push(acc)
        acc = acc + [i] + [i * 10]
    }
    print(snaps)
    print(acc)
    var m: Map[String, List[Int]] = [:]
    m.update(key: "a", default: [], fn(g) => g + [1])
    let snap = m
    m.update(key: "a", default: [], fn(g) => g + [2])
    print(snap)
    print(m)
    print(extend([5], 6))
    var s = "ab"
    let t = s
    s = s + "c" + "d"
    s += "e"
    print(t)
    print(s)
    var b = "q"
    let f = fn() => b
    b = b + "r"
    print(f())
    print(b)
}
"#;
    let (out, copies) = run_counting(src);
    let want = "\
[1, 2]
[1, 2, 3, 4]
[1, 2, 3, 4, 1, 2, 3, 4]
[[], [0, 0], [0, 0, 1, 10]]
[0, 0, 1, 10, 2, 20]
[\"a\": [1]]
[\"a\": [1, 2]]
[5, 6]
ab
abcde
q
qr
";
    assert_eq!(out, want);
    // The copies kept alive above (`ys`, `snaps`, `snap`, `g` in `extend`, `t`, the
    // closure's `b`) each force one copy.
    assert!(copies >= 6, "only {copies} copies: a shared value was appended to in place");
}

/// Each idiom appends `n` times; none may copy the buffer it is growing. A quadratic
/// implementation copies on every append (n copies at n, 4n at 4n).
#[test]
fn appending_in_a_loop_is_linear() {
    let idioms = [
        ("xs = xs + [i]", "var xs: List[Int] = []\n    for i in 0..N {\n        xs = xs + [i]\n    }\n    print(xs.len())"),
        ("xs += [i]", "var xs: List[Int] = []\n    for i in 0..N {\n        xs += [i]\n    }\n    print(xs.len())"),
        (
            "m.update(k, [], fn(g) => g + [i])",
            "var m: Map[Int, List[Int]] = [:]\n    for i in 0..N {\n        m.update(key: i % 3, default: [], fn(g) => g + [i])\n    }\n    print(m[0].len() + m[1].len() + m[2].len())",
        ),
        ("s = s + piece", "var s = \"\"\n    for i in 0..N {\n        s = s + \"${i % 10}\"\n    }\n    print(s.len())"),
        ("acc = acc + [a] + [b]", "var acc: List[Int] = []\n    for i in 0..N {\n        acc = acc + [i] + [i]\n    }\n    print(acc.len() / 2)"),
    ];
    for (name, body) in idioms {
        for n in [500, 2000] {
            let src = format!("fn main() uses io {{\n    {}\n}}\n", body.replace('N', &n.to_string()));
            let (out, copies) = run_counting(&src);
            assert_eq!(out.trim(), n.to_string(), "{name} at n = {n}");
            assert_eq!(copies, 0, "`{name}` copied its buffer {copies} times for n = {n} appends: building it is quadratic");
        }
    }
}

/// `xs = xs.sorted_by(key)` (and `sorted`, `reversed`, `unique`) on a list nothing else
/// holds reorders it without copying it first; a copy taken earlier keeps its order.
#[test]
fn sorting_a_unique_list_does_not_copy_it() {
    let src = r#"
struct Rec {
    id: Int,
    score: Int,
}

fn main() uses io {
    var xs: List[Rec] = []
    for i in 0..2000 {
        xs.push(Rec { id: i, score: (i * 7919) % 1000 })
    }
    xs = xs.sorted_by(fn(r) => r.score)
    xs = xs.reversed()
    var ns = xs.map(fn(r) => r.id)
    ns = ns.sorted()
    ns = ns.unique()
    print("${xs[0].score} ${ns.len()}")
}
"#;
    let before = glass_vm::vm::list_copies();
    let out = output(src);
    assert_eq!(out, "999 2000\n");
    assert_eq!(glass_vm::vm::list_copies() - before, 0, "a unique list was copied before sorting");

    let shared = r#"
fn main() uses io {
    let xs = [3, 1, 2]
    let ys = xs.sorted()
    let zs = xs.reversed()
    print("${xs} ${ys} ${zs}")
}
"#;
    assert_eq!(output(shared), "[3, 1, 2] [1, 2, 3] [2, 1, 3]\n");
}
