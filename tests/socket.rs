//! Probing a runtime that listens on a unix socket.

use std::io::{Read, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::Path;
use std::process::Command;
use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::{Duration, Instant};

use cair::probe::{ProbeStatus, probe};
use cair::runtime::{RuntimeDecl, load_catalog};
use socket2::{Domain, SockAddr, Socket, Type};
use tempfile::TempDir;

fn write_runtime(dir: &Path, endpoint: &Path, more: &str) -> RuntimeDecl {
    let text = format!(
        "[[runtime]]\nid = \"sock\"\ntitle = \"Sock\"\nbackend = \"llama.cpp\"\nzone = \"private\"\nendpoint = \"{}\"\ntimeout_secs = 2\n{more}",
        endpoint.display()
    );
    std::fs::write(dir.join("sock.toml"), text).expect("write runtime");
    load_catalog(dir).expect("load").runtimes.remove(0)
}

fn reply(status: &str, headers: &str, body: &str) -> String {
    format!(
        "HTTP/1.1 {status}\r\n{headers}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
}

fn ok(body: &str) -> String {
    reply("200 OK", "", body)
}

/// Answers one connection per reply on `path` and reports each request head.
fn serve(path: &Path, replies: Vec<String>) -> Receiver<String> {
    let listener = UnixListener::bind(path).expect("bind socket");
    let (sent, heads) = mpsc::channel();
    thread::spawn(move || {
        for answer in replies {
            let (mut stream, _) = listener.accept().expect("accept");
            let mut head = Vec::new();
            let mut byte = [0u8];
            while !head.ends_with(b"\r\n\r\n") && stream.read(&mut byte).expect("read") == 1 {
                head.push(byte[0]);
            }
            sent.send(String::from_utf8(head).expect("utf-8 head"))
                .expect("report");
            stream.write_all(answer.as_bytes()).expect("write");
        }
    });
    heads
}

fn request_lines(heads: &Receiver<String>) -> Vec<String> {
    heads
        .try_iter()
        .map(|head| head.lines().next().unwrap_or_default().to_string())
        .collect()
}

fn models_ok(ids: &[&str]) -> ProbeStatus {
    ProbeStatus::Ok {
        models: ids.iter().map(|id| id.to_string()).collect(),
    }
}

#[test]
fn a_socket_runtime_is_probed_with_two_gets_and_no_credential() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("r.sock");
    let heads = serve(
        &path,
        vec![ok("{}"), ok(r#"{"data":[{"id":"m2"},{"id":"m1"}]}"#)],
    );
    let decl = write_runtime(dir.path(), &path, "");

    assert_eq!(
        probe(&decl, Duration::from_secs(2)),
        models_ok(&["m1", "m2"])
    );

    let heads: Vec<String> = heads.try_iter().collect();
    assert_eq!(heads.len(), 2);
    assert!(
        heads[0].starts_with("GET /health HTTP/1.1\r\n"),
        "{heads:?}"
    );
    assert!(
        heads[1].starts_with("GET /v1/models HTTP/1.1\r\n"),
        "{heads:?}"
    );
    for head in &heads {
        let head = head.to_ascii_lowercase();
        assert!(head.contains("accept: application/json"), "{head}");
        assert!(!head.contains("authorization"), "{head}");
        assert!(!head.contains("cookie"), "{head}");
    }
}

#[test]
fn declared_paths_are_requested_over_the_socket() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("r.sock");
    let heads = serve(&path, vec![ok("{}"), ok(r#"{"data":[]}"#)]);
    let decl = write_runtime(
        dir.path(),
        &path,
        "health_path = \"/ready\"\nmodels_path = \"/api/models\"\n",
    );

    assert_eq!(probe(&decl, Duration::from_secs(2)), models_ok(&[]));
    assert_eq!(
        request_lines(&heads),
        ["GET /ready HTTP/1.1", "GET /api/models HTTP/1.1"]
    );
}

#[test]
fn a_socket_runtime_reports_its_http_status() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("r.sock");
    let _heads = serve(&path, vec![reply("503 Service Unavailable", "", "{}")]);
    let decl = write_runtime(dir.path(), &path, "");

    assert_eq!(
        probe(&decl, Duration::from_secs(2)),
        ProbeStatus::HttpError { status: 503 }
    );
}

#[test]
fn a_redirect_stays_on_the_socket_or_is_refused() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("relative.sock");
    let heads = serve(
        &path,
        vec![
            reply("302 Found", "Location: /healthz\r\n", ""),
            ok("{}"),
            ok(r#"{"data":[{"id":"m1"}]}"#),
        ],
    );
    let decl = write_runtime(dir.path(), &path, "");
    assert_eq!(probe(&decl, Duration::from_secs(2)), models_ok(&["m1"]));
    assert_eq!(request_lines(&heads)[1], "GET /healthz HTTP/1.1");

    let path = dir.path().join("elsewhere.sock");
    let heads = serve(
        &path,
        vec![
            reply("302 Found", "Location: http://example.invalid/x\r\n", ""),
            ok("{}"),
        ],
    );
    let decl = write_runtime(dir.path(), &path, "");
    assert_eq!(
        probe(&decl, Duration::from_secs(2)),
        ProbeStatus::Unreachable
    );
    assert_eq!(request_lines(&heads).len(), 1);
}

#[test]
fn a_silent_socket_runtime_times_out() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("r.sock");
    // Listening, but never answering.
    let _listener = UnixListener::bind(&path).expect("bind socket");
    let decl = write_runtime(dir.path(), &path, "");

    let started = Instant::now();
    assert_eq!(
        probe(&decl, Duration::from_secs(1)),
        ProbeStatus::Unreachable
    );
    assert!(started.elapsed() < Duration::from_secs(10));
}

#[test]
fn a_socket_with_a_full_backlog_times_out() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("r.sock");
    let listener = Socket::new(Domain::UNIX, Type::STREAM, None).expect("socket");
    listener
        .bind(&SockAddr::unix(&path).expect("address"))
        .expect("bind");
    listener.listen(0).expect("listen");
    // Fills the queue: a further connect waits until someone accepts.
    let _queued = UnixStream::connect(&path).expect("first connect");
    let decl = write_runtime(dir.path(), &path, "");

    let started = Instant::now();
    assert_eq!(
        probe(&decl, Duration::from_secs(1)),
        ProbeStatus::Unreachable
    );
    assert!(started.elapsed() < Duration::from_secs(10));
}

#[test]
fn the_binary_probes_a_socket_and_no_proxy_applies_to_it() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("r.sock");
    let heads = serve(&path, vec![ok("{}"), ok(r#"{"data":[{"id":"m1"}]}"#)]);
    write_runtime(dir.path(), &path, "");

    let out = Command::new(env!("CARGO_BIN_EXE_cair"))
        .args(["probe", "--json", "--dir"])
        .arg(dir.path())
        .env("HTTP_PROXY", "http://127.0.0.1:9")
        .env("ALL_PROXY", "http://127.0.0.1:9")
        .output()
        .expect("run cair probe");

    assert!(out.status.success(), "{out:?}");
    let value: serde_json::Value = serde_json::from_slice(&out.stdout).expect("json");
    assert_eq!(value[0]["status"]["models"], serde_json::json!(["m1"]));
    // Origin-form request lines: nothing was addressed to a proxy.
    assert_eq!(
        request_lines(&heads),
        ["GET /health HTTP/1.1", "GET /v1/models HTTP/1.1"]
    );
}

#[test]
fn a_socket_probe_names_no_host_that_has_to_be_looked_up() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("r.sock");
    let heads = serve(&path, vec![ok("{}"), ok(r#"{"data":[]}"#)]);
    let decl = write_runtime(dir.path(), &path, "");

    assert_eq!(probe(&decl, Duration::from_secs(2)), models_ok(&[]));

    // ureq resolves the URL's host before it connects: only an address
    // literal keeps the probe off the hosts file and DNS.
    for head in heads.try_iter() {
        assert!(
            head.to_ascii_lowercase()
                .contains("\r\nhost: 127.0.0.1\r\n"),
            "{head}"
        );
    }
}

#[test]
fn a_socket_path_with_a_nul_is_refused_not_cut_short() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("good.sock");
    let _heads = serve(&path, vec![ok("{}"), ok(r#"{"data":[]}"#)]);

    let text = format!(
        "[[runtime]]\nid = \"sock\"\ntitle = \"Sock\"\nbackend = \"b\"\nzone = \"private\"\nendpoint = \"{}\\u0000/other\"\n",
        path.display()
    );
    std::fs::write(dir.path().join("sock.toml"), text).expect("write runtime");
    let err = load_catalog(dir.path()).expect_err("a NUL must not load");
    assert!(format!("{err:#}").contains("NUL"), "{err:#}");

    // A declaration built in code is not probed on the path before the NUL.
    let mut decl = write_runtime(dir.path(), &path, "");
    decl.endpoint.push_str("\0/other");
    assert_eq!(
        probe(&decl, Duration::from_secs(1)),
        ProbeStatus::Unreachable
    );
}
