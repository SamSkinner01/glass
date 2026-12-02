//! `glass test --timeout-ms`: a test that never finishes fails with T0004 instead of
//! hanging the run, whether it spins, recurses, or waits for a server that never stops.
//! A test that is its own server's client, and leaves the scope when done, passes.

use serde_json::Value;
use std::path::Path;
use std::process::Command;
use std::time::{Duration, Instant};

const SRC: &str = r#"use std.net

fn spin(n: Int) -> Int {
    var i = 0
    while true {
        i += 1
    }
    n
}

fn fib(n: Int) -> Int {
    if n < 2 { n } else { fib(n - 1) + fib(n - 2) }
}

test "spins" {
    assert(spin(1) == 1)
}

test "recurses for a long time" {
    assert(fib(60) > 0)
}

test "quick" {
    assert(fib(10) == 55)
}

fn greet(c: net.Conn) uses net {
    let _ = c.write_text("hello\n")
    c.close()
}

test "reads from a peer task" {
    let listener = net.listen(0).expect("bound")
    scope {
        let _ = spawn listener.serve(greet)
        match net.connect(host: "127.0.0.1", port: listener.port()) {
            Ok(c) => assert(c.read_line() == Ok(Some("hello"))),
            Err(e) => panic("connect failed: ${e}"),
        }
        // Leaving the scope early cancels `serve`.
        return
    }
}

test "waits for a server that never stops" {
    let listener = net.listen(0).expect("bound")
    scope {
        let _ = spawn listener.serve(greet)
        match net.connect(host: "127.0.0.1", port: listener.port()) {
            Ok(c) => assert(c.read_line() == Ok(Some("hello"))),
            Err(e) => panic("connect failed: ${e}"),
        }
        // The scope waits for `serve`, which runs until it is cancelled.
    }
}
"#;

#[test]
fn hung_tests_fail_with_t0004() {
    for native in [false, true] {
        hung_tests_fail_with_t0004_on(native);
    }
}

fn hung_tests_fail_with_t0004_on(native: bool) {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("test_timeout");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("hang.gls");
    std::fs::write(&file, SRC).unwrap();
    let started = Instant::now();
    let out = Command::new(env!("CARGO_BIN_EXE_glass"))
        .args(["test", "--json", "--timeout-ms", "300", "--allow", "net=127.0.0.1", "--allow", "net=listen:0"])
        .args(native.then_some("--native"))
        .arg(&file)
        .output()
        .unwrap();
    assert!(started.elapsed() < Duration::from_secs(20), "the run took {:?}", started.elapsed());
    let stdout = String::from_utf8_lossy(&out.stdout);
    let records: Vec<Value> = stdout.lines().filter_map(|l| serde_json::from_str(l).ok()).collect();
    let status = |name: &str| -> (String, String) {
        let r = records.iter().find(|r| r["test"] == name).unwrap_or_else(|| panic!("no record for {name}:\n{stdout}"));
        let code = r["failure"]["code"].as_str().unwrap_or("").to_string();
        (r["status"].as_str().unwrap_or("").to_string(), code)
    };
    assert_eq!(status("spins"), ("failed".into(), "T0004".into()), "{stdout}");
    assert_eq!(status("recurses for a long time"), ("failed".into(), "T0004".into()), "{stdout}");
    assert_eq!(status("waits for a server that never stops"), ("failed".into(), "T0004".into()), "{stdout}");
    assert_eq!(status("reads from a peer task").0, "passed", "{stdout}");
    assert_eq!(status("quick").0, "passed", "{stdout}");
    assert_eq!(out.status.code(), Some(1));
}
