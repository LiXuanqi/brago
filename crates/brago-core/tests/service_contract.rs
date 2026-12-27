use brago_core::{
    entry::{Actor, Status},
    evidence::{Access, EvidenceInput, Export},
    ports::{CreateEntry, Curation, Error, Journal, Query, Store},
    service::{Profile, Service},
    storage::LocalStore,
};
use serde_json::{from_value, json};

fn request(content: &str) -> CreateEntry {
    from_value(json!({"content":content, "projects":["payments"]})).unwrap()
}

fn as_agent(store: &LocalStore, profile: Profile) -> Service<LocalStore> {
    Service::new(
        store.clone(),
        Actor::Agent {
            name: "integration".into(),
        },
        profile,
    )
}

#[test]
fn capture_is_write_only_and_retries_survive_reopen() {
    let dir = tempfile::tempdir().unwrap();
    let store = LocalStore::init(dir.path(), "work").unwrap();
    let agent = as_agent(&store, Profile::Capture);
    let mut input = request("Implemented retry");
    input.request_id = Some("do-not-persist-me".into());
    let first = agent.create(input.clone()).unwrap();
    assert!(first.created);
    assert_eq!(first.status, Status::Unreviewed);
    assert!(!store.raw(first.id).unwrap().contains("do-not-persist-me"));
    assert!(matches!(agent.get(first.id), Err(Error::PermissionDenied)));
    assert!(matches!(
        agent.list(Query::default()),
        Err(Error::PermissionDenied)
    ));
    assert_eq!(
        agent.classifications().unwrap_err(),
        Error::PermissionDenied
    );
    assert_eq!(
        agent.set_status(first.id, "none", Status::Confirmed),
        Err(Error::PermissionDenied)
    );
    let mut forbidden = input.clone();
    forbidden.sources.push(first.id);
    assert_eq!(
        agent.create(forbidden).unwrap_err(),
        Error::PermissionDenied
    );

    let owner = Service::owner(store);
    let row = owner.get(first.id).unwrap();
    assert_eq!(
        owner.set_highlight(first.id, &row.revision, true),
        Err(Error::InvalidInput)
    );
    owner
        .set_status(first.id, &row.revision, Status::Confirmed)
        .unwrap();
    let fresh = LocalStore::open(dir.path()).unwrap();
    let agent = as_agent(&fresh, Profile::Capture);
    let retry = agent.create(input.clone()).unwrap();
    assert!(!retry.created);
    assert_eq!(retry.id, first.id);
    assert_eq!(retry.status, Status::Unreviewed);
    input.content.push('!');
    assert_eq!(agent.create(input).unwrap_err(), Error::Conflict);
    assert_eq!(fresh.entries().unwrap().len(), 1);
}

#[test]
fn shared_evidence_requires_explicit_grant_independent_of_review() {
    let dir = tempfile::tempdir().unwrap();
    let store = LocalStore::init(dir.path(), "work").unwrap();
    let owner = Service::owner(store.clone());
    let agent = as_agent(&store, Profile::Assistant);
    let id = owner.create(request("Feature")).unwrap().id;
    let revision = agent.get(id).unwrap().revision;
    let ev: EvidenceInput =
        from_value(json!({"kind":"text","excerpt":"PRIVATE_SENTINEL","provider":"slack"})).unwrap();
    let added = agent
        .append_evidence(id, &revision, ev.clone(), Some("append"))
        .unwrap();
    let replay = agent
        .append_evidence(id, &revision, ev.clone(), Some("append"))
        .unwrap();
    assert_eq!(added.id, replay.id);
    assert!(!replay.created);
    assert_eq!(
        agent.append_evidence(id, &revision, ev, None).unwrap_err(),
        Error::Conflict
    );
    let row = owner.get(id).unwrap();
    assert_eq!(row.value.status, Status::Confirmed);
    assert_eq!(row.value.evidence[0].status, Status::Unreviewed);
    assert_eq!(row.value.evidence.len(), 1);
    owner
        .review_evidence(id, added.id, &row.revision, Status::Confirmed)
        .unwrap();
    let row = agent.get(id).unwrap();
    assert!(row.value.evidence.is_empty());
    assert!(row.value.request_history.is_empty());
    assert!(
        !serde_json::to_string(&row)
            .unwrap()
            .contains("PRIVATE_SENTINEL")
    );
    owner
        .share_evidence(
            id,
            added.id,
            &row.revision,
            Access::AgentAllowed,
            Export::ReferenceOnly,
        )
        .unwrap();
    assert_eq!(agent.get(id).unwrap().value.evidence.len(), 1);
    let revision = owner.get(id).unwrap().revision;
    owner
        .share_evidence(id, added.id, &revision, Access::Private, Export::Link)
        .unwrap();
    assert!(agent.get(id).unwrap().value.evidence.is_empty());
}

#[test]
fn cross_project_grants_cover_all_members_and_never_leak_source_ids() {
    let dir = tempfile::tempdir().unwrap();
    let store = LocalStore::init(dir.path(), "work").unwrap();
    let owner = Service::owner(store.clone());
    let reader = as_agent(&store, Profile::ReadOnly).scope(vec!["payments".into()]);
    let mut shared = request("Cross-team secret");
    shared.projects.push("infra".into());
    shared.tags.push("secret".into());
    let private = owner.create(shared).unwrap().id;
    let mut summary = request("Payment project");
    summary.sources.push(private);
    let public = owner.create(summary).unwrap().id;
    assert!(reader.get(public).unwrap().value.sources.is_empty());
    assert_eq!(reader.get(private).unwrap_err(), Error::EntryNotFound);
    assert_eq!(
        reader.create(request("nope")).unwrap_err(),
        Error::PermissionDenied
    );
    let query = Query {
        project: Some("payments".into()),
        keyword: Some("PROJECT".into()),
        ..Query::default()
    };
    let visible = reader.list(query).unwrap();
    assert_eq!(visible.len(), 1);
    assert_eq!(visible[0].id, public);
    let (projects, tags) = reader.classifications().unwrap();
    assert!(!projects.contains("infra") && !tags.contains("secret"));

    let mut cycle = request("Cycle");
    cycle.sources.push(public);
    let revision = owner.get(private).unwrap().revision;
    assert_eq!(
        owner.edit(private, &revision, cycle),
        Err(Error::InvalidInput)
    );
    let revision = owner.get(public).unwrap().revision;
    owner
        .set_status(public, &revision, Status::Dismissed)
        .unwrap();
    assert!(reader.list(Query::default()).unwrap().is_empty());
    assert_eq!(reader.get(public).unwrap_err(), Error::EntryNotFound);
}

#[test]
fn invalid_dates_unsafe_links_and_file_probes_are_rejected() {
    let dir = tempfile::tempdir().unwrap();
    let store = LocalStore::init(dir.path(), "work").unwrap();
    let writer = as_agent(&store, Profile::Assistant);
    let mut input: CreateEntry =
        from_value(json!({"date":"2026-03-20","end_date":"2026-03-19","content":"invalid range"}))
            .unwrap();
    assert_eq!(
        writer.create(input.clone()).unwrap_err(),
        Error::InvalidInput
    );
    input.end_date = None;
    input
        .evidence
        .push(from_value(json!({"kind":"link","url":"javascript:alert(0)"})).unwrap());
    assert_eq!(
        writer.create(input.clone()).unwrap_err(),
        Error::InvalidInput
    );
    input.evidence[0] =
        from_value(json!({"kind":"image","path":"attachments/does-not-exist.png"})).unwrap();
    assert_eq!(writer.create(input).unwrap_err(), Error::PermissionDenied);
}

#[test]
fn editing_preserves_provenance_and_filters_dates_by_overlap() {
    let dir = tempfile::tempdir().unwrap();
    let store = LocalStore::init(dir.path(), "work").unwrap();
    let owner = Service::owner(store.clone());
    let agent = as_agent(&store, Profile::Assistant);
    let initial: CreateEntry = from_value(json!({
        "content":"Implemented retry", "date":"2026-02-28", "request_id":"retry-feature",
        "evidence":[{"kind":"link","url":"https://example.org/pr/2"}]
    }))
    .unwrap();
    let id = agent.create(initial.clone()).unwrap().id;
    let old = owner.get(id).unwrap();
    let revised: CreateEntry = from_value(json!({
        "content":"Completed the retry policy", "end_date":"2026-03-04",
        "tags":["reliability", "reliability"]
    }))
    .unwrap();
    owner.edit(id, &old.revision, revised.clone()).unwrap();
    assert_eq!(owner.edit(id, &old.revision, revised), Err(Error::Conflict));
    let entry = owner.get(id).unwrap().value;
    assert_eq!(entry.status, Status::Unreviewed);
    assert_eq!(entry.created_by, old.value.created_by);
    assert_eq!(entry.created_at, old.value.created_at);
    assert_eq!(entry.evidence[0].id, old.value.evidence[0].id);
    assert_eq!(entry.tags, ["reliability"]);
    assert!(!agent.create(initial).unwrap().created);
    for (day, count) in [
        ("2026-02-27", 0),
        ("2026-02-28", 1),
        ("2026-03-01", 1),
        ("2026-03-04", 1),
        ("2026-03-05", 0),
    ] {
        let query = from_value(json!({"since":day,"until":day,"tag":"reliability"})).unwrap();
        assert_eq!(owner.list(query).unwrap().len(), count);
    }
}

#[test]
fn two_writers_cannot_form_a_cycle_with_individually_current_revisions() {
    let dir = tempfile::tempdir().unwrap();
    let first = LocalStore::init(dir.path(), "work").unwrap();
    let second = LocalStore::open(dir.path()).unwrap();
    let owner = Service::owner(first.clone());
    let a = owner.create(request("A")).unwrap().id;
    let b = owner.create(request("B")).unwrap().id;
    // Both writers finish reading before either acquires the write lock.
    let mut left = first.load(a).unwrap();
    let mut right = second.load(b).unwrap();
    left.value.sources.push(b);
    right.value.sources.push(a);
    first.replace(&left.value, &left.revision).unwrap();
    assert_eq!(
        second.replace(&right.value, &right.revision),
        Err(Error::InvalidInput)
    );
    assert!(first.load(b).unwrap().value.sources.is_empty());
}
