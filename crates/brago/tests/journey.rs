use serde_json::Value;
use std::{path::Path, process::Command};
use tempfile::tempdir;

fn cli(dir: &Path) -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_brago"));
    cmd.current_dir(dir)
        .env_remove("BRAGO_WORKSPACE")
        .env("BRAGO_CONFIG_DIR", dir.join("settings"))
        .arg("--json");
    cmd
}
fn run(dir: &Path, args: &[&str]) -> Value {
    let out = cli(dir).args(args).output().unwrap();
    assert!(
        out.status.success(),
        "{args:?} {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let result: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(result["schema_version"], 1);
    result["data"].clone()
}

#[test]
fn agent_to_owner_to_private_backup() {
    let root = tempdir().unwrap();
    let d = root.path();
    run(d, &["init", "Work Notes"]);
    run(d, &["init", "personal"]);
    let capture = [
        "--agent",
        "codex",
        "add",
        "缩短构建时间",
        "--date",
        "2026-02-10",
        "--project",
        "build",
        "--evidence",
        "https://example.com/private",
        "--request-id",
        "build-42",
    ];
    let receipt = run(d, &capture);
    assert_eq!(receipt["status"], "unreviewed");
    assert_eq!(run(d, &capture)["created"], false);
    let id = receipt["id"].as_str().unwrap();
    assert_eq!(run(d, &["inbox"])[0]["id"], id);
    assert_eq!(run(d, &["-w", "personal", "list"]), serde_json::json!([]));
    let denied = cli(d)
        .args(["--agent", "codex", "confirm", id])
        .output()
        .unwrap();
    assert!(!denied.status.success());
    assert_eq!(
        serde_json::from_slice::<Value>(&denied.stderr).unwrap()["error"]["code"],
        "PERMISSION_DENIED"
    );
    run(d, &["confirm", id]);
    run(d, &["highlight", id]);
    let report = run(
        d,
        &[
            "report",
            "create",
            "--from",
            "2026-02-01",
            "--to",
            "2026-02-28",
        ],
    );
    let rid = report["id"].as_str().unwrap();
    let md = run(d, &["export", rid]);
    let text = md.as_str().unwrap();
    assert!(text.contains("缩短构建时间") && !text.contains("private"));
    run(d, &["backup", "private.json"]);
    run(d, &["restore", "private.json", "copy"]);
    assert_eq!(run(d, &["-w", "./copy", "export", rid]), md);
}

#[test]
fn parallel_retries_create_one_markdown_entry() {
    let root = tempdir().unwrap();
    let d = root.path();
    run(d, &["init", "work"]);
    let jobs: Vec<_> = (0..8)
        .map(|_| {
            cli(d)
                .args([
                    "--agent",
                    "ci",
                    "add",
                    "Rolled out",
                    "--request-id",
                    "deploy-1",
                ])
                .stdout(std::process::Stdio::piped())
                .spawn()
                .unwrap()
        })
        .collect();
    let mut created = 0;
    for job in jobs {
        let output = job.wait_with_output().unwrap();
        assert!(output.status.success());
        if serde_json::from_slice::<Value>(&output.stdout).unwrap()["data"]["created"] == true {
            created += 1;
        }
    }
    assert_eq!(created, 1);
    assert_eq!(run(d, &["list"]).as_array().unwrap().len(), 1);
}

#[test]
fn concurrent_pull_requests_stay_on_one_entry() {
    let root = tempdir().unwrap();
    let d = root.path();
    run(d, &["init", "work"]);
    let added = run(d, &["add", "Shipped checkout"]);
    let id = added["id"].as_str().unwrap();
    let jobs: Vec<_> = (1..=4)
        .map(|n| {
            cli(d)
                .args([
                    "evidence",
                    "add",
                    id,
                    "--url",
                    &format!("https://example.com/pr/{n}"),
                ])
                .stdout(std::process::Stdio::null())
                .spawn()
                .unwrap()
        })
        .collect();
    for mut job in jobs {
        assert!(job.wait().unwrap().success());
    }
    assert_eq!(
        run(d, &["show", id])["evidence"].as_array().unwrap().len(),
        4
    );
    assert_eq!(run(d, &["list"]).as_array().unwrap().len(), 1);
    assert!(
        !cli(d)
            .args(["-w", "unknown", "add", "do not save"])
            .output()
            .unwrap()
            .status
            .success()
    );
    assert_eq!(run(d, &["list"]).as_array().unwrap().len(), 1);
}
