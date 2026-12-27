use brago_core::{
    backup,
    entry::Status,
    evidence::{Export, Material},
    ports::{Error, Reports, Store},
    report::{Purpose, Report},
    reviews::{self, Generate},
    storage::LocalStore,
};
use std::{fs, path::Path};
use tempfile::{TempDir, tempdir};
use walkdir::WalkDir;

fn workspace() -> (TempDir, LocalStore) {
    let tmp = tempdir().unwrap();
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/work");
    for node in WalkDir::new(&root) {
        let node = node.unwrap();
        let relative = node.path().strip_prefix(&root).unwrap();
        if node.file_type().is_file() {
            let dest = tmp.path().join(relative);
            fs::create_dir_all(dest.parent().unwrap()).unwrap();
            fs::copy(node.path(), dest).unwrap();
        }
    }
    let store = LocalStore::open(tmp.path()).unwrap();
    (tmp, store)
}

fn request() -> Generate {
    serde_json::from_str(r#"{"from":"2026-03-01","to":"2026-03-31"}"#).unwrap()
}

fn draft(store: &LocalStore) -> Report {
    reviews::generate(store, request()).unwrap()
}

#[test]
fn defaults_match_expected_output_and_ignore_private_feedback() {
    let (_tmp, store) = workspace();
    let mut report = draft(&store);
    assert_eq!(report.citations.len(), 6); // four PRs, one feedback item, one personal account
    report.citations.reverse();
    let expected = include_str!("../../../fixtures/review.md").replace("\r\n", "\n");
    assert_eq!(store.preview_markdown(&report).unwrap(), expected);
    assert_eq!(reviews::render(&store, &report, true).unwrap(), expected);
    let mut input = request();
    input.purpose = Purpose::PromotionPacket;
    let promotion = reviews::generate(&store, input).unwrap();
    assert!(
        store
            .preview_markdown(&promotion)
            .unwrap()
            .contains("## Payment retry")
    );
}

#[test]
fn changed_statement_requires_recheck_and_stale_saves_fail() {
    let (_tmp, store) = workspace();
    let report = draft(&store);
    store.save_report(&report, None).unwrap();
    let saved = store.load_report(report.id).unwrap();
    let mut edited = saved.value;
    edited.content = edited.content.replace("mentored", "supported");
    let check = reviews::check(&store, &edited).unwrap();
    assert_eq!(check.issues.len(), 1);
    let token = check.review_token.unwrap();
    assert_eq!(store.preview_markdown(&edited), Err(Error::Conflict));
    reviews::review(&store, &mut edited, &token).unwrap();
    store.save_report(&edited, Some(&saved.revision)).unwrap();
    assert_eq!(
        store.save_report(&report, Some(&saved.revision)),
        Err(Error::Conflict)
    );
    assert_eq!(store.load_report(report.id).unwrap().value.version, 2);
    assert_eq!(reviews::list(&store).unwrap().len(), 1);
    edited.content.push_str("uncited");
    assert_eq!(
        reviews::review(&store, &mut edited, &token),
        Err(Error::InvalidInput)
    );
}

#[test]
fn only_the_replaced_attachment_needs_rechecking() {
    let (tmp, store) = workspace();
    let mut retry = store
        .entries()
        .unwrap()
        .into_iter()
        .find(|e| !e.value.evidence.is_empty())
        .unwrap();
    let image = retry
        .value
        .evidence
        .iter_mut()
        .find(|ev| matches!(ev.detail.material, Material::Image { .. }))
        .unwrap();
    image.status = Status::Confirmed;
    image.export = Export::Embed;
    let image_id = image.id;
    retry.value.evidence[0].export = Export::Link;
    store.replace(&retry.value, &retry.revision).unwrap();
    let report = draft(&store);
    assert!(!store.preview_markdown(&report).unwrap().contains("https"));
    let opt_in = reviews::render(&store, &report, true).unwrap();
    assert!(opt_in.contains("https://example.org/pull/101"));
    assert!(opt_in.contains("data:image/png;base64,"));
    assert!(!opt_in.contains("PRIVATE_SLACK_SENTINEL"));
    let checked = reviews::check(&store, &report).unwrap();
    let token = checked.review_token.unwrap();
    fs::write(tmp.path().join("attachments/chart.png"), b"new bytes").unwrap();
    let mut report = report;
    assert_eq!(
        reviews::review(&store, &mut report, &token),
        Err(Error::Conflict)
    );
    let changed = reviews::check(&store, &report).unwrap();
    assert_ne!(checked.attachment_digests, changed.attachment_digests);
    assert_eq!(checked.entry_revisions, changed.entry_revisions);
    let issues = changed.issues;
    assert_eq!(issues.len(), 1);
    let expected = report
        .citations
        .iter()
        .find(|c| c.evidence_id == Some(image_id))
        .unwrap();
    assert_eq!(issues[0].citation_id, expected.id);
    assert_eq!(store.preview_markdown(&report), Err(Error::Conflict));
}

#[test]
fn selected_summary_replaces_source_prose_but_preserves_original_citations() {
    let (_tmp, store) = workspace();
    let mut summary = store
        .entries()
        .unwrap()
        .into_iter()
        .find(|e| !e.value.sources.is_empty())
        .unwrap();
    let source_id = summary.value.sources[0];
    let mut input = request();
    input.entry_ids = vec![summary.value.id, source_id, source_id];
    assert!(matches!(
        reviews::generate(
            &store,
            Generate {
                entry_ids: input.entry_ids.clone(),
                ..request()
            }
        ),
        Err(Error::Conflict)
    ));
    summary.value.status = Status::Confirmed;
    summary.value.content = "My retry rollout.".to_string();
    store.replace(&summary.value, &summary.revision).unwrap();
    let mut report = reviews::generate(&store, input).unwrap();
    assert_eq!(
        store.preview_markdown(&report).unwrap(),
        "# Self review\n\nMy retry rollout.\n"
    );
    assert!(
        report
            .citations
            .iter()
            .any(|c| c.entry_id == source_id && c.evidence_id.is_some())
    );
    let mut source = store.load(source_id).unwrap();
    let token = reviews::check(&store, &report)
        .unwrap()
        .review_token
        .unwrap();
    source.value.status = Status::Dismissed;
    store.replace(&source.value, &source.revision).unwrap();
    assert_eq!(store.preview_markdown(&report), Err(Error::Conflict));
    assert_eq!(
        reviews::review(&store, &mut report, &token),
        Err(Error::Conflict)
    );
}

#[test]
fn backup_roundtrip_excludes_credentials_and_preserves_citations() {
    let (tmp, store) = workspace();
    let report = draft(&store);
    store.save_report(&report, None).unwrap();
    fs::write(tmp.path().join(".brago/token"), "never share").unwrap();
    let backup = backup::export(&store).unwrap();
    let restored = tempdir().unwrap();
    backup::restore(restored.path(), &backup).unwrap();
    assert!(!restored.path().join(".brago/token").exists());
    let other = LocalStore::open(restored.path()).unwrap();
    assert_eq!(store.config.id, other.config.id);
    assert_eq!(
        store.attachment("attachments/chart.png"),
        other.attachment("attachments/chart.png")
    );
    let restored_report = other.load_report(report.id).unwrap();
    assert_eq!(
        other.preview_markdown(&restored_report.value),
        store.preview_markdown(&report)
    );
    assert_eq!(
        backup::restore(restored.path(), &backup),
        Err(Error::Conflict)
    );
}

#[test]
fn restore_rejects_traversal_and_corrupt_bytes_without_writing_destination() {
    let (_tmp, store) = workspace();
    let mut archive: serde_json::Value =
        serde_json::from_slice(&backup::export(&store).unwrap()).unwrap();
    let root = tempdir().unwrap();
    let dest = root.path().join("restored");
    let last = archive["files"].as_array_mut().unwrap().last_mut().unwrap();
    last["path"] = "entries/../../outside.md".into();
    assert_eq!(
        backup::restore(&dest, &serde_json::to_vec(&archive).unwrap()),
        Err(Error::PermissionDenied)
    );
    assert!(!root.path().join("outside.md").exists());
    let last = archive["files"].as_array_mut().unwrap().last_mut().unwrap();
    last["path"] = "entries/inside.md".into();
    last["digest"] = "bad".into();
    assert_eq!(
        backup::restore(&dest, &serde_json::to_vec(&archive).unwrap()),
        Err(Error::InvalidInput)
    );
    assert!(!dest.exists());
}

#[cfg(unix)]
#[test]
fn no_symlink_escape_for_report_or_backup() {
    let (tmp, store) = workspace();
    let other = tempdir().unwrap();
    std::os::unix::fs::symlink(other.path(), tmp.path().join("reports")).unwrap();
    assert_eq!(
        store.save_report(&draft(&store), None),
        Err(Error::PermissionDenied)
    );
    assert_eq!(backup::export(&store), Err(Error::PermissionDenied));
    assert_eq!(fs::read_dir(other.path()).unwrap().count(), 0);
}

#[test]
fn pasted_prose_does_not_republish_private_evidence() {
    let (_tmp, store) = workspace();
    let mut report = draft(&store);
    report.title = "PRIVATE_SLACK_SENTINEL".into();
    report.content.insert_str(
        0,
        "PRIVATE_SLACK_SENTINEL https://internal.example.org attachments/chart.png ",
    );
    let token = reviews::check(&store, &report)
        .unwrap()
        .review_token
        .unwrap();
    reviews::review(&store, &mut report, &token).unwrap();
    for opt_in in [false, true] {
        let output = reviews::render(&store, &report, opt_in).unwrap();
        assert!(!output.contains("PRIVATE_SLACK_SENTINEL"));
        assert!(!output.contains("internal.example.org"));
        assert!(!output.contains("chart.png"));
    }
}

#[test]
fn invalid_draft_is_isolated_and_preserved() {
    let (tmp, store) = workspace();
    let report = draft(&store);
    store.save_report(&report, None).unwrap();
    let broken = uuid::Uuid::now_v7();
    let path = tmp.path().join(format!("reports/{broken}.md"));
    fs::write(&path, "broken").unwrap();
    assert_eq!(reviews::list(&store).unwrap().len(), 1);
    assert!(matches!(
        store.load_report(broken),
        Err(Error::InvalidInput)
    ));
    assert_eq!(fs::read_to_string(path).unwrap(), "broken");
}

#[test]
fn review_rejects_a_source_changed_after_check_without_partially_approving() {
    let (_tmp, store) = workspace();
    let mut report = draft(&store);
    report.content = report.content.replace("implemented", "shipped");
    let check = reviews::check(&store, &report).unwrap();
    let token = check.review_token.unwrap();
    let original = serde_json::to_value(&report).unwrap();
    let id = report.citations.last().unwrap().entry_id;
    let mut row = store.load(id).unwrap();
    assert_eq!(check.entry_revisions[&id], row.revision);
    row.value.content = "I mentored two teammates.".into();
    store.replace(&row.value, &row.revision).unwrap();

    assert_eq!(
        reviews::review(&store, &mut report, &token),
        Err(Error::Conflict)
    );
    assert_eq!(serde_json::to_value(&report).unwrap(), original);
    assert_eq!(store.preview_markdown(&report), Err(Error::Conflict));

    report.content = report.content.replace("a teammate", "two teammates");
    let fresh = reviews::check(&store, &report).unwrap();
    assert_ne!(check.entry_revisions[&id], fresh.entry_revisions[&id]);
    reviews::review(&store, &mut report, &fresh.review_token.unwrap()).unwrap();
    assert!(
        store
            .preview_markdown(&report)
            .unwrap()
            .contains("two teammates")
    );
}

#[test]
fn review_is_bound_to_the_draft_and_current_evidence() {
    let (_tmp, store) = workspace();
    let mut report = draft(&store);
    let token = reviews::check(&store, &report)
        .unwrap()
        .review_token
        .unwrap();
    report.content = report.content.replace("mentored", "managed");
    assert_eq!(
        reviews::review(&store, &mut report, &token),
        Err(Error::Conflict)
    );

    let token = reviews::check(&store, &report)
        .unwrap()
        .review_token
        .unwrap();
    let c = report
        .citations
        .iter()
        .find(|c| c.evidence_id.is_some())
        .unwrap();
    let mut row = store.load(c.entry_id).unwrap();
    row.value
        .evidence
        .iter_mut()
        .find(|ev| Some(ev.id) == c.evidence_id)
        .unwrap()
        .detail
        .note = Some("Incorrect benchmark".into());
    store.replace(&row.value, &row.revision).unwrap();
    assert_eq!(
        reviews::review(&store, &mut report, &token),
        Err(Error::Conflict)
    );
}
