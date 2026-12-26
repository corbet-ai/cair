//! How the program `cdcs` refuses to start. It needs no model.

#![cfg(feature = "download")]

use std::process::{Command, Output, Stdio};

fn cdcs(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_cdcs"))
        .args(args)
        .stdin(Stdio::null())
        .output()
        .unwrap()
}

#[test]
fn it_says_why_it_cannot_start() {
    for (args, why) in [
        (&["--nonsense"][..], "unknown argument"),
        (&[][..], "--model is needed"),
        (&["--model", "none"][..], "no model \"none\""),
        (&["--threads", "many"][..], "--threads"),
        (&["--models"][..], "needs a value"),
        (
            &["--list", "--model", "none"][..],
            "--list takes no --model",
        ),
        (&["--list", "--fetch"][..], "--list takes no --fetch"),
        (&["--help", "--nonsense"][..], "unknown argument"),
    ] {
        let out = cdcs(args);
        assert_eq!(out.status.code(), Some(2), "{args:?}");
        assert!(out.stdout.is_empty(), "{args:?}");
        let said = String::from_utf8_lossy(&out.stderr);
        assert!(said.contains(why), "{args:?}: {said}");
    }
    assert!(cdcs(&["--list"]).status.success());
}

#[test]
fn help_and_version() {
    let out = cdcs(&["--help"]);
    assert!(out.status.success());
    assert!(String::from_utf8_lossy(&out.stdout).starts_with("usage: cdcs"));
    let out = cdcs(&["--version"]);
    assert!(out.status.success());
    let want = format!("cdcs {}\n", env!("CARGO_PKG_VERSION"));
    assert_eq!(String::from_utf8_lossy(&out.stdout), want);
}

#[cfg(feature = "gguf")]
#[test]
fn a_model_that_is_not_there_is_not_fetched_unasked() {
    let dir = std::env::temp_dir().join(format!("cdcs-cli-{}", std::process::id()));
    let out = cdcs(&[
        "--model",
        cdcs::gguf::T_DECISION_0_8B.id,
        "--models",
        dir.to_str().unwrap(),
    ]);
    assert_eq!(out.status.code(), Some(2));
    let said = String::from_utf8_lossy(&out.stderr);
    assert!(said.contains("fetch it first"), "{said}");
    assert!(!dir.join(cdcs::gguf::T_DECISION_0_8B.id).exists());
}
