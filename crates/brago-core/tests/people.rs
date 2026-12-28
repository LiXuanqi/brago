use brago_core::{
    backup,
    entry::Actor,
    people::Person,
    ports::{Error, Journal, Reports, Store},
    reviews,
    service::{Profile, Service},
    storage::LocalStore,
};
use serde_json::{from_value, json};
use uuid::Uuid;

#[test]
fn identity_keys_are_workspace_scoped_and_revision_checked() {
    let dir = tempfile::tempdir().unwrap();
    let store = LocalStore::init(dir.path(), "work").unwrap();
    let mut maya: Person = from_value(json!({"name":"Maya","identities":[
    {"provider":"email","value":"Maya@example.org"},
    {"provider":"slack","workspace":"T1","value":"U123","handle":"maya"},
    {"provider":"github","value":"123","handle":"mayac"}
    ]}))
    .unwrap();
    store.save_person(&maya, None).unwrap();
    let revision = store.people(&mut vec![]).unwrap().remove(0).revision;
    for account in [
        json!({"provider":"email","value":"maya@example.org"}),
        json!({"provider":"github","value":"00123"}),
        json!({"provider":"slack","workspace":"t1","value":"u123"}),
    ] {
        let duplicate: Person = from_value(json!({"name":"Other","identities":[account]})).unwrap();
        assert_eq!(
            store.save_person(&duplicate, None),
            Err(Error::InvalidInput)
        );
    }
    let other:Person=from_value(json!({"name":"Maya","identities":[{"provider":"slack","workspace":"T2","value":"U123","handle":"maya"},{"provider":"github","value":"","handle":"mayac"}]})).unwrap();
    store.save_person(&other, None).unwrap();
    maya.name = "Maya Chen".into();
    maya.identities[2].handle = "newname".into();
    store.save_person(&maya, Some(&revision)).unwrap();
    assert_eq!(
        store.save_person(&maya, Some(&revision)),
        Err(Error::Conflict)
    );
    assert_eq!(store.person_name(maya.id).unwrap(), "Maya Chen");
    let dest = dir.path().join("copy");
    backup::restore(&dest, &backup::export(&store).unwrap()).unwrap();
    assert_eq!(
        LocalStore::open(&dest)
            .unwrap()
            .people(&mut vec![])
            .unwrap()
            .len(),
        2
    );
}

#[test]
fn peer_drafts_are_isolated_and_track_only_the_subjects_note() {
    let dir = tempfile::tempdir().unwrap();
    let store = LocalStore::init(dir.path(), "work").unwrap();
    let owner = Service::owner(store.clone());
    let agent = Service::new(
        store.clone(),
        Actor::Agent {
            name: "codex".into(),
        },
        Profile::Assistant,
    );
    let maya: Person = from_value(json!({"name":"Maya"})).unwrap();
    let alex: Person = from_value(json!({"name":"Alex"})).unwrap();
    for p in [&maya, &alex] {
        store.save_person(p, None).unwrap()
    }
    let create = |links| {
        from_value(
            json!({"content":"My own contribution","date":"2026-12-02","collaborators":links}),
        )
        .unwrap()
    };
    let links = json!([{"person":maya.id,"contribution":"Maya tested rollback."},{"person":alex.id,"contribution":"Alex ran load tests."}]);
    assert_eq!(
        agent.create(create(links.clone())).unwrap_err(),
        Error::PermissionDenied
    );
    for invalid in [
        json!([{"person":maya.id},{"person":maya.id}]),
        json!([{"person":Uuid::now_v7()}]),
    ] {
        assert_eq!(
            owner.create(create(invalid)).unwrap_err(),
            Error::InvalidInput
        );
    }
    let id = owner.create(create(links)).unwrap().id;
    assert!(agent.get(id).unwrap().value.collaborators.is_empty());
    let empty = owner.create(create(json!([{"person":maya.id}]))).unwrap();
    let generate = |ids| {
        reviews::generate(&store,from_value(json!({"purpose":"peer_review","peer_id":maya.id,"from":"2026-12-01","to":"2026-12-31","entry_ids":ids})).unwrap())
    };
    assert!(generate(vec![empty.id]).is_err());
    let draft = generate(vec![]).unwrap();
    store.save_report(&draft, None).unwrap();
    let draft = store.load_report(draft.id).unwrap().value;
    assert_eq!(draft.peer_id, Some(maya.id));
    assert_eq!(
        reviews::render(&store, &draft, true).unwrap(),
        "# Peer review — Maya\n\nMaya tested rollback.\n"
    );
    let mut row = owner.get(id).unwrap();
    row.value.collaborators[1].contribution = "Alex led rollout".into();
    store.replace(&row.value, &row.revision).unwrap();
    assert!(reviews::check(&store, &draft).unwrap().issues.is_empty());
    let mut row = owner.get(id).unwrap();
    row.value.collaborators[0].contribution =
        "Maya proposed rollback.\nShe wrote the guide.".into();
    store.replace(&row.value, &row.revision).unwrap();
    assert_eq!(reviews::render(&store, &draft, false), Err(Error::Conflict));
    let row = owner.get(id).unwrap();
    owner.edit(id, &row.revision, create(json!([]))).unwrap();
    assert!(generate(vec![id]).is_err());
    assert!(
        reviews::check(&store, &draft)
            .unwrap()
            .review_token
            .is_none()
    );
}
