//! Persisted records. These types are not untrusted create requests.
use chrono::{DateTime, NaiveDate, Utc};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorkspaceConfig {
    pub schema_version: u32,
    pub id: Uuid,
    pub name: String,
    pub created_at: DateTime<Utc>,
}

/// Optional metadata. Entry project slugs exist independently of this document.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Project {
    pub id: String,
    pub name: Option<String>,
    pub status: Option<String>,
    pub start_date: Option<NaiveDate>,
    pub end_date: Option<NaiveDate>,
    #[serde(default)]
    pub repositories: Vec<String>,
    #[serde(default)]
    pub tags: Vec<String>,
    pub content: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Unreviewed,
    Confirmed,
    Dismissed,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Actor {
    Human,
    Agent { name: String },
}

/// Digests only. Keys are scoped by caller and operation, never raw request IDs.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RequestRecord {
    pub digest: String,
    pub evidence_id: Option<Uuid>,
}

/// The Markdown body maps to content. Only metadata goes in frontmatter.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Entry {
    pub schema_version: u32,
    pub id: Uuid,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub request_history: BTreeMap<String, RequestRecord>,
    pub date: NaiveDate,
    pub end_date: Option<NaiveDate>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    pub created_by: Actor,
    pub title: Option<String>,
    pub content: String,
    #[serde(default)]
    pub projects: Vec<String>,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub collaborators: Vec<crate::people::Collaborator>,
    #[serde(default)]
    pub sources: Vec<Uuid>,
    #[serde(default)]
    pub source_refs: Vec<Uuid>,
    #[serde(default)]
    pub evidence: Vec<crate::evidence::Evidence>,
    pub status: Status,
    #[serde(default)]
    pub highlight: bool,
}

impl Entry {
    /// Inclusive work dates. Backfilled entries keep their original period.
    pub fn overlaps(&self, from: NaiveDate, to: NaiveDate) -> bool {
        let end = self.end_date.unwrap_or(self.date);
        from <= to && self.date <= end && self.date <= to && end >= from
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backfilled_entry_keeps_both_project_links_and_inclusive_dates() {
        let mut entry: Entry = serde_json::from_value(serde_json::json!({
            "schema_version": 1, "id": "0195a808-7e12-7ab3-89cd-123456789abc",
            "date": "2026-03-31", "projects": ["payments", "platform"],
            "content": "Retry rollout", "created_by": {"type": "human"},
            "created_at": "2026-06-01T00:00:00Z", "updated_at": "2026-06-01T00:00:00Z",
            "status": "confirmed"
        }))
        .unwrap();
        let april = NaiveDate::from_ymd_opt(2026, 4, 1).unwrap();
        assert!(entry.overlaps(entry.date, entry.date));
        assert!(!entry.overlaps(april, april));
        entry.end_date = Some(april);
        assert!(entry.overlaps(april, april));
        assert!(!entry.overlaps(april, entry.date));
        assert_eq!(entry.projects, ["payments", "platform"]);
        assert!(!entry.highlight);
    }
}
