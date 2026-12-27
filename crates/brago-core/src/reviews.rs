//! Owner-only review builder. Snapshots track provenance and changes, not the
//! truth of a claim. Preparing a report never confirms an entry or evidence.
mod markdown;
mod repository;

pub use markdown::render;
pub use repository::list;

use crate::{
    entry::{Entry, Status},
    evidence::{Evidence, Material},
    ports::{Error, Store},
    report::{Citation, Purpose, Report, Snapshot},
};
use chrono::NaiveDate;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use uuid::Uuid;

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Generate {
    #[serde(default = "self_review")]
    pub purpose: Purpose,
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

fn snapshot(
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
        entry_content: fingerprint(&(
            entry.id,
            &entry.title,
            &entry.content,
            entry.date,
            entry.end_date,
            &entry.projects,
            &entry.sources,
            &entry.created_by,
        ))?,
        evidence: evidence.map(fingerprint).transpose()?,
        attachment,
    })
}

// A disk Store may rescan when reading by ID. Take one fresh view for each
// operation, so N citations never trigger N full workspace scans.
type Sources = HashMap<Uuid, Entry>;
fn sources(store: &impl Store) -> Result<Sources, Error> {
    let mut sources = HashMap::new();
    for row in store.entries()? {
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
    let wanted: HashSet<_> = input.entry_ids.into_iter().collect();
    let mut selected = sources(store)?;
    selected.retain(|id, entry| {
        entry.overlaps(input.from, input.to) && (wanted.is_empty() || wanted.contains(id))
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
    entries.retain(|e| !covered.contains(&e.id));
    if entries.is_empty() {
        return Err(Error::InvalidInput);
    }
    entries.sort_by_key(|e| (!e.highlight, e.date, e.id));
    let title = input.title.unwrap_or_else(|| match input.purpose {
        Purpose::SelfReview => "Self review".into(),
        Purpose::PromotionPacket => "Promotion packet".into(),
    });
    if title.trim().is_empty() || title.contains(['\n', '\r']) {
        return Err(Error::InvalidInput);
    }
    let mut paragraphs = Vec::new();
    let mut citations = Vec::new();
    for entry in entries {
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
        reviewed: Some(snapshot(store, entry, ev, text)?),
    });
    block.push_str(&format!("[^{id}]"));
    Ok(())
}

/// Markers follow the statement they refer to. Adjacent markers refer to
/// the same statement. Reject stray text rather than export an uncited tail.
fn statements(report: &Report) -> Result<HashMap<Uuid, &str>, Error> {
    if report.schema_version != 1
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
    let current = snapshot(store, entry, evidence, text)?;
    Ok((entry, current))
}

pub fn check(store: &impl Store, report: &Report) -> Result<Vec<Issue>, Error> {
    let texts = statements(report)?;
    let selected = sources(store)?;
    let mut issues = Vec::new();
    for citation in &report.citations {
        let reason = match resolve(store, &selected, citation, texts[&citation.id]) {
            Ok((_, current)) if citation.matches_review(&current) => continue,
            Ok(_) => "Statement or source has changed. Review it again.",
            Err(_) => "Source missing, inaccessible or unconfirmed.",
        };
        issues.push(Issue {
            citation_id: citation.id,
            reason: reason.to_owned(),
        });
    }
    Ok(issues)
}

/// Explicit owner action. Resolve the whole report before mutating any snapshot.
pub fn review(store: &impl Store, report: &mut Report) -> Result<(), Error> {
    let texts = statements(report)?;
    let selected = sources(store)?;
    let fresh = report
        .citations
        .iter()
        .map(|c| resolve(store, &selected, c, texts[&c.id]).map(|(_, s)| s))
        .collect::<Result<Vec<_>, _>>()?;
    for (citation, current) in report.citations.iter_mut().zip(fresh) {
        citation.reviewed = Some(current);
    }
    Ok(())
}
