//! Workspace-local durable storage. The in-memory cache is always disposable.
mod frontmatter;
use crate::{
    entry::{Entry, Project, WorkspaceConfig},
    ports::{Error, Store, Versioned},
};
use Error::{Conflict, Internal, InvalidInput, PermissionDenied, WorkspaceNotFound};
use chrono::{Datelike, Utc};
pub(crate) use frontmatter::rewrite;
use serde::{Serialize, de::DeserializeOwned};
use serde_yaml_ng::Value;
use std::{
    collections::{BTreeMap, HashMap},
    fs::{self, File, OpenOptions},
    io::Write,
    path::{Component, Path, PathBuf},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use uuid::Uuid;
use walkdir::WalkDir;

pub fn decode<T: DeserializeOwned>(raw: &str) -> Result<T, Error> {
    let raw = raw.replace("\r\n", "\n");
    let (meta, body) = raw
        .strip_prefix("---\n")
        .and_then(|s| s.split_once("\n---\n"))
        .ok_or(InvalidInput)?;
    let mut value: Value = serde_yaml_ng::from_str(meta).map_err(|_| InvalidInput)?;
    let map = value.as_mapping_mut().ok_or(InvalidInput)?;
    if map.contains_key("content") {
        return Err(InvalidInput);
    }
    map.insert(
        "content".into(),
        body.strip_suffix('\n').unwrap_or(body).into(),
    );
    serde_yaml_ng::from_value(value).map_err(|_| InvalidInput)
}

pub fn encode<T: Serialize>(v: &T) -> Result<String, Error> {
    let (mut map, content) = frontmatter::fields(v)?;
    map.retain(|_, v| !v.is_null());
    let yaml = serde_yaml_ng::to_string(&map).map_err(|_| Internal)?;
    Ok(format!("---\n{yaml}---\n{content}\n"))
}

pub fn atomic_write(path: &Path, bytes: &[u8], overwrite: bool) -> Result<(), Error> {
    let parent = path.parent().ok_or(InvalidInput)?;
    let mut file = tempfile::NamedTempFile::new_in(parent).map_err(|_| Internal)?;
    file.write_all(bytes)
        .and_then(|_| file.as_file().sync_all())
        .map_err(|_| Internal)?;
    if overwrite {
        file.persist(path)
    } else {
        file.persist_noclobber(path)
    }
    .map_err(|e| {
        if e.error.kind() == std::io::ErrorKind::AlreadyExists {
            Conflict
        } else {
            Internal
        }
    })?;
    #[cfg(unix)]
    File::open(parent)
        .and_then(|f| f.sync_all())
        .map_err(|_| Internal)?;
    Ok(())
}

pub fn acquire(path: &Path) -> Result<File, Error> {
    if path.is_symlink() {
        return Err(PermissionDenied);
    }
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(path)
        .map_err(|_| Internal)?;
    let start = Instant::now();
    loop {
        match file.try_lock() {
            Ok(()) => return Ok(file),
            Err(fs::TryLockError::WouldBlock) if start.elapsed() < Duration::from_secs(3) => {
                std::thread::sleep(Duration::from_millis(20))
            }
            Err(fs::TryLockError::WouldBlock) => return Err(Error::Locked),
            Err(_) => return Err(Internal),
        }
    }
}

pub(crate) fn child(root: &Path, rel: &Path) -> Result<PathBuf, Error> {
    let mut out = root.to_owned();
    for c in rel.components() {
        let Component::Normal(part) = c else {
            return Err(PermissionDenied);
        };
        out.push(part);
        if out.is_symlink() {
            return Err(PermissionDenied);
        }
    }
    Ok(out)
}

pub(crate) fn directory(root: &Path, name: &str) -> Result<PathBuf, Error> {
    let path = child(root, Path::new(name))?;
    fs::create_dir_all(&path).map_err(|_| Internal)?;
    Ok(path)
}

fn hash(data: &[u8]) -> String {
    blake3::hash(data).to_hex().to_string()
}

thread_local! {
    static HELD: std::cell::RefCell<Vec<PathBuf>>=const {std::cell::RefCell::new(Vec::new())};
}

type Cached = HashMap<PathBuf, Versioned<Entry>>;
#[derive(Clone)]
pub struct LocalStore {
    root: PathBuf,
    pub config: WorkspaceConfig,
    cache: Arc<Mutex<Cached>>,
}
#[derive(Default)]
pub struct Index {
    pub entries: BTreeMap<Uuid, (PathBuf, Versioned<Entry>)>,
    pub warnings: Vec<String>,
}

fn valid_project(p: &Project) -> bool {
    !p.id.is_empty()
        && p.id
            .chars()
            .all(|c| c.is_alphanumeric() || "-_".contains(c))
        && p.start_date.zip(p.end_date).is_none_or(|(a, b)| a <= b)
}

impl LocalStore {
    pub fn init(root: &Path, name: &str) -> Result<Self, Error> {
        if name.trim().is_empty() {
            return Err(InvalidInput);
        }
        fs::create_dir_all(root).map_err(|_| Internal)?;
        let root = root.canonicalize().map_err(|_| Internal)?;
        let config = directory(&root, ".brago")?.join("config.toml");
        if config.exists() {
            return Err(Conflict);
        }
        for d in ["entries", "reports"] {
            directory(&root, d)?;
        }
        let cfg = WorkspaceConfig {
            schema_version: 1,
            id: Uuid::now_v7(),
            name: name.to_owned(),
            created_at: Utc::now(),
        };
        atomic_write(
            &config,
            toml::to_string(&cfg).map_err(|_| Internal)?.as_bytes(),
            false,
        )?;
        for (name, body) in [
            (
                ".gitignore",
                ".brago/workspace.lock\n.brago/cache/\n.brago/backfills/\n.brago/sources/\n",
            ),
            (
                "AGENTS.md",
                "Use Brago MCP or CLI to record meaningful contributions as unreviewed. Preserve original entries, distinguish personal contributions and never invent metrics. Do not share private evidence.\n",
            ),
        ] {
            let path = root.join(name);
            if !path.exists() {
                atomic_write(&path, body.as_bytes(), false)?;
            }
        }
        Self::open(&root)
    }
    pub fn open(root: &Path) -> Result<Self, Error> {
        let root = root.canonicalize().map_err(|_| WorkspaceNotFound)?;
        let path = child(&root, Path::new(".brago/config.toml"))?;
        let config: WorkspaceConfig =
            toml::from_str(&fs::read_to_string(path).map_err(|_| WorkspaceNotFound)?)
                .map_err(|_| InvalidInput)?;
        if config.schema_version != 1 {
            return Err(InvalidInput);
        }
        Ok(Self {
            root,
            config,
            cache: Default::default(),
        })
    }
    pub fn root(&self) -> &Path {
        &self.root
    }
    pub fn lock(&self) -> Result<Option<File>, Error> {
        if HELD.with(|held| held.borrow().contains(&self.root)) {
            return Ok(None);
        }
        acquire(&child(&self.root, Path::new(".brago/workspace.lock"))?).map(Some)
    }

    /// Serialize an entire synchronous read/check/write operation. Nested calls
    /// on this thread reuse the guard. Multi-file crash recovery belongs to callers.
    pub fn transaction<T>(&self, operation: impl FnOnce() -> Result<T, Error>) -> Result<T, Error> {
        let Some(_file) = self.lock()? else {
            return operation();
        };
        struct Reset<'a>(&'a Path);
        impl Drop for Reset<'_> {
            fn drop(&mut self) {
                HELD.with(|held| held.borrow_mut().retain(|path| path != self.0));
            }
        }
        HELD.with(|held| held.borrow_mut().push(self.root.clone()));
        let _reset = Reset(&self.root);
        operation()
    }

    pub(crate) fn remove_entry(&self, id: Uuid, expected: &str) -> Result<(), Error> {
        let _guard = self.lock()?;
        let index = self.scan()?;
        let (path, row) = index.entries.get(&id).ok_or(Error::EntryNotFound)?;
        if row.revision != expected
            || !index.warnings.is_empty()
            || index
                .entries
                .values()
                .any(|(_, r)| r.value.sources.contains(&id))
            || hash(&fs::read(path).map_err(|_| Conflict)?) != expected
        {
            return Err(Conflict);
        }
        fs::remove_file(path).map_err(|_| Internal)
    }
    /// Check bytes on demand so a missed file event cannot hide external edits.
    /// Only changed files need YAML parsing.
    pub fn scan(&self) -> Result<Index, Error> {
        let base = child(&self.root, Path::new("entries"))?;
        let mut cache = self.cache.lock().map_err(|_| Internal)?;
        let mut next = HashMap::new();
        let mut index = Index::default();
        let mut seen = std::collections::HashSet::new();
        for item in WalkDir::new(&base).follow_root_links(false) {
            let item = item.map_err(|_| Internal)?;
            let path = item.path();
            if !item.file_type().is_file() || path.extension().is_none_or(|e| e != "md") {
                continue;
            }
            let raw = fs::read(path).map_err(|_| Internal)?;
            let revision = hash(&raw);
            let cached = if let Some(prev) = cache.get(path).filter(|v| v.revision == revision) {
                prev.clone()
            } else {
                match std::str::from_utf8(&raw)
                    .ok()
                    .and_then(|text| decode::<Entry>(text).ok())
                {
                    Some(value)
                        if value.schema_version == 1
                            && value.end_date.is_none_or(|d| d >= value.date) =>
                    {
                        Versioned { revision, value }
                    }
                    _ => {
                        index.warnings.push(format!(
                            "Invalid entry: {}",
                            path.strip_prefix(&base).unwrap_or(path).display()
                        ));
                        continue;
                    }
                }
            };
            let id = cached.value.id;
            next.insert(path.to_owned(), cached.clone());
            if seen.insert(id) {
                index.entries.insert(id, (path.to_owned(), cached));
            } else {
                index.entries.remove(&id);
                index.warnings.push(format!("Duplicate entry ID: {id}"));
            }
        }
        *cache = next;
        Ok(index)
    }
    pub fn raw(&self, id: Uuid) -> Result<String, Error> {
        let (path, _) = self
            .scan()?
            .entries
            .remove(&id)
            .ok_or(Error::EntryNotFound)?;
        fs::read_to_string(path).map_err(|_| Internal)
    }
    pub fn project_docs(&self) -> Result<Vec<Versioned<Project>>, Error> {
        self.scan_projects(&mut Vec::new())
    }

    /// Isolate invalid project documents just like invalid entries. Never
    /// supply an edit revision for a file that we could not safely parse.
    pub fn scan_projects(
        &self,
        warnings: &mut Vec<String>,
    ) -> Result<Vec<Versioned<Project>>, Error> {
        let dir = child(&self.root, Path::new("projects"))?;
        if !dir.exists() {
            return Ok(vec![]);
        }
        let mut docs = vec![];
        for item in fs::read_dir(&dir).map_err(|_| Internal)? {
            let path = item.map_err(|_| Internal)?.path();
            if path.extension().is_none_or(|e| e != "md") {
                continue;
            }
            let doc = (!path.is_symlink() && path.is_file())
                .then(|| fs::read_to_string(&path).ok())
                .flatten()
                .and_then(|text| {
                    let value: Project = decode(&text).ok()?;
                    (path.file_stem()?.to_str()? == value.id && valid_project(&value)).then(|| {
                        Versioned {
                            revision: hash(text.as_bytes()),
                            value,
                        }
                    })
                });
            if let Some(doc) = doc {
                docs.push(doc);
            } else {
                warnings.push(format!(
                    "Invalid or unreadable project: {}",
                    path.strip_prefix(&self.root).unwrap_or(&path).display()
                ));
            }
        }
        docs.sort_by(|a, b| a.value.id.cmp(&b.value.id));
        Ok(docs)
    }
    pub fn save_project(&self, p: &Project, expected: Option<&str>) -> Result<(), Error> {
        if !valid_project(p) {
            return Err(InvalidInput);
        }
        let _guard = self.lock()?;
        let path = directory(&self.root, "projects")?.join(format!("{}.md", p.id));
        if path.is_symlink() {
            return Err(PermissionDenied);
        }
        let text = if let Some(old) = expected {
            let raw = fs::read_to_string(&path).map_err(|_| Conflict)?;
            if hash(raw.as_bytes()) != old {
                return Err(Conflict);
            }
            rewrite(&raw, p)?
        } else {
            encode(p)?
        };
        atomic_write(&path, text.as_bytes(), expected.is_some())
    }
    pub fn import_file(&self, filename: &str, bytes: &[u8]) -> Result<String, Error> {
        if bytes.is_empty() || bytes.len() > 16 * 1024 * 1024 {
            return Err(InvalidInput);
        }
        let ext = Path::new(filename)
            .extension()
            .and_then(|x| x.to_str())
            .filter(|s| s.len() <= 10 && s.chars().all(|c| c.is_ascii_alphanumeric()))
            .unwrap_or("bin")
            .to_ascii_lowercase();
        let _guard = self.lock()?;
        let dir = format!("attachments/{}", Utc::now().year());
        let name = format!("{}.{ext}", hash(bytes));
        let path = directory(&self.root, &dir)?.join(&name);
        if path.is_symlink() {
            return Err(PermissionDenied);
        }
        if !path.exists() {
            atomic_write(&path, bytes, false)?
        } else if fs::read(&path).map_err(|_| Internal)? != bytes {
            return Err(Conflict);
        }
        Ok(format!("{dir}/{name}"))
    }
    fn write_new(&self, e: &Entry) -> Result<(), Error> {
        self.validate_links(&e.collaborators)?;
        let dir = directory(&self.root, &format!("entries/{}", e.date.year()))?;
        let slug = e
            .title
            .as_deref()
            .unwrap_or(&e.content)
            .split(|c: char| !c.is_alphanumeric())
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join("-")
            .to_lowercase()
            .chars()
            .take(40)
            .collect::<String>();
        let slug = if slug.is_empty() { "entry" } else { &slug };
        let id = e.id.simple().to_string();
        for len in [8, 16, 32] {
            let path = dir.join(format!("{}-{slug}-{}.md", e.date, &id[32 - len..]));
            match atomic_write(&path, encode(e)?.as_bytes(), false) {
                Err(Conflict) => continue,
                other => return other,
            }
        }
        Err(Conflict)
    }
}

impl Store for LocalStore {
    fn person_name(&self, id: Uuid) -> Result<String, Error> {
        self.people(&mut vec![])?
            .into_iter()
            .find(|p| p.value.id == id)
            .map(|p| p.value.name)
            .ok_or(InvalidInput)
    }
    fn validate_refs(
        &self,
        ids: &[Uuid],
        projects: &[String],
        smart: bool,
        target: Option<Uuid>,
    ) -> Result<(), Error> {
        if ids.is_empty() {
            return Ok(());
        }
        let scope = projects.iter().cloned().collect();
        for hit in self.source_matches(ids, Some(&scope))? {
            if smart
                && (hit.ignored
                    || hit.pending
                    || hit.linked_entries.iter().any(|id| Some(*id) != target))
            {
                return Err(Conflict);
            }
        }
        Ok(())
    }
    fn entries(&self) -> Result<Vec<Versioned<Entry>>, Error> {
        Ok(self.scan()?.entries.into_values().map(|(_, e)| e).collect())
    }
    fn projects(&self) -> Result<Vec<Project>, Error> {
        Ok(self.project_docs()?.into_iter().map(|v| v.value).collect())
    }
    fn load(&self, id: Uuid) -> Result<Versioned<Entry>, Error> {
        self.scan()?
            .entries
            .remove(&id)
            .map(|(_, e)| e)
            .ok_or(Error::EntryNotFound)
    }
    fn insert(&self, e: &Entry) -> Result<(), Error> {
        let _guard = self.lock()?;
        if self.scan()?.entries.contains_key(&e.id) {
            return Err(Conflict);
        }
        self.write_new(e)
    }
    fn insert_once(&self, e: &Entry, key: &str) -> Result<Option<Entry>, Error> {
        let _guard = self.lock()?;
        for found in self.entries()? {
            if found.value.request_history.contains_key(key) {
                return Ok(Some(found.value));
            }
            if found.value.id == e.id
                || e.request_history
                    .keys()
                    .any(|k| found.value.request_history.contains_key(k))
            {
                return Err(Conflict);
            }
        }
        self.write_new(e)?;
        Ok(None)
    }
    fn replace(&self, e: &Entry, expected: &str) -> Result<(), Error> {
        let _guard = self.lock()?;
        let entries = self.scan()?.entries;
        let (path, old) = entries.get(&e.id).ok_or(Error::EntryNotFound)?;
        if old.revision != expected {
            return Err(Conflict);
        }
        if old.value.collaborators != e.collaborators {
            self.validate_links(&e.collaborators)?;
        }
        // Compare new link reservations under the same lock as insertion.
        for key in e
            .request_history
            .keys()
            .filter(|k| !old.value.request_history.contains_key(*k))
        {
            if entries
                .values()
                .any(|(_, row)| row.value.request_history.contains_key(key))
            {
                return Err(Conflict);
            }
        }
        // A second writer could have changed a different entry's ancestry
        // since service validation without touching the expected revision.
        if e.sources != old.value.sources {
            crate::service::validate_ancestry(e.id, &e.sources, |key| {
                entries
                    .get(&key)
                    .map(|(_, row)| row.value.sources.as_slice())
            })?;
        }
        let raw = fs::read_to_string(path).map_err(|_| Conflict)?;
        if hash(raw.as_bytes()) != expected {
            return Err(Conflict);
        }
        atomic_write(path, rewrite(&raw, e)?.as_bytes(), true)
    }
    fn attachment(&self, relative_path: &str) -> Result<Vec<u8>, Error> {
        let rel = Path::new(relative_path);
        if !rel.starts_with("attachments") || relative_path.contains(['\\', ':']) {
            return Err(PermissionDenied);
        }
        let path = child(&self.root, rel)?;
        if !path.is_file() {
            return Err(Error::EntryNotFound);
        }
        fs::read(path).map_err(|_| Internal)
    }
}
