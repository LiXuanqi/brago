//! Evidence belongs to one entry. File paths are untrusted workspace-relative
//! references until storage validates containment, including symlinks.
use crate::entry::Status;
use chrono::{DateTime, NaiveDate, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Access {
    #[default]
    Private,
    AgentAllowed,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Export {
    #[default]
    ReferenceOnly,
    Link,
    Excerpt,
    Image,
    /// Legacy policy. An image with a caption was offered as "Allow excerpt".
    Embed,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Supports {
    Context,
    Contribution,
    Impact,
    Feedback,
    Collaboration,
    Decision,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Material {
    Link {
        url: String,
        excerpt: Option<String>,
    },
    Text {
        excerpt: String,
        url: Option<String>,
    },
    Image {
        path: String,
        url: Option<String>,
        excerpt: Option<String>,
    },
    File {
        path: String,
        url: Option<String>,
        excerpt: Option<String>,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Evidence {
    pub id: Uuid,
    pub created_at: DateTime<Utc>,
    pub status: Status,
    #[serde(default)]
    pub access: Access,
    #[serde(default)]
    pub export: Export,
    #[serde(flatten)]
    pub detail: EvidenceInput,
}

/// The caller supplies the material. The service owns identity and review state.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EvidenceInput {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_ref: Option<Uuid>,
    pub provider: Option<String>,
    pub title: Option<String>,
    pub date: Option<NaiveDate>,
    pub note: Option<String>,
    #[serde(default)]
    pub supports: Vec<Supports>,
    #[serde(flatten)]
    pub material: Material,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{from_value, json};

    #[test]
    fn sharing_requires_separate_grants() {
        let mut record = json!({
            "id":"0195a809-7e12-7ab3-89cd-123456789abc",
            "created_at":"2026-03-18T10:00:00Z","status":"unreviewed",
            "kind":"link","url":"https://example.org/pr/1"
        });
        let ev: Evidence = from_value(record.clone()).unwrap();
        assert_eq!(ev.access, Access::Private);
        assert_eq!(ev.export, Export::ReferenceOnly);
        record["access"] = json!("agent_allowed");
        assert_eq!(
            from_value::<Evidence>(record).unwrap().export,
            Export::ReferenceOnly
        );
    }

    #[test]
    fn reject_missing_payloads_and_policy_overrides() {
        for kind in ["image", "file", "text", "link"] {
            assert!(from_value::<EvidenceInput>(json!({"kind":kind})).is_err());
        }
        assert!(
            from_value::<EvidenceInput>(json!({
                "kind":"text","excerpt":"Thanks!","status":"confirmed"
            }))
            .is_err()
        );
    }
}
