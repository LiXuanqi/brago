//! Owner-only review builder. Snapshots track provenance and changes, not the
//! truth of a claim. Preparing a report never confirms an entry or evidence.
mod markdown;
mod repository;

pub use markdown::render;
pub use repository::list;

use crate::{
    entry::{Entry, Status},
    evidence::{Evidence, Material},
    ports::{Error, Store, Versioned},
    report::{Citation, Purpose, Report, Snapshot},
};
use chrono::NaiveDate;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};
use uuid::Uuid;

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Generate {
    #[serde(default = "self_review")]
    pub purpose: Purpose,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub peer_id: Option<Uuid>,
    pub from: NaiveDate,
    pub to: NaiveDate,
    /// Empty means all confirmed records overlapping the selected period.
    #[serde(default)]
    pub entry_ids: Vec<Uuid>,
    pub title: Option<String>,
}

fn self_review() -> Purpose {
    Purpose::SelfReview
}

#[derive(Debug, Serialize)]
pub struct Issue {
    pub citation_id: Uuid,
    pub reason: String,
}

fn digest(bytes: &[u8]) -> String {
    blake3::hash(bytes).to_hex().to_string()
}

/// The review panel must display the exact attachment bytes checked by the owner.
pub fn attachment_matches(bytes: &[u8], expected: &str) -> bool {
    digest(bytes) == expected
}

fn fingerprint<T: Serialize>(value: &T) -> Result<String, Error> {
    Ok(digest(
        &serde_json::to_vec(value).map_err(|_| Error::Internal)?,
    ))
}

fn evidence_for(entry: &Entry, id: Uuid) -> Result<&Evidence, Error> {
    let mut candidates = entry.evidence.iter().filter(|ev| ev.id == id);
    let ev = candidates.next().ok_or(Error::EntryNotFound)?;
    if candidates.next().is_some() || ev.status != Status::Confirmed {
        return Err(Error::Conflict);
    }
    Ok(ev)
}

fn contribution(entry: &Entry, person: Uuid) -> Option<&str> {
    let mut links = entry
        .collaborators
        .iter()
        .filter(|link| link.person == person);
    let text = links.next()?.contribution.trim();
    (!text.is_empty() && links.next().is_none()).then_some(text)
}

fn snapshot(
    peer: Option<Uuid>,
    store: &impl Store,
    entry: &Entry,
    evidence: Option<&Evidence>,
    statement: &str,
) -> Result<Snapshot, Error> {
    let attachment = match evidence.map(|ev| &ev.detail.material) {
        Some(Material::File { path, .. } | Material::Image { path, .. }) => {
            Some(digest(&store.attachment(path)?))
        }
        _ => None,
    };
    Ok(Snapshot {
        statement: digest(statement.as_bytes()),
        // Adding evidence or a tag must not invalidate unrelated statements.
        entry_content: if let Some(person) = peer {
            if evidence.is_some() {
                return Err(Error::InvalidInput);
            }
            fingerprint(&(
                person,
                entry.id,
                entry.date,
                entry.end_date,
                contribution(entry, person).ok_or(Error::Conflict)?,
            ))?
        } else {
            fingerprint(&(
                entry.id,
                &entry.title,
                &entry.content,
                entry.date,
                entry.end_date,
                &entry.projects,
                &entry.sources,
                &entry.created_by,
            ))?
        },
        evidence: evidence.map(fingerprint).transpose()?,
        attachment,
    })
}

// A disk Store may rescan when reading by ID. Take one fresh view for each
// operation, so N citations never trigger N full workspace scans.
type Sources = HashMap<Uuid, Entry>;
fn sources(store: &impl Store) -> Result<Sources, Error> {
    index_sources(store.entries()?)
}

fn index_sources(rows: Vec<Versioned<Entry>>) -> Result<Sources, Error> {
    let mut sources = HashMap::new();
    for row in rows {
        let entry = row.value;
        if entry.status == Status::Confirmed && sources.insert(entry.id, entry).is_some() {
            return Err(Error::Conflict);
        }
    }
    Ok(sources)
}

/// Generate an offline draft from confirmed text. Never synthesize metrics
/// from evidence, project goals or unconfirmed entries.
pub fn generate(store: &impl Store, input: Generate) -> Result<Report, Error> {
    if input.from > input.to {
        return Err(Error::InvalidInput);
    }
    if matches!(input.purpose, Purpose::PeerReview) != input.peer_id.is_some() {
        return Err(Error::InvalidInput);
    }
    let peer_name = input.peer_id.map(|id| store.person_name(id)).transpose()?;
    let wanted: HashSet<_> = input.entry_ids.into_iter().collect();
    let mut selected = sources(store)?;
    selected.retain(|id, entry| {
        input
            .peer_id
            .is_none_or(|id| contribution(entry, id).is_some())
            && entry.overlaps(input.from, input.to)
            && (wanted.is_empty() || wanted.contains(id))
    });
    if !wanted.iter().all(|id| selected.contains_key(id)) {
        return Err(Error::Conflict);
    }
    let mut entries: Vec<_> = selected.values().collect();

    // When a selected synthesis covers a selected source, use the synthesis
    // once. A shared project or URL alone never collapses separate contributions.
    let covered: HashSet<_> = entries
        .iter()
        .flat_map(|e| e.sources.iter().copied())
        .collect();
    if input.peer_id.is_none() {
        entries.retain(|e| !covered.contains(&e.id));
    }
    if entries.is_empty() {
        return Err(Error::InvalidInput);
    }
    entries.sort_by_key(|e| (!e.highlight, e.date, e.id));
    let title = input.title.unwrap_or_else(|| match input.purpose {
        Purpose::PeerReview => format!("Peer review — {}", peer_name.unwrap_or_default()),
        Purpose::SelfReview => "Self review".into(),
        Purpose::PromotionPacket => "Promotion packet".into(),
    });
    if title.trim().is_empty() || title.contains(['\n', '\r']) {
        return Err(Error::InvalidInput);
    }
    let mut paragraphs = Vec::new();
    let mut citations = Vec::new();
    for entry in entries {
        if let Some(person) = input.peer_id {
            // Cite only the selected person's note. The activity body and evidence
            // may describe someone else, even on a shared project.
            let text = contribution(entry, person)
                .ok_or(Error::Conflict)?
                .replace("[^", "&#91;^");
            let id = Uuid::now_v7();
            citations.push(Citation {
                id,
                entry_id: entry.id,
                evidence_id: None,
                reviewed: Some(snapshot(Some(person), store, entry, None, &text)?),
            });
            paragraphs.push(format!("{text}[^{id}]"));
            continue;
        }
        let mut text = entry.content.trim().to_owned();
        if matches!(input.purpose, Purpose::PromotionPacket) {
            let heading = entry
                .title
                .as_deref()
                .filter(|s| !s.is_empty())
                .unwrap_or("Contribution");
            text = format!("## {heading}\n{text}");
        }
        if text.is_empty() {
            return Err(Error::InvalidInput);
        }
        // Preserve literal footnotes in user prose without creating citation IDs.
        text = text.replace("[^", "&#91;^");
        let mut block = text.clone();
        // A summary can cite original materials, but only from explicitly
        // selected, confirmed sources. Never copy source prose into the draft.
        let mut queue = vec![entry];
        let mut cited = HashSet::new();
        while let Some(origin) = queue.pop() {
            if !cited.insert(origin.id) {
                continue;
            }
            queue.extend(
                origin
                    .sources
                    .iter()
                    .rev()
                    .filter_map(|id| selected.get(id)),
            );
            let mut evidence = origin
                .evidence
                .iter()
                .filter(|ev| ev.status == Status::Confirmed)
                .peekable();
            if evidence.peek().is_none() {
                cite(store, origin, None, &text, &mut block, &mut citations)?;
            }
            for ev in evidence {
                cite(store, origin, Some(ev), &text, &mut block, &mut citations)?;
            }
        }
        paragraphs.push(block);
    }
    Ok(Report {
        schema_version: 1,
        id: Uuid::now_v7(),
        version: 1,
        title,
        purpose: input.purpose,
        peer_id: input.peer_id,
        from: input.from,
        to: input.to,
        content: paragraphs.join("\n\n"),
        citations,
    })
}

fn cite(
    store: &impl Store,
    entry: &Entry,
    ev: Option<&Evidence>,
    text: &str,
    block: &mut String,
    citations: &mut Vec<Citation>,
) -> Result<(), Error> {
    let id = Uuid::now_v7();
    citations.push(Citation {
        id,
        entry_id: entry.id,
        evidence_id: ev.map(|e| e.id),
        reviewed: Some(snapshot(None, store, entry, ev, text)?),
    });
    block.push_str(&format!("[^{id}]"));
    Ok(())
}

/// Markers follow the statement they refer to. Adjacent markers refer to
/// the same statement. Reject stray text rather than export an uncited tail.
fn statements(report: &Report) -> Result<HashMap<Uuid, &str>, Error> {
    if matches!(report.purpose, Purpose::PeerReview) != report.peer_id.is_some()
        || report.schema_version != 1
        || report.from > report.to
        || report.title.trim().is_empty()
        || report.title.contains(['\n', '\r'])
        || report.citations.is_empty()
    {
        return Err(Error::InvalidInput);
    }
    let mut rest = report.content.as_str();
    let mut statement = "";
    let mut map = HashMap::new();
    while let Some((preceding, tail)) = rest.split_once("[^") {
        let (id, remaining) = tail.split_once(']').ok_or(Error::InvalidInput)?;
        let key = Uuid::parse_str(id).map_err(|_| Error::InvalidInput)?;
        if !preceding.trim().is_empty() {
            statement = preceding.trim();
        }
        if key.to_string() != id || statement.is_empty() || map.insert(key, statement).is_some() {
            return Err(Error::InvalidInput);
        }
        rest = remaining;
    }
    let ids: HashSet<_> = report.citations.iter().map(|c| c.id).collect();
    if !rest.trim().is_empty()
        || map.len() != report.citations.len()
        || ids.len() != map.len()
        || !ids.iter().all(|id| map.contains_key(id))
    {
        return Err(Error::InvalidInput);
    }
    Ok(map)
}

fn resolve<'a>(
    peer: Option<Uuid>,
    store: &impl Store,
    selected: &'a Sources,
    citation: &Citation,
    text: &str,
) -> Result<(&'a Entry, Snapshot), Error> {
    let entry = selected.get(&citation.entry_id).ok_or(Error::Conflict)?;
    let evidence = citation
        .evidence_id
        .map(|id| evidence_for(entry, id))
        .transpose()?;
    let current = snapshot(peer, store, entry, evidence, text)?;
    Ok((entry, current))
}

/// Ephemeral precondition for the report editor. Never persisted in a draft.
#[derive(Debug, Serialize)]
pub struct ReviewCheck {
    pub issues: Vec<Issue>,
    pub entry_revisions: BTreeMap<Uuid, String>,
    pub attachment_digests: BTreeMap<Uuid, String>,
    pub review_token: Option<String>,
    #[serde(skip)]
    snapshots: Vec<Snapshot>,
}

pub fn check(store: &impl Store, report: &Report) -> Result<ReviewCheck, Error> {
    let texts = statements(report)?;
    let rows = store.entries()?;
    let cited: HashSet<_> = report.citations.iter().map(|c| c.entry_id).collect();
    let entry_revisions: BTreeMap<_, _> = rows
        .iter()
        .filter(|row| cited.contains(&row.value.id))
        .map(|row| (row.value.id, row.revision.clone()))
        .collect();
    let selected = index_sources(rows)?;
    let mut snapshots = Vec::new();
    let mut attachment_digests = BTreeMap::new();
    let mut issues = Vec::new();
    for citation in &report.citations {
        let reason = match resolve(
            report.peer_id,
            store,
            &selected,
            citation,
            texts[&citation.id],
        ) {
            Ok((_, current)) => {
                if let Some(digest) = &current.attachment {
                    attachment_digests.insert(citation.id, digest.clone());
                }
                let matches = citation.matches_review(&current);
                snapshots.push(current);
                if matches {
                    continue;
                }
                "Statement or source has changed. Review it again."
            }
            Err(_) => "Source missing, inaccessible or unconfirmed.",
        };
        issues.push(Issue {
            citation_id: citation.id,
            reason: reason.to_owned(),
        });
    }
    // Bind the exact draft, visible entry revisions and ordered evidence snapshots,
    // including file contents. A missing source can never be acknowledged.
    let review_token = if snapshots.len() == report.citations.len() {
        Some(fingerprint(&(report, &entry_revisions, &snapshots))?)
    } else {
        None
    };
    Ok(ReviewCheck {
        issues,
        entry_revisions,
        attachment_digests,
        review_token,
        snapshots,
    })
}

/// Apply only the snapshots that matched the owner's check. No further reads
/// after comparison can substitute new source material during approval.
pub fn review(store: &impl Store, report: &mut Report, expected: &str) -> Result<(), Error> {
    let current = check(store, report)?;
    if current.review_token.as_deref() != Some(expected) {
        return Err(Error::Conflict);
    }
    for (citation, snapshot) in report.citations.iter_mut().zip(current.snapshots) {
        citation.reviewed = Some(snapshot);
    }
    Ok(())
}
