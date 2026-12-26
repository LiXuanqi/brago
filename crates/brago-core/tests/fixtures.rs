use brago_core::{
    entry::{Entry, Project, Status},
    evidence::{Access, Export, Material},
};
use serde::de::DeserializeOwned;
use serde_yaml_ng::Value;
use std::path::Path;

fn read<T: DeserializeOwned>(path: &str) -> T {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures");
    let file = std::fs::read_to_string(root.join(path))
        .unwrap()
        .replace("\r\n", "\n");
    let (meta, body) = file
        .strip_prefix("---\n")
        .unwrap()
        .split_once("\n---\n")
        .unwrap();
    let mut fields: Value = serde_yaml_ng::from_str(meta).unwrap();
    fields["content"] = Value::String(body.trim_end().into());
    serde_yaml_ng::from_value(fields).unwrap()
}

#[test]
fn two_workspaces_one_slug_and_one_feature_across_four_prs() {
    let project: Project = read("work/projects/payments.md");
    let retry: Entry = read("work/entries/2026/retry.md");
    let other: Entry = read("personal/entries/2026/other.md");
    assert_ne!(retry.id, other.id);
    assert_eq!(other.projects, [project.id]);
    assert_eq!(retry.projects, ["payments", "platform"]);
    assert_eq!(
        retry
            .evidence
            .iter()
            .filter(|e| matches!(e.detail.material, Material::Link { .. }))
            .count(),
        4
    );
    assert!(
        retry
            .evidence
            .iter()
            .all(|e| e.access == Access::Private && e.export == Export::ReferenceOnly)
    );
    assert_eq!(retry.status, Status::Confirmed);
    assert_eq!(retry.evidence[4].status, Status::Unreviewed);
    let summary: Entry = read("work/entries/2026/summary.md");
    assert_eq!(summary.sources, [retry.id]);
    assert_eq!(summary.status, Status::Unreviewed);
    let mentoring: Entry = read("work/entries/2026/mentoring.md");
    assert!(mentoring.evidence.is_empty());
}

#[test]
fn expected_review_uses_only_the_two_confirmed_statements() {
    let retry: Entry = read("work/entries/2026/retry.md");
    let mentoring: Entry = read("work/entries/2026/mentoring.md");
    let expected = include_str!("../../../fixtures/review.md").replace("\r\n", "\n");
    assert_eq!(
        expected,
        format!(
            "# Self review\n\n{}\n\n{}\n",
            retry.content, mentoring.content
        )
    );
}
