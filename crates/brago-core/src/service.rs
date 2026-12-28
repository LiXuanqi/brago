//! Workspace-bound entry operations shared by the CLI, HTTP and MCP adapters.
//! Keep the actor and its grants outside the deserialized client request.
use std::collections::{BTreeSet, HashMap, HashSet};

use chrono::{Local, Utc};
use serde::Serialize;
use uuid::Uuid;

use crate::{
    entry::{Actor, Entry, RequestRecord, Status},
    evidence::{Access, Evidence, EvidenceInput, Export, Material},
    ports::{CreateEntry, Curation, Error, Journal, Query, Receipt, Store, Summary, Versioned},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Profile {
    Capture,
    ReadOnly,
    Assistant,
}

pub struct Service<S> {
    store: S,
    actor: Actor,
    profile: Profile,
    projects: BTreeSet<String>,
    smart_capture: bool,
}

impl<S> Service<S> {
    pub fn new(store: S, actor: Actor, profile: Profile) -> Self {
        Self {
            store,
            actor,
            profile,
            projects: BTreeSet::new(),
            smart_capture: false,
        }
    }

    /// Reserve canonical link identities alongside request IDs for Smart Capture.
    pub fn smart_capture(mut self) -> Self {
        self.smart_capture = true;
        self
    }

    fn reserve_links(&self, entry: &mut Entry, evidence: &[Evidence]) -> Result<(), Error> {
        if !self.smart_capture {
            return Ok(());
        }
        for ev in evidence {
            if let Material::Link { url, .. } = &ev.detail.material {
                let bytes = serde_json::to_vec(&(
                    "smart-link",
                    &self.actor,
                    &entry.projects,
                    crate::capture::reference(url),
                ))
                .map_err(|_| Error::Internal)?;
                let key = blake3::hash(&bytes).to_hex().to_string();
                let record = RequestRecord {
                    digest: key.clone(),
                    evidence_id: Some(ev.id),
                };
                if entry.request_history.insert(key, record).is_some() {
                    return Err(Error::Conflict);
                }
            }
        }
        Ok(())
    }

    pub fn owner(store: S) -> Self {
        Self::new(store, Actor::Human, Profile::Assistant)
    }

    /// A nonempty allowlist requires grants for every project on the entry.
    pub fn scope(mut self, projects: Vec<String>) -> Self {
        self.projects = projects.into_iter().collect();
        self
    }

    pub fn store(&self) -> &S {
        &self.store
    }

    pub fn profile(&self) -> Profile {
        self.profile
    }

    /// Explicit grants from the adapter, including projects with no entries.
    pub fn project_allowlist(&self) -> Option<&BTreeSet<String>> {
        (!self.projects.is_empty()).then_some(&self.projects)
    }

    pub fn is_owner(&self) -> bool {
        matches!(self.actor, Actor::Human)
    }

    fn ensure_owner(&self) -> Result<(), Error> {
        self.is_owner().then_some(()).ok_or(Error::PermissionDenied)
    }

    pub(crate) fn in_scope(&self, projects: &[String]) -> bool {
        self.projects.is_empty()
            || (!projects.is_empty() && projects.iter().all(|p| self.projects.contains(p)))
    }

    pub(crate) fn can_read(&self, entry: &Entry) -> bool {
        self.is_owner()
            || (self.profile != Profile::Capture
                && entry.status != Status::Dismissed
                && self.in_scope(&entry.projects))
    }

    fn initial_status(&self) -> Status {
        if self.is_owner() {
            Status::Confirmed
        } else {
            Status::Unreviewed
        }
    }

    fn request<T: Serialize>(
        &self,
        request_id: Option<&str>,
        target: Option<Uuid>,
        input: &T,
    ) -> Result<Option<(String, String)>, Error> {
        let Some(id) = request_id else {
            return Ok(None);
        };
        if id.trim().is_empty() || id.len() > 256 {
            return Err(Error::InvalidInput);
        }
        let encode = |bytes: Vec<u8>| blake3::hash(&bytes).to_hex().to_string();
        let key =
            encode(serde_json::to_vec(&(&self.actor, target, id)).map_err(|_| Error::Internal)?);
        let digest = encode(serde_json::to_vec(input).map_err(|_| Error::InvalidInput)?);
        Ok(Some((key, digest)))
    }
}

fn valid_label(s: &str) -> bool {
    !s.is_empty() && s.trim() == s && !s.chars().any(char::is_control)
}

pub(crate) fn normalize(input: &mut CreateEntry) -> Result<(), Error> {
    if input.content.trim().is_empty()
        || input.title.as_deref().is_some_and(|t| !valid_label(t))
        || input.tags.iter().any(|s| !valid_label(s))
        || input.projects.iter().any(|s| {
            s.is_empty()
                || s.chars()
                    .any(|ch| !(ch.is_alphanumeric() || ch == '-' || ch == '_'))
        })
    {
        return Err(Error::InvalidInput);
    }
    let mut projects = HashSet::new();
    input.projects.retain(|p| projects.insert(p.clone()));
    let mut tags = HashSet::new();
    input.tags.retain(|t| tags.insert(t.clone()));
    let mut sources = HashSet::new();
    input.sources.retain(|id| sources.insert(*id));
    input
        .source_refs
        .extend(input.evidence.iter().filter_map(|e| e.source_ref));
    let mut refs = HashSet::new();
    input.source_refs.retain(|id| refs.insert(*id));
    Ok(())
}

fn safe_link(link: &str) -> bool {
    url::Url::parse(link).is_ok_and(|url| {
        matches!(url.scheme(), "https" | "http")
            && url.host().is_some()
            && url.username().is_empty()
            && url.password().is_none()
    }) && !link.chars().any(|c| c.is_control() || c.is_whitespace())
}

/// Walk iteratively so a deep imported graph cannot overflow the stack.
pub(crate) fn validate_ancestry<'a>(
    id: Uuid,
    sources: &[Uuid],
    lookup: impl Fn(Uuid) -> Option<&'a [Uuid]>,
) -> Result<(), Error> {
    let mut seen = HashSet::new();
    let mut path = HashSet::from([id]);
    let mut stack: Vec<_> = sources.iter().map(|s| (*s, false)).collect();
    while let Some((source, exiting)) = stack.pop() {
        if exiting {
            path.remove(&source);
            seen.insert(source);
        } else if !seen.contains(&source) {
            if !path.insert(source) {
                return Err(Error::InvalidInput);
            }
            let children = lookup(source).ok_or(Error::EntryNotFound)?;
            stack.push((source, true));
            stack.extend(children.iter().map(|s| (*s, false)));
        }
    }
    Ok(())
}

impl<S: Store> Service<S> {
    pub(crate) fn evidence(&self, detail: EvidenceInput) -> Result<Evidence, Error> {
        let link = match &detail.material {
            Material::Link { url, .. } => Some(url),
            Material::Text { excerpt, url } => {
                if excerpt.trim().is_empty() {
                    return Err(Error::InvalidInput);
                }
                url.as_ref()
            }
            Material::Image { path, url, .. } | Material::File { path, url, .. } => {
                // Agents may not probe local attachment paths.
                self.ensure_owner()?;
                if !path.starts_with("attachments/")
                    || path.contains(['\\', ':'])
                    || path.split('/').any(|part| matches!(part, "" | "." | ".."))
                {
                    return Err(Error::InvalidInput);
                }
                self.store.attachment(path)?;
                url.as_ref()
            }
        };
        if link.is_some_and(|s| !safe_link(s)) {
            return Err(Error::InvalidInput);
        }
        Ok(Evidence {
            id: Uuid::now_v7(),
            created_at: Utc::now(),
            status: self.initial_status(),
            access: Access::Private,
            export: Export::ReferenceOnly,
            detail,
        })
    }

    /// Associate additional work objects without promoting them to evidence.
    pub fn attach_sources(
        &self,
        entry: Uuid,
        expected: &str,
        refs: Vec<Uuid>,
        request_id: &str,
    ) -> Result<Receipt, Error> {
        if self.profile != Profile::Assistant {
            return Err(Error::PermissionDenied);
        }
        if refs.is_empty() {
            return Err(Error::InvalidInput);
        }
        let mut row = self.store.load(entry)?;
        if !self.can_read(&row.value) {
            return Err(Error::EntryNotFound);
        }
        let (key, digest) = self
            .request(Some(request_id), Some(entry), &("attach", &refs))?
            .ok_or(Error::InvalidInput)?;
        let receipt = |created| Receipt {
            id: entry,
            status: self.initial_status(),
            created,
        };
        if let Some(old) = row.value.request_history.get(&key) {
            return if old.digest == digest {
                Ok(receipt(false))
            } else {
                Err(Error::Conflict)
            };
        }
        if row.revision != expected {
            return Err(Error::Conflict);
        }
        self.store
            .validate_refs(&refs, &row.value.projects, self.smart_capture, Some(entry))?;
        let before = row.value.source_refs.len();
        for id in refs {
            if !row.value.source_refs.contains(&id) {
                row.value.source_refs.push(id)
            }
        }
        let changed = before != row.value.source_refs.len();
        row.value.request_history.insert(
            key,
            RequestRecord {
                digest,
                evidence_id: None,
            },
        );
        if changed {
            row.value.updated_at = Utc::now()
        }
        self.store.replace(&row.value, expected)?;
        Ok(receipt(changed))
    }

    fn validate_sources(&self, id: Uuid, sources: &[Uuid]) -> Result<(), Error> {
        if sources.is_empty() {
            return Ok(());
        }
        if !self.is_owner() && self.profile == Profile::Capture {
            return Err(Error::PermissionDenied);
        }
        let graph: HashMap<_, _> = self
            .store
            .entries()?
            .into_iter()
            .filter(|e| self.can_read(&e.value))
            .map(|e| (e.value.id, e.value.sources))
            .collect();
        validate_ancestry(id, sources, |key| graph.get(&key).map(Vec::as_slice))
    }

    fn update(
        &self,
        id: Uuid,
        expected: &str,
        mutate: impl FnOnce(&mut Entry) -> Result<(), Error>,
    ) -> Result<(), Error> {
        self.ensure_owner()?;
        let mut row = self.store.load(id)?;
        if row.revision != expected {
            return Err(Error::Conflict);
        }
        mutate(&mut row.value)?;
        row.value.updated_at = Utc::now();
        self.store.replace(&row.value, expected)
    }

    /// Replace owner-editable fields. Evidence and provenance use distinct APIs.
    pub fn edit(&self, id: Uuid, expected: &str, mut input: CreateEntry) -> Result<(), Error> {
        self.update(id, expected, |entry| {
            normalize(&mut input)?;
            if !input.evidence.is_empty() {
                return Err(Error::InvalidInput);
            }
            self.validate_sources(id, &input.sources)?;
            let date = input.date.unwrap_or(entry.date);
            if input.end_date.is_some_and(|end| end < date) {
                return Err(Error::InvalidInput);
            }
            entry.date = date;
            entry.end_date = input.end_date;
            entry.content = input.content;
            entry.title = input.title;
            entry.projects = input.projects;
            entry.tags = input.tags;
            entry.sources = input.sources;
            if let Some(links) = input.collaborators {
                entry.collaborators = links;
            }
            Ok(())
        })
    }

    pub fn share_evidence(
        &self,
        entry: Uuid,
        evidence: Uuid,
        expected: &str,
        access: Access,
        export: Export,
    ) -> Result<(), Error> {
        self.update(entry, expected, |row| {
            let item = row
                .evidence
                .iter_mut()
                .find(|e| e.id == evidence)
                .ok_or(Error::EntryNotFound)?;
            item.access = access;
            item.export = export;
            Ok(())
        })
    }

    /// Return visible classifications only, including tags on entries that a
    /// plain summary would omit. Never read private project descriptions here.
    pub fn classifications(&self) -> Result<(BTreeSet<String>, BTreeSet<String>), Error> {
        if !self.is_owner() && self.profile == Profile::Capture {
            return Err(Error::PermissionDenied);
        }
        let mut projects = BTreeSet::new();
        let mut tags = BTreeSet::new();
        for row in self.store.entries()? {
            if self.can_read(&row.value) && row.value.status != Status::Dismissed {
                projects.extend(row.value.projects);
                tags.extend(row.value.tags);
            }
        }
        if self.is_owner() {
            projects.extend(self.store.projects()?.into_iter().map(|p| p.id));
        }
        Ok((projects, tags))
    }

    /// Short IDs search the same records as get(), including dismissed entries
    /// for owners. Hidden rows must not make a visible suffix ambiguous.
    pub fn resolve_suffix(&self, suffix: &str) -> Result<Uuid, Error> {
        if !self.is_owner() && self.profile == Profile::Capture {
            return Err(Error::PermissionDenied);
        }
        if !(8..=32).contains(&suffix.len()) || !suffix.bytes().all(|c| c.is_ascii_hexdigit()) {
            return Err(Error::InvalidInput);
        }
        let suffix = suffix.to_ascii_lowercase();
        let mut matches = self
            .store
            .entries()?
            .into_iter()
            .filter(|row| self.can_read(&row.value))
            .map(|row| row.value.id)
            .filter(|id| id.simple().to_string().ends_with(&suffix));
        let id = matches.next().ok_or(Error::EntryNotFound)?;
        if matches.next().is_some() {
            return Err(Error::Conflict);
        }
        Ok(id)
    }

    /// Persist the initial owner highlight and receipt in the same insertion.
    /// Agent-facing CreateEntry deliberately has no field for curation.
    pub fn create_with_highlight(
        &self,
        mut input: CreateEntry,
        highlight: bool,
    ) -> Result<Receipt, Error> {
        if highlight || input.collaborators.is_some() {
            self.ensure_owner()?;
        }
        if !self.is_owner()
            && (self.profile == Profile::ReadOnly || !self.in_scope(&input.projects))
        {
            return Err(Error::PermissionDenied);
        }
        normalize(&mut input)?;
        // Keep the original digest format for ordinary requests. Never use
        // the mutable highlight on the stored entry to infer caller intent.
        let request = if highlight {
            self.request(input.request_id.as_deref(), None, &(&input, highlight))?
        } else {
            self.request(input.request_id.as_deref(), None, &input)?
        };
        if !input.source_refs.is_empty() {
            if self.profile == Profile::Capture {
                return Err(Error::PermissionDenied);
            }
            // Replay before checking mutable links. Older Smart Capture requests
            // hashed the original link payload without derived references.
            if let Some((key, digest)) = &request
                && let Some(previous) = self
                    .store
                    .entries()?
                    .into_iter()
                    .find(|row| row.value.request_history.contains_key(key))
            {
                if !self.in_scope(&previous.value.projects) {
                    return Err(Error::PermissionDenied);
                }
                let old = &previous.value.request_history[key];
                if old.digest != *digest {
                    if !self.smart_capture
                        || !previous.value.source_refs.is_empty()
                        || input
                            .source_refs
                            .iter()
                            .any(|id| !input.evidence.iter().any(|e| e.source_ref == Some(*id)))
                    {
                        return Err(Error::Conflict);
                    }
                    let mut legacy = input.clone();
                    legacy.source_refs.clear();
                    for ev in &mut legacy.evidence {
                        ev.source_ref = None
                    }
                    if self
                        .request(legacy.request_id.as_deref(), None, &legacy)?
                        .is_none_or(|(_, d)| old.digest != d)
                    {
                        return Err(Error::Conflict);
                    }
                }
                return Ok(Receipt {
                    id: previous.value.id,
                    status: self.initial_status(),
                    created: false,
                });
            }
            self.store.validate_refs(
                &input.source_refs,
                &input.projects,
                self.smart_capture,
                None,
            )?;
        }
        let date = input.date.unwrap_or_else(|| Local::now().date_naive());
        if input.end_date.is_some_and(|end| end < date) {
            return Err(Error::InvalidInput);
        }
        let now = Utc::now();
        let id = Uuid::now_v7();
        self.validate_sources(id, &input.sources)?;
        let mut entry = Entry {
            schema_version: 1,
            id,
            date,
            end_date: input.end_date,
            created_at: now,
            updated_at: now,
            created_by: self.actor.clone(),
            title: input.title,
            content: input.content,
            projects: input.projects,
            tags: input.tags,
            source_refs: input.source_refs,
            collaborators: input.collaborators.unwrap_or_default(),
            sources: input.sources,
            status: self.initial_status(),
            highlight,
            evidence: input
                .evidence
                .into_iter()
                .map(|e| self.evidence(e))
                .collect::<Result<_, _>>()?,
            request_history: Default::default(),
        };
        if let Some((key, digest)) = request {
            let evidence = std::mem::take(&mut entry.evidence);
            self.reserve_links(&mut entry, &evidence)?;
            entry.evidence = evidence;
            entry.request_history.insert(
                key.clone(),
                RequestRecord {
                    digest: digest.clone(),
                    evidence_id: None,
                },
            );
            if let Some(previous) = self.store.insert_once(&entry, &key)? {
                if !self.is_owner() && !self.in_scope(&previous.projects) {
                    return Err(Error::PermissionDenied);
                }
                let old = previous.request_history.get(&key).ok_or(Error::Internal)?;
                if old.digest != digest {
                    return Err(Error::Conflict);
                }
                // A replay must not disclose the owner's subsequent decisions.
                return Ok(Receipt {
                    id: previous.id,
                    status: self.initial_status(),
                    created: false,
                });
            }
        } else {
            self.store.insert(&entry)?;
        }
        Ok(Receipt {
            id,
            status: entry.status,
            created: true,
        })
    }
}

impl<S: Store> Journal for Service<S> {
    fn create(&self, input: CreateEntry) -> Result<Receipt, Error> {
        self.create_with_highlight(input, false)
    }

    fn get(&self, id: Uuid) -> Result<Versioned<Entry>, Error> {
        if !self.is_owner() && self.profile == Profile::Capture {
            return Err(Error::PermissionDenied);
        }
        let mut row = self.store.load(id)?;
        if !self.can_read(&row.value) {
            return Err(Error::EntryNotFound);
        }
        row.value.request_history.clear();
        if !self.is_owner() {
            row.value.collaborators.clear();
            row.value
                .evidence
                .retain(|e| e.access == Access::AgentAllowed && e.status != Status::Dismissed);
            if !row.value.sources.is_empty() {
                let visible: HashSet<_> = self
                    .store
                    .entries()?
                    .into_iter()
                    .filter(|e| self.can_read(&e.value))
                    .map(|e| e.value.id)
                    .collect();
                row.value.sources.retain(|id| visible.contains(id));
            }
        }
        Ok(row)
    }

    fn list(&self, query: Query) -> Result<Vec<Summary>, Error> {
        if !self.is_owner() && self.profile == Profile::Capture {
            return Err(Error::PermissionDenied);
        }
        let from = query.since.unwrap_or(chrono::NaiveDate::MIN);
        let until = query.until.unwrap_or(chrono::NaiveDate::MAX);
        if from > until {
            return Err(Error::InvalidInput);
        }
        let needle = query.keyword.map(|s| s.to_lowercase());
        let mut entries: Vec<_> = self
            .store
            .entries()?
            .into_iter()
            .map(|e| e.value)
            .filter(|e| {
                self.can_read(e)
                    && e.overlaps(from, until)
                    && query
                        .status
                        .map_or(e.status != Status::Dismissed, |status| e.status == status)
                    && query
                        .project
                        .as_ref()
                        .is_none_or(|p| e.projects.contains(p))
                    && query.tag.as_ref().is_none_or(|t| e.tags.contains(t))
                    && query
                        .highlight
                        .is_none_or(|h| h == (e.highlight && e.status == Status::Confirmed))
                    && needle.as_ref().is_none_or(|s| {
                        e.content.to_lowercase().contains(s)
                            || e.title
                                .as_ref()
                                .is_some_and(|t| t.to_lowercase().contains(s))
                    })
            })
            .map(|e| Summary {
                id: e.id,
                date: e.date,
                title: e.title.unwrap_or_else(|| {
                    e.content
                        .trim()
                        .lines()
                        .next()
                        .unwrap_or("")
                        .chars()
                        .take(120)
                        .collect()
                }),
                status: e.status,
                highlight: e.highlight && e.status == Status::Confirmed,
                projects: e.projects,
            })
            .collect();
        entries.sort_unstable_by_key(|e| std::cmp::Reverse((e.date, e.id)));
        if let Some(limit) = query.limit {
            entries.truncate(limit);
        }
        Ok(entries)
    }

    fn append_evidence(
        &self,
        entry: Uuid,
        expected: &str,
        input: EvidenceInput,
        request_id: Option<&str>,
    ) -> Result<Receipt, Error> {
        if !self.is_owner() && self.profile != Profile::Assistant {
            return Err(Error::PermissionDenied);
        }
        let mut row = self.store.load(entry)?;
        if !self.can_read(&row.value) {
            return Err(Error::EntryNotFound);
        }
        let request = self.request(request_id, Some(entry), &input)?;
        if let Some((key, digest)) = &request
            && let Some(old) = row.value.request_history.get(key)
        {
            if old.digest != *digest {
                let mut legacy = input.clone();
                legacy.source_ref = None;
                if !self.smart_capture
                    || !row
                        .value
                        .evidence
                        .iter()
                        .any(|ev| Some(ev.id) == old.evidence_id && ev.detail.source_ref.is_none())
                    || self
                        .request(request_id, Some(entry), &legacy)?
                        .is_none_or(|(_, d)| old.digest != d)
                {
                    return Err(Error::Conflict);
                }
            }
            return Ok(Receipt {
                id: old.evidence_id.ok_or(Error::Internal)?,
                status: self.initial_status(),
                created: false,
            });
        }
        if row.revision != expected {
            return Err(Error::Conflict);
        }
        if let Some(id) = input.source_ref {
            self.store.validate_refs(
                &[id],
                &row.value.projects,
                self.smart_capture,
                Some(entry),
            )?;
            if self.smart_capture
                && row
                    .value
                    .evidence
                    .iter()
                    .any(|ev| ev.detail.source_ref == Some(id))
            {
                return Err(Error::Conflict);
            }
            if !row.value.source_refs.contains(&id) {
                row.value.source_refs.push(id);
            }
        }
        let evidence = self.evidence(input)?;
        self.reserve_links(&mut row.value, std::slice::from_ref(&evidence))?;
        let id = evidence.id;
        if let Some((key, digest)) = request {
            row.value.request_history.insert(
                key,
                RequestRecord {
                    digest,
                    evidence_id: Some(id),
                },
            );
        }
        row.value.evidence.push(evidence);
        row.value.updated_at = Utc::now();
        self.store.replace(&row.value, expected)?;
        Ok(Receipt {
            id,
            status: self.initial_status(),
            created: true,
        })
    }
}

impl<S: Store> Curation for Service<S> {
    fn set_status(&self, entry: Uuid, expected: &str, status: Status) -> Result<(), Error> {
        self.update(entry, expected, |e| {
            e.status = status;
            if status != Status::Confirmed {
                e.highlight = false;
            }
            Ok(())
        })
    }

    fn set_highlight(&self, entry: Uuid, expected: &str, highlight: bool) -> Result<(), Error> {
        self.update(entry, expected, |e| {
            if highlight && e.status != Status::Confirmed {
                return Err(Error::InvalidInput);
            }
            e.highlight = highlight;
            Ok(())
        })
    }

    fn review_evidence(
        &self,
        entry: Uuid,
        evidence: Uuid,
        expected: &str,
        status: Status,
    ) -> Result<(), Error> {
        self.update(entry, expected, |e| {
            let item = e
                .evidence
                .iter_mut()
                .find(|ev| ev.id == evidence)
                .ok_or(Error::EntryNotFound)?;
            item.status = status;
            Ok(())
        })
    }
}
