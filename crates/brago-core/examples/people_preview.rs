//! Stage synthetic GitHub and Slack discoveries in a disposable demo workspace.
use brago_core::{
    backfill::invoke,
    entry::Actor,
    ports::Store,
    service::{Profile, Service},
    storage::LocalStore,
};
use serde_json::{Value, json};
use std::path::Path;

fn main() {
    let path = std::env::args()
        .nth(1)
        .expect("Pass the path to a copy of the demo workspace");
    let store = LocalStore::open(Path::new(&path)).unwrap();
    assert_eq!(store.config.name, "demo", "Use a disposable demo workspace");
    let mut fixture: Value =
        serde_json::from_str(include_str!("../../../fixtures/backfill-people.json")).unwrap();
    let agent = Service::new(
        store.clone(),
        Actor::Agent {
            name: "demo".into(),
        },
        Profile::ReadOnly,
    );
    let stage = |action, args| invoke(&store, Some(&agent), action, args).unwrap();
    let sources: Vec<_> = serde_json::from_value(fixture["sources"].take()).unwrap();
    let resolved = store
        .resolve_sources(&sources, Some("backfill"), None)
        .unwrap();
    let entries = store.entries().unwrap();
    let replace = |v: &mut Value| *v = json!(resolved[v.as_u64().unwrap() as usize].id.unwrap());
    for c in fixture["candidates"].as_array_mut().unwrap() {
        for id in c["draft"]["source_refs"].as_array_mut().unwrap() {
            replace(id)
        }
        for p in c["participants"].as_array_mut().unwrap() {
            replace(&mut p["source_ref"])
        }
        if let Some(row) = entries
            .iter()
            .find(|r| json!(r.value.title) == c["draft"]["title"])
        {
            c["action"] = json!("enrich");
            c["target_entry"] = json!(row.value.id);
            c["target_revision"] = json!(row.revision);
        }
    }
    let id = stage("create_backfill", fixture["scope"].take())["id"].clone();
    stage(
        "upsert_candidates",
        json!({"id":id,"candidates":fixture["candidates"]}),
    );
    for provider in ["github", "slack"] {
        stage(
            "update_backfill_progress",
            json!({"id":id,"progress":{"provider":provider,"month":"2026-12","status":"complete","detail":"Synthetic preview data"}}),
        );
    }
    stage("finish_backfill", json!({"id":id}));
    println!("/backfill/{}", id.as_str().unwrap());
}
