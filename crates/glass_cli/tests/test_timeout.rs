//! `glass test --timeout-ms`: a test that never finishes fails with T0004 instead of
//! hanging the run, whether it spins, recurses, or blocks in a network call.

use serde_json::Value;
use std::path::Path;
use std::process::Command;
use std::time::{Duration, Instant};

const SRC: &str = r#"use std.net
use std.time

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

test "reads from a peer task" {
    scope {
        let server = spawn net.listen(port: PORT, handler: fn(c) => {
            let _ = c.write_text("hello\n")
            c.close()
        })
        // Let the server task bind first (sleeping yields to it).
        time.sleep(50)
        match net.connect(host: "127.0.0.1", port: PORT) {
            Ok(c) => assert(c.read_line() == Ok(Some("hello"))),
            Err(e) => panic("connect failed: ${e}"),
        }
        let _ = server
    }
}
"#;

#[test]
fn hung_tests_fail_with_t0004() {
    let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("test_timeout");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("hang.gls");
    std::fs::write(&file, SRC.replace("PORT", &port.to_string())).unwrap();
    let started = Instant::now();
    let out = Command::new(env!("CARGO_BIN_EXE_glass"))
        .args(["test", "--json", "--timeout-ms", "300", "--allow", "net=127.0.0.1"])
        .arg("--allow")
        .arg(format!("net=listen:{port}"))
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
    assert_eq!(status("reads from a peer task"), ("failed".into(), "T0004".into()), "{stdout}");
    assert_eq!(status("quick").0, "passed", "{stdout}");
    assert_eq!(out.status.code(), Some(1));
}
