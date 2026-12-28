//! An import row changes at most one Entry file. Write the intended result
//! (including its exact post-write revision) before touching the journal. On
//! restart a matching revision proves that this row reached disk.
use super::*;
use crate::{
    entry::{Actor, Entry, Status},
    ports::Store,
    reviews,
};
use chrono::Utc;

struct Write {
    outcome: Outcome,
    after: Option<Entry>,
    expected: Option<String>,
}
impl Write {
    fn plan(
        store: &LocalStore,
        mut outcome: Outcome,
        after: Option<Entry>,
        expected: Option<String>,
    ) -> Result<Self> {
        outcome.revision = if let Some(entry) = &after {
            let text = if expected.is_some() {
                storage::rewrite(&store.raw(entry.id)?, entry)?
            } else {
                storage::encode(entry)?
            };
            Some(hash(text.as_bytes()))
        } else {
            None
        };
        Ok(Self {
            outcome,
            after,
            expected,
        })
    }

    fn apply(&self, store: &LocalStore) -> Result<()> {
        match (&self.after, &self.expected) {
            (Some(row), Some(expected)) => store.replace(row, expected),
            (Some(row), None) => store.insert(row),
            (None, Some(expected)) => {
                store.remove_entry(self.outcome.entry_id.ok_or(InvalidInput)?, expected)
            }
            (None, None) if self.outcome.status == "skipped" => Ok(()),
            _ => Err(InvalidInput),
        }
    }
}

fn prepare(store: &LocalStore, s: &Session, mut c: Candidate) -> Result<Write> {
    matching::validate(store, s, &mut c)?;
    let (hits, versions, ignored) = matching::associations(store, s, &c)?;
    if ignored
        || s.matches.get(&c.key) != Some(&hits)
        || s.fingerprints.get(&c.key) != Some(&versions)
    {
        return Err(Conflict);
    }
    let now = Utc::now();
    let api = matching::service(store);
    let mut row = Outcome {
        key: c.key,
        ..Default::default()
    };

    let mut entry = match c.action.as_str() {
        "create" => {
            row.status = "created".into();
            Entry {
                schema_version: 1,
                id: Uuid::now_v7(),
                date: c.draft.date.ok_or(InvalidInput)?,
                end_date: c.draft.end_date,
                created_by: Actor::Agent {
                    name: "backfill".into(),
                },
                created_at: now,
                updated_at: now,
                title: c.draft.title,
                content: c.draft.content,
                projects: c.draft.projects,
                tags: c.draft.tags,
                collaborators: vec![],
                sources: vec![],
                source_refs: vec![],
                evidence: vec![],
                status: Status::Unreviewed,
                highlight: false,
                request_history: Default::default(),
            }
        }
        "enrich" => {
            let target = matching::target(store, s, c.target_entry.ok_or(InvalidInput)?)?;
            if c.target_revision.as_ref() != Some(&target.revision) {
                return Err(Conflict);
            }
            row.status = "enriched".into();
            target.value
        }
        _ => return Err(InvalidInput),
    };
    participants::apply(
        s,
        store,
        &c.participants,
        &mut entry.collaborators,
        &mut row,
    )?;
    row.previous_links.retain(|id, prior| {
        prior.as_ref() != entry.collaborators.iter().find(|link| link.person == *id)
    });
    row.entry_id = Some(entry.id);
    for id in c.draft.source_refs {
        if !entry.source_refs.contains(&id) {
            entry.source_refs.push(id);
            row.added_refs.push(id);
        }
    }
    for input in c.draft.evidence {
        if !matching::duplicate(&entry, &input) {
            let ev = api.evidence(input)?;
            row.evidence_ids.push(ev.id);
            entry.evidence.push(ev);
        }
    }
    if c.action == "enrich"
        && row.added_refs.is_empty()
        && row.evidence_ids.is_empty()
        && row.previous_links.is_empty()
    {
        if !c.participants.is_empty() {
            row.status = "skipped".into();
            return Ok(Write {
                outcome: row,
                after: None,
                expected: None,
            });
        }
        return Err(Conflict);
    }
    entry.updated_at = now;
    Write::plan(
        store,
        row,
        Some(entry),
        if c.action == "enrich" {
            c.target_revision
        } else {
            None
        },
    )
}

fn undo(store: &LocalStore, mut result: Outcome) -> Result<Write> {
    let id = result.entry_id.ok_or(InvalidInput)?;
    let mut entry = store.load(id)?;
    if Some(&entry.revision) != result.revision.as_ref()
        || reviews::list(store)?
            .iter()
            .any(|r| r.value.citations.iter().any(|c| c.entry_id == id))
    {
        return Err(Conflict);
    }
    let after = if result.status == "created" {
        if entry.value.status != Status::Unreviewed
            || entry.value.created_by
                != (Actor::Agent {
                    name: "backfill".into(),
                })
        {
            return Err(Conflict);
        }
        None
    } else {
        entry
            .value
            .evidence
            .retain(|ev| !result.evidence_ids.contains(&ev.id));
        entry
            .value
            .source_refs
            .retain(|id| !result.added_refs.contains(id));
        entry.value.collaborators.retain_mut(|link| {
            match result.previous_links.get(&link.person) {
                Some(Some(old)) => {
                    *link = old.clone();
                    true
                }
                Some(None) => false,
                None => true,
            }
        });
        entry.value.updated_at = Utc::now();
        Some(entry.value)
    };
    result.status = "undone".into();
    Write::plan(store, result, after, Some(entry.revision))
}

fn record(s: &mut Session, result: Outcome) {
    s.results.retain(|r| r.key != result.key);
    if let Some(c) = s.candidates.iter_mut().find(|c| c.key == result.key) {
        c.selected = false;
        if result.status == "conflict" {
            c.action = "review".into();
            c.match_reasons
                .push("Changed after preview. Review again.".into());
        }
    }
    s.results.push(result);
    s.intent = None;
}

pub(super) fn recover(store: &LocalStore, s: &mut Session) -> Result<()> {
    if let Some(intent) = s.intent.take() {
        let current = match store.load(intent.entry_id.ok_or(InvalidInput)?) {
            Ok(row) => Some(row.revision),
            Err(Error::EntryNotFound) => None,
            Err(e) => return Err(e),
        };
        if current == intent.revision {
            record(s, intent)
        } else if intent.status == "created" && current.is_some() {
            // Someone edited the just-created entry before recovery.
            record(
                s,
                Outcome {
                    status: "protected".into(),
                    ..intent
                },
            )
        }
    }
    Ok(())
}

pub(super) fn batch(
    store: &LocalStore,
    s: &mut Session,
    keys: Vec<String>,
    undoing: bool,
    signature: String,
) -> Result<()> {
    if keys.is_empty()
        || !matches!(s.status.as_str(), "ready" | "completed" | "importing")
        || keys
            .iter()
            .any(|key| !s.candidates.iter().any(|c| &c.key == key))
    {
        return Err(InvalidInput);
    }
    recover(store, s)?;
    s.last_request = Some(signature);
    s.status = "importing".into();
    for key in keys {
        let old = s.results.iter().find(|r| r.key == key).cloned();
        let plan = if undoing {
            let Some(result) = old.filter(|r| matches!(r.status.as_str(), "created" | "enriched"))
            else {
                continue;
            };
            undo(store, result)
        } else {
            if s.terminal(&key) {
                continue;
            }
            let c = s
                .candidates
                .iter()
                .find(|c| c.key == key)
                .ok_or(InvalidInput)?;
            if !c.actionable() || !c.selected {
                continue;
            }
            prepare(store, s, c.clone())
        };
        let result = match plan {
            Ok(write) => {
                s.intent = Some(write.outcome.clone());
                s.save(store)?;
                write.apply(store).map(|()| write.outcome)
            }
            Err(err) => Err(err),
        };
        match result {
            Ok(done) => record(s, done),
            Err(err) => {
                // A failed fsync may still have committed the rename.
                recover(store, s)?;
                if undoing {
                    if let Some(r) = s
                        .results
                        .iter_mut()
                        .find(|r| r.key == key && r.status != "undone")
                    {
                        r.status = "protected".into()
                    }
                } else if !s.terminal(&key) {
                    let status =
                        if matches!(err, Conflict | PermissionDenied | Error::EntryNotFound) {
                            "conflict"
                        } else {
                            "failed"
                        };
                    record(
                        s,
                        Outcome {
                            key,
                            status: status.into(),
                            ..Default::default()
                        },
                    );
                }
            }
        }
        s.save(store)?;
    }
    update_status(s);
    Ok(())
}

pub(super) fn update_status(s: &mut Session) {
    s.status = if s
        .candidates
        .iter()
        .any(|c| c.action != "skip" && !s.terminal(&c.key))
    {
        "ready"
    } else {
        "completed"
    }
    .into();
}
