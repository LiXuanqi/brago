//! Each handle is bound to one workspace. Adapters bind a trusted principal
//! when opening a service. Clients cannot set identity in request payloads.
use crate::{
    entry::{Entry, Project, Status},
    evidence::EvidenceInput,
    report::Report,
};
use chrono::NaiveDate;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Error {
    Internal,
    InvalidInput,
    WorkspaceNotFound,
    EntryNotFound,
    PermissionDenied,
    Conflict,
    Locked,
    PartialSuccess,
}

impl Error {
    pub fn exit_code(self) -> u8 {
        match self {
            Self::Internal => 1,
            Self::InvalidInput => 2,
            Self::WorkspaceNotFound => 3,
            Self::EntryNotFound => 4,
            Self::PermissionDenied => 5,
            Self::Conflict => 6,
            Self::Locked => 7,
            Self::PartialSuccess => 8,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Versioned<T> {
    pub revision: String,
    pub value: T,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CreateEntry {
    pub content: String,
    pub title: Option<String>,
    pub date: Option<NaiveDate>,
    pub end_date: Option<NaiveDate>,
    #[serde(default)]
    pub projects: Vec<String>,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub sources: Vec<Uuid>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub collaborators: Option<Vec<crate::people::Collaborator>>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub source_refs: Vec<Uuid>,
    #[serde(default)]
    pub evidence: Vec<EvidenceInput>,
    pub request_id: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Query {
    pub since: Option<NaiveDate>,
    pub until: Option<NaiveDate>,
    pub project: Option<String>,
    pub tag: Option<String>,
    pub status: Option<Status>,
    pub highlight: Option<bool>,
    pub keyword: Option<String>,
    pub limit: Option<usize>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Summary {
    pub id: Uuid,
    pub date: NaiveDate,
    pub title: String,
    pub projects: Vec<String>,
    pub status: Status,
    pub highlight: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Receipt {
    pub id: Uuid,
    pub status: Status,
    pub created: bool,
}

/// Internal storage only. Compare and replace under the same workspace lock.
pub trait Store {
    fn person_name(&self, _id: Uuid) -> Result<String, Error> {
        Err(Error::InvalidInput)
    }
    fn validate_refs(
        &self,
        ids: &[Uuid],
        projects: &[String],
        smart: bool,
        target: Option<Uuid>,
    ) -> Result<(), Error> {
        let _ = (projects, smart, target);
        if ids.is_empty() {
            Ok(())
        } else {
            Err(Error::PermissionDenied)
        }
    }
    fn entries(&self) -> Result<Vec<Versioned<Entry>>, Error>;
    fn projects(&self) -> Result<Vec<Project>, Error>;
    fn load(&self, id: Uuid) -> Result<Versioned<Entry>, Error>;
    fn insert(&self, entry: &Entry) -> Result<(), Error>;
    /// Return the original record on retry. Concurrent stores override this
    /// with a single check-and-insert transaction under the workspace lock.
    fn insert_once(&self, entry: &Entry, request_key: &str) -> Result<Option<Entry>, Error> {
        if let Some(previous) = self
            .entries()?
            .into_iter()
            .find(|row| row.value.request_history.contains_key(request_key))
        {
            return Ok(Some(previous.value));
        }
        self.insert(entry)?;
        Ok(None)
    }
    fn replace(&self, entry: &Entry, expected: &str) -> Result<(), Error>;
    fn attachment(&self, relative_path: &str) -> Result<Vec<u8>, Error>;
}

/// Every read must be filtered by the bound principal, including metadata.
/// A capture-only writer receives a receipt, never the full stored record.
pub trait Journal {
    fn create(&self, input: CreateEntry) -> Result<Receipt, Error>;
    fn list(&self, query: Query) -> Result<Vec<Summary>, Error>;
    fn get(&self, id: Uuid) -> Result<Versioned<Entry>, Error>;
    fn append_evidence(
        &self,
        entry: Uuid,
        expected: &str,
        input: EvidenceInput,
        request_id: Option<&str>,
    ) -> Result<Receipt, Error>;
}

/// Only exposed to owner-facing adapters. Each batch item has its own revision.
pub trait Curation {
    fn set_status(&self, entry: Uuid, expected: &str, status: Status) -> Result<(), Error>;
    fn set_highlight(&self, entry: Uuid, expected: &str, highlight: bool) -> Result<(), Error>;
    fn review_evidence(
        &self,
        entry: Uuid,
        evidence: Uuid,
        expected: &str,
        status: Status,
    ) -> Result<(), Error>;
}

/// The report engine resolves references again immediately before export.
pub trait Reports {
    fn load_report(&self, id: Uuid) -> Result<Versioned<Report>, Error>;
    fn save_report(&self, report: &Report, expected: Option<&str>) -> Result<(), Error>;
    fn preview_markdown(&self, report: &Report) -> Result<String, Error>;
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{from_value, json};

    #[test]
    fn only_content_is_required_and_authority_is_not_client_input() {
        let mut input = json!({"content":"Helped with onboarding"});
        let request: CreateEntry = from_value(input.clone()).unwrap();
        assert!(request.projects.is_empty());
        for field in ["created_by", "status", "highlight", "workspace"] {
            input[field] = json!("override");
            assert!(from_value::<CreateEntry>(input.clone()).is_err());
            input.as_object_mut().unwrap().remove(field);
        }
        assert_eq!(Error::Conflict.exit_code(), 6);
        assert_eq!(json!(Error::PermissionDenied), "PERMISSION_DENIED");
    }
}
