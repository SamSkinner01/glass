//! Latency on a generated 10k-line package (§5.2 budgets: completion and
//! hover < 50 ms, diagnostics < 200 ms after typing stops, startup < 1 s).
//!
//! Ignored by default; run with
//! `cargo test --release --offline -p glass_lsp --test latency -- --ignored --nocapture`.

mod common;

use common::*;
use serde_json::json;
use std::fmt::Write as _;
use std::path::Path;
use std::time::{Duration, Instant};

/// Writes a package of `mods` modules with `fns` functions each; returns its line count.
fn generate(root: &Path, mods: usize, fns: usize) -> usize {
    std::fs::create_dir_all(root.join("src")).unwrap();
    std::fs::write(root.join("glass.toml"), "[package]\nname = \"big\"\nlanguage = \"0.1\"\n\n[dependencies]\n").unwrap();
    let mut total = 0;
    for m in 0..mods {
        let mut s = String::new();
        if m > 0 {
            let p = m - 1;
            writeln!(s, "use mod{p}.{{Rec{p}, compute{p}_0}}\n").unwrap();
        }
        writeln!(
            s,
            "/// A record of module {m}.\npub struct Rec{m} {{\n    id: Int,\n    name: String,\n    score: Float,\n    tags: List[String],\n}}\n\n\
             /// A kind of module {m}.\npub enum Kind{m} {{\n    Small(value: Int),\n    Large(text: String),\n    Nothing,\n}}\n\n\
             impl Rec{m} {{\n    /// The total score.\n    pub fn total(self, factor: Float) -> Float {{\n        self.score * factor + self.tags.len().to_float()\n    }}\n}}\n\n\
             /// Describes a kind.\npub fn describe{m}(k: Kind{m}) -> String {{\n    match k {{\n        Kind{m}.Small(value) => \"small ${{value}}\",\n        Kind{m}.Large(text) => text,\n        Kind{m}.Nothing => \"nothing\",\n    }}\n}}\n"
        )
        .unwrap();
        for j in 0..fns {
            writeln!(
                s,
                "/// Computes thing {j}.\npub fn compute{m}_{j}(xs: List[Int], scale: Int) -> Int {{\n    var acc = 0\n    for x in xs {{\n        if x > scale {{\n            acc += x * 2\n        }} else {{\n            acc -= 1\n        }}\n    }}\n    let names = xs.map(fn(v) => \"${{v}}\").filter(fn(s) => s.len() > 1)"
            )
            .unwrap();
            if m > 0 && j == 0 {
                let p = m - 1;
                writeln!(s, "    let r = Rec{p} {{ id: 1, name: \"a\", score: 1.0, tags: names }}\n    acc + names.len() + compute{p}_0(xs, scale: 3) + r.id").unwrap();
            } else {
                writeln!(s, "    let r = Rec{m} {{ id: 1, name: \"a\", score: 1.0, tags: names }}\n    acc + r.tags.len() + r.id").unwrap();
            }
            writeln!(s, "}}\n").unwrap();
        }
        writeln!(s, "test \"module {m} works\" {{\n    assert(compute{m}_1([1, 2, 3], scale: 2) > 0)\n}}").unwrap();
        total += s.lines().count();
        std::fs::write(root.join("src").join(format!("mod{m}.gls")), s).unwrap();
    }
    let last = mods - 1;
    std::fs::write(root.join("src/main.gls"), format!("use mod{last}.{{compute{last}_0}}\nfn main() uses io {{\n    print(compute{last}_0([1, 2], scale: 1))\n}}\n")).unwrap();
    total + 4
}

struct Samples(Vec<Duration>);

impl Samples {
    fn report(&mut self, what: &str) -> Duration {
        self.0.sort();
        let ms = |d: Duration| d.as_secs_f64() * 1000.0;
        let med = self.0[self.0.len() / 2];
        let p95 = self.0[(self.0.len() * 95 / 100).min(self.0.len() - 1)];
        println!("{what:<44} median {:>7.2} ms   p95 {:>7.2} ms   max {:>7.2} ms   (n={})", ms(med), ms(p95), ms(*self.0.last().unwrap()), self.0.len());
        p95
    }
}

#[test]
#[ignore]
fn latency_on_a_10k_line_package() {
    let dir = tempfile::tempdir().unwrap();
    let lines = generate(dir.path(), 20, 32);
    println!("\nworkspace: {lines} lines in 21 files");
    let file = "src/mod10.gls";
    let uri = file_uri(dir.path(), file);
    let text = std::fs::read_to_string(dir.path().join(file)).unwrap();

    // Startup: initialize + load the package + first diagnostics for the opened file.
    let t0 = Instant::now();
    let mut c = Client::initialized(Some(dir.path()), json!({}));
    c.open(&uri, &text);
    let (ds, t) = c.diagnostics(&uri);
    let startup = t - t0;
    assert!(ds.is_empty(), "{ds:?}");
    println!("{:<44} {:>7.2} ms", "startup (initialize to first diagnostics)", startup.as_secs_f64() * 1000.0);

    // Completion after `r.` while typing in a body (each request follows an edit).
    let anchor = "    acc + r.tags.len() + r.id\n}\n\n/// Computes thing 7.";
    let mut comp = Samples(Vec::new());
    for i in 0..40 {
        let typed = format!("    let q{i} = r.\n{anchor}");
        let cur = text.replacen(anchor, &typed, 1);
        c.change(&uri, 2 + i, &cur);
        let p = pos(&cur, &format!("q{i} = r."), format!("q{i} = r.").len() as isize);
        let (r, dt) = c.request_timed("textDocument/completion", json!({ "textDocument": td(&uri), "position": p }));
        assert!(labels(&r["result"]).contains(&"tags".to_string()));
        comp.0.push(dt);
    }
    let comp_p95 = comp.report("completion after `.` (with a pending edit)");
    let cur = text.clone();
    c.change(&uri, 99, &cur);

    let mut comp_idle = Samples(Vec::new());
    for i in 0..40 {
        let p = pos(&cur, "acc + r.tags", (8 + i % 4) as isize);
        let (_, dt) = c.request_timed("textDocument/completion", json!({ "textDocument": td(&uri), "position": p }));
        comp_idle.0.push(dt);
    }
    comp_idle.report("completion in a body (no pending edit)");

    // Hover on items, locals and expressions.
    let mut hov = Samples(Vec::new());
    for needle in ["compute9_0(xs", "names.len()", "Rec9 {", "self.score", "describe10(k", "x * 2", "xs.map"] {
        for _ in 0..10 {
            let p = pos(&cur, needle, 1);
            let (r, dt) = c.request_timed("textDocument/hover", json!({ "textDocument": td(&uri), "position": p }));
            assert!(r["result"].is_object(), "hover on {needle}: {r}");
            hov.0.push(dt);
        }
    }
    let hov_p95 = hov.report("hover");

    // Diagnostics after the last keystroke of a body edit (debounce included).
    c.drain(Duration::from_millis(500));
    c.inbox.clear();
    let mut diag = Samples(Vec::new());
    for i in 0..15 {
        let body = if i % 2 == 1 { "        acc += x * 3\n" } else { "        acc += x * \"3\"\n" };
        let edited = cur.replacen("            acc += x * 2\n", &format!("    {body}"), 1);
        let t_last = Instant::now();
        c.change(&uri, 100 + i, &edited);
        let (ds, t) = c.diagnostics(&uri);
        assert_eq!(ds.is_empty(), i % 2 == 1, "{ds:?}");
        diag.0.push(t - t_last);
        c.drain(Duration::from_millis(400));
        c.inbox.clear();
    }
    let diag_p95 = diag.report("diagnostics after a body edit (incl. 150 ms debounce)");

    // A signature edit: the whole package is re-checked.
    let mut sig = Samples(Vec::new());
    for i in 0..10 {
        let edited = if i % 2 == 0 { cur.replacen("pub fn compute10_1(xs: List[Int], scale: Int)", "pub fn compute10_1(xs: List[Int], scale: Int, extra: Bool)", 1) } else { cur.clone() };
        let t_last = Instant::now();
        c.change(&uri, 200 + i, &edited);
        let (_, t) = c.diagnostics(&uri);
        sig.0.push(t - t_last);
        c.drain(Duration::from_millis(400));
        c.inbox.clear();
    }
    let sig_p95 = sig.report("diagnostics after a signature edit (debounce incl.)");

    let st = c.call("glass/status", json!({ "textDocument": td(&uri) }));
    println!("status: {}", st["projects"][0]);
    assert_eq!(c.stop(), 0);

    if !cfg!(debug_assertions) {
        assert!(startup < Duration::from_secs(1), "startup {startup:?}");
        assert!(comp_p95 < Duration::from_millis(50), "completion p95 {comp_p95:?}");
        assert!(hov_p95 < Duration::from_millis(50), "hover p95 {hov_p95:?}");
        assert!(diag_p95 < Duration::from_millis(200), "diagnostics p95 {diag_p95:?}");
        assert!(sig_p95 < Duration::from_millis(300), "signature-edit diagnostics p95 {sig_p95:?}");
    }
}
