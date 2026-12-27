use super::tools::{catalog, invoke};
use brago_core::{
    entry::Actor,
    ports::{Error, Store},
    service::{Profile, Service},
    storage::LocalStore,
};
use serde_json::{Value, json};

fn journal(store: &LocalStore, profile: Profile) -> Service<LocalStore> {
    Service::new(
        store.clone(),
        Actor::Agent {
            name: "codex".into(),
        },
        profile,
    )
    .scope(vec!["payments".into()])
}

fn fixture() -> Value {
    serde_json::from_str(include_str!("../../../fixtures/backfill.json")).unwrap()
}

#[test]
fn separate_daily_and_staging_permissions() {
    let root = tempfile::tempdir().unwrap();
    let store = LocalStore::init(root.path(), "Work").unwrap();
    for (profile, mode) in [
        (Profile::ReadOnly, "backfill"),
        (Profile::ReadOnly, "manual"),
        (Profile::Assistant, "smart"),
        (Profile::Capture, "manual"),
    ] {
        let api = journal(&store, profile);
        let tools = catalog(profile, mode);
        let has = |name: &str| tools.iter().any(|t| t.name == name);
        assert_eq!(has("create_backfill"), mode == "backfill");
        assert_eq!(has("resolve_sources"), profile != Profile::Capture);
        assert_eq!(
            has("upsert_sources"),
            mode == "backfill" || profile == Profile::Assistant
        );
        assert_eq!(has("attach_sources"), profile == Profile::Assistant);
        for name in [
            "add_entry",
            "add_evidence",
            "attach_sources",
            "upsert_candidates",
            "resolve_sources",
            "upsert_sources",
            "import_backfill",
            "undo_backfill",
            "set_source_preference",
        ] {
            if !has(name) {
                assert_eq!(
                    invoke(&api, "Work", mode, name, json!({})),
                    Err(Error::PermissionDenied)
                );
            }
        }
        let info = invoke(&api, "Work", mode, "get_workspace_info", json!({})).unwrap();
        assert_eq!(info["permissions"]["backfill"], mode == "backfill");
        assert_eq!(info["permissions"]["create"], has("add_entry"));
    }
    let api = journal(&store, Profile::Capture);
    let args = json!({"projects":["payments"],"content":"try","source_refs":["0195a809-7e12-7ab3-89cd-123456789abc"]});
    assert_eq!(
        invoke(&api, "Work", "manual", "add_entry", args),
        Err(Error::PermissionDenied)
    );
    assert!(store.entries().unwrap().is_empty());
}

#[test]
fn smart_links_replay_and_reference_only_attachment() {
    let root = tempfile::tempdir().unwrap();
    let store = LocalStore::init(root.path(), "Work").unwrap();
    let repo = "github.com/team/payments";
    store
        .save_project(
            &serde_json::from_value(json!({"id":"payments","content":"","repositories":[repo]}))
                .unwrap(),
            None,
        )
        .unwrap();
    let api = journal(&store, Profile::Assistant).smart_capture();
    let call = |name, args| invoke(&api, "Work", "smart", name, args);
    let sources = fixture()["sources"].clone();
    let entry = json!({"content":"Retry payments","repository":repo,"request_id":"create-101","projects":["payments"],"evidence":[{"kind":"link","url":sources[0]["url"]}]});
    let created = call("add_entry", entry.clone()).unwrap();
    assert_eq!(call("add_entry", entry).unwrap()["created"], false);
    let rows = store.entries().unwrap();
    let row = &rows[0];
    assert_eq!(row.value.source_refs.len(), 1);
    assert_eq!(
        row.value.evidence[0].detail.source_ref,
        Some(row.value.source_refs[0])
    );
    let resolved = call("resolve_sources", json!({"sources":[sources[0]]})).unwrap();
    assert_eq!(
        resolved["sources"][0]["id"],
        json!(row.value.source_refs[0])
    );
    let other = json!({"repository":repo,"sources":[{"provider":"github","kind":"pull_request","projects":["other"],"url":sources[1]["url"]}]});
    assert_eq!(call("upsert_sources", other), Err(Error::PermissionDenied));
    let result = call(
        "upsert_sources",
        json!({"repository":repo,"sources":[sources[1]]}),
    )
    .unwrap();
    let source = &result["sources"][0]["id"];
    let attach = json!({"repository":repo,"entry_id":created["id"],"revision":row.revision,"source_refs":[source],"request_id":"attach-105"});
    call("attach_sources", attach.clone()).unwrap();
    assert_eq!(call("attach_sources", attach).unwrap()["created"], false);
    let row = &store.entries().unwrap()[0];
    assert_eq!(row.value.source_refs.len(), 2);
    assert_eq!(row.value.evidence.len(), 1);
    assert_eq!(row.value.content, "Retry payments");
}

#[test]
fn candidate_is_staged_and_suppresses_duplicate_smart_creation() {
    let root = tempfile::tempdir().unwrap();
    let store = LocalStore::init(root.path(), "Work").unwrap();
    let repo = "github.com/team/payments";
    store
        .save_project(
            &serde_json::from_value(json!({"id":"payments","content":"","repositories":[repo]}))
                .unwrap(),
            None,
        )
        .unwrap();
    let api = journal(&store, Profile::ReadOnly);
    let call = |name, args| invoke(&api, "Work", "backfill", name, args);
    let sample = fixture();
    let session = call("create_backfill", sample["scope"].clone()).unwrap();
    let id = &session["id"];
    let source = &sample["sources"][0];
    let result = call("upsert_sources", json!({"sources":[source]})).unwrap();
    let mut draft = sample["candidate"].clone();
    draft["draft"]["source_refs"] = json!([result["sources"][0]["id"]]);
    let batch = json!({"id":id,"candidates":[draft]});
    call("upsert_candidates", batch.clone()).unwrap();
    call("upsert_candidates", batch).unwrap();
    call(
        "update_backfill_progress",
        json!({"id":id,"progress":{"provider":"github","month":"2025-03","status":"complete"}}),
    )
    .unwrap();
    let ready = call("finish_backfill", json!({"id":id})).unwrap();
    assert_eq!(ready["candidates"].as_array().unwrap().len(), 1);
    assert_eq!(ready["status"], "ready");
    let smart = journal(&store, Profile::Assistant).smart_capture();
    let duplicate = json!({"content":"Retry","projects":["payments"],"request_id":"duplicate-101","repository":repo,"evidence":[{"kind":"link","url":source["url"]}]});
    assert_eq!(
        invoke(&smart, "Work", "smart", "add_entry", duplicate),
        Err(Error::Conflict)
    );
    assert!(store.entries().unwrap().is_empty());
}

#[test]
fn linked_repository_cannot_relabel_another_projects_existing_source() {
    let root = tempfile::tempdir().unwrap();
    let store = LocalStore::init(root.path(), "Work").unwrap();
    let repo = "github.com/team/payments";
    store
        .save_project(
            &serde_json::from_value(json!({"id":"payments","content":"","repositories":[repo]}))
                .unwrap(),
            None,
        )
        .unwrap();
    let api = journal(&store, Profile::Assistant)
        .scope(vec![])
        .smart_capture();
    let mut row = fixture()["sources"][0].clone();
    row["projects"] = json!(["other"]);
    let saved = store
        .resolve_sources(
            &[serde_json::from_value(row).unwrap()],
            Some("backfill"),
            None,
        )
        .unwrap();
    let source = fixture()["sources"][0].clone();
    let upsert = json!({"repository":repo,"sources":[source]});
    assert_eq!(
        invoke(&api, "Work", "smart", "upsert_sources", upsert),
        Err(Error::PermissionDenied)
    );
    let entry = json!({"content":"Retry","projects":["payments"],"request_id":"other-existing","repository":repo,"evidence":[{"kind":"link","url":source["url"]}]});
    assert_eq!(
        invoke(&api, "Work", "smart", "add_entry", entry),
        Err(Error::PermissionDenied)
    );
    assert!(store.entries().unwrap().is_empty());
    let other = std::collections::BTreeSet::from(["other".into()]);
    assert!(
        store
            .source_matches(&[saved[0].id.unwrap()], Some(&other))
            .is_ok()
    );
}
