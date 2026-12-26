use std::process::Command;

#[test]
fn version_flag() {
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
fn version_subcommand() {
    let out = Command::new(env!("CARGO_BIN_EXE_cair"))
        .arg("version")
        .output()
        .expect("run cair version");
    assert!(out.status.success());
    assert_eq!(
        String::from_utf8_lossy(&out.stdout).trim(),
        concat!("cair ", env!("CARGO_PKG_VERSION"))
    );
}

#[test]
fn unknown_subcommand_fails() {
    let out = Command::new(env!("CARGO_BIN_EXE_cair"))
        .arg("no-such-subcommand")
        .output()
        .expect("run cair with unknown subcommand");
    assert!(!out.status.success());
}
