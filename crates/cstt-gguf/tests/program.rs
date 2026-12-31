// SPDX-License-Identifier: LGPL-3.0-only WITH LGPL-3.0-linking-exception
// Copyright 2026 Julian Y. Richard Corbet

//! The program `cstt` as somebody at a prompt meets it, without a model.
#![cfg(feature = "download")]

use std::process::Command;

/// Exit code, standard output, standard error.
fn cstt(args: &[&str]) -> (i32, String, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_cstt"))
        .args(args)
        .output()
        .unwrap();
    let text = |bytes: Vec<u8>| String::from_utf8(bytes).unwrap();
    (
        out.status.code().unwrap(),
        text(out.stdout),
        text(out.stderr),
    )
}

#[test]
fn it_says_what_it_is() {
    for (arg, says) in [
        ("--help", "usage: cstt --list\n"),
        (
            "--version",
            concat!("cstt ", env!("CARGO_PKG_VERSION"), "\n"),
        ),
        ("--list", "cohere-transcribe-2.0-q8\t2352361856 bytes\t"),
    ] {
        let (code, out, err) = cstt(&[arg]);
        assert_eq!((code, err.as_str()), (0, ""), "{arg}");
        assert!(out.starts_with(says), "{arg}: {out}");
    }
    // The MIT licence asks for its text in every copy.
    let (_, licences, _) = cstt(&["--licences"]);
    for work in ["transcribe.cpp", "ggml", "miniz", "Silero VAD"] {
        let own = licences.split(&format!("---- {work} ----")).nth(1);
        assert!(
            own.unwrap().contains("Permission is hereby granted"),
            "{work}"
        );
    }
}

#[test]
fn what_it_cannot_do_it_refuses_with_a_reason() {
    let known = ["--model", "cohere-transcribe-2.0-q8"];
    for (args, why) in [
        (&["talk.mp3"][..], "--model is needed\nusage: "),
        (&["--model"], "--model needs a value\n"),
        (
            &["--model", "x"],
            "no model \"x\"; this program has cohere-transcribe-2.0-q8\n",
        ),
        (&known, "no recording is named\n"),
        (&["--to", "srt"], "--to knows text, vtt and json, not srt\n"),
        (&["--device", "abacus"], ""),
        (&["--thread", "4"], "unknown argument --thread\n"),
        (
            &["a.mp3", "b.mp3"],
            "one recording at a time; b.mp3 is a second one\n",
        ),
    ] {
        let (code, out, err) = cstt(args);
        assert_eq!((code, out.as_str()), (2, ""), "{args:?}");
        assert!(err.starts_with(&format!("cstt: {why}")), "{args:?}: {err}");
    }
}

#[test]
fn a_model_that_is_not_there_is_not_fetched_by_itself() {
    let nothing = std::env::temp_dir().join(format!("cstt-no-models-{}", std::process::id()));
    let (code, _, err) = cstt(&[
        "--model",
        "cohere-transcribe-2.0-q8",
        "--models",
        nothing.to_str().unwrap(),
        "talk.mp3",
    ]);
    assert_eq!(code, 2, "{err}");
    assert!(err.contains("fetch it first"), "{err}");
    assert!(!nothing.exists());
}
