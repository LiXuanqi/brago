//! Connectors supply observations. Only the owner sees directory matches or
//! decides which of those observations can become collaborator notes.
use super::*;
use crate::people::{Collaborator, Identity, Person, Provider};
use crate::ports::{Store, Versioned};

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Participant {
    pub source_ref: Uuid,
    pub account: Identity,
    #[serde(default)]
    name: String,
    #[serde(default)]
    email: String,
    role: String,
    contribution: String,
}

#[derive(Clone, Deserialize, Serialize)]
pub(super) struct Approval {
    index: usize,
    person: Uuid,
    text: String,
}

impl Participant {
    fn key(&self) -> Result<String> {
        let key = self.account.key()?.unwrap_or_else(|| {
            (
                format!("handle-{:?}", self.account.provider),
                self.account.workspace.to_uppercase(),
                self.account.handle.to_lowercase(),
            )
        });
        Ok(hash(&bytes(&key)?))
    }
    pub(super) fn validate(&self, provider: &str) -> Result<()> {
        self.key()?;
        let valid = match self.account.provider {
            Provider::Github => {
                provider == "github"
                    && matches!(
                        self.role.as_str(),
                        "author" | "reviewer" | "coauthor" | "commenter"
                    )
            }
            Provider::Slack => {
                provider == "slack"
                    && matches!(self.role.as_str(), "author" | "respondent" | "feedback")
            }
            _ => false,
        };
        if !valid
            || self.contribution.trim().is_empty()
            || self.contribution.len() > 4096
            || self.name.len() > 200
            || self.name.chars().any(char::is_control)
            || self.email.len() > 320
            || self.account.handle.len() > 128
            || self.account.value.len() > 128
            || self.account.workspace.len() > 128
        {
            return Err(InvalidInput);
        }
        if !self.email.is_empty() {
            Identity {
                provider: Provider::Email,
                value: self.email.clone(),
                workspace: String::new(),
                handle: String::new(),
            }
            .key()?;
        }
        Ok(())
    }
}

#[derive(Serialize)]
struct Resolution<'a> {
    account: &'a Identity,
    name: &'a str,
    email: &'a str,
    count: usize,
    matched: Option<Uuid>,
    suggestions: BTreeSet<Uuid>,
    reason: &'static str,
    ignored: bool,
}

fn resolve<'a>(
    s: &'a Session,
    people: &[Versioned<Person>],
) -> Result<BTreeMap<String, Resolution<'a>>> {
    let mut groups = BTreeMap::<String, Vec<&Participant>>::new();
    for c in &s.candidates {
        if c.action == "skip" {
            continue;
        }
        for p in &c.participants {
            groups.entry(p.key()?).or_default().push(p);
        }
    }
    let mut result = BTreeMap::new();
    for (key, group) in groups {
        let first = group[0];
        let mut exact = BTreeSet::new();
        let mut suggestions = BTreeSet::new();
        let mut id_match = false;
        let first_key = first.account.key()?;
        for row in people {
            let person = &row.value;
            for a in &person.identities {
                if first_key.is_some() && a.key()? == first_key {
                    exact.insert(person.id);
                    id_match = true;
                }
                for p in &group {
                    if matches!(a.provider, Provider::Email)
                        && a.value.eq_ignore_ascii_case(&p.email)
                    {
                        exact.insert(person.id);
                    }
                    if !p.account.handle.is_empty()
                        && a.handle.eq_ignore_ascii_case(&p.account.handle)
                    {
                        suggestions.insert(person.id);
                    }
                }
            }
            if group.iter().any(|p| {
                !p.name.is_empty()
                    && std::iter::once(&person.name)
                        .chain(&person.aliases)
                        .any(|name| name.to_lowercase() == p.name.to_lowercase())
            }) {
                suggestions.insert(person.id);
            }
        }
        let (matched, reason) = if let Some(id) = s
            .assigned
            .get(&key)
            .filter(|id| people.iter().any(|p| p.value.id == **id))
        {
            (Some(*id), "This scan")
        } else {
            match exact.len() {
                1 => (
                    exact.first().copied(),
                    if id_match { "Account ID" } else { "Email" },
                ),
                0 => (
                    None,
                    if suggestions.is_empty() {
                        "Unknown"
                    } else {
                        "Name or handle"
                    },
                ),
                _ => {
                    suggestions = exact;
                    (None, "Conflicting IDs")
                }
            }
        };
        let ignored = s.ignored_accounts.contains(&key);
        result.insert(
            key,
            Resolution {
                account: &first.account,
                name: &first.name,
                email: &first.email,
                count: group.len(),
                matched,
                suggestions,
                reason,
                ignored,
            },
        );
    }
    Ok(result)
}

pub(super) fn preview(s: &Session, store: &LocalStore, data: &mut Value) -> Result<()> {
    if !s.candidates.iter().any(|c| !c.participants.is_empty()) {
        return Ok(());
    }
    let groups = resolve(s, &store.people(&mut vec![])?)?;
    data["accounts"] = json!(groups);
    data["approved"] = json!(s.approved);
    for (i, c) in s.candidates.iter().enumerate() {
        data["candidates"][i]["account_keys"] = json!(
            c.participants
                .iter()
                .map(Participant::key)
                .collect::<Result<Vec<_>>>()?
        );
    }
    Ok(())
}

pub(super) fn decide(s: &mut Session, store: &LocalStore, args: &Value) -> Result<()> {
    let groups = resolve(s, &store.people(&mut vec![])?)?;
    if let Some(key) = args["account"].as_str() {
        if !groups.contains_key(key) {
            return Err(InvalidInput);
        }
        if let Some(value) = args.get("assign") {
            if value.is_null() {
                s.assigned.remove(key);
            } else {
                let id = parse(value.clone())?;
                store.person_name(id)?;
                s.assigned.insert(key.into(), id);
            }
            s.ignored_accounts.remove(key);
        } else if parse(args["ignore"].clone())? {
            s.ignored_accounts.insert(key.into());
        } else {
            s.ignored_accounts.remove(key);
        }
        for c in &s.candidates {
            if !s.terminal(&c.key)
                && let Some(notes) = s.approved.get_mut(&c.key)
            {
                notes.retain(|a| {
                    c.participants
                        .get(a.index)
                        .is_some_and(|p| p.key().as_deref() != Ok(key))
                });
            }
        }
        return Ok(());
    }
    let key = args["key"].as_str().ok_or(InvalidInput)?;
    let c = s
        .candidates
        .iter()
        .find(|c| c.key == key)
        .ok_or(InvalidInput)?;
    if s.terminal(key) || !c.actionable() {
        return Err(InvalidInput);
    }
    let index: usize = parse(args["index"].clone())?;
    let participant = c.participants.get(index).ok_or(InvalidInput)?;
    let group = groups.get(&participant.key()?).ok_or(InvalidInput)?;
    let matched = group.matched;
    let ignored = group.ignored;
    let notes = s.approved.entry(key.to_owned()).or_default();
    notes.retain(|a| a.index != index);
    if !args["person"].is_null() {
        let person = parse(args["person"].clone())?;
        if ignored || matched != Some(person) {
            return Err(Conflict);
        }
        let text = args["text"].as_str().ok_or(InvalidInput)?.trim();
        if text.is_empty() || text.len() > 4096 {
            return Err(InvalidInput);
        }
        notes.push(Approval {
            index,
            person,
            text: text.into(),
        });
    }
    s.edited.insert(key.to_owned());
    Ok(())
}

pub(super) fn apply(
    s: &Session,
    store: &LocalStore,
    participants: &[Participant],
    links: &mut Vec<Collaborator>,
    row: &mut Outcome,
) -> Result<()> {
    let Some(notes) = s.approved.get(&row.key).filter(|n| !n.is_empty()) else {
        return Ok(());
    };
    let groups = resolve(s, &store.people(&mut vec![])?)?;
    for note in notes {
        let p = participants.get(note.index).ok_or(Conflict)?;
        let account = groups.get(&p.key()?).ok_or(Conflict)?;
        if account.ignored || account.matched != Some(note.person) {
            return Err(Conflict);
        }
        let existing = links.iter().position(|l| l.person == note.person);
        let link = if let Some(i) = existing {
            row.previous_links
                .entry(note.person)
                .or_insert_with(|| Some(links[i].clone()));
            &mut links[i]
        } else {
            row.previous_links.insert(note.person, None);
            links.push(Collaborator {
                person: note.person,
                contribution: String::new(),
                roles: vec![],
                source_refs: vec![],
            });
            links.last_mut().ok_or(Internal)?
        };
        if !format!("\n{}\n", link.contribution).contains(&format!("\n{}\n", note.text)) {
            if !link.contribution.is_empty() {
                link.contribution.push('\n')
            }
            link.contribution.push_str(&note.text);
        }
        if !link.roles.contains(&p.role) {
            link.roles.push(p.role.clone())
        }
        if !link.source_refs.contains(&p.source_ref) {
            link.source_refs.push(p.source_ref)
        }
    }
    Ok(())
}
