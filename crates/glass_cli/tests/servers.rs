//! Servers bind first, then serve (ADR-252): a test can be its own server's client on a port
//! the OS picks, with no sleeping or polling, on the VM and natively. Leaving the scope stops
//! the server, and the same socket can serve again.

use serde_json::Value;
use std::path::Path;
use std::process::Command;

const SRC: &str = r#"use std.http
use std.net

fn home(server: http.Server, n: Int) -> Result[String, http.HttpError] uses net {
    scope {
        let _ = spawn server.serve(fn(req) => http.Response { status: 200, body: "round ${n} ${req.path}" })
        let resp = http.get("http://127.0.0.1:${server.port()}/home")?
        return Ok(resp.body)
    }
}

fn greet(listener: net.Listener, n: Int) -> Result[Option[String], net.NetError] uses net {
    scope {
        let _ = spawn listener.serve(fn(conn) => {
            let _ = conn.write_text("round ${n}\n")
            conn.close()
        })
        let conn = net.connect("127.0.0.1", listener.port())?
        return conn.read_line()
    }
}

test "an http server on a port the OS picks" {
    let server = http.listen(0).expect("bound")
    assert(server.port() > 0)
    assert(home(server, 1) == Ok("round 1 /home"))
}

test "a tcp listener on a port the OS picks" {
    let listener = net.listen(0).expect("bound")
    assert(greet(listener, 1) == Ok(Some("round 1")))
}

test "a server serves again after its scope ends" {
    let server = http.listen(0).expect("bound")
    for n in 0..5 {
        assert(home(server, n) == Ok("round ${n} /home"))
    }
    let listener = net.listen(0).expect("bound")
    for n in 0..5 {
        assert(greet(listener, n) == Ok(Some("round ${n}")))
    }
}

test "servers on fresh sockets, one after another" {
    for n in 0..3 {
        let server = http.listen(0).expect("bound")
        assert(home(server, n) == Ok("round ${n} /home"))
    }
}

test "an explicit host" {
    let server = http.listen(0, host: "127.0.0.1").expect("bound")
    assert(home(server, 7) == Ok("round 7 /home"))
}

test "two serves of one socket at once" {
    let server = http.listen(0).expect("bound")
    scope {
        let _ = spawn server.serve(fn(_) => http.Response { status: 200 })
        let _ = spawn server.serve(fn(_) => http.Response { status: 500 })
    }
}
"#;

fn run(native: bool) -> (String, Vec<Value>) {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(if native { "servers_native" } else { "servers_vm" });
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("servers.gls");
    std::fs::write(&file, SRC).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_glass"))
        .args(["test", "--json", "--timeout-ms", "20000", "--allow", "net=listen:0", "--allow", "net=127.0.0.1"])
        .args(native.then_some("--native"))
        .arg(&file)
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
    let records = stdout.lines().filter_map(|l| serde_json::from_str(l).ok()).collect();
    (stdout, records)
}

#[test]
fn tests_are_their_own_servers_clients() {
    for native in [false, true] {
        let (stdout, records) = run(native);
        let status = |name: &str| -> (String, String) {
            let r = records.iter().find(|r| r["test"] == name).unwrap_or_else(|| panic!("no record for {name}:\n{stdout}"));
            let code = r["failure"]["code"].as_str().unwrap_or("").to_string();
            let notes = r["failure"]["notes"].to_string();
            (r["status"].as_str().unwrap_or("").to_string(), format!("{code} {notes}"))
        };
        for name in [
            "an http server on a port the OS picks",
            "a tcp listener on a port the OS picks",
            "a server serves again after its scope ends",
            "servers on fresh sockets, one after another",
            "an explicit host",
        ] {
            assert_eq!(status(name).0, "passed", "native: {native}, {name}:\n{stdout}");
        }
        let (st, detail) = status("two serves of one socket at once");
        assert_eq!(st, "failed", "native: {native}:\n{stdout}");
        assert!(detail.contains("R0013") && detail.contains("already serving"), "native: {native}: {detail}\n{stdout}");
    }
}
