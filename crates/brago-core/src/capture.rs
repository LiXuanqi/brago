//! Deterministic repository routing and evidence-aware matching.
use crate::{
    entry::Status,
    evidence::{Access, Material},
    ports::{Error, Store},
    service::{Profile, Service},
};
use serde::Deserialize;
use serde_json::{Value, json};
use url::Url;

/// Accept network origins only. Do not retain credentials or URL parameters.
pub fn repository(raw: &str) -> Result<String, Error> {
    let raw = raw.trim();
    let full = if raw.contains("://") {
        raw.to_owned()
    } else if let Some((host, path)) = raw.split_once(':') {
        if host.contains('/') || path.starts_with('/') {
            return Err(Error::InvalidInput);
        }
        format!("ssh://{host}/{path}")
    } else {
        format!("https://{raw}")
    };
    let u = Url::parse(&full).map_err(|_| Error::InvalidInput)?;
    let host = u.host_str().ok_or(Error::InvalidInput)?;
    let path = u.path().trim_end_matches('/');
    let path = path
        .strip_suffix(".git")
        .unwrap_or(path)
        .trim_start_matches('/');
    if !matches!(u.scheme(), "https" | "http" | "ssh" | "git")
        || !host.contains('.')
        || u.port().is_some()
        || !path.contains('/')
        || path.split('/').any(|s| {
            s.is_empty()
                || !s
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
        })
        || (host == "github.com" && path.matches('/').count() != 1)
    {
        return Err(Error::InvalidInput);
    }
    let key = format!("{host}/{path}");
    Ok(if host == "github.com" {
        key.to_ascii_lowercase()
    } else {
        key
    })
}

pub fn reference(raw: &str) -> String {
    if let Ok(u) = Url::parse(raw)
        && u.host_str() == Some("github.com")
        && let Some(parts) = u.path_segments()
        && let [org, repo, "pull", n, ..] = parts.collect::<Vec<_>>().as_slice()
        && n.parse::<u64>().is_ok()
    {
        return format!("https://github.com/{org}/{repo}/pull/{n}").to_ascii_lowercase();
    }
    raw.to_owned()
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Related {
    pub project: String,
    pub title: Option<String>,
    #[serde(default)]
    pub keywords: Vec<String>,
    #[serde(default)]
    pub references: Vec<String>,
}

impl<S: Store> Service<S> {
    pub fn resolve_repository(&self, raw: &str) -> Result<Option<String>, Error> {
        if self.profile() == Profile::Capture {
            return Err(Error::PermissionDenied);
        }
        let key = repository(raw)?;
        let mut found = None;
        for p in self.store().projects()? {
            if p.repositories
                .iter()
                .any(|s| repository(s).ok().as_ref() == Some(&key))
            {
                if found.is_some() || !self.in_scope(std::slice::from_ref(&p.id)) {
                    return Ok(None);
                }
                found = Some(p.id);
            }
        }
        Ok(found)
    }

    pub fn related(&self, q: Related) -> Result<Value, Error> {
        if self.profile() == Profile::Capture || !self.in_scope(std::slice::from_ref(&q.project)) {
            return Err(Error::PermissionDenied);
        }
        let refs: Vec<_> = q.references.iter().map(|s| reference(s)).collect();
        let terms: std::collections::BTreeSet<_> = q
            .keywords
            .iter()
            .map(|s| s.trim().to_lowercase())
            .filter(|s| !s.is_empty())
            .collect();
        let mut exact = vec![];
        let mut candidates = vec![];
        for row in self.store().entries()? {
            let e = row.value;
            if !self.can_read(&e)
                || e.status == Status::Dismissed
                || !e.projects.contains(&q.project)
            {
                continue;
            }
            let matched = e.evidence.iter().any(|ev| {
                ev.status != Status::Dismissed
                    && (self.is_owner() || ev.access == Access::AgentAllowed)
                    && matches!(&ev.detail.material, Material::Link { url, .. } if refs.contains(&reference(url)))
            });
            let title = e.title.unwrap_or_else(|| {
                e.content
                    .trim()
                    .lines()
                    .next()
                    .unwrap_or("")
                    .chars()
                    .take(120)
                    .collect()
            });
            let same = q
                .title
                .as_ref()
                .is_some_and(|s| s.trim().to_lowercase() == title.to_lowercase());
            let body = format!("{}\n{}\n{}", title, e.content, e.tags.join("\n")).to_lowercase();
            let hits: Vec<_> = terms.iter().filter(|s| body.contains(s.as_str())).collect();
            let item = json!({"id":e.id,"revision":row.revision,"date":e.date,"title":title,"same_title":same,"keywords":hits,"reference_match":matched});
            if matched {
                exact.push(item)
            } else if same || !hits.is_empty() {
                candidates.push(((same, hits.len(), e.date, e.id), item))
            }
        }
        candidates.sort_by_key(|(key, _)| std::cmp::Reverse(*key));
        Ok(
            json!({"exact_matches":exact,"candidates":candidates.iter().take(5).map(|(_,v)|v).collect::<Vec<_>>(),"truncated":candidates.len()>5}),
        )
    }
}

#[test]
fn canonical_identity() {
    let key = "github.com/org/repo";
    for url in [
        "git@github.com:Org/Repo.git",
        "https://token@github.com/Org/Repo.git?key=123",
        "ssh://git@github.com/org/repo",
        key,
    ] {
        assert_eq!(repository(url).unwrap(), key);
    }
    for url in [
        "../work",
        "file:///org/repo",
        "https://github.com/org/repo/pull/2",
        "",
    ] {
        assert!(repository(url).is_err())
    }
    assert_eq!(
        reference("https://github.com/Org/Repo/pull/42/files#abc"),
        "https://github.com/org/repo/pull/42"
    );
    assert_ne!(
        reference("https://github.com/org/a/pull/1"),
        reference("https://github.com/org/b/pull/1")
    );
}
