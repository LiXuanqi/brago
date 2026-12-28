use super::*;
use crate::{
    entry::{Actor, Entry, Status},
    evidence::{Access, EvidenceInput, Material},
    ports::Store,
    service::normalize,
    sources::SourceInput,
};

pub(super) fn service(store: &LocalStore) -> Service<LocalStore> {
    Service::new(
        store.clone(),
        Actor::Agent {
            name: "backfill".into(),
        },
        Profile::Assistant,
    )
}

fn link(e: &EvidenceInput) -> Option<String> {
    match &e.material {
        Material::Link { url, .. } => SourceInput::link(url, vec![]).ok().and_then(|s| s.url),
        _ => None,
    }
}

pub(super) fn duplicate(e: &Entry, input: &EvidenceInput) -> bool {
    e.evidence.iter().any(|old| {
        old.detail.source_ref.is_some() && old.detail.source_ref == input.source_ref
            || link(input).is_some_and(|l| Some(l) == link(&old.detail))
            || json!(old.detail) == json!(input)
    })
}

fn within(projects: &[String], allowed: &[String]) -> bool {
    allowed.is_empty() || (!projects.is_empty() && projects.iter().all(|p| allowed.contains(p)))
}

pub(super) fn validate(store: &LocalStore, s: &Session, c: &mut Candidate) -> Result<()> {
    let draft = &mut c.draft;
    normalize(draft)?;
    let start = draft.date.ok_or(InvalidInput)?;
    let end = draft.end_date.unwrap_or(start);
    if c.key.trim().is_empty()
        || c.key.len() > 256
        || !matches!(c.action.as_str(), "create" | "enrich" | "skip" | "review")
        || end < start
        || start > s.scope.to
        || end < s.scope.from
        || !draft.sources.is_empty()
        || draft.collaborators.is_some()
        || c.participants.len() > 100
        || c.participants
            .iter()
            .any(|p| !draft.source_refs.contains(&p.source_ref))
    {
        return Err(InvalidInput);
    }
    if !within(&draft.projects, &s.scope.projects) {
        return Err(PermissionDenied);
    }
    draft.request_id = None;
    let validator = service(store);
    for ev in &draft.evidence {
        validator.evidence(ev.clone())?;
    }
    let mut urls = BTreeSet::new();
    draft
        .evidence
        .retain(|e| link(e).is_none_or(|url| urls.insert(url)));
    Ok(())
}

pub(super) fn associations(
    store: &LocalStore,
    s: &Session,
    c: &Candidate,
) -> Result<(BTreeSet<Uuid>, BTreeSet<String>, bool)> {
    let mut hits = BTreeSet::new();
    let mut ignored = false;
    let mut versions = BTreeSet::new();
    let scope: BTreeSet<_> = c.draft.projects.iter().cloned().collect();
    if !c.draft.source_refs.is_empty() {
        for found in
            store.source_matches(&c.draft.source_refs, (!scope.is_empty()).then_some(&scope))?
        {
            let provider = found.provider.as_str();
            if !s.scope.providers.iter().any(|p| {
                p == provider
                    || (p == "documents"
                        && matches!(
                            provider,
                            "notion" | "google" | "google_docs" | "docs" | "web"
                        ))
            }) {
                return Err(PermissionDenied);
            }
            for p in c
                .participants
                .iter()
                .filter(|p| Some(p.source_ref) == found.id)
            {
                p.validate(provider)?;
            }
            hits.extend(found.linked_entries);
            ignored |= found.ignored;
            if let Some(fp) = found.fingerprint {
                versions.insert(format!("{:?}-{fp}", found.id));
            }
        }
    }
    let urls: BTreeSet<_> = c.draft.evidence.iter().filter_map(link).collect();
    if !urls.is_empty() {
        for row in store.entries()? {
            let entry = row.value;
            if entry.status != Status::Dismissed
                && within(&entry.projects, &s.scope.projects)
                && entry.evidence.iter().any(|e| {
                    e.access == Access::AgentAllowed
                        && e.status != Status::Dismissed
                        && link(&e.detail).is_some_and(|u| urls.contains(&u))
                })
            {
                hits.insert(entry.id);
            }
        }
    }
    Ok((hits, versions, ignored))
}

pub(super) fn target(
    store: &LocalStore,
    s: &Session,
    id: Uuid,
) -> Result<crate::ports::Versioned<Entry>> {
    let row = store.load(id).map_err(|_| PermissionDenied)?;
    if row.value.status == Status::Dismissed || !within(&row.value.projects, &s.scope.projects) {
        return Err(PermissionDenied);
    }
    Ok(row)
}

pub(super) fn upsert(
    store: &LocalStore,
    s: &mut Session,
    mut c: Candidate,
    agent: bool,
) -> Result<()> {
    if s.terminal(&c.key) || (agent && s.edited.contains(&c.key)) {
        return Ok(());
    }
    let previous = s.candidates.iter().find(|p| p.key == c.key);
    validate(store, s, &mut c)?;
    // When a client supplied only links, register known in-scope providers
    // using the same permalink rules as Smart Capture.
    let mut links = vec![];
    let mut positions = vec![];
    for (i, evidence) in c.draft.evidence.iter().enumerate() {
        if evidence.source_ref.is_none()
            && let Material::Link { url, .. } = &evidence.material
        {
            let input = SourceInput::link(url, c.draft.projects.clone())?;
            if input.provider != "web"
                && (s.scope.providers.contains(&input.provider)
                    || (input.provider == "google"
                        && s.scope.providers.iter().any(|v| v == "documents")))
            {
                links.push(input);
                positions.push(i);
            }
        }
    }
    if !links.is_empty() {
        let projects: BTreeSet<_> = c.draft.projects.iter().cloned().collect();
        let matches = store.resolve_sources(
            &links,
            Some("backfill"),
            (!projects.is_empty()).then_some(&projects),
        )?;
        for (i, hit) in positions.into_iter().zip(matches) {
            c.draft.evidence[i].source_ref = hit.id;
        }
        normalize(&mut c.draft)?;
    }
    let (hits, versions, ignored) = associations(store, s, &c)?;
    let manual = !agent && previous.is_some();
    if manual
        && previous.is_some_and(|prior| {
            prior.draft.source_refs == c.draft.source_refs
                && prior.action == c.action
                && prior.target_entry == c.target_entry
        })
        && (s.matches.get(&c.key) != Some(&hits)
            || s.fingerprints.get(&c.key) != Some(&versions)
            || ignored)
    {
        c.action = "review".into();
        c.match_reasons.push("Source changed after preview".into());
    }
    if !manual {
        let projects: BTreeSet<_> = s.scope.projects.iter().cloned().collect();
        let other = pending_except(
            store,
            (!projects.is_empty()).then_some(&projects),
            Some(s.id),
        )?;
        let duplicate_proposal = c.draft.source_refs.iter().any(|id| other.contains(id))
            || s.candidates.iter().any(|r| {
                r.key != c.key
                    && r.action != "skip"
                    && r.draft
                        .source_refs
                        .iter()
                        .any(|id| c.draft.source_refs.contains(id))
            });
        if ignored {
            c.action = "skip".into();
            c.match_reasons.push("Ignored source".into());
        } else if duplicate_proposal
            || hits.len() > 1
            || (!hits.is_empty() && c.target_entry.is_some_and(|id| !hits.contains(&id)))
        {
            c.action = "review".into();
            c.match_reasons
                .push("Multiple candidate or entry matches".into());
        } else if c.actionable()
            && let Some(id) = hits.first()
        {
            c.target_entry = Some(*id);
            c.action = "enrich".into();
            c.match_reasons.push("Shared source".into());
        }
    }
    if c.action == "create" {
        c.target_entry = None
    }
    if let Some(id) = c.target_entry {
        let row = target(store, s, id)?;
        if c.action == "enrich" {
            if (!manual && !within(&row.value.projects, &c.draft.projects))
                || c.target_revision
                    .as_ref()
                    .is_some_and(|r| r != &row.revision)
            {
                c.action = "review".into();
                c.match_reasons.push("Project or revision differs".into());
            } else if c.participants.is_empty()
                && c.draft
                    .source_refs
                    .iter()
                    .all(|r| row.value.source_refs.contains(r))
                && c.draft.evidence.iter().all(|ev| {
                    ev.source_ref.is_some()
                        && row.value.evidence.iter().any(|old| {
                            old.detail.source_ref == ev.source_ref
                                && old.access == Access::AgentAllowed
                        })
                })
            {
                c.action = "skip".into();
                c.match_reasons.push("Already recorded".into());
            }
        }
        c.target_revision = Some(row.revision);
    } else if c.action == "enrich" {
        return Err(InvalidInput);
    }
    if !manual {
        c.selected = c.actionable()
    }
    if !c.actionable() {
        c.selected = false
    }
    if manual {
        if previous.is_some_and(|old| {
            json!(old.participants) != json!(c.participants)
                || old.target_entry != c.target_entry
                || old.action != c.action
        }) {
            s.approved.remove(&c.key);
        }
        s.edited.insert(c.key.clone());
    }
    s.matches.insert(c.key.clone(), hits);
    s.fingerprints.insert(c.key.clone(), versions);
    if let Some(old) = s.candidates.iter_mut().find(|p| p.key == c.key) {
        *old = c
    } else {
        s.candidates.push(c)
    }
    Ok(())
}
