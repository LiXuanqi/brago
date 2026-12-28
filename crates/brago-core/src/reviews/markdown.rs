use super::{digest, evidence_for, resolve, statements};
use crate::{
    evidence::{Evidence, Export, Material},
    ports::{Error, Store},
    report::Report,
};
use std::collections::{HashMap, HashSet};
use url::Url;

fn public_url(raw: &str) -> Option<String> {
    let url = Url::parse(raw).ok()?;
    (matches!(url.scheme(), "http" | "https")
        && url.username().is_empty()
        && url.password().is_none()
        && url.host().is_some())
    .then(|| format!("<{url}>"))
}

// Never project arbitrary files into a document. Only opt-in image previews
// in recognized raster formats and explicitly exportable excerpts are embedded.
fn footnote(
    store: &impl Store,
    ev: &Evidence,
    expected: Option<&str>,
) -> Result<Option<String>, Error> {
    let material = &ev.detail.material;
    // Old clients used one policy for both choices. Resolve ambiguous
    // grants to the excerpt, never to the full screenshot.
    let policy = match (ev.export, material) {
        (Export::Embed, Material::Image { excerpt: None, .. }) => Export::Image,
        (other, _) => other,
    };
    match policy {
        Export::ReferenceOnly => Ok(None),
        Export::Link => {
            let url = match material {
                Material::Link { url, .. } => Some(url.as_str()),
                Material::Image { url, .. }
                | Material::File { url, .. }
                | Material::Text { url, .. } => url.as_deref(),
            };
            Ok(url.and_then(public_url))
        }
        Export::Image => {
            let Material::Image { path, .. } = material else {
                return Ok(None);
            };
            use base64::{Engine, engine::general_purpose::STANDARD};
            let bytes = store.attachment(path)?;
            if Some(digest(&bytes).as_str()) != expected {
                return Err(Error::Conflict);
            }
            let mime = if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
                "png"
            } else if bytes.starts_with(&[0xff, 0xd8, 0xff]) {
                "jpeg"
            } else {
                return Ok(None);
            };
            Ok(Some(format!(
                "![Evidence](data:image/{mime};base64,{})",
                STANDARD.encode(bytes)
            )))
        }
        Export::Excerpt | Export::Embed => {
            let excerpt = match material {
                Material::Text { excerpt, .. } => Some(excerpt.as_str()),
                Material::Link { excerpt, .. }
                | Material::File { excerpt, .. }
                | Material::Image { excerpt, .. } => excerpt.as_deref(),
            };
            Ok(excerpt.map(|s| redact(&s.split_whitespace().collect::<Vec<_>>().join(" "))))
        }
    }
}

// Defensive removal for pasted URLs and local paths in prose. Arbitrary human
// prose still requires owner review. Evidence fields never enter this text.
fn redact(text: &str) -> String {
    text.split_inclusive(char::is_whitespace)
        .map(|part| {
            let token = part.trim_end();
            let lower = token.to_ascii_lowercase();
            if lower.contains("://")
                || lower.contains("attachments/")
                || lower.contains("attachments\\")
                || lower.contains("](")
                || lower.contains("www.")
                || lower.contains("mailto:")
                || lower.starts_with('/')
                || lower.contains(":\\")
            {
                format!("[redacted]{}", &part[token.len()..])
            } else {
                part.replace('<', "&lt;").replace('>', "&gt;")
            }
        })
        .collect()
}

/// Re-resolve every source before rendering. A stale report must be reviewed
/// again. Markers are replaced in statement order, independent of array order.
pub fn render(
    store: &impl Store,
    report: &Report,
    include_evidence: bool,
) -> Result<String, Error> {
    let texts = statements(report)?;
    let selected = super::sources(store)?;
    let mut labels = HashMap::new();
    let mut cited = HashSet::new();
    for citation in &report.citations {
        let (entry, current) = resolve(
            report.peer_id,
            store,
            &selected,
            citation,
            texts[&citation.id],
        )?;
        cited.insert(entry.id);
        if !citation.matches_review(&current) {
            return Err(Error::Conflict);
        }
        if include_evidence
            && let Some(id) = citation.evidence_id
            && let Some(label) = footnote(
                store,
                evidence_for(entry, id)?,
                current.attachment.as_deref(),
            )?
        {
            labels.insert(citation.id.to_string(), label);
        }
    }
    // Catch verbatim pasted evidence, including unreviewed items on a cited
    // entry. Short, common words cannot safely identify a pasted quotation.
    let mut excerpts: Vec<_> = cited
        .iter()
        .flat_map(|id| &selected[id].evidence)
        .filter_map(|ev| match &ev.detail.material {
            Material::Text { excerpt, .. } => Some(excerpt.as_str()),
            Material::Link { excerpt, .. }
            | Material::Image { excerpt, .. }
            | Material::File { excerpt, .. } => excerpt.as_deref(),
        })
        .map(str::trim)
        .filter(|text| text.chars().take(8).count() == 8)
        .collect();
    excerpts.sort_unstable_by_key(|s| (std::cmp::Reverse(s.len()), *s));
    excerpts.dedup();
    let prose = |text: &str| {
        let mut text = text.to_owned();
        for excerpt in &excerpts {
            if text.contains(excerpt) {
                text = text.replace(excerpt, "[redacted]");
            }
        }
        redact(&text)
    };
    let mut output = format!("# {}\n\n", prose(&report.title));
    let mut notes = Vec::new();
    let mut rest = report.content.as_str();
    while let Some((statement, tail)) = rest.split_once("[^") {
        let (key, remaining) = tail.split_once(']').ok_or(Error::InvalidInput)?;
        output.push_str(&prose(statement));
        if let Some(label) = labels.get(key) {
            notes.push(label);
            output.push_str(&format!("[^{}]", notes.len()));
        }
        rest = remaining;
    }
    for (index, label) in notes.iter().enumerate() {
        output.push_str(&format!("\n\n[^{}]: {label}", index + 1));
    }
    output.push('\n');
    Ok(output)
}
