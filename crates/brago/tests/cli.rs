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

#[test]
fn backfill_setup_replaces_daily_write_grant_and_can_switch_back() {
    let home = tempfile::tempdir().unwrap();
    let codex = home.path().join("codex");
    let workspace = home.path().join("work");
    let run = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_brago"))
            .env("HOME", home.path())
            .env("CODEX_HOME", &codex)
            .env("BRAGO_CONFIG_DIR", home.path().join("config"))
            .env_remove("BRAGO_WORKSPACE")
            .args(args)
            .output()
            .unwrap()
    };
    assert!(run(&["init", workspace.to_str().unwrap()]).status.success());
    for mode in ["smart", "backfill", "smart"] {
        let out = run(&["-w", "work", "setup", "codex", "--mode", mode]);
        assert!(out.status.success(), "{out:?}");
        let config = std::fs::read_to_string(codex.join("config.toml"))
            .unwrap()
            .parse::<toml::Table>()
            .unwrap();
        let args = config["mcp_servers"]["brago"]["args"].as_array().unwrap();
        let command = args.iter().map(|v| v.as_str().unwrap()).collect::<Vec<_>>();
        let access = command.iter().position(|&s| s == "--access").unwrap() + 1;
        if mode == "backfill" {
            assert_eq!(&command[access..], ["backfill"]);
        } else {
            assert_eq!(&command[access..], ["assistant", "--capture-mode", "smart"]);
        }
        // Clap parses the exact generated arguments without starting stdio.
        let mut help = command;
        help.push("--help");
        assert!(run(&help).status.success());
    }
    let invalid = run(&[
        "-w",
        "work",
        "mcp",
        "--access",
        "backfill",
        "--capture-mode",
        "smart",
    ]);
    assert_eq!(invalid.status.code(), Some(2));
}
