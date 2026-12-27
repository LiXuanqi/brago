use brago_core::{
    evidence::{Access, Export},
    ports::Journal,
    reviews,
    service::Service,
    storage::LocalStore,
};
use serde_json::json;

#[test]
fn authorizing_an_excerpt_never_includes_the_image() {
    let temp = tempfile::tempdir().unwrap();
    let store = LocalStore::init(temp.path(), "work").unwrap();
    let path = store
        .import_file(
            "chart.png",
            include_bytes!("../../../fixtures/work/attachments/chart.png"),
        )
        .unwrap();
    let journal = Service::owner(store.clone());
    let receipt = journal
        .create(
            serde_json::from_value(json!({
                "content": "Reviewed the rollout",
                "date": "2026-01-01",
                "evidence": [{"kind":"image","path":path,"excerpt":"Approved caption"}]
            }))
            .unwrap(),
        )
        .unwrap();
    for (policy, caption, image) in [
        (Export::ReferenceOnly, false, false),
        (Export::Embed, true, false),
        (Export::Excerpt, true, false),
        (Export::Image, false, true),
    ] {
        let current = journal.get(receipt.id).unwrap();
        journal
            .share_evidence(
                receipt.id,
                current.value.evidence[0].id,
                &current.revision,
                Access::Private,
                policy,
            )
            .unwrap();
        let report = reviews::generate(
            &store,
            serde_json::from_value(json!({
                "from":"2026-01-01","to":"2026-01-01"
            }))
            .unwrap(),
        )
        .unwrap();
        for include in [false, true] {
            let md = reviews::render(&store, &report, include).unwrap();
            assert_eq!(md.contains("Approved caption"), include && caption);
            assert_eq!(md.contains("data:image/png;base64,"), include && image);
        }
    }
}
