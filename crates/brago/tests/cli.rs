use std::process::Command;

#[test]
fn version_is_machine_readable_and_extra_arguments_are_rejected() {
    let mut cli = Command::new(env!("CARGO_BIN_EXE_brago"));
    let version = cli.arg("--version").output().unwrap();
    assert!(version.status.success());
    assert_eq!(
        version.stdout,
        format!("brago {}\n", env!("CARGO_PKG_VERSION")).as_bytes()
    );
    let invalid = cli.arg("unexpected").output().unwrap();
    assert_eq!(invalid.status.code(), Some(2));
    assert!(invalid.stdout.is_empty());
}
