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

#[test]
fn participants_match_privately_and_only_approved_notes_import() {
    let (_dir, store, f) = setup();
    let maya:brago_core::people::Person=serde_json::from_value(json!({"name":"Maya Chen","identities":[{"provider":"github","value":"123"},{"provider":"email","value":"private@example.org"}]})).unwrap();
    store.save_person(&maya, None).unwrap();
    let inputs: Vec<_> = serde_json::from_value(f["sources"].clone()).unwrap();
    let refs: Vec<_> = store
        .resolve_sources(&inputs, Some("backfill"), None)
        .unwrap()
        .iter()
        .map(|x| x.id.unwrap())
        .collect();
    let mut c = f["candidate"].clone();
    c["draft"]["source_refs"] = json!([refs[0], refs[4]]);
    c["participants"] = json!([
    {"source_ref":refs[0],"account":{"provider":"github","value":"123","handle":"maya"},"role":"reviewer","contribution":"Checked retry handling."},
    {"source_ref":refs[4],"account":{"provider":"slack","value":"U123","workspace":"T1"},"name":"Maya Chen","role":"feedback","contribution":"Unapproved note."}
    ]);
    let visible = ready(&store, &f, json!([c]));
    assert!(visible.get("accounts").is_none());
    assert!(!visible.to_string().contains("private@example.org"));
    let s = invoke(&store, None, "get_backfill", json!({"id":visible["id"]})).unwrap();
    let keys = &s["candidates"][0]["account_keys"];
    let github = keys[0].as_str().unwrap();
    let slack = keys[1].as_str().unwrap();
    assert_eq!(s["accounts"][github]["matched"], json!(maya.id));
    assert!(s["accounts"][slack]["matched"].is_null());
    assert_eq!(s["accounts"][slack]["suggestions"], json!([maya.id]));
    let cmd = |s: &Value, index: usize| json!({"id":s["id"],"revision":s["revision"],"key":"pay-42","index":index,"person":maya.id,"text":"Maya caught an edge case."});
    assert_eq!(
        invoke(&store, None, "review_participant", cmd(&s, 1)),
        Err(Error::Conflict)
    );
    let agent = Service::new(
        store.clone(),
        Actor::Agent {
            name: "test".into(),
        },
        Profile::ReadOnly,
    );
    assert_eq!(
        invoke(&store, Some(&agent), "review_participant", cmd(&s, 0)),
        Err(Error::PermissionDenied)
    );
    let approved = invoke(&store, None, "review_participant", cmd(&s, 0)).unwrap();
    assert_eq!(
        invoke(&store, None, "review_participant", cmd(&s, 0)),
        Err(Error::Conflict)
    );
    let redacted = invoke(&store, Some(&agent), "get_backfill", json!({"id":s["id"]})).unwrap();
    assert!(!redacted.to_string().contains("edge case"));
    let assigned = invoke(
        &store,
        None,
        "review_participant",
        json!({"id":s["id"],"revision":approved["revision"],"account":slack,"assign":maya.id}),
    )
    .unwrap();
    assert_eq!(assigned["accounts"][slack]["matched"], json!(maya.id));
    let both = invoke(&store, None, "review_participant", cmd(&assigned, 1)).unwrap();
    let ignored = invoke(
        &store,
        None,
        "review_participant",
        json!({"id":s["id"],"revision":both["revision"],"account":slack,"ignore":true}),
    )
    .unwrap();
    let imported = invoke(&store, None, "import_backfill", approval(&ignored)).unwrap();
    let entry = store.entries().unwrap().remove(0).value;
    assert_eq!(entry.status, Status::Unreviewed);
    assert_eq!(entry.collaborators.len(), 1);
    assert_eq!(entry.collaborators[0].person, maya.id);
    assert_eq!(
        entry.collaborators[0].contribution,
        "Maya caught an edge case."
    );
    assert_eq!(entry.collaborators[0].source_refs, [refs[0]]);
    assert_eq!(entry.collaborators[0].roles, ["reviewer"]);
    invoke(&store, None, "undo_backfill", approval(&imported)).unwrap();
    assert!(store.entries().unwrap().is_empty());
}

#[test]
fn enrich_and_undo_preserve_existing_contributions() {
    let (_dir, store, f) = setup();
    let maya: brago_core::people::Person = serde_json::from_value(
        json!({"name":"Maya","identities":[{"provider":"github","value":"123"}]}),
    )
    .unwrap();
    store.save_person(&maya, None).unwrap();
    let inputs: Vec<_> = serde_json::from_value(f["sources"].clone()).unwrap();
    let source = store
        .resolve_sources(&inputs, Some("backfill"), None)
        .unwrap()[0]
        .id
        .unwrap();
    let mut draft = f["candidate"]["draft"].clone();
    draft["collaborators"] = json!([{"person":maya.id,"contribution":"Original"}]);
    let owner = Service::owner(store.clone());
    let id = owner
        .create(serde_json::from_value(draft).unwrap())
        .unwrap()
        .id;
    let mut c = f["candidate"].clone();
    c["draft"]["source_refs"] = json!([source]);
    c["target_entry"] = json!(id);
    c["action"] = json!("enrich");
    c["participants"] = json!([{"source_ref":source,"account":{"provider":"github","value":"123"},"role":"reviewer","contribution":"Additional"}]);
    let s = ready(&store, &f, json!([c]));
    let s=invoke(&store,None,"review_participant",json!({"id":s["id"],"revision":s["revision"],"key":"pay-42","index":0,"person":maya.id,"text":"Additional"})).unwrap();
    let imported = invoke(&store, None, "import_backfill", approval(&s)).unwrap();
    assert_eq!(imported["results"][0]["status"], "enriched");
    let e = store.load(id).unwrap().value;
    assert_eq!(e.status, Status::Confirmed);
    assert_eq!(e.collaborators[0].contribution, "Original\nAdditional");
    let undone = invoke(&store, None, "undo_backfill", approval(&imported)).unwrap();
    assert_eq!(undone["results"][0]["status"], "undone");
    let e = store.load(id).unwrap().value;
    assert!(e.source_refs.is_empty());
    assert_eq!(e.collaborators[0].contribution, "Original");
    assert!(e.collaborators[0].source_refs.is_empty());
}

#[test]
fn participant_sources_must_belong_to_the_candidate_and_provider() {
    let (_dir, store, f) = setup();
    let inputs: Vec<_> = serde_json::from_value(f["sources"].clone()).unwrap();
    let refs = store
        .resolve_sources(&inputs, Some("backfill"), None)
        .unwrap();
    let mut c = f["candidate"].clone();
    c["draft"]["source_refs"] = json!([refs[0].id]);
    c["participants"] = json!([{"source_ref":refs[4].id,"account":{"provider":"slack","workspace":"T100","value":"U200"},"role":"feedback","contribution":"Tested rollout."}]);
    let s = create(&store, &f);
    let stage = |c: &Value| {
        invoke(
            &store,
            None,
            "upsert_candidates",
            json!({"id":s["id"],"revision":s["revision"],"candidates":[c]}),
        )
    };
    assert_eq!(stage(&c), Err(Error::InvalidInput));
    c["participants"][0]["source_ref"] = json!(refs[0].id);
    assert_eq!(stage(&c), Err(Error::InvalidInput));
    c["participants"] = json!([]);
    c["draft"]["collaborators"] = json!([{"person":Uuid::now_v7()}]);
    assert_eq!(stage(&c), Err(Error::InvalidInput));
}
