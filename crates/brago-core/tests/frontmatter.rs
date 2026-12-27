use brago_core::{
    entry::{Project, Status},
    ports::{Curation, Journal, Reports, Store},
    reviews,
    service::Service,
    storage::LocalStore,
};
use std::fs;
use tempfile::tempdir;

const EXTENSION: &str = "# 手工备注\ncustom_cost: 4321  # in cents\ncustom_details:\n  owners: ['Dev', 'Ops']\n  context: |-\n    line 1\n    # literal";
fn decorate(text: &str) -> String {
    text.replacen("---\n", &format!("---\n{EXTENSION}\n"), 1)
}

#[test]
fn highlighting_then_editing_preserves_extra_fields_comments_and_crlf() {
    let tmp = tempdir().unwrap();
    let store = LocalStore::init(tmp.path(), "work").unwrap();
    let journal = Service::owner(store.clone());
    let request = serde_json::from_str(
        r#"{"content":"Worked on payment retries","request_id":"feature-123"}"#,
    )
    .unwrap();
    let id = journal.create(request).unwrap().id;
    let (path, _) = store.scan().unwrap().entries.remove(&id).unwrap();
    let raw = decorate(&store.raw(id).unwrap())
        .replace("highlight: false", "highlight: false # select for review")
        .replace("status: confirmed", "status: confirmed # checked")
        .replace('\n', "\r\n");
    fs::write(&path, &raw).unwrap();
    journal
        .set_highlight(id, &store.load(id).unwrap().revision, true)
        .unwrap();
    let highlighted = store.raw(id).unwrap();
    assert!(highlighted.contains(&EXTENSION.replace('\n', "\r\n")));
    assert!(highlighted.contains("highlight: true # select for review"));
    assert!(highlighted.contains("status: confirmed # checked"));
    assert!(highlighted.ends_with("---\r\nWorked on payment retries\r\n"));
    let edit = serde_json::from_str(
        r#"{"content":"Edited body","title":"A: B # C","tags":["中文","test"]}"#,
    )
    .unwrap();
    journal
        .edit(id, &store.load(id).unwrap().revision, edit)
        .unwrap();
    let edited = store.raw(id).unwrap();
    assert!(edited.contains(&EXTENSION.replace('\n', "\r\n")));
    assert!(edited.ends_with("---\r\nEdited body\r\n"));
    assert_eq!(
        store.load(id).unwrap().value.title.as_deref(),
        Some("A: B # C")
    );
}

#[test]
fn evidence_changes_keep_nested_annotations() {
    let tmp = tempdir().unwrap();
    let store = LocalStore::init(tmp.path(), "work").unwrap();
    let journal = Service::owner(store.clone());
    let request = serde_json::from_str(
        r#"{"content":"Implemented","evidence":[{"kind":"text","excerpt":"Approved"}]}"#,
    )
    .unwrap();
    let id = journal.create(request).unwrap().id;
    let (path, row) = store.scan().unwrap().entries.remove(&id).unwrap();
    let raw = store
        .raw(id)
        .unwrap()
        .replace("excerpt: Approved", "excerpt: Approved # original words");
    fs::write(path, &raw).unwrap();
    journal
        .review_evidence(
            id,
            row.value.evidence[0].id,
            &store.load(id).unwrap().revision,
            Status::Dismissed,
        )
        .unwrap();
    journal
        .append_evidence(
            id,
            &store.load(id).unwrap().revision,
            serde_json::from_str(r#"{"kind":"link","url":"https://example.org/2"}"#).unwrap(),
            Some("request-2"),
        )
        .unwrap();
    assert!(
        store
            .raw(id)
            .unwrap()
            .contains("excerpt: Approved # original words")
    );
    assert_eq!(store.load(id).unwrap().value.evidence.len(), 2);
}

#[test]
fn project_and_report_updates_preserve_custom_metadata() {
    let tmp = tempdir().unwrap();
    let store = LocalStore::init(tmp.path(), "work").unwrap();
    let project: Project = serde_json::from_str(r#"{"id":"work","content":"Goal"}"#).unwrap();
    store.save_project(&project, None).unwrap();
    let path = tmp.path().join("projects/work.md");
    fs::write(&path, decorate(&fs::read_to_string(&path).unwrap())).unwrap();
    let mut doc = store.project_docs().unwrap().pop().unwrap();
    doc.value.name = Some("New name".into());
    store.save_project(&doc.value, Some(&doc.revision)).unwrap();
    assert!(fs::read_to_string(&path).unwrap().contains(EXTENSION));
    let request = serde_json::from_str(r#"{"content":"Test","date":"2026-05-01"}"#).unwrap();
    Service::owner(store.clone()).create(request).unwrap();
    let report = reviews::generate(
        &store,
        serde_json::from_str(r#"{"from":"2026-01-01","to":"2026-06-01"}"#).unwrap(),
    )
    .unwrap();
    store.save_report(&report, None).unwrap();
    let path = tmp.path().join("reports").join(format!("{}.md", report.id));
    fs::write(&path, decorate(&fs::read_to_string(&path).unwrap())).unwrap();
    let mut doc = store.load_report(report.id).unwrap();
    doc.value.title = "Quarterly".into();
    store.save_report(&doc.value, Some(&doc.revision)).unwrap();
    assert!(fs::read_to_string(&path).unwrap().contains(EXTENSION));
    assert_eq!(store.load_report(report.id).unwrap().value.version, 2);
}

#[test]
fn unsafe_rewrite_does_not_modify_the_original_file() {
    let tmp = tempdir().unwrap();
    let store = LocalStore::init(tmp.path(), "work").unwrap();
    let journal = Service::owner(store.clone());
    let request = serde_json::from_str(r#"{"content":"Works"}"#).unwrap();
    let id = journal.create(request).unwrap().id;
    let (path, _) = store.scan().unwrap().entries.remove(&id).unwrap();
    let raw = store.raw(id).unwrap().replace(
        "highlight: false",
        "highlight: &flag false\ncustom_flag: *flag",
    );
    fs::write(&path, &raw).unwrap();
    let rev = store.load(id).unwrap().revision;
    assert!(journal.set_highlight(id, &rev, true).is_err());
    assert_eq!(fs::read_to_string(&path).unwrap(), raw);
}
