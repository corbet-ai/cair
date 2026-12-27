use cair::probe::{ProbeStatus, probe};
use cair::runtime::{RuntimeDecl, Zone};
use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

fn decl(endpoint: &str) -> RuntimeDecl {
    RuntimeDecl {
        id: "local-llama-cpp".to_string(),
        title: "Local llama.cpp".to_string(),
        backend: "llama.cpp".to_string(),
        zone: Zone::Private,
        endpoint: endpoint.to_string(),
        models_path: "/v1/models".to_string(),
        health_path: "/health".to_string(),
        timeout_secs: 2,
        tools: false,
        output: "text".to_string(),
        note: String::new(),
        weights_id: None,
    }
}

#[derive(Clone)]
struct ResponseSpec {
    status: u16,
    body: String,
    location: Option<String>,
}

impl ResponseSpec {
    fn new(status: u16, body: impl Into<String>) -> Self {
        Self {
            status,
            body: body.into(),
            location: None,
        }
    }

    fn redirect(status: u16, location: impl Into<String>) -> Self {
        Self {
            status,
            body: String::new(),
            location: Some(location.into()),
        }
    }
}

fn http_response(spec: &ResponseSpec) -> Vec<u8> {
    let reason = match spec.status {
        200 => "OK",
        302 => "Found",
        404 => "Not Found",
        503 => "Service Unavailable",
        _ => "Status",
    };
    let body = spec.body.as_bytes();
    let location = spec
        .location
        .as_ref()
        .map(|v| format!("Location: {v}\r\n"))
        .unwrap_or_default();
    let header = format!(
        "HTTP/1.1 {} {}\r\nContent-Type: application/json\r\n{}Content-Length: {}\r\nConnection: close\r\n\r\n",
        spec.status,
        reason,
        location,
        body.len()
    );
    let mut out = header.into_bytes();
    out.extend_from_slice(body);
    out
}

struct Stub {
    base: String,
    count: Arc<AtomicUsize>,
    shutdown: Arc<std::sync::atomic::AtomicBool>,
    server: Option<thread::JoinHandle<()>>,
}

impl Stub {
    fn base(&self) -> &str {
        &self.base
    }

    fn count(&self) -> usize {
        self.count.load(Ordering::SeqCst)
    }
}

impl Drop for Stub {
    fn drop(&mut self) {
        self.shutdown.store(true, Ordering::SeqCst);
        // Unblock the accept loop with a self-connect.
        if let Ok(mut s) =
            std::net::TcpStream::connect(self.base.strip_prefix("http://").unwrap_or(&self.base))
        {
            let _ = s.write_all(b"GET / HTTP/1.1\r\nHost: x\r\n\r\n");
        }
        if let Some(h) = self.server.take() {
            let _ = h.join();
        }
    }
}

/// Serves `responses` in order to incoming connections, one response per
/// connection. The stub stops when dropped.
fn spawn_stub(responses: Vec<ResponseSpec>) -> Stub {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind stub");
    listener
        .set_nonblocking(true)
        .expect("nonblocking listener");
    let addr = listener.local_addr().expect("local addr");
    let count = Arc::new(AtomicUsize::new(0));
    let count_clone = Arc::clone(&count);
    let responses = Arc::new(Mutex::new(responses));
    let shutdown = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let shutdown_clone = Arc::clone(&shutdown);

    let server = thread::spawn(move || {
        let mut handlers: Vec<thread::JoinHandle<()>> = Vec::new();
        loop {
            if shutdown_clone.load(Ordering::SeqCst) {
                break;
            }
            match listener.accept() {
                Ok((mut stream, _)) => {
                    if shutdown_clone.load(Ordering::SeqCst) {
                        break;
                    }
                    count_clone.fetch_add(1, Ordering::SeqCst);
                    let responses = Arc::clone(&responses);
                    let h = thread::spawn(move || {
                        let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
                        let mut buf = [0u8; 8192];
                        let mut read_total = 0usize;
                        loop {
                            match stream.read(&mut buf[read_total..]) {
                                Ok(0) => break,
                                Ok(n) => {
                                    read_total += n;
                                    if read_total >= 4
                                        && buf[..read_total].windows(4).any(|w| w == b"\r\n\r\n")
                                    {
                                        break;
                                    }
                                    if read_total >= buf.len() {
                                        break;
                                    }
                                }
                                Err(_) => break,
                            }
                        }
                        let spec = {
                            let mut guard = responses.lock().expect("lock responses");
                            if guard.is_empty() {
                                ResponseSpec::new(500, "{\"error\":\"no more responses\"}")
                            } else {
                                guard.remove(0)
                            }
                        };
                        let resp = http_response(&spec);
                        let _ = stream.write_all(&resp);
                        let _ = stream.flush();
                    });
                    handlers.push(h);
                }
                Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    thread::sleep(Duration::from_millis(10));
                }
                Err(_) => break,
            }
        }
        for h in handlers {
            let _ = h.join();
        }
    });

    Stub {
        base: format!("http://127.0.0.1:{}", addr.port()),
        count,
        shutdown,
        server: Some(server),
    }
}

#[test]
fn health_ok_models_sorted_deduped() {
    let stub = spawn_stub(vec![
        ResponseSpec::new(200, "{\"status\":\"ok\"}"),
        ResponseSpec::new(
            200,
            "{\"data\":[{\"id\":\"m2\",\"x\":1},{\"id\":\"m1\"},{\"id\":\"m1\"}]}",
        ),
    ]);
    let status = probe(&decl(stub.base()), Duration::from_secs(2));
    assert_eq!(
        status,
        ProbeStatus::Ok {
            models: vec!["m1".to_string(), "m2".to_string()]
        }
    );
    std::thread::sleep(Duration::from_millis(50));
    assert_eq!(stub.count(), 2);
}

#[test]
fn health_ok_but_models_not_openai_shape_is_unreachable() {
    let stub = spawn_stub(vec![
        ResponseSpec::new(200, "{\"status\":\"ok\"}"),
        ResponseSpec::new(200, "{\"nope\":true}"),
    ]);
    let status = probe(&decl(stub.base()), Duration::from_secs(2));
    assert_eq!(status, ProbeStatus::Unreachable);
    std::thread::sleep(Duration::from_millis(50));
    assert_eq!(stub.count(), 2);
}

#[test]
fn health_503_is_http_error() {
    let stub = spawn_stub(vec![ResponseSpec::new(503, "{\"status\":\"down\"}")]);
    let status = probe(&decl(stub.base()), Duration::from_secs(2));
    assert_eq!(status, ProbeStatus::HttpError { status: 503 });
    std::thread::sleep(Duration::from_millis(50));
    assert_eq!(stub.count(), 1);
}

#[test]
fn models_500_after_healthy_health_is_http_error() {
    let stub = spawn_stub(vec![
        ResponseSpec::new(200, "{\"status\":\"ok\"}"),
        ResponseSpec::new(500, "{\"error\":\"boom\"}"),
    ]);
    let status = probe(&decl(stub.base()), Duration::from_secs(2));
    assert_eq!(status, ProbeStatus::HttpError { status: 500 });
    std::thread::sleep(Duration::from_millis(50));
    assert_eq!(stub.count(), 2);
}

#[test]
fn redirect_to_different_host_is_rejected() {
    let stub = spawn_stub(vec![ResponseSpec::redirect(
        302,
        "http://127.0.0.1:9/other",
    )]);
    let status = probe(&decl(stub.base()), Duration::from_secs(2));
    assert_eq!(status, ProbeStatus::Unreachable);
    std::thread::sleep(Duration::from_millis(50));
    assert_eq!(stub.count(), 1, "cross-host redirect must not be followed");
}

#[test]
fn same_host_relative_redirect_is_followed_once() {
    // Health responds with a same-host relative redirect; the next response
    // is the real health 200, then models 200.
    let stub = spawn_stub(vec![
        ResponseSpec::redirect(302, "/healthz"),
        ResponseSpec::new(200, "{\"status\":\"ok\"}"),
        ResponseSpec::new(200, "{\"data\":[{\"id\":\"m1\"}]}"),
    ]);
    let status = probe(&decl(stub.base()), Duration::from_secs(2));
    assert_eq!(
        status,
        ProbeStatus::Ok {
            models: vec!["m1".to_string()]
        }
    );
    std::thread::sleep(Duration::from_millis(50));
    assert_eq!(stub.count(), 3);
}

#[test]
fn connection_refused_is_unreachable() {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    let port = listener.local_addr().expect("addr").port();
    drop(listener);
    let endpoint = format!("http://127.0.0.1:{port}");
    let status = probe(&decl(&endpoint), Duration::from_secs(1));
    assert_eq!(status, ProbeStatus::Unreachable);
}

#[test]
fn placeholder_endpoint_makes_no_connection() {
    let stub = spawn_stub(vec![ResponseSpec::new(200, "{\"data\":[]}")]);
    // Use a declaration whose endpoint is the placeholder; the stub base is
    // irrelevant but proves we can count connections against a live listener.
    let mut d = decl("to be declared");
    d.id = "placeholder".to_string();
    let status = probe(&d, Duration::from_secs(1));
    assert_eq!(status, ProbeStatus::Undeclared);
    // Give the would-be client time to connect if it (wrongly) tried.
    std::thread::sleep(Duration::from_millis(100));
    assert_eq!(
        stub.count(),
        0,
        "placeholder must not make any network connection"
    );
}

#[test]
fn socket_endpoint_makes_no_tcp_connection() {
    let dir = tempfile::tempdir().expect("tempdir");
    let sock_path = dir.path().join("cair.sock");
    let listener = std::os::unix::net::UnixListener::bind(&sock_path).expect("bind socket");
    let handle = thread::spawn(move || {
        for body in ["{}", r#"{"data":[{"id":"m1"}]}"#] {
            let (mut stream, _) = listener.accept().expect("accept");
            let mut buf = [0u8; 4096];
            let _ = stream.read(&mut buf);
            let resp = http_response(&ResponseSpec::new(200, body));
            let _ = stream.write_all(&resp);
            let _ = stream.flush();
        }
    });
    let toml = format!(
        "[[runtime]]\nid = \"sock\"\ntitle = \"Sock\"\nbackend = \"llama.cpp\"\nzone = \"private\"\nendpoint = \"{}\"\n",
        sock_path.display()
    );
    std::fs::write(dir.path().join("sock.toml"), toml).expect("write runtime");

    let stub = spawn_stub(vec![ResponseSpec::new(200, "{\"data\":[]}")]);
    let out = std::process::Command::new(env!("CARGO_BIN_EXE_cair"))
        .args(["probe", "--json", "--dir"])
        .arg(dir.path())
        .env("HTTP_PROXY", stub.base())
        .env("ALL_PROXY", stub.base())
        .output()
        .expect("run cair probe");
    let _ = handle.join();
    assert!(
        out.status.success(),
        "stdout={} stderr={}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let value: serde_json::Value = serde_json::from_slice(&out.stdout).expect("json");
    assert_eq!(value[0]["status"]["models"], serde_json::json!(["m1"]));
    assert_eq!(
        stub.count(),
        0,
        "socket endpoint must not make any TCP connection"
    );

    let d = decl("/nonexistent/cair.sock");
    assert_eq!(probe(&d, Duration::from_secs(1)), ProbeStatus::Unreachable);
}

#[test]
fn binary_probe_json_reports_sorted_models_and_exits_zero() {
    let stub = spawn_stub(vec![
        ResponseSpec::new(200, "{\"status\":\"ok\"}"),
        ResponseSpec::new(
            200,
            "{\"data\":[{\"id\":\"m2\"},{\"id\":\"m1\"},{\"id\":\"m1\"}]}",
        ),
    ]);

    let dir = tempfile::tempdir().expect("tempdir");
    let toml = format!(
        "[[runtime]]\nid = \"stub\"\ntitle = \"Stub\"\nbackend = \"llama.cpp\"\nzone = \"private\"\nendpoint = \"{}\"\n",
        stub.base()
    );
    std::fs::write(dir.path().join("stub.toml"), toml).expect("write stub toml");

    let out = std::process::Command::new(env!("CARGO_BIN_EXE_cair"))
        .arg("probe")
        .arg("--dir")
        .arg(dir.path())
        .arg("--json")
        .output()
        .expect("run cair probe");
    assert!(
        out.status.success(),
        "stdout={} stderr={}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let text = String::from_utf8_lossy(&out.stdout);
    let value: serde_json::Value = serde_json::from_str(&text).expect("json output");
    let arr = value.as_array().expect("array");
    assert_eq!(arr.len(), 1);
    assert_eq!(arr[0]["id"], "stub");
    assert_eq!(arr[0]["status"]["kind"], "ok");
    let models = arr[0]["status"]["models"].as_array().expect("models");
    let ids: Vec<&str> = models.iter().map(|v| v.as_str().unwrap()).collect();
    assert_eq!(ids, vec!["m1", "m2"]);
}

#[test]
fn binary_probe_placeholder_is_nonzero_and_reports_undeclared() {
    // Use the repo's shipped example placeholder fixture, but select only the
    // placeholder runtime so the test never contacts the declared loopback
    // endpoint in examples/local-declared.toml.
    let manifest_dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let examples = manifest_dir.join("examples");
    let out = std::process::Command::new(env!("CARGO_BIN_EXE_cair"))
        .arg("probe")
        .arg("--dir")
        .arg(&examples)
        .arg("--runtime")
        .arg("local-llama-cpp")
        .arg("--json")
        .output()
        .expect("run cair probe");
    assert!(
        !out.status.success(),
        "placeholder probe must exit non-zero: {out:?}"
    );
    let text = String::from_utf8_lossy(&out.stdout);
    let value: serde_json::Value = serde_json::from_str(&text).expect("json output");
    let arr = value.as_array().expect("array");
    assert_eq!(
        arr.len(),
        1,
        "only the selected runtime must be probed: {text}"
    );
    assert_eq!(arr[0]["id"], "local-llama-cpp");
    assert_eq!(arr[0]["status"]["kind"], "undeclared");
}

#[test]
fn binary_probe_unknown_runtime_id_fails_without_probe() {
    let dir = tempfile::tempdir().expect("tempdir");
    let toml = "[[runtime]]\nid = \"known\"\ntitle = \"Known\"\nbackend = \"llama.cpp\"\nzone = \"private\"\nendpoint = \"http://127.0.0.1:9\"\n";
    std::fs::write(dir.path().join("one.toml"), toml).expect("write toml");
    let out = std::process::Command::new(env!("CARGO_BIN_EXE_cair"))
        .arg("probe")
        .arg("--dir")
        .arg(dir.path())
        .arg("--runtime")
        .arg("nope")
        .output()
        .expect("run cair probe");
    assert!(!out.status.success());
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("unknown runtime id"), "{stderr}");
}

#[test]
fn an_endpoint_with_userinfo_is_refused_and_never_sent() {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    listener.set_nonblocking(true).expect("nonblocking");
    let addr = listener.local_addr().expect("address");

    for endpoint in [
        format!("http://someuser:not-a-real-value@{addr}"),
        format!("https://not-a-real-value@{addr}"),
        format!("http://someuser:not-a-real value@{addr}"),
        "http://someuser:not-a-real-value@".to_string(),
    ] {
        let dir = tempfile::TempDir::new().expect("tempdir");
        let text = format!(
            "[[runtime]]\nid = \"u\"\ntitle = \"U\"\nbackend = \"b\"\nzone = \"private\"\nendpoint = \"{endpoint}\"\n"
        );
        std::fs::write(dir.path().join("u.toml"), text).expect("write runtime");
        let err = cair::runtime::load_catalog(dir.path()).expect_err("userinfo must not load");
        let shown = format!("{err:#}");
        assert!(shown.contains("userinfo"), "{shown}");
        assert!(!shown.contains("not-a-real"), "{shown}");

        // A declaration built in code is not probed either.
        assert_eq!(
            probe(&decl(&endpoint), Duration::from_secs(1)),
            ProbeStatus::Unreachable
        );
    }
    let reached = listener.accept();
    assert!(
        matches!(&reached, Err(err) if err.kind() == std::io::ErrorKind::WouldBlock),
        "{reached:?}"
    );
}

#[test]
fn no_refusal_quotes_what_stands_before_an_at_sign() {
    for endpoint in [
        "HTTP://someuser:not-a-real-value@host.invalid",
        "ftp://someuser:not-a-real-value@host.invalid",
        "someuser:not-a-real-value@host.invalid",
        "HTTP://someuser:not-a-real value@host.invalid",
    ] {
        let dir = tempfile::TempDir::new().expect("tempdir");
        let text = format!(
            "[[runtime]]\nid = \"u\"\ntitle = \"U\"\nbackend = \"b\"\nzone = \"private\"\nendpoint = \"{endpoint}\"\n"
        );
        std::fs::write(dir.path().join("u.toml"), text).expect("write runtime");
        let err = cair::runtime::load_catalog(dir.path()).expect_err("must not load");
        let shown = format!("{err:#}");
        assert!(!shown.contains("not-a-real"), "{shown}");
        assert!(shown.contains("not shown"), "{shown}");
    }
}

#[test]
fn requested_timeout_can_exceed_decl_timeout_secs() {
    let stub = spawn_stub(vec![
        ResponseSpec::new(200, "{}"),
        ResponseSpec::new(200, r#"{"data":[{"id":"m1"}]}"#),
    ]);
    let mut d = decl(stub.base());
    d.timeout_secs = 0;
    assert_eq!(
        probe(&d, Duration::from_secs(2)),
        ProbeStatus::Ok {
            models: vec!["m1".to_string()]
        }
    );

    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    let addr = listener.local_addr().expect("addr");
    let handle = thread::spawn(move || {
        for (i, body) in ["{}", r#"{"data":[{"id":"m1"}]}"#].into_iter().enumerate() {
            let Ok((mut stream, _)) = listener.accept() else {
                break;
            };
            let mut buf = [0u8; 4096];
            let _ = stream.read(&mut buf);
            if i == 0 {
                thread::sleep(Duration::from_millis(1150));
            }
            let resp = http_response(&ResponseSpec::new(200, body));
            let _ = stream.write_all(&resp);
            let _ = stream.flush();
        }
    });
    let mut d = decl(&format!("http://127.0.0.1:{}", addr.port()));
    d.timeout_secs = 1;
    let status = probe(&d, Duration::from_secs(5));
    let _ = handle.join();
    assert_eq!(
        status,
        ProbeStatus::Ok {
            models: vec!["m1".to_string()]
        }
    );
}

#[test]
fn scheme_relative_and_nul_socket_endpoints_never_load_or_leak_secrets() {
    for endpoint in [
        "//someuser:not-a-real-secret@host.invalid",
        "//someuser:not-a-real-secret@host.invalid\u{0000}",
        "/tmp/someuser:not-a-real-secret@cair.sock\u{0000}",
    ] {
        let dir = tempfile::TempDir::new().expect("tempdir");
        let escaped = endpoint.replace('\0', r"\u0000");
        let text = format!(
            "[[runtime]]\nid = \"u\"\ntitle = \"U\"\nbackend = \"b\"\nzone = \"private\"\nendpoint = \"{escaped}\"\n"
        );
        std::fs::write(dir.path().join("u.toml"), text).expect("write runtime");
        let err = cair::runtime::load_catalog(dir.path()).expect_err("must not load");
        let shown = format!("{err:#}");
        assert!(!shown.contains("not-a-real-secret"), "{shown}");
        assert!(shown.contains("not shown"), "{shown}");

        assert_eq!(
            probe(&decl(endpoint), Duration::from_secs(1)),
            ProbeStatus::Unreachable
        );
    }
}
