//! A runtime may name the weight set it serves; the name is checked with
//! `caiw`'s own manifest rules.

use std::fs;
use std::path::Path;
use std::process::{Command, Output};

use cair::runtime::load_catalog;
use tempfile::TempDir;

fn write_runtime(dir: &Path, weights_id: &str) {
    let text = format!(
        "[[runtime]]\nid = \"r\"\ntitle = \"R\"\nbackend = \"llama.cpp\"\nzone = \"private\"\nendpoint = \"http://127.0.0.1:8080\"\nweights_id = \"{weights_id}\"\n"
    );
    fs::write(dir.join("r.toml"), text).expect("write runtime");
}

/// A store with one set, `tiny`. Its payload is not there: `cair` reads the
/// manifest only, and `caiw check` verifies the bytes.
fn write_set(store: &Path, dir_name: &str, id: &str) {
    let set = store.join(dir_name);
    fs::create_dir(&set).expect("set dir");
    let text = format!(
        "id = \"{id}\"\nmodel = \"example/tiny\"\nvendor = \"example\"\nformat = \"gguf\"\nlicense = \"apache-2.0\"\nprivate = false\nsource = \"https://example.invalid/tiny\"\n\n[[files]]\npath = \"tiny.gguf\"\nsha256 = \"{}\"\nbytes = 1\n",
        "0".repeat(64)
    );
    fs::write(set.join("weights.toml"), text).expect("write manifest");
}

fn check(dir: &Path, store: Option<&Path>) -> Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_cair"));
    command.args(["check", "--json", "--dir"]).arg(dir);
    if let Some(store) = store {
        command.arg("--store").arg(store);
    }
    command.output().expect("run cair")
}

#[test]
fn weights_id_is_loaded() {
    let dir = TempDir::new().unwrap();
    write_runtime(dir.path(), "tiny");
    let catalog = load_catalog(dir.path()).expect("load");
    assert_eq!(catalog.runtimes[0].weights_id.as_deref(), Some("tiny"));
}

#[test]
fn a_weights_id_that_is_no_set_id_does_not_load() {
    for bad in ["", "../tiny", "a/b", "Tiny", "."] {
        let dir = TempDir::new().unwrap();
        write_runtime(dir.path(), bad);
        let err = load_catalog(dir.path()).expect_err(bad);
        assert!(format!("{err:#}").contains("weights_id"), "{bad}: {err:#}");
    }
}

#[test]
fn check_with_a_store_accepts_a_declared_set() {
    let dir = TempDir::new().unwrap();
    let store = TempDir::new().unwrap();
    write_runtime(dir.path(), "tiny");
    write_set(store.path(), "tiny", "tiny");
    let out = check(dir.path(), Some(store.path()));
    assert!(out.status.success(), "{out:?}");
    assert!(out.stderr.is_empty(), "{out:?}");
}

#[test]
fn check_with_a_store_refuses_a_missing_or_invalid_set() {
    let dir = TempDir::new().unwrap();
    write_runtime(dir.path(), "tiny");

    let empty = TempDir::new().unwrap();
    let out = check(dir.path(), Some(empty.path()));
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    assert!(out.stdout.is_empty(), "{out:?}");

    let wrong = TempDir::new().unwrap();
    write_set(wrong.path(), "tiny", "other");
    let out = check(dir.path(), Some(wrong.path()));
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("weights_id `tiny`"), "{stderr}");
}

#[test]
fn check_without_a_store_says_what_it_did_not_check() {
    let dir = TempDir::new().unwrap();
    write_runtime(dir.path(), "tiny");
    let out = check(dir.path(), None);
    assert!(out.status.success(), "{out:?}");
    assert_eq!(
        String::from_utf8_lossy(&out.stderr).trim(),
        "weights not checked (no --store): r"
    );
}
