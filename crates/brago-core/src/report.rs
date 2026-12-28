//! Internal report drafts. Never serialize this document as a public export.
use chrono::NaiveDate;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Purpose {
    SelfReview,
    PromotionPacket,
    PeerReview,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Report {
    pub schema_version: u32,
    pub id: Uuid,
    pub version: u32,
    pub title: String,
    pub purpose: Purpose,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub peer_id: Option<Uuid>,
    pub from: NaiveDate,
    pub to: NaiveDate,
    /// Markdown footnotes point to citation IDs, never array positions.
    pub content: String,
    pub citations: Vec<Citation>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Citation {
    pub id: Uuid,
    pub entry_id: Uuid,
    /// None denotes a first-person statement without external evidence.
    pub evidence_id: Option<Uuid>,
    /// Snapshot taken when a human reviewed this specific statement.
    pub reviewed: Option<Snapshot>,
}

/// Digests cover only the text and source material used by this citation.
/// File-backed material includes a digest of the actual attachment bytes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Snapshot {
    pub statement: String,
    pub entry_content: String,
    pub evidence: Option<String>,
    pub attachment: Option<String>,
}

impl Citation {
    /// Compare versions only. Callers must separately check ownership, current
    /// permissions and confirmation before assembling a publishable report.
    pub fn matches_review(&self, current: &Snapshot) -> bool {
        self.evidence_id.is_some() == current.evidence.is_some()
            && (current.attachment.is_none() || current.evidence.is_some())
            && self.reviewed.as_ref() == Some(current)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replacing_an_image_or_editing_a_sentence_invalidates_review() {
        let mut snapshot = Snapshot {
            statement: "sentence".into(),
            entry_content: "contribution".into(),
            evidence: Some("chart".into()),
            attachment: Some("original".into()),
        };
        let citation = Citation {
            id: Uuid::from_u128(1),
            entry_id: Uuid::from_u128(2),
            evidence_id: Some(Uuid::from_u128(3)),
            reviewed: Some(snapshot.clone()),
        };
        assert!(citation.matches_review(&snapshot));
        snapshot.attachment = Some("replacement".into());
        assert!(!citation.matches_review(&snapshot));
        snapshot.attachment = Some("original".into());
        snapshot.statement.push('!');
        assert!(!citation.matches_review(&snapshot));
    }

    #[test]
    fn personal_statement_cannot_count_as_evidence() {
        let personal = Snapshot {
            statement: "mentoring".into(),
            entry_content: "note".into(),
            evidence: None,
            attachment: None,
        };
        let mut citation = Citation {
            id: Uuid::from_u128(1),
            entry_id: Uuid::from_u128(2),
            evidence_id: None,
            reviewed: None,
        };
        assert!(!citation.matches_review(&personal));
        citation.reviewed = Some(personal.clone());
        assert!(citation.matches_review(&personal));
        citation.evidence_id = Some(Uuid::from_u128(3));
        assert!(!citation.matches_review(&personal));
    }
}
