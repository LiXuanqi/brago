//! Offline sample data shared by the disposable demo and the fixture example.
/// Example scan used by adapter tests.
pub const BACKFILL_FIXTURE: &str = include_str!("../fixtures/backfill.json");

use crate::{
    backfill::invoke,
    entry::{Actor, Entry},
    people::Person,
    ports::{Error, Reports, Store},
    report::Purpose,
    reviews::{Generate, generate},
    service::{Profile, Service},
    storage::{LocalStore, decode},
};
use Error::InvalidInput;
use chrono::{Days, NaiveDate, TimeDelta};
use serde_json::{Value, json};
use uuid::Uuid;

const PEOPLE: [&str; 3] = [
    include_str!("../fixtures/peer-review/people/25072679-ff04-5e27-b131-857fa3603528.md"),
    include_str!("../fixtures/peer-review/people/93f98217-6ded-5d29-a8f1-cc853623c66d.md"),
    include_str!("../fixtures/peer-review/people/db79de33-b562-58de-a7ce-5ce47c81c1b8.md"),
];
const ENTRIES: [&str; 5] = [
    include_str!("../fixtures/peer-review/entries/2026/2026-12-12.md"),
    include_str!("../fixtures/peer-review/entries/2026/2026-12-24.md"),
    include_str!("../fixtures/peer-review/entries/2026/2026-12-26.md"),
    include_str!("../fixtures/peer-review/entries/2026/2026-12-27.md"),
    include_str!("../fixtures/peer-review/entries/2026/2026-12-28.md"),
];

pub fn seed(store: &LocalStore, today: NaiveDate) -> Result<(), Error> {
    if store.config.name != "demo"
        || !store.entries()?.is_empty()
        || !store.people(&mut vec![])?.is_empty()
    {
        return Err(InvalidInput);
    }
    let shift = today - NaiveDate::from_ymd_opt(2026, 12, 28).ok_or(InvalidInput)?;
    let mut peer = None;
    for raw in PEOPLE {
        let person: Person = decode(raw)?;
        if person.name == "Maya Chen" {
            peer = Some(person.id)
        }
        store.save_person(&person, None)?;
    }
    for raw in ENTRIES {
        let mut entry: Entry = decode(raw)?;
        entry.date += shift;
        entry.created_at += shift;
        entry.updated_at += shift;
        for item in &mut entry.evidence {
            item.created_at += shift
        }
        store.insert(&entry)?;
    }
    for (purpose, peer_id) in [(Purpose::SelfReview, None), (Purpose::PeerReview, peer)] {
        let report = generate(
            store,
            Generate {
                purpose,
                peer_id,
                from: today - Days::new(27),
                to: today,
                title: None,
                entry_ids: vec![],
            },
        )?;
        store.save_report(&report, None)?;
    }
    stage(store, shift)?;
    Ok(())
}

pub fn stage(store: &LocalStore, shift: TimeDelta) -> Result<Uuid, Error> {
    if store.config.name != "demo" {
        return Err(InvalidInput);
    }
    let mut fixture: Value = serde_json::from_str(include_str!("../fixtures/backfill-people.json"))
        .map_err(|_| InvalidInput)?;
    let agent = Service::new(
        store.clone(),
        Actor::Agent {
            name: "demo".into(),
        },
        Profile::ReadOnly,
    );
    let call = |action, args| invoke(store, Some(&agent), action, args);
    let sources: Vec<_> =
        serde_json::from_value(fixture["sources"].take()).map_err(|_| InvalidInput)?;
    let resolved = store.resolve_sources(&sources, Some("backfill"), None)?;
    let entries = store.entries()?;
    let replace = |v: &mut Value| -> Result<(), Error> {
        let idx = v.as_u64().ok_or(InvalidInput)? as usize;
        *v = json!(resolved.get(idx).and_then(|r| r.id).ok_or(InvalidInput)?);
        Ok(())
    };
    let move_date = |v: &mut Value| -> Result<(), Error> {
        let date: NaiveDate = serde_json::from_value(v.take()).map_err(|_| InvalidInput)?;
        *v = json!(date + shift);
        Ok(())
    };
    move_date(&mut fixture["scope"]["from"])?;
    move_date(&mut fixture["scope"]["to"])?;
    for c in fixture["candidates"].as_array_mut().ok_or(InvalidInput)? {
        move_date(&mut c["draft"]["date"])?;
        for id in c["draft"]["source_refs"]
            .as_array_mut()
            .ok_or(InvalidInput)?
        {
            replace(id)?
        }
        for p in c["participants"].as_array_mut().ok_or(InvalidInput)? {
            replace(&mut p["source_ref"])?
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
    let scope = fixture["scope"].take();
    let from = scope["from"].as_str().ok_or(InvalidInput)?[..7].to_string();
    let to = scope["to"].as_str().ok_or(InvalidInput)?[..7].to_string();
    let id: Uuid = serde_json::from_value(call("create_backfill", scope)?["id"].clone())
        .map_err(|_| InvalidInput)?;
    call(
        "upsert_candidates",
        json!({"id":id,"candidates":fixture["candidates"]}),
    )?;
    for provider in ["github", "slack"] {
        for month in std::collections::BTreeSet::from([&from, &to]) {
            call(
                "update_backfill_progress",
                json!({"id":id,"progress":{"provider":provider,"month":month,"status":"complete","detail":"Synthetic preview data"}}),
            )?;
        }
    }
    call("finish_backfill", json!({"id":id}))?;
    Ok(id)
}
