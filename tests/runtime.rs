use cair::runtime::{RuntimeDecl, Zone, effective_models_url, load_catalog};
use std::io::Write;
use std::process::Command;

fn runtime_toml(id: &str, endpoint: &str) -> String {
    format!(
        "[[runtime]]\nid = \"{id}\"\ntitle = \"Runtime {id}\"\nbackend = \"llama.cpp\"\nzone = \"private\"\nendpoint = \"{endpoint}\"\n"
    )
}

fn write_file(dir: &std::path::Path, name: &str, content: &str) {
    let mut f = std::fs::File::create(dir.join(name)).expect("create fixture");
    f.write_all(content.as_bytes()).expect("write fixture");
}

fn declared_decl(endpoint: &str) -> RuntimeDecl {
    RuntimeDecl {
        id: "local-llama-cpp".to_string(),
        title: "Local llama.cpp".to_string(),
        backend: "llama.cpp".to_string(),
        zone: Zone::Private,
        endpoint: endpoint.to_string(),
        models_path: "/v1/models".to_string(),
        health_path: "/health".to_string(),
        timeout_secs: 600,
        tools: false,
        output: "text".to_string(),
        note: String::new(),
        weights_id: None,
    }
}

#[test]
fn loads_two_runtime_catalog_in_sorted_file_order() {
    let dir = tempfile::tempdir().expect("tempdir");
    write_file(
        dir.path(),
        "b-second.toml",
        &runtime_toml("second", "http://127.0.0.1:8081"),
    );
    write_file(
        dir.path(),
        "a-first.toml",
        &runtime_toml("first", "http://127.0.0.1:8080"),
    );
    let catalog = load_catalog(dir.path()).expect("load catalog");
    let ids: Vec<&str> = catalog.runtimes.iter().map(|d| d.id.as_str()).collect();
    assert_eq!(ids, ["first", "second"]);
    assert_eq!(catalog.runtimes[0].models_path, "/v1/models");
    assert_eq!(catalog.runtimes[0].health_path, "/health");
    assert_eq!(catalog.runtimes[0].timeout_secs, 600);
}

#[test]
fn rejects_unknown_field() {
    let dir = tempfile::tempdir().expect("tempdir");
    let mut content = runtime_toml("one", "http://127.0.0.1:8080");
    content.push_str("surprise = true\n");
    write_file(dir.path(), "one.toml", &content);
    assert!(load_catalog(dir.path()).is_err());
}

#[test]
fn rejects_duplicate_id() {
    let dir = tempfile::tempdir().expect("tempdir");
    write_file(
        dir.path(),
        "a.toml",
        &runtime_toml("dup", "http://127.0.0.1:8080"),
    );
    write_file(
        dir.path(),
        "b.toml",
        &runtime_toml("dup", "http://127.0.0.1:8081"),
    );
    let err = load_catalog(dir.path()).expect_err("duplicate id must fail");
    assert!(format!("{err:#}").contains("duplicate"));
}

#[test]
fn rejects_missing_endpoint() {
    let dir = tempfile::tempdir().expect("tempdir");
    write_file(
        dir.path(),
        "one.toml",
        "[[runtime]]\nid = \"one\"\ntitle = \"One\"\nbackend = \"llama.cpp\"\nzone = \"private\"\n",
    );
    assert!(load_catalog(dir.path()).is_err());
}

#[test]
fn placeholder_loads_as_undeclared_but_validate_rejects() {
    let dir = tempfile::tempdir().expect("tempdir");
    write_file(
        dir.path(),
        "one.toml",
        &runtime_toml("one", "to be declared"),
    );
    let catalog = load_catalog(dir.path()).expect("placeholder retained for listing");
    assert!(!cair::runtime::is_declared(&catalog.runtimes[0]));
    assert!(cair::runtime::validate(&catalog.runtimes[0]).is_err());
}

#[test]
fn rejects_zero_timeout() {
    let dir = tempfile::tempdir().expect("tempdir");
    let mut content = runtime_toml("one", "http://127.0.0.1:8080");
    content.push_str("timeout_secs = 0\n");
    write_file(dir.path(), "one.toml", &content);
    assert!(load_catalog(dir.path()).is_err());
}

#[test]
fn rejects_models_path_without_leading_slash() {
    let dir = tempfile::tempdir().expect("tempdir");
    let mut content = runtime_toml("one", "http://127.0.0.1:8080");
    content.push_str("models_path = \"v1/models\"\n");
    write_file(dir.path(), "one.toml", &content);
    assert!(load_catalog(dir.path()).is_err());
}

#[test]
fn effective_models_url_joining() {
    assert_eq!(
        effective_models_url(&declared_decl("http://127.0.0.1:8080")),
        "http://127.0.0.1:8080/v1/models"
    );
    assert_eq!(
        effective_models_url(&declared_decl("http://127.0.0.1:8080/")),
        "http://127.0.0.1:8080/v1/models"
    );
    assert_eq!(
        effective_models_url(&declared_decl("/run/cair.sock")),
        "/run/cair.sock"
    );
}

#[test]
fn binary_runtimes_json_reports_declared() {
    let dir = tempfile::tempdir().expect("tempdir");
    write_file(
        dir.path(),
        "one.toml",
        &runtime_toml("one", "http://127.0.0.1:8080"),
    );
    let out = Command::new(env!("CARGO_BIN_EXE_cair"))
        .arg("runtimes")
        .arg("--dir")
        .arg(dir.path())
        .arg("--json")
        .output()
        .expect("run cair runtimes");
    assert!(out.status.success(), "{out:?}");
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(text.contains("\"one\""), "{text}");
    assert!(text.contains("llama.cpp"), "{text}");
    assert!(text.contains("\"declared\": true"), "{text}");
}

#[test]
fn binary_check_placeholder_fails_without_flag_and_passes_with_it() {
    let dir = tempfile::tempdir().expect("tempdir");
    write_file(
        dir.path(),
        "one.toml",
        &runtime_toml("one", "to be declared"),
    );
    let without = Command::new(env!("CARGO_BIN_EXE_cair"))
        .arg("check")
        .arg("--dir")
        .arg(dir.path())
        .output()
        .expect("run cair check");
    assert!(!without.status.success());
    let without_out = String::from_utf8_lossy(&without.stdout);
    assert!(
        without_out.contains("undeclared: one"),
        "stdout must report undeclared id: stdout={without_out:?} stderr={:?}",
        String::from_utf8_lossy(&without.stderr)
    );
    let with = Command::new(env!("CARGO_BIN_EXE_cair"))
        .arg("check")
        .arg("--dir")
        .arg(dir.path())
        .arg("--allow-undeclared")
        .output()
        .expect("run cair check --allow-undeclared");
    assert!(with.status.success(), "{with:?}");
}

#[test]
fn binary_check_reports_all_undeclared_runtimes() {
    let dir = tempfile::tempdir().expect("tempdir");
    write_file(
        dir.path(),
        "a.toml",
        &runtime_toml("first", "to be declared"),
    );
    write_file(
        dir.path(),
        "b.toml",
        &runtime_toml("second", "to be declared"),
    );
    let out = Command::new(env!("CARGO_BIN_EXE_cair"))
        .arg("check")
        .arg("--dir")
        .arg(dir.path())
        .output()
        .expect("run cair check");
    assert!(!out.status.success(), "undeclared catalog must fail");
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("undeclared: first"), "stdout={stdout:?}");
    assert!(stdout.contains("undeclared: second"), "stdout={stdout:?}");
}

#[test]
fn binary_version_still_prints() {
    let out = Command::new(env!("CARGO_BIN_EXE_cair"))
        .arg("--version")
        .output()
        .expect("run cair --version");
    assert!(out.status.success());
    assert_eq!(
        String::from_utf8_lossy(&out.stdout).trim(),
        concat!("cair ", env!("CARGO_PKG_VERSION"))
    );
}

#[test]
fn rejects_non_kebab_id_and_tsv_control_chars() {
    for bad_id in [
        "Bad ID",
        "bad_id",
        "-bad",
        "bad-",
        "bad--id",
        "id\twith\nnewline",
    ] {
        let dir = tempfile::tempdir().expect("tempdir");
        let escaped = bad_id.replace('\t', r"\t").replace('\n', r"\n");
        write_file(
            dir.path(),
            "one.toml",
            &runtime_toml(&escaped, "http://127.0.0.1:8080"),
        );
        assert!(
            load_catalog(dir.path()).is_err(),
            "id {bad_id:?} must be rejected"
        );
    }

    for bad_backend in [r"llama\tcpp", r"llama\ncpp"] {
        let dir = tempfile::tempdir().expect("tempdir");
        write_file(
            dir.path(),
            "one.toml",
            &format!(
                "[[runtime]]\nid = \"one\"\ntitle = \"One\"\nbackend = \"{bad_backend}\"\nzone = \"private\"\nendpoint = \"http://127.0.0.1:8080\"\n"
            ),
        );
        assert!(
            load_catalog(dir.path()).is_err(),
            "backend {bad_backend:?} must be rejected"
        );
    }

    for bad_endpoint in [
        r"/tmp/a\tb.sock",
        r"/tmp/a\nb.sock",
        r"http://127.0.0.1:8080\n",
    ] {
        let dir = tempfile::tempdir().expect("tempdir");
        write_file(dir.path(), "one.toml", &runtime_toml("one", bad_endpoint));
        assert!(
            load_catalog(dir.path()).is_err(),
            "endpoint {bad_endpoint:?} must be rejected"
        );
    }
}
