use std::process::Command;

#[test]
fn version_flag() {
    let out = Command::new(env!("CARGO_BIN_EXE_cair"))
        .arg("--version")
        .output()
        .expect("run cair --version");
    assert!(out.status.success());
    assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "cair 0.1.0");
}

#[test]
fn version_subcommand() {
    let out = Command::new(env!("CARGO_BIN_EXE_cair"))
        .arg("version")
        .output()
        .expect("run cair version");
    assert!(out.status.success());
    assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "cair 0.1.0");
}

#[test]
fn unknown_subcommand_fails() {
    let out = Command::new(env!("CARGO_BIN_EXE_cair"))
        .arg("no-such-subcommand")
        .output()
        .expect("run cair with unknown subcommand");
    assert!(!out.status.success());
}
