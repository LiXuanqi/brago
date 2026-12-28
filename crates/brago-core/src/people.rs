//! Owner-managed, workspace-local identities. Activity links use immutable IDs.
use crate::{
    ports::{Error, Versioned},
    storage::{LocalStore, atomic_write, child, decode, directory, encode, rewrite},
};
use Error::{Conflict, Internal, InvalidInput};
use serde::{Deserialize, Serialize};
use std::{collections::HashSet, fs, path::Path};
use uuid::Uuid;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Collaborator {
    pub person: Uuid,
    #[serde(default)]
    pub contribution: String,
    #[serde(default)]
    pub roles: Vec<String>,
    #[serde(default)]
    pub source_refs: Vec<Uuid>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Provider {
    Email,
    Github,
    Slack,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Identity {
    pub provider: Provider,
    pub value: String,
    #[serde(default)]
    pub workspace: String,
    #[serde(default)]
    pub handle: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Person {
    #[serde(default = "Uuid::now_v7")]
    pub id: Uuid,
    pub name: String,
    #[serde(default)]
    pub aliases: Vec<String>,
    #[serde(default)]
    pub identities: Vec<Identity>,
    #[serde(default)]
    pub content: String,
}

fn label(s: &str) -> bool {
    !s.is_empty() && s.trim() == s && !s.chars().any(char::is_control)
}

pub(crate) type AccountKey = (String, String, String);
impl Identity {
    // Handles are search hints. Only confirmed account IDs and emails are unique.
    pub(crate) fn key(&self) -> Result<Option<AccountKey>, Error> {
        if self.value.is_empty()
            && label(&self.handle)
            && match self.provider {
                Provider::Github => self.workspace.is_empty(),
                Provider::Slack => {
                    label(&self.workspace) && !self.workspace.contains(char::is_whitespace)
                }
                Provider::Email => false,
            }
        {
            return Ok(None);
        }
        if !label(&self.value)
            || self.value.contains(char::is_whitespace)
            || (!self.handle.is_empty() && !label(&self.handle))
        {
            return Err(InvalidInput);
        }
        let (kind, scope, value) = match self.provider {
            Provider::Email
                if self.workspace.is_empty()
                    && self.handle.is_empty()
                    && self.value.split_once('@').is_some_and(|(a, b)| {
                        !a.is_empty() && !b.is_empty() && !b.contains('@')
                    }) =>
            {
                ("email", "".into(), self.value.to_lowercase())
            }
            Provider::Github
                if self.workspace.is_empty() && self.value.bytes().all(|b| b.is_ascii_digit()) =>
            {
                (
                    "github",
                    "".into(),
                    self.value
                        .parse::<u64>()
                        .map_err(|_| InvalidInput)?
                        .to_string(),
                )
            }
            Provider::Slack
                if label(&self.workspace) && !self.workspace.contains(char::is_whitespace) =>
            {
                (
                    "slack",
                    self.workspace.to_uppercase(),
                    self.value.to_uppercase(),
                )
            }
            _ => return Err(InvalidInput),
        };
        Ok(Some((kind.into(), scope, value)))
    }
}
impl Person {
    fn validate(&self) -> Result<(), Error> {
        if !label(&self.name) || self.aliases.iter().any(|a| !label(a)) {
            return Err(InvalidInput);
        }
        let mut keys = HashSet::new();
        for account in &self.identities {
            if let Some(key) = account.key()?
                && !keys.insert(key)
            {
                return Err(InvalidInput);
            }
        }
        Ok(())
    }
}

impl LocalStore {
    pub fn people(&self, warnings: &mut Vec<String>) -> Result<Vec<Versioned<Person>>, Error> {
        let dir = child(self.root(), Path::new("people"))?;
        if !dir.exists() {
            return Ok(vec![]);
        }
        let mut people = Vec::new();
        for item in fs::read_dir(dir).map_err(|_| Internal)? {
            let path = item.map_err(|_| Internal)?.path();
            if path.extension().is_none_or(|x| x != "md") {
                continue;
            }
            let doc = (|| {
                if path.is_symlink() || !path.is_file() {
                    return None;
                }
                let raw = fs::read_to_string(&path).ok()?;
                let value: Person = decode(&raw).ok()?;
                value.validate().ok()?;
                if path.file_stem()?.to_str()? != value.id.to_string() {
                    return None;
                }
                Some(Versioned {
                    value,
                    revision: blake3::hash(raw.as_bytes()).to_string(),
                })
            })();
            if let Some(doc) = doc {
                people.push(doc)
            } else {
                warnings.push(format!(
                    "Invalid person file: {}",
                    path.file_name().unwrap_or_default().to_string_lossy()
                ))
            }
        }
        people.sort_by_key(|p| (p.value.name.to_lowercase(), p.value.id));
        Ok(people)
    }

    pub fn save_person(&self, p: &Person, expected: Option<&str>) -> Result<(), Error> {
        p.validate()?;
        let _guard = self.lock()?;
        let path = directory(self.root(), "people")?.join(format!("{}.md", p.id));
        if path.is_symlink() {
            return Err(Error::PermissionDenied);
        }
        let people = self.people(&mut vec![])?;
        let keys = p
            .identities
            .iter()
            .filter_map(|a| a.key().transpose())
            .collect::<Result<HashSet<_>, _>>()?;
        for other in people.iter().filter(|row| row.value.id != p.id) {
            for account in &other.value.identities {
                if let Some(key) = account.key()?
                    && keys.contains(&key)
                {
                    return Err(InvalidInput);
                }
            }
        }
        let text = if let Some(revision) = expected {
            let raw = fs::read_to_string(&path).map_err(|_| Conflict)?;
            if blake3::hash(raw.as_bytes()).to_string() != revision
                || decode::<Person>(&raw)?.id != p.id
            {
                return Err(Conflict);
            }
            rewrite(&raw, p)?
        } else {
            encode(p)?
        };
        atomic_write(&path, text.as_bytes(), expected.is_some())
    }

    pub(crate) fn validate_links(&self, links: &[Collaborator]) -> Result<(), Error> {
        if links.is_empty() {
            return Ok(());
        }
        let mut ids: HashSet<_> = self
            .people(&mut vec![])?
            .into_iter()
            .map(|p| p.value.id)
            .collect();
        if links.iter().any(|link| !ids.remove(&link.person)) {
            return Err(InvalidInput);
        }
        Ok(())
    }
}
