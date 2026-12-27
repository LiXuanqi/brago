use brago_core::{
    backfill::invoke,
    entry::{Actor, Status},
    ports::{Curation, Error, Journal, Store},
    service::{Profile, Service},
    storage::LocalStore,
};
use serde_json::{Value, json};
use uuid::Uuid;

fn setup() -> (tempfile::TempDir, LocalStore, Value) {
    let dir = tempfile::tempdir().unwrap();
    let store = LocalStore::init(dir.path(), "work").unwrap();
    let fixture: Value =
        serde_json::from_str(include_str!("../../../fixtures/backfill.json")).unwrap();
    (dir, store, fixture)
}

fn create(store: &LocalStore, f: &Value) -> Value {
    invoke(store, None, "create_backfill", f["scope"].clone()).unwrap()
}

fn ready(store: &LocalStore, f: &Value, candidates: Value) -> Value {
    let session = create(store, f);
    let agent = Service::new(
        store.clone(),
        Actor::Agent {
            name: "codex".into(),
        },
        Profile::ReadOnly,
    )
    .scope(vec!["payments".into()]);
    invoke(
        store,
        Some(&agent),
        "upsert_candidates",
        json!({"id":session["id"],"candidates":candidates}),
    )
    .unwrap();
    invoke(
        store,
        Some(&agent),
        "finish_backfill",
        json!({"id":session["id"]}),
    )
    .unwrap()
}

fn approval(row: &Value) -> Value {
    json!({"id":row["id"],"revision":row["revision"],"keys":["pay-42"]})
}

#[test]
fn repeated_import_and_safe_undo() {
    let (_dir, store, f) = setup();
    let s = ready(&store, &f, json!([f["candidate"]]));
    assert!(store.entries().unwrap().is_empty());
    let imported = invoke(&store, None, "import_backfill", approval(&s)).unwrap();
    assert_eq!(imported["results"][0]["status"], "created");
    let reopened = LocalStore::open(store.root()).unwrap();
    assert_eq!(
        invoke(&reopened, None, "import_backfill", approval(&s)).unwrap(),
        imported
    );
    let rows = store.entries().unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].value.status, Status::Unreviewed);
    assert_eq!(rows[0].value.date.to_string(), "2025-03-12");
    let undone = invoke(&store, None, "undo_backfill", approval(&imported)).unwrap();
    assert_eq!(undone["results"][0]["status"], "undone");
    assert!(store.entries().unwrap().is_empty());
}

#[test]
fn smart_to_backfill_preserves_existing_contribution() {
    let (_dir, store, f) = setup();
    let inputs: Vec<_> = serde_json::from_value(f["sources"].clone()).unwrap();
    let ids: Vec<_> = store
        .resolve_sources(&inputs, Some("smart_capture"), None)
        .unwrap()
        .iter()
        .map(|r| r.id.unwrap())
        .collect();
    let evidence =
        |i: usize| json!({"kind":"link","url":f["sources"][i]["url"],"source_ref":ids[i]});
    let mut seed = f["candidate"]["draft"].clone();
    seed["source_refs"] = json!(ids[..2]);
    seed["evidence"] = json!([evidence(0), evidence(1)]);
    seed["content"] = json!("Reviewed by owner");
    let api = Service::owner(store.clone());
    let id = api
        .create(serde_json::from_value(seed).unwrap())
        .unwrap()
        .id;
    let mut proposal = f["candidate"].clone();
    proposal["draft"]["source_refs"] = json!(ids);
    proposal["draft"]["evidence"] = json!([evidence(2), evidence(4)]);
    let session = ready(&store, &f, json!([proposal]));
    assert_eq!(session["candidates"][0]["action"], "enrich");
    assert_eq!(session["candidates"][0]["target_entry"], json!(id));
    let imported = invoke(&store, None, "import_backfill", approval(&session)).unwrap();
    assert_eq!(imported["results"][0]["status"], "enriched");
    assert_eq!(store.entries().unwrap().len(), 1);
    let entry = store.load(id).unwrap().value;
    assert_eq!(entry.source_refs.len(), 5);
    assert_eq!(entry.evidence.len(), 4);
    assert_eq!(entry.content, "Reviewed by owner");
    assert_eq!(entry.status, Status::Confirmed);
    assert_eq!(entry.evidence[2].status, Status::Unreviewed);
    let undone = invoke(&store, None, "undo_backfill", approval(&imported)).unwrap();
    assert_eq!(undone["results"][0]["status"], "undone");
    let prior = store.load(id).unwrap().value;
    assert_eq!(prior.source_refs.len(), 2);
    assert_eq!(prior.evidence.len(), 2);
}

#[test]
fn user_edit_protected_and_agent_permissions() {
    let (_dir, store, f) = setup();
    let s = create(&store, &f);
    let agent = Service::new(
        store.clone(),
        Actor::Agent {
            name: "codex".into(),
        },
        Profile::ReadOnly,
    )
    .scope(vec!["payments".into()]);
    let other = Service::new(
        store.clone(),
        Actor::Agent {
            name: "other".into(),
        },
        Profile::ReadOnly,
    )
    .scope(vec!["other".into()]);
    let id = json!({"id":s["id"]});
    assert_eq!(
        invoke(&store, Some(&other), "get_backfill", id.clone()),
        Err(Error::PermissionDenied)
    );
    assert_eq!(
        invoke(&store, Some(&agent), "import_backfill", approval(&s)),
        Err(Error::PermissionDenied)
    );
    let args = json!({"id":s["id"],"candidates":[f["candidate"]]});
    let mut staged = invoke(&store, Some(&agent), "upsert_candidates", args.clone()).unwrap();
    staged["candidates"][0]["draft"]["content"] = json!("private");
    invoke(
        &store,
        None,
        "upsert_candidates",
        json!({"id":s["id"],"revision":staged["revision"],"candidates":staged["candidates"]}),
    )
    .unwrap();
    let replay = invoke(&store, Some(&agent), "upsert_candidates", args).unwrap();
    assert!(!replay.to_string().contains("private"));
    let session = invoke(&store, None, "finish_backfill", id).unwrap();
    assert_eq!(session["candidates"][0]["draft"]["content"], "private");
    let imported = invoke(&store, None, "import_backfill", approval(&session)).unwrap();
    let id: Uuid = serde_json::from_value(imported["results"][0]["entry_id"].clone()).unwrap();
    Service::owner(store.clone())
        .set_status(id, &store.load(id).unwrap().revision, Status::Confirmed)
        .unwrap();
    let undo = invoke(&store, None, "undo_backfill", approval(&imported)).unwrap();
    assert_eq!(undo["results"][0]["status"], "protected");
    assert_eq!(store.load(id).unwrap().value.status, Status::Confirmed);
}

#[test]
fn stale_target_only_blocks_affected_row() {
    let (_dir, store, f) = setup();
    let owner = Service::owner(store.clone());
    let id = owner
        .create(serde_json::from_value(f["candidate"]["draft"].clone()).unwrap())
        .unwrap()
        .id;
    let mut p = f["candidate"].clone();
    p["action"] = json!("enrich");
    p["target_entry"] = json!(id);
    p["draft"]["evidence"] = json!([{"kind":"link","url":"https://example.com/pr/123"}]);
    let mut other = f["candidate"].clone();
    other["key"] = json!("other");
    let s = ready(&store, &f, json!([p, other]));
    owner
        .set_highlight(id, &store.load(id).unwrap().revision, true)
        .unwrap();
    let mut batch = approval(&s);
    batch["keys"] = json!(["pay-42", "other"]);
    let result = invoke(&store, None, "import_backfill", batch).unwrap();
    assert_eq!(result["results"][0]["status"], "conflict");
    assert_eq!(result["results"][1]["status"], "created");
    assert_eq!(result["status"], "ready");
    assert!(store.load(id).unwrap().value.evidence.is_empty());
}

#[test]
fn reconcile_interrupted_import_without_recreating_a_record() {
    let (_dir, store, f) = setup();
    let s = ready(&store, &f, json!([f["candidate"]]));
    let imported = invoke(&store, None, "import_backfill", approval(&s)).unwrap();
    let path = store
        .root()
        .join(".brago/backfills")
        .join(s["id"].as_str().unwrap())
        .join("session.json");
    let mut snapshot: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    // Simulate process termination after the entry rename, before final receipt.
    snapshot["status"] = json!("importing");
    snapshot["intent"] = snapshot["results"][0].clone();
    snapshot["results"] = json!([]);
    snapshot["candidates"][0]["selected"] = json!(true);
    std::fs::write(path, serde_json::to_vec(&snapshot).unwrap()).unwrap();
    let reopened = LocalStore::open(store.root()).unwrap();
    let recovered = invoke(&reopened, None, "get_backfill", json!({"id":s["id"]})).unwrap();
    assert_eq!(recovered["results"], imported["results"]);
    assert_eq!(recovered["status"], "completed");
    invoke(&reopened, None, "import_backfill", approval(&recovered)).unwrap();
    assert_eq!(store.entries().unwrap().len(), 1);
}

#[test]
fn pagination_pause_scope_and_stale_selection() {
    let (_dir, store, f) = setup();
    let s = create(&store, &f);
    let agent = Service::new(
        store.clone(),
        Actor::Agent {
            name: "codex".into(),
        },
        Profile::ReadOnly,
    )
    .scope(vec!["payments".into()]);
    let id = json!({"id":s["id"]});
    let mut event = json!({"id":s["id"],"progress":{"provider":"slack","month":"2025-03","status":"partial","cursor":"p3"}});
    invoke(
        &store,
        Some(&agent),
        "update_backfill_progress",
        event.clone(),
    )
    .unwrap();
    invoke(&store, None, "pause_backfill", id.clone()).unwrap();
    assert_eq!(
        invoke(
            &store,
            Some(&agent),
            "update_backfill_progress",
            event.clone()
        ),
        Err(Error::InvalidInput)
    );
    let reopened = LocalStore::open(store.root()).unwrap();
    let resumed = invoke(&reopened, None, "resume_backfill", id).unwrap();
    assert_eq!(resumed["progress"][0]["cursor"], "p3");
    event["progress"]["status"] = json!("complete");
    let advanced = invoke(&store, Some(&agent), "update_backfill_progress", event).unwrap();
    assert_eq!(advanced["progress"].as_array().unwrap().len(), 1);
    let mut row = f["candidate"].clone();
    row["draft"]["projects"] = json!(["other"]);
    let invalid = json!({"id":s["id"],"candidates":[row]});
    assert_eq!(
        invoke(&store, Some(&agent), "upsert_candidates", invalid),
        Err(Error::PermissionDenied)
    );
    let stale = json!({"id":s["id"],"revision":resumed["revision"],"candidates":[f["candidate"]]});
    assert_eq!(
        invoke(&store, None, "upsert_candidates", stale),
        Err(Error::Conflict)
    );
}

#[test]
fn proposals_do_not_reveal_private_evidence() {
    let (_dir, store, f) = setup();
    let owner = Service::owner(store.clone());
    let ev = json!({"kind":"link","url":"https://example.com/private"});
    let mut seed = f["candidate"]["draft"].clone();
    seed["evidence"] = json!([ev]);
    let id = owner
        .create(serde_json::from_value(seed).unwrap())
        .unwrap()
        .id;
    let mut c = f["candidate"].clone();
    c["draft"]["evidence"] = json!([ev]);
    let first = ready(&store, &f, json!([c]));
    assert_eq!(first["candidates"][0]["action"], "create");
    c["target_entry"] = json!(id);
    c["action"] = json!("enrich");
    let second = ready(&store, &f, json!([c]));
    assert_eq!(second["candidates"][0]["action"], "enrich");
}

#[test]
fn year_of_monthly_pages_is_idempotent_across_sessions() {
    let (_dir, store, f) = setup();
    let agent = Service::new(
        store.clone(),
        Actor::Agent {
            name: "codex".into(),
        },
        Profile::ReadOnly,
    );
    for round in 0..2 {
        let s = create(&store, &f);
        let mut keys = Vec::new();
        for month in 1..=12 {
            let key = format!("milestone-{month}");
            let url = format!("https://github.com/team/payments/pull/{month}");
            let input =
                brago_core::sources::SourceInput::link(&url, vec!["payments".into()]).unwrap();
            let hit = store
                .resolve_sources(&[input], Some("backfill"), None)
                .unwrap();
            let mut row = f["candidate"].clone();
            row["key"] = json!(key);
            row["draft"]["source_refs"] = json!([hit[0].id]);
            row["draft"]["date"] = json!(format!("2025-{month:02}-03"));
            let args = json!({"id":s["id"],"candidates":[row]});
            invoke(&store, Some(&agent), "upsert_candidates", args.clone()).unwrap();
            invoke(&store, Some(&agent), "upsert_candidates", args).unwrap();
            invoke(&store,Some(&agent),"update_backfill_progress",json!({"id":s["id"],"progress":{"month":format!("2025-{month:02}"),"provider":"github","status":"complete"}})).unwrap();
            keys.push(key);
        }
        let session = invoke(
            &store,
            Some(&agent),
            "finish_backfill",
            json!({"id":s["id"]}),
        )
        .unwrap();
        assert_eq!(session["progress"].as_array().unwrap().len(), 12);
        let candidates = session["candidates"].as_array().unwrap();
        assert_eq!(candidates.len(), 12);
        if round == 0 {
            assert!(candidates.iter().all(|c| c["action"] == "create"));
            invoke(
                &store,
                None,
                "import_backfill",
                json!({"id":s["id"],"revision":session["revision"],"keys":keys}),
            )
            .unwrap();
        } else {
            assert!(candidates.iter().all(|c| c["action"] == "skip"));
        }
        assert_eq!(store.entries().unwrap().len(), 12);
    }
}

#[test]
fn link_only_candidate_registers_source_and_owner_rescan_skips_private_proof() {
    let (_dir, store, f) = setup();
    let mut c = f["candidate"].clone();
    c["draft"]["evidence"] = json!([{"kind":"link","url":f["sources"][0]["url"]}]);
    let s = ready(&store, &f, json!([c]));
    assert_eq!(
        s["candidates"][0]["draft"]["source_refs"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    invoke(&store, None, "import_backfill", approval(&s)).unwrap();
    let staged = ready(&store, &f, json!([c]));
    assert_eq!(staged["candidates"][0]["action"], "enrich");
    let owner = invoke(&store, None, "get_backfill", json!({"id":staged["id"]})).unwrap();
    assert_eq!(owner["candidates"][0]["action"], "skip");
    assert_eq!(owner["candidates"][0]["selected"], false);
}
