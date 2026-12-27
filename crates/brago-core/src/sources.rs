//! A workspace-local registry of work objects. Each JSON file is authoritative.
//! Alias and reverse indices are rebuilt from a single snapshot for each batch.
use crate::{
    backfill,
    entry::Status,
    evidence::{Access, Material},
    ports::{Error, Store},
    storage::{LocalStore, atomic_write, child, directory},
};
use Error::{Conflict, Internal, InvalidInput, PermissionDenied};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::Path,
};
use url::Url;
use uuid::Uuid;
use walkdir::WalkDir;

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct SourceInput {
    pub provider: String,
    pub kind: String,
    pub external_id: Option<String>,
    pub url: Option<String>,
    #[serde(default)]
    pub projects: Vec<String>,
    pub title: Option<String>,
    pub summary: Option<String>,
    pub role: Option<String>,
    pub source_status: Option<String>,
    pub occurred_at: Option<String>,
    pub source_updated_at: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct SourceMatch {
    pub provider: String,
    pub id: Option<Uuid>,
    pub state: String,
    pub linked_entries: Vec<Uuid>,
    pub pending: bool,
    pub ignored: bool,
    pub fingerprint: Option<String>,
}

#[derive(Clone, Serialize, Deserialize)]
struct Record {
    id: Uuid,
    #[serde(flatten)]
    input: SourceInput,
    aliases: BTreeSet<String>,
    fingerprint: String,
    first_seen_at: DateTime<Utc>,
    last_seen_at: DateTime<Utc>,
    discovered_via: BTreeSet<String>,
    preference: String,
    until: Option<DateTime<Utc>>,
}

fn label(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 128
        && s.chars()
            .all(|c| c.is_alphanumeric() || matches!(c, '-' | '_'))
}

fn link_key(raw: &str) -> Result<(String, String, String), Error> {
    let mut u = Url::parse(raw).map_err(|_| InvalidInput)?;
    if !matches!(u.scheme(), "https" | "http")
        || !u.username().is_empty()
        || u.password().is_some()
        || raw.chars().any(|c| c.is_control() || c.is_whitespace())
        || raw.len() > 4096
    {
        return Err(InvalidInput);
    }
    let host = u.host_str().ok_or(InvalidInput)?;
    let path = u.path_segments().ok_or(InvalidInput)?.collect::<Vec<_>>();
    let (provider, kind, key) = match (host, path.as_slice()) {
        ("github.com", [org, repo, kind @ ("pull" | "issues"), n, ..])
            if n.parse::<u64>().is_ok() && label_repo(org) && label_repo(repo) =>
        {
            let base = format!("https://github.com/{org}/{repo}/{kind}/{n}").to_ascii_lowercase();
            if let Some(review) = u
                .fragment()
                .and_then(|v| v.strip_prefix("pullrequestreview-"))
                .filter(|s| s.parse::<u64>().is_ok())
            {
                (
                    "github",
                    "review",
                    format!("{base}#pullrequestreview-{review}"),
                )
            } else {
                (
                    "github",
                    if *kind == "pull" {
                        "pull_request"
                    } else {
                        "issue"
                    },
                    base,
                )
            }
        }
        (_, ["archives", channel, stamp, ..])
            if host.ends_with(".slack.com") && label(channel) && stamp.starts_with('p') =>
        {
            (
                "slack",
                "message",
                format!("https://{host}/archives/{channel}/{stamp}"),
            )
        }
        ("linear.app", [team, "issue", key, ..]) => (
            "linear",
            "issue",
            format!("https://linear.app/{team}/issue/{key}"),
        ),
        ("docs.google.com", [kind, "d", id, ..]) => (
            "google",
            "document",
            format!("https://docs.google.com/{kind}/d/{id}"),
        ),
        _ => {
            if u.query_pairs().any(|(k, _)| {
                [
                    "token",
                    "auth",
                    "password",
                    "signature",
                    "secret",
                    "api_key",
                    "credential",
                ]
                .iter()
                .any(|part| k.to_lowercase().contains(part))
            }) {
                return Err(InvalidInput);
            }
            if u.fragment() == Some("") {
                u.set_fragment(None)
            }
            ("web", "link", u.to_string())
        }
    };
    Ok((provider.into(), kind.into(), key))
}

fn label_repo(s: &str) -> bool {
    !s.is_empty()
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
}

impl SourceInput {
    pub fn link(url: &str, projects: Vec<String>) -> Result<Self, Error> {
        let (provider, kind, key) = link_key(url)?;
        Ok(Self {
            provider,
            kind,
            url: Some(key),
            projects,
            ..Default::default()
        })
    }

    fn normalize(&mut self) -> Result<(), Error> {
        if !label(&self.provider)
            || !label(&self.kind)
            || self.projects.iter().any(|p| !label(p))
            || self.external_id.as_ref().is_some_and(|s| {
                s.trim().is_empty() || s.len() > 512 || s.chars().any(char::is_control)
            })
            || self.external_id.is_none() && self.url.is_none()
        {
            return Err(InvalidInput);
        }
        if self
            .title
            .iter()
            .chain(&self.summary)
            .chain(&self.role)
            .chain(&self.source_status)
            .chain(&self.occurred_at)
            .any(|v| v.len() > 4096)
        {
            return Err(InvalidInput);
        }
        if let Some(url) = &self.url {
            let (provider, kind, key) = link_key(url)?;
            if provider != "web"
                && (self.provider != provider
                    || self.kind != kind && !(provider == "slack" && self.kind == "thread"))
            {
                return Err(InvalidInput);
            }
            self.url = Some(key);
        }
        self.updated()?;
        self.projects.sort();
        self.projects.dedup();
        Ok(())
    }
    fn updated(&self) -> Result<Option<DateTime<Utc>>, Error> {
        self.source_updated_at
            .as_ref()
            .map(|s| s.parse().map_err(|_| InvalidInput))
            .transpose()
    }
    fn identities(&self) -> BTreeSet<String> {
        let mut set = BTreeSet::new();
        for (namespace, key) in [("id", &self.external_id), ("url", &self.url)] {
            if let Some(s) = key {
                set.insert(format!("{}:{}:{namespace}:{s}", self.provider, self.kind));
            }
        }
        set
    }
    fn fingerprint(&self) -> String {
        let value = json!([
            self.title,
            self.summary,
            self.role,
            self.occurred_at,
            self.source_status
        ]);
        blake3::hash(value.to_string().as_bytes())
            .to_hex()
            .to_string()
    }
    fn informative(&self) -> bool {
        self.title.is_some()
            || self.summary.is_some()
            || self.role.is_some()
            || self.source_status.is_some()
            || self.occurred_at.is_some()
    }
}

fn granted(projects: &[String], scope: Option<&BTreeSet<String>>) -> bool {
    scope.is_none_or(|allowed| !projects.is_empty() && projects.iter().all(|p| allowed.contains(p)))
}

impl Record {
    fn save(&self, store: &LocalStore) -> Result<(), Error> {
        let key = self.id.simple().to_string();
        let dir = directory(
            store.root(),
            &format!(
                ".brago/sources/{}/{}",
                self.input.provider,
                &key[key.len() - 2..]
            ),
        )?;
        let file = child(&dir, Path::new(&format!("{}.json", self.id)))?;
        atomic_write(
            &file,
            &serde_json::to_vec_pretty(self).map_err(|_| Internal)?,
            true,
        )
    }
    fn merge(&mut self, input: &SourceInput) -> Result<&'static str, Error> {
        if let (Some(first), Some(next)) = (&self.input.external_id, &input.external_id)
            && first != next
        {
            return Err(Conflict);
        }
        self.aliases.extend(input.identities());
        self.input.external_id = self
            .input
            .external_id
            .clone()
            .or_else(|| input.external_id.clone());
        self.input.projects.extend(input.projects.clone());
        self.input.projects.sort();
        self.input.projects.dedup();
        let previous = self.input.updated()?;
        let next = input.updated()?;
        if previous > next {
            return Ok("unknown");
        }
        if let Some(url) = &input.url {
            self.input.url = Some(url.clone())
        }
        if !input.informative() && next != previous {
            return Ok("unknown");
        }
        let old = self.fingerprint.clone();
        for (current, incoming) in [
            (&mut self.input.title, &input.title),
            (&mut self.input.summary, &input.summary),
            (&mut self.input.role, &input.role),
            (&mut self.input.source_status, &input.source_status),
            (&mut self.input.occurred_at, &input.occurred_at),
            (&mut self.input.source_updated_at, &input.source_updated_at),
        ] {
            if incoming.is_some() {
                current.clone_from(incoming)
            }
        }
        self.fingerprint = self.input.fingerprint();
        Ok(if old != self.fingerprint {
            "updated"
        } else if !input.informative() && next.is_none() {
            "unknown"
        } else {
            "unchanged"
        })
    }
}

#[derive(Default)]
struct Registry {
    rows: BTreeMap<Uuid, Record>,
    keys: BTreeMap<String, Uuid>,
    links: BTreeMap<Uuid, BTreeSet<Uuid>>,
    pending: BTreeSet<Uuid>,
}

impl Registry {
    fn load(store: &LocalStore) -> Result<Self, Error> {
        let mut registry = Self::default();
        let root = child(store.root(), Path::new(".brago/sources"))?;
        if !root.exists() {
            return Ok(registry);
        }
        for file in WalkDir::new(&root).follow_root_links(false) {
            let file = file.map_err(|_| Internal)?;
            if file.file_type().is_symlink() {
                return Err(PermissionDenied);
            }
            if !file.file_type().is_file() || file.path().extension().is_none_or(|s| s != "json") {
                continue;
            }
            let mut row: Record =
                serde_json::from_slice(&fs::read(file.path()).map_err(|_| Internal)?)
                    .map_err(|_| InvalidInput)?;
            row.input.normalize()?;
            let key = row.id.simple().to_string();
            if file.path()
                != root
                    .join(&row.input.provider)
                    .join(&key[key.len() - 2..])
                    .join(format!("{}.json", row.id))
                || registry.rows.contains_key(&row.id)
            {
                return Err(Conflict);
            }
            registry.index(row)?;
        }
        Ok(registry)
    }

    fn index(&mut self, row: Record) -> Result<(), Error> {
        for key in &row.aliases {
            if self
                .keys
                .insert(key.clone(), row.id)
                .is_some_and(|other| other != row.id)
            {
                return Err(Conflict);
            }
        }
        self.rows.insert(row.id, row);
        Ok(())
    }
    fn find(&self, input: &SourceInput) -> Result<Option<Uuid>, Error> {
        let mut found = None;
        for key in input.identities() {
            if let Some(&id) = self.keys.get(&key) {
                if found.is_some_and(|other| other != id) {
                    return Err(Conflict);
                }
                found = Some(id)
            }
        }
        Ok(found)
    }

    fn associations(
        &mut self,
        store: &LocalStore,
        scope: Option<&BTreeSet<String>>,
    ) -> Result<(), Error> {
        self.pending = backfill::pending(store, scope)?;
        for row in store.entries()? {
            let e = row.value;
            if e.status == Status::Dismissed || !granted(&e.projects, scope) {
                continue;
            }
            for id in e.source_refs {
                self.links.entry(id).or_default().insert(e.id);
            }
            for ev in e.evidence {
                if ev.status == Status::Dismissed || ev.access != Access::AgentAllowed {
                    continue;
                }
                if let Material::Link { url, .. } = ev.detail.material
                    && let Ok(input) = SourceInput::link(&url, vec![])
                    && let Some(id) = self.find(&input)?
                {
                    self.links.entry(id).or_default().insert(e.id);
                }
            }
        }
        Ok(())
    }
    fn result(
        &self,
        id: Uuid,
        state: &str,
        scope: Option<&BTreeSet<String>>,
    ) -> Result<SourceMatch, Error> {
        let row = self.rows.get(&id).ok_or(PermissionDenied)?;
        if !granted(&row.input.projects, scope) {
            return Err(PermissionDenied);
        }
        Ok(SourceMatch {
            provider: row.input.provider.clone(),
            id: Some(id),
            state: state.into(),
            fingerprint: Some(row.fingerprint.clone()),
            ignored: row.preference == "ignored"
                || row.preference == "snoozed" && row.until.is_some_and(|t| t > Utc::now()),
            pending: self.pending.contains(&id),
            linked_entries: self
                .links
                .get(&id)
                .map(|s| s.iter().copied().collect())
                .unwrap_or_default(),
        })
    }
}

impl LocalStore {
    pub fn resolve_sources(
        &self,
        inputs: &[SourceInput],
        via: Option<&str>,
        scope: Option<&BTreeSet<String>>,
    ) -> Result<Vec<SourceMatch>, Error> {
        if inputs.is_empty()
            || inputs.len() > 500
            || !matches!(via, None | Some("smart_capture" | "backfill"))
        {
            return Err(InvalidInput);
        }
        self.transaction(|| {
            let mut registry = Registry::load(self)?;
            let mut requests = vec![];
            let mut dirty = BTreeSet::new();
            for mut input in inputs.iter().cloned() {
                input.normalize()?;
                if !granted(&input.projects, scope) {
                    return Err(PermissionDenied);
                }
                let now = Utc::now();
                let (mut row, state) = if let Some(id) = registry.find(&input)? {
                    let mut row = registry.rows[&id].clone();
                    if !granted(&row.input.projects, scope) {
                        return Err(PermissionDenied);
                    }
                    let state = row.merge(&input)?;
                    (row, state)
                } else {
                    (
                        Record {
                            id: Uuid::now_v7(),
                            aliases: input.identities(),
                            fingerprint: input.fingerprint(),
                            input,
                            first_seen_at: now,
                            last_seen_at: now,
                            discovered_via: BTreeSet::new(),
                            preference: "default".into(),
                            until: None,
                        },
                        "new",
                    )
                };
                row.last_seen_at = now;
                if let Some(method) = via {
                    row.discovered_via.insert(method.into());
                    dirty.insert(row.id);
                }
                requests.push((row.id, state));
                registry.index(row)?;
            }
            registry.associations(self, scope)?;
            for id in dirty {
                registry.rows[&id].save(self)?
            }
            requests
                .into_iter()
                .map(|(id, state)| {
                    let mut result = registry.result(id, state, scope)?;
                    if via.is_none() && registry.rows[&id].discovered_via.is_empty() {
                        result.id = None;
                    }
                    Ok(result)
                })
                .collect()
        })
    }

    pub fn source_matches(
        &self,
        ids: &[Uuid],
        scope: Option<&BTreeSet<String>>,
    ) -> Result<Vec<SourceMatch>, Error> {
        if ids.is_empty() {
            return Ok(vec![]);
        }
        let mut registry = Registry::load(self)?;
        registry.associations(self, scope)?;
        ids.iter()
            .map(|id| registry.result(*id, "unknown", scope))
            .collect()
    }
}

pub fn summaries(store: &LocalStore, ids: &BTreeSet<Uuid>) -> Result<Vec<Value>, Error> {
    let registry = Registry::load(store)?;
    Ok(ids.iter().filter_map(|id|registry.rows.get(id)).map(|row|json!({
        "id":row.id,"title":row.input.title,"url":row.input.url,"provider":row.input.provider,
        "kind":row.input.kind,"projects":row.input.projects,"preference":row.preference,"fingerprint":row.fingerprint
    })).collect())
}

pub fn preference(store: &LocalStore, args: Value) -> Result<Value, Error> {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Choice {
        id: Uuid,
        preference: String,
        until: Option<DateTime<Utc>>,
    }
    let c: Choice = serde_json::from_value(args).map_err(|_| InvalidInput)?;
    match c.preference.as_str() {
        "default" | "ignored" if c.until.is_none() => (),
        "snoozed" if c.until.is_some_and(|t| t > Utc::now()) => (),
        _ => return Err(InvalidInput),
    }
    store.transaction(|| {
        let mut registry = Registry::load(store)?;
        let row = registry.rows.get_mut(&c.id).ok_or(InvalidInput)?;
        row.preference = c.preference;
        row.until = c.until;
        row.save(store)?;
        Ok(json!({"id":c.id,"preference":row.preference,"until":row.until}))
    })
}
