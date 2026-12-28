//! Historical discovery is isolated from the journal until the owner approves
//! specific candidates. The session snapshot is the commit point. Markdown,
//! progress and JSONL files are disposable human-readable projections.
mod import;
mod matching;
mod participants;

use crate::{
    ports::{CreateEntry, Error},
    service::{Profile, Service},
    storage::{self, LocalStore, atomic_write, child, directory},
};
use Error::{Conflict, Internal, InvalidInput, PermissionDenied};
use chrono::NaiveDate;
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::Path,
};
use uuid::Uuid;

type Result<T> = std::result::Result<T, Error>;
fn parse<T: DeserializeOwned>(v: Value) -> Result<T> {
    serde_json::from_value(v).map_err(|_| InvalidInput)
}
fn bytes<T: Serialize>(v: &T) -> Result<Vec<u8>> {
    serde_json::to_vec(v).map_err(|_| Internal)
}
fn hash(s: &[u8]) -> String {
    blake3::hash(s).to_hex().to_string()
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Scope {
    from: NaiveDate,
    to: NaiveDate,
    #[serde(default)]
    timezone: String,
    providers: Vec<String>,
    #[serde(default)]
    projects: Vec<String>,
    #[serde(default)]
    context: String,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Progress {
    provider: String,
    month: String,
    status: String,
    detail: Option<String>,
    cursor: Option<String>,
}

#[derive(Deserialize, Serialize, Clone)]
struct Candidate {
    key: String,
    action: String,
    draft: CreateEntry,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    participants: Vec<participants::Participant>,
    target_entry: Option<Uuid>,
    target_revision: Option<String>,
    #[serde(default)]
    match_reasons: Vec<String>,
    #[serde(default)]
    selected: bool,
}

impl Candidate {
    fn actionable(&self) -> bool {
        matches!(self.action.as_str(), "create" | "enrich")
    }
}

#[derive(Deserialize, Serialize, Default, Clone)]
struct Outcome {
    key: String,
    status: String,
    entry_id: Option<Uuid>,
    evidence_ids: Vec<Uuid>,
    added_refs: Vec<Uuid>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    previous_links: BTreeMap<Uuid, Option<crate::people::Collaborator>>,
    revision: Option<String>,
}
impl Outcome {
    fn terminal(&self) -> bool {
        matches!(
            self.status.as_str(),
            "created" | "enriched" | "undone" | "protected" | "skipped"
        )
    }
}

#[derive(Deserialize, Serialize)]
struct Session {
    id: Uuid,
    revision: Uuid,
    status: String,
    scope: Scope,
    progress: Vec<Progress>,
    candidates: Vec<Candidate>,
    results: Vec<Outcome>,
    // Private state never accepted from an agent.
    #[serde(default)]
    approved: BTreeMap<String, Vec<participants::Approval>>,
    #[serde(default)]
    ignored_accounts: BTreeSet<String>,
    #[serde(default)]
    assigned: BTreeMap<String, Uuid>,
    edited: BTreeSet<String>,
    matches: BTreeMap<String, BTreeSet<Uuid>>,
    fingerprints: BTreeMap<String, BTreeSet<String>>,
    intent: Option<Outcome>,
    last_request: Option<String>,
}

impl Session {
    fn terminal(&self, key: &str) -> bool {
        self.results.iter().any(|r| r.key == key && r.terminal())
    }
    fn response(&self, agent: bool) -> Value {
        let mut data = json!({"id":self.id,"revision":self.revision,"status":self.status,"scope":self.scope,"progress":self.progress});
        if agent {
            // Owner edits may contain private evidence or a new target outside
            // the original grant. Do not serialize them or import history.
            data["candidates"] = json!(
                self.candidates
                    .iter()
                    .filter(|c| !self.edited.contains(&c.key))
                    .collect::<Vec<_>>()
            );
            data["results"] = json!([]);
        } else {
            data["candidates"] = json!(self.candidates);
            data["results"] = json!(self.results);
        }
        data
    }

    // Private proofs affect the owner's preview only. Do not reveal their
    // presence to a connector through a "skip" response or shared status.
    fn preview(&self, store: &LocalStore, agent: bool) -> Result<Value> {
        let mut data = self.response(agent);
        if !agent {
            participants::preview(self, store, &mut data)?;
        }
        if agent || !self.candidates.iter().any(|c| c.action == "enrich") {
            return Ok(data);
        }
        let entries = store.scan()?.entries;
        for (i, c) in self.candidates.iter().enumerate() {
            if c.action != "enrich" || self.terminal(&c.key) {
                continue;
            }
            let Some((_, row)) = c.target_entry.and_then(|id| entries.get(&id)) else {
                continue;
            };
            if Some(&row.revision) == c.target_revision.as_ref()
                && c.draft
                    .source_refs
                    .iter()
                    .all(|id| row.value.source_refs.contains(id))
                && c.draft
                    .evidence
                    .iter()
                    .all(|e| matching::duplicate(&row.value, e))
            {
                let candidate = &mut data["candidates"][i];
                if !c.participants.is_empty() {
                    candidate["notes_only"] = json!(true);
                    continue;
                }
                candidate["action"] = json!("skip");
                candidate["selected"] = json!(false);
                candidate["match_reasons"] = json!(["All sources and evidence already recorded"]);
            }
        }
        Ok(data)
    }

    fn save(&mut self, store: &LocalStore) -> Result<()> {
        self.revision = Uuid::now_v7();
        let dir = directory(store.root(), &format!(".brago/backfills/{}", self.id))?;
        let save = |name: &str, data: &[u8]| -> Result<()> {
            let path = child(&dir, Path::new(name))?;
            if fs::read(&path).ok().as_deref() != Some(data) {
                atomic_write(&path, data, true)?;
            }
            Ok(())
        };
        save("progress.json", &bytes(&self.progress)?)?;
        if !self.candidates.is_empty() {
            directory(&dir, "candidates")?;
            for candidate in &self.candidates {
                save(
                    &format!("candidates/{}.md", hash(candidate.key.as_bytes())),
                    storage::encode(&candidate.draft)?.as_bytes(),
                )?;
            }
        }
        let mut log = Vec::new();
        for row in self.results.iter().chain(&self.intent) {
            log.extend(bytes(row)?);
            log.push(b'\n');
        }
        save("import-log.jsonl", &log)?;
        save("session.json", &bytes(self)?)
    }
}

fn load(store: &LocalStore, id: Uuid) -> Result<Session> {
    let path = child(
        store.root(),
        Path::new(&format!(".brago/backfills/{id}/session.json")),
    )?;
    let s: Session = serde_json::from_slice(&fs::read(path).map_err(|_| Error::EntryNotFound)?)
        .map_err(|_| InvalidInput)?;
    if s.id != id {
        return Err(InvalidInput);
    }
    Ok(s)
}

fn sessions(store: &LocalStore) -> Result<Vec<Session>> {
    let dir = child(store.root(), Path::new(".brago/backfills"))?;
    let mut out = Vec::new();
    if !dir.exists() {
        return Ok(out);
    }
    for item in fs::read_dir(dir).map_err(|_| Internal)? {
        let path = item.map_err(|_| Internal)?.path();
        if !path.is_symlink()
            && let Some(id) = path
                .file_name()
                .and_then(|s| s.to_str())
                .and_then(|s| Uuid::parse_str(s).ok())
            && let Ok(session) = load(store, id)
        {
            out.push(session)
        }
    }
    out.sort_by_key(|s| std::cmp::Reverse(s.id));
    Ok(out)
}

pub(crate) fn pending(
    store: &LocalStore,
    scope: Option<&BTreeSet<String>>,
) -> Result<BTreeSet<Uuid>> {
    pending_except(store, scope, None)
}
fn pending_except(
    store: &LocalStore,
    scope: Option<&BTreeSet<String>>,
    exclude: Option<Uuid>,
) -> Result<BTreeSet<Uuid>> {
    let mut ids = BTreeSet::new();
    for s in sessions(store)? {
        if Some(s.id) != exclude && !matches!(s.status.as_str(), "completed" | "cancelled") {
            for c in &s.candidates {
                if c.action != "skip"
                    && !s.terminal(&c.key)
                    && scope.is_none_or(|allowed| {
                        !c.draft.projects.is_empty()
                            && c.draft.projects.iter().all(|p| allowed.contains(p))
                    })
                {
                    ids.extend(c.draft.source_refs.iter().copied())
                }
            }
        }
    }
    Ok(ids)
}

pub fn invoke(
    store: &LocalStore,
    agent_scope: Option<&Service<LocalStore>>,
    action: &str,
    args: Value,
) -> Result<Value> {
    let agent = agent_scope.is_some();
    if let Some(grant) = agent_scope
        && (grant.profile() == Profile::Capture
            || grant.store().root() != store.root()
            || !matches!(
                action,
                "create_backfill"
                    | "get_backfill"
                    | "list_candidates"
                    | "finish_backfill"
                    | "update_backfill_progress"
                    | "upsert_candidates"
            ))
    {
        return Err(PermissionDenied);
    }
    let authorized = |scope: &Scope| agent_scope.is_none_or(|a| a.in_scope(&scope.projects));
    if action == "list_backfills" {
        return Ok(
            json!({"sessions":sessions(store)?.iter().map(|s|s.response(false)).collect::<Vec<_>>()}),
        );
    }
    store.transaction(|| {
        if action == "create_backfill" {
            let scope: Scope = parse(args)?;
            if !authorized(&scope) {
                return Err(PermissionDenied);
            }
            if scope.from > scope.to
                || scope.providers.is_empty()
                || scope.providers.iter().any(|v| v.trim().is_empty())
            {
                return Err(InvalidInput);
            }
            let mut s = Session {
                id: Uuid::now_v7(),
                revision: Uuid::nil(),
                scope,
                status: "draft".into(),
                progress: vec![],
                candidates: vec![],
                results: vec![],
                approved: BTreeMap::new(),
                ignored_accounts: BTreeSet::new(),
                assigned: BTreeMap::new(),
                edited: BTreeSet::new(),
                matches: BTreeMap::new(),
                fingerprints: BTreeMap::new(),
                intent: None,
                last_request: None,
            };
            s.save(store)?;
            return s.preview(store, agent);
        }
        let mut s = load(store, parse(args["id"].clone())?)?;
        if !authorized(&s.scope) {
            return Err(PermissionDenied);
        }
        if matches!(action, "get_backfill" | "list_candidates") {
            if !agent && s.status == "importing" {
                // We acquired the writer lock, so no batch is still executing.
                // Reconcile the last rename without auto-approving further writes.
                import::recover(store, &mut s)?;
                import::update_status(&mut s);
                s.last_request = None;
                s.save(store)?;
            }
            return s.preview(store, agent);
        }
        let revision_ok = args["revision"] == json!(s.revision);
        match action {
            "import_backfill" | "undo_backfill" => {
                let keys: Vec<String> = parse(args["keys"].clone())?;
                let signature = hash(&bytes(&(action, &args["revision"], &keys))?);
                if s.last_request.as_ref() == Some(&signature) && s.status != "importing" {
                    return s.preview(store, false);
                }
                if !(revision_ok
                    || s.status == "importing" && s.last_request.as_ref() == Some(&signature))
                {
                    return Err(Conflict);
                }
                import::batch(store, &mut s, keys, action == "undo_backfill", signature)?;
            }
            "review_participant" if s.status == "ready" => {
                if !revision_ok {
                    return Err(Conflict);
                }
                participants::decide(&mut s, store, &args)?;
            }
            "pause_backfill" if matches!(s.status.as_str(), "draft" | "scanning") => {
                s.status = "paused".into()
            }
            "resume_backfill" if s.status == "paused" => s.status = "scanning".into(),
            "cancel_backfill"
                if matches!(s.status.as_str(), "draft" | "paused" | "ready" | "scanning") =>
            {
                s.status = "cancelled".into()
            }
            "finish_backfill" if matches!(s.status.as_str(), "draft" | "scanning" | "ready") => {
                s.status = "ready".into()
            }
            "update_backfill_progress" if matches!(s.status.as_str(), "draft" | "scanning") => {
                let row: Progress = parse(args["progress"].clone())?;
                if !s.scope.providers.contains(&row.provider)
                    || row.month.is_empty()
                    || row.status.is_empty()
                {
                    return Err(InvalidInput);
                }
                s.progress
                    .retain(|p| p.provider != row.provider || p.month != row.month);
                s.progress.push(row);
                s.status = "scanning".into();
            }
            "upsert_candidates"
                if matches!(s.status.as_str(), "draft" | "scanning")
                    || (!agent && matches!(s.status.as_str(), "paused" | "ready")) =>
            {
                if !agent && !revision_ok {
                    return Err(Conflict);
                }
                let rows: Vec<Candidate> = parse(args["candidates"].clone())?;
                for row in rows {
                    matching::upsert(store, &mut s, row, agent)?
                }
                if s.status == "draft" {
                    s.status = "scanning".into()
                }
            }
            _ => return Err(InvalidInput),
        }
        s.save(store)?;
        s.preview(store, agent)
    })
}
