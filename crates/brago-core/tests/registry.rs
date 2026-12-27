use brago_core::{
    backup,
    entry::Actor,
    evidence::{Access, Export},
    ports::{Error, Journal, Store},
    service::{Profile, Service},
    sources::{SourceInput, preference, summaries},
    storage::LocalStore,
};
use serde_json::{from_value, json};
use std::{
    collections::BTreeSet,
    sync::{Arc, Barrier},
    thread,
};
fn pr(n: u32) -> SourceInput {
    SourceInput::link(
        &format!("https://github.com/Team/Payments/pull/{n}/files?token=strip"),
        vec!["payments".into()],
    )
    .unwrap()
}

#[test]
fn two_writers_share_identity_but_not_other_workspaces() {
    let root = tempfile::tempdir().unwrap();
    let work = LocalStore::init(&root.path().join("work"), "work").unwrap();
    let other = LocalStore::init(&root.path().join("personal"), "personal").unwrap();
    let gate = Arc::new(Barrier::new(2));
    let tasks: Vec<_> = ["smart_capture", "backfill"]
        .into_iter()
        .map(|via| {
            let store = LocalStore::open(work.root()).unwrap();
            let gate = gate.clone();
            thread::spawn(move || {
                gate.wait();
                store.resolve_sources(&[pr(42)], Some(via), None).unwrap()[0]
                    .id
                    .unwrap()
            })
        })
        .collect();
    let ids: BTreeSet<_> = tasks.into_iter().map(|t| t.join().unwrap()).collect();
    assert_eq!(ids.len(), 1);
    assert_ne!(
        other
            .resolve_sources(&[pr(42)], Some("backfill"), None)
            .unwrap()[0]
            .id,
        ids.first().copied()
    );
    assert!(
        !summaries(&work, &ids).unwrap()[0]["url"]
            .as_str()
            .unwrap()
            .contains("token")
    );
    let backup = backup::export(&work).unwrap();
    let dest = root.path().join("restore");
    backup::restore(&dest, &backup).unwrap();
    assert_eq!(
        LocalStore::open(&dest)
            .unwrap()
            .resolve_sources(&[pr(42)], None, None)
            .unwrap()[0]
            .id,
        ids.first().copied()
    );
}

#[test]
fn aliases_versions_and_ignores_survive_reopen() {
    let dir = tempfile::tempdir().unwrap();
    let store = LocalStore::init(dir.path(), "work").unwrap();
    let mut input = pr(42);
    assert!(
        store.resolve_sources(&[input.clone()], None, None).unwrap()[0]
            .id
            .is_none()
    );
    assert!(!dir.path().join(".brago/sources").exists());
    let save = |s: &SourceInput| {
        store
            .resolve_sources(std::slice::from_ref(s), Some("backfill"), None)
            .unwrap()
            .remove(0)
    };
    let id = save(&input).id.unwrap();
    input.external_id = Some("github.com/R_10/42".into());
    input.title = Some("Open".into());
    input.source_updated_at = Some("2025-03-03T00:00:00Z".into());
    assert_eq!(save(&input).state, "updated");
    let stale = input.clone();
    input.title = Some("Merged".into());
    input.source_updated_at = Some("2025-03-04T00:00:00Z".into());
    input.url = Some("https://github.com/org/renamed/pull/42".into());
    assert_eq!(save(&input).id, Some(id));
    assert_eq!(save(&stale).state, "unknown");
    assert_eq!(save(&input).state, "unchanged");
    assert_eq!(save(&pr(42)).id, Some(id));
    assert_eq!(
        summaries(&store, &[id].into()).unwrap()[0]["title"],
        "Merged"
    );
    save(&pr(44));
    input.url = pr(44).url;
    assert_eq!(
        store
            .resolve_sources(&[input], Some("backfill"), None)
            .unwrap_err(),
        Error::Conflict
    );
    preference(&store, json!({"id":id,"preference":"ignored"})).unwrap();
    let reopened = LocalStore::open(dir.path()).unwrap();
    assert!(reopened.source_matches(&[id], None).unwrap()[0].ignored);
    assert_eq!(
        reopened
            .source_matches(&[id], Some(&["other".into()].into()))
            .unwrap_err(),
        Error::PermissionDenied
    );
    assert!(SourceInput::link("https://person:secret@example.com/test", vec![]).is_err());
}

#[test]
fn legacy_links_only_match_when_visible_and_do_not_rewrite_markdown() {
    let dir = tempfile::tempdir().unwrap();
    let store = LocalStore::init(dir.path(), "work").unwrap();
    let api = Service::owner(store.clone());
    let entry=api.create(from_value(json!({"content":"First","projects":["payments"],"evidence":[{"kind":"link","url":pr(1).url}]})).unwrap()).unwrap();
    let row = store.load(entry.id).unwrap();
    let id = store
        .resolve_sources(&[pr(1)], Some("backfill"), None)
        .unwrap()[0]
        .id
        .unwrap();
    assert!(
        store.source_matches(&[id], None).unwrap()[0]
            .linked_entries
            .is_empty()
    );
    api.share_evidence(
        entry.id,
        row.value.evidence[0].id,
        &row.revision,
        Access::AgentAllowed,
        Export::ReferenceOnly,
    )
    .unwrap();
    let before = store.raw(entry.id).unwrap();
    assert_eq!(
        store.source_matches(&[id], None).unwrap()[0].linked_entries,
        vec![entry.id]
    );
    assert_eq!(store.raw(entry.id).unwrap(), before);
}

#[test]
fn pre_registry_replay_and_smart_duplicate_guard() {
    let dir = tempfile::tempdir().unwrap();
    let store = LocalStore::init(dir.path(), "work").unwrap();
    let api = Service::new(
        store.clone(),
        Actor::Agent {
            name: "codex".into(),
        },
        Profile::Assistant,
    )
    .smart_capture();
    let mut input = json!({"content":"First","request_id":"create","projects":["payments"],"evidence":[{"kind":"link","url":pr(1).url}]});
    let first = api.create(from_value(input.clone()).unwrap()).unwrap();
    let source = store
        .resolve_sources(&[pr(1)], Some("smart_capture"), None)
        .unwrap()[0]
        .id
        .unwrap();
    input["evidence"][0]["source_ref"] = json!(source);
    assert_eq!(
        api.create(from_value(input.clone()).unwrap()).unwrap().id,
        first.id
    );
    input["content"] = json!("changed");
    assert_eq!(
        api.create(from_value(input).unwrap()).unwrap_err(),
        Error::Conflict
    );
    preference(&store, json!({"id":source,"preference":"ignored"})).unwrap();
    let new = json!({"content":"Other","request_id":"new","projects":["payments"],"source_refs":[source]});
    assert_eq!(
        api.create(from_value(new).unwrap()).unwrap_err(),
        Error::Conflict
    );
}

#[test]
fn provider_specific_granularity_and_meaningful_changes() {
    let dir = tempfile::tempdir().unwrap();
    let store = LocalStore::init(dir.path(), "work").unwrap();
    let rows: Vec<_> = [
        "https://github.com/team/payments/pull/101",
        "https://github.com/team/payments/pull/101#pullrequestreview-123",
        "https://github.com/team/payments/issues/101",
        "https://team.slack.com/archives/C001/p1234567?thread_ts=123",
        "https://team.slack.com/archives/C001/p1234567",
        "https://team.slack.com/archives/C001/p1234568",
        "https://linear.app/team/issue/PAY-20/old",
        "https://linear.app/team/issue/PAY-20/new",
        "https://docs.google.com/document/d/demo/edit",
        "https://docs.google.com/document/d/demo/view",
    ]
    .into_iter()
    .map(|s| SourceInput::link(s, vec!["payments".into()]).unwrap())
    .collect();
    let results = store
        .resolve_sources(&rows, Some("backfill"), None)
        .unwrap();
    assert_eq!(
        results.iter().map(|s| s.id).collect::<BTreeSet<_>>().len(),
        7
    );
    for (a, b) in [(3, 4), (6, 7), (8, 9)] {
        assert_eq!(results[a].id, results[b].id)
    }
    let mut update = rows[0].clone();
    update.source_status = Some("merged".into());
    let hit = &store
        .resolve_sources(&[update], Some("backfill"), None)
        .unwrap()[0];
    assert_eq!(hit.state, "updated");
    assert_eq!(hit.id, results[0].id);
}
