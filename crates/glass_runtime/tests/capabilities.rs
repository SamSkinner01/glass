//! Phase 5 acceptance (PROMPT.md §9.2): each effect is denied without a grant and allowed
//! with exactly the granted scope (host, port, path, read/write, name, program), through the
//! real operations and the public API only.

use glass_runtime::caps::Capabilities;
use glass_runtime::runtime::{Runtime, TempRoot};
use glass_runtime::{env, fs, http, net, RtResult};
use std::fmt::Debug;

fn denied<T: Debug>(r: RtResult<T>) -> String {
    let p = r.expect_err("expected a capability denial");
    assert_eq!(p.code, "R0009", "{}", p.message);
    assert!(p.message.contains("rerun with --allow "), "{}", p.message);
    p.message
}

fn caps_in(base: &std::path::Path, flags: &[&str]) -> Capabilities {
    let mut c = Capabilities::with_base(base.to_path_buf());
    for f in flags {
        c.allow(f).unwrap();
    }
    c
}

#[test]
fn fs_is_scoped_to_path_and_access() {
    let t = TempRoot::new("accept-fs").unwrap();
    let root = t.path();
    std::fs::create_dir_all(root.join("in/sub")).unwrap();
    std::fs::create_dir_all(root.join("out")).unwrap();
    std::fs::create_dir_all(root.join("private")).unwrap();
    std::fs::write(root.join("in/sub/a.txt"), "data").unwrap();
    std::fs::write(root.join("private/key"), "secret").unwrap();

    // No grant: nothing, not even `exists`.
    let none = caps_in(root, &[]);
    denied(fs::read_text(&none, "in/sub/a.txt"));
    denied(fs::exists(&none, "in"));
    denied(fs::write_text(&none, "out/x", "x"));

    let c = caps_in(root, &["fs=in:read", "fs=out:write"]);
    // Read grant: reads inside, below, and nothing else.
    assert_eq!(fs::read_text(&c, "in/sub/a.txt").unwrap().unwrap(), "data");
    assert_eq!(fs::walk(&c, "in").unwrap().unwrap(), ["in/sub/a.txt"]);
    let m = denied(fs::write_text(&c, "in/sub/a.txt", "overwrite"));
    assert!(m.ends_with(":write"), "{m}");
    denied(fs::remove(&c, "in/sub/a.txt"));
    denied(fs::read_text(&c, "private/key"));
    denied(fs::read_text(&c, "in/../private/key"));
    // Write grant: write and read inside.
    fs::write_text(&c, "out/report.txt", "ok").unwrap().unwrap();
    assert_eq!(fs::read_text(&c, "out/report.txt").unwrap().unwrap(), "ok");
    // Copy needs read on the source and write on the destination.
    fs::copy(&c, "in/sub/a.txt", "out/copy.txt").unwrap().unwrap();
    denied(fs::copy(&c, "out/report.txt", "in/sub/b.txt"));
    assert_eq!(std::fs::read_to_string(root.join("private/key")).unwrap(), "secret");

    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(root.join("private"), root.join("out/link")).unwrap();
        denied(fs::read_text(&c, "out/link/key"));
        denied(fs::write_text(&c, "out/link/key", "pwned"));
        assert_eq!(std::fs::read_to_string(root.join("private/key")).unwrap(), "secret");
    }
}

/// A local line-echo server on an OS-chosen port.
fn echo_server() -> u16 {
    let l = net::Listener::bind(&Capabilities::from_flags(&["net=listen:0"]).unwrap(), 0, "127.0.0.1").unwrap().unwrap();
    let port = l.port();
    std::thread::spawn(move || {
        while let Ok(c) = l.accept() {
            std::thread::spawn(move || {
                while let Ok(Some(line)) = c.read_line() {
                    let _ = c.write_text(&format!("{line}\n"));
                }
            });
        }
    });
    port
}

#[test]
fn net_connect_is_scoped_to_host_and_port() {
    let port = echo_server() as i64;
    denied(net::connect(&Capabilities::none(), "127.0.0.1", port, 1000));

    let exact = Capabilities::from_flags(&[&format!("net=127.0.0.1:{port}")]).unwrap();
    let conn = net::connect(&exact, "127.0.0.1", port, 1000).unwrap().unwrap();
    conn.write_text("ping\n").unwrap();
    assert_eq!(conn.read_line().unwrap().as_deref(), Some("ping"));
    let m = denied(net::connect(&exact, "127.0.0.1", port + 1, 1000));
    assert!(m.contains(&format!("--allow net=127.0.0.1:{}", port + 1)), "{m}");
    denied(net::connect(&exact, "localhost", port, 1000));

    let host = Capabilities::from_flags(&["net=127.0.0.1"]).unwrap();
    assert!(net::connect(&host, "127.0.0.1", port, 1000).unwrap().is_ok());
    denied(net::connect(&host, "127.0.0.2", port, 1000));
    // A connect grant doesn't allow listening.
    denied(net::Listener::bind(&host, 0, "127.0.0.1"));
}

#[test]
fn net_listen_is_scoped_to_port() {
    denied(net::Listener::bind(&Capabilities::none(), 0, "127.0.0.1"));
    // Find a free port and bind it under a grant for exactly that port. Another
    // test can take the port between the probe's drop and the bind, so retry.
    let (c, l, port) = (0..20)
        .find_map(|_| {
            let probe = net::Listener::bind(&Capabilities::from_flags(&["net=listen:0"]).unwrap(), 0, "127.0.0.1").unwrap().unwrap();
            let port = probe.port() as i64;
            drop(probe);
            let c = Capabilities::from_flags(&[&format!("net=listen:{port}")]).unwrap();
            let l = net::Listener::bind(&c, port, "127.0.0.1").unwrap().ok()?;
            Some((c, l, port))
        })
        .expect("no free port after 20 tries");
    assert_eq!(l.port() as i64, port);
    denied(net::Listener::bind(&c, port + 1, "127.0.0.1"));
    denied(http::Server::bind(&c, port + 1, "0.0.0.0"));
    // A listen grant doesn't allow connecting out.
    denied(net::connect(&c, "127.0.0.1", port, 1000));
}

#[test]
fn http_is_scoped_to_host_including_redirects() {
    let server = http::Server::bind(&Capabilities::from_flags(&["net=listen:0"]).unwrap(), 0, "127.0.0.1").unwrap().unwrap();
    let port = server.port();
    server.serving.begin("Server").unwrap();
    let stop = server.serving.stopper();
    let t = std::thread::spawn(move || {
        server.run(|req: http::Request| {
            Ok(if req.path == "/out" {
                http::Response {
                    status: 302,
                    headers: vec![("location".into(), "http://elsewhere.example/".into())],
                    body: String::new(),
                }
            } else {
                http::Response::new(200, format!("hi {}", req.path))
            })
        })
    });
    let url = format!("http://127.0.0.1:{port}/x");
    denied(http::get(&Capabilities::none(), &url, &[], 5000));
    denied(http::get(&Capabilities::from_flags(&["net=example.com"]).unwrap(), &url, &[], 5000));
    let c = Capabilities::from_flags(&[&format!("net=127.0.0.1:{port}")]).unwrap();
    assert_eq!(http::get(&c, &url, &[], 5000).unwrap().unwrap().body, "hi /x");
    let m = denied(http::get(&c, &format!("http://127.0.0.1:{port}/out"), &[], 5000));
    assert!(m.contains("--allow net=elsewhere.example"), "{m}");
    stop.stop();
    t.join().unwrap().unwrap();
}

#[test]
fn env_is_scoped_to_name() {
    denied(env::get(&Capabilities::none(), "PATH"));
    let c = Capabilities::from_flags(&["env=PATH"]).unwrap();
    assert!(env::get(&c, "PATH").unwrap().is_some());
    denied(env::get(&c, "HOME"));
    assert!(env::get(&Capabilities::from_flags(&["env"]).unwrap(), "HOME").is_ok());
}

#[cfg(unix)]
#[test]
fn proc_is_scoped_to_program() {
    use glass_runtime::proc;
    denied(proc::run(&Capabilities::none(), "echo", &["x".into()]));
    let c = Capabilities::from_flags(&["proc=echo"]).unwrap();
    assert_eq!(proc::run(&c, "echo", &["hi".into()]).unwrap().unwrap().stdout, "hi\n");
    denied(proc::run(&c, "sh", &["-c".into(), "echo hi".into()]));
    denied(proc::run(&c, "/bin/echo", &[]));
    // Unbounded: a proc grant alongside network access is reported.
    let both = Capabilities::from_flags(&["proc=curl", "net=api.example.com"]).unwrap();
    assert_eq!(both.unbounded(), ["proc=curl"]);
}

#[test]
fn default_effects_need_no_grant() {
    let rt = Runtime::for_run::<&str>(&[]).unwrap();
    let start = rt.clock.now();
    rt.clock.sleep(1);
    assert!(rt.clock.elapsed_ms(start) >= 1);
    assert!(rt.random_int(1, 6).unwrap() <= 6);
    for flag in ["io", "clock", "random", "state"] {
        assert!(Capabilities::from_flags(&[flag]).is_ok());
    }
}

#[test]
fn test_environment_is_deterministic_and_closed() {
    let rt = Runtime::for_test(&["env=PATH"], 99).unwrap();
    let again = Runtime::for_test::<&str>(&[], 99).unwrap();
    // Deterministic clock and random.
    assert_eq!(rt.clock.unix_ms(), again.clock.unix_ms());
    let a: Vec<i64> = (0..5).map(|_| rt.random_int(0, 1000).unwrap()).collect();
    let b: Vec<i64> = (0..5).map(|_| again.random_int(0, 1000).unwrap()).collect();
    assert_eq!(a, b);
    // fs is rooted in a fresh directory: relative paths land there, outside is denied.
    fs::write_text(&rt.caps, "out.txt", "x").unwrap().unwrap();
    assert!(rt.test_root().unwrap().join("out.txt").exists());
    assert!(!fs::exists(&again.caps, "out.txt").unwrap());
    let m = denied(fs::read_text(&rt.caps, "/etc/hostname"));
    assert!(m.contains("temporary directory"), "{m}");
    // net, proc and ungranted env stay closed.
    denied(net::connect(&rt.caps, "127.0.0.1", 80, 100));
    denied(env::get(&again.caps, "PATH"));
    assert!(env::get(&rt.caps, "PATH").is_ok());
}
