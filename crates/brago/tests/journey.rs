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

fn expect_error(dir: &Path, args: &[&str], code: &str) {
    let out = cli(dir).args(args).output().unwrap();
    assert!(!out.status.success(), "{args:?} unexpectedly succeeded");
    let result: Value = serde_json::from_slice(&out.stderr).unwrap();
    assert_eq!(result["error"]["code"], code, "{args:?}");
}

#[test]
fn dismissed_suffix_can_be_shown_and_restored_only_by_the_owner() {
    let root = tempdir().unwrap();
    let d = root.path();
    run(d, &["init", "work"]);
    let receipt = run(d, &["add", "Archived work"]);
    let id = receipt["id"].as_str().unwrap();
    let suffix = &id[id.len() - 8..];
    run(d, &["dismiss", suffix]);
    assert_eq!(run(d, &["list"]), serde_json::json!([]));
    assert_eq!(run(d, &["show", suffix]), run(d, &["show", id]));
    for key in [suffix, id] {
        expect_error(d, &["--agent", "codex", "show", key], "ENTRY_NOT_FOUND");
    }
    run(d, &["confirm", suffix]);
    assert_eq!(run(d, &["list"])[0]["id"], id);
}

#[test]
fn initial_highlight_is_part_of_the_idempotent_create() {
    let root = tempdir().unwrap();
    let d = root.path();
    run(d, &["init", "work"]);
    let plain = ["add", "Release", "--request-id", "ordinary"];
    let first = run(d, &plain);
    expect_error(
        d,
        &["add", "Release", "--request-id", "ordinary", "--highlight"],
        "CONFLICT",
    );
    assert_eq!(
        run(d, &["show", first["id"].as_str().unwrap()])["highlight"],
        false
    );

    let starred = ["add", "Release", "--request-id", "starred", "--highlight"];
    let second = run(d, &starred);
    let id = second["id"].as_str().unwrap();
    let row = run(d, &["show", id]);
    assert_eq!(row["highlight"], true);
    assert_eq!(row["created_at"], row["updated_at"]);
    expect_error(
        d,
        &["add", "Release", "--request-id", "starred"],
        "CONFLICT",
    );

    // Replaying a create after an owner edit must leave that edit intact.
    run(d, &["unhighlight", id]);
    let replay = run(d, &starred);
    assert_eq!(replay["id"], id);
    assert_eq!(replay["created"], false);
    assert_eq!(run(d, &["show", id])["highlight"], false);
    assert_eq!(run(d, &["list"]).as_array().unwrap().len(), 2);
}
