use super::{digest, render, statements};
use crate::{
    ports::{Error, Reports, Versioned},
    report::Report,
    storage::{LocalStore, atomic_write, decode, encode, rewrite},
};
use std::{fs, path::PathBuf};
use uuid::Uuid;

fn folder(store: &LocalStore) -> Result<PathBuf, Error> {
    let reports = store.root().join("reports");
    if reports.is_symlink() {
        return Err(Error::PermissionDenied);
    }
    Ok(reports)
}

/// Ignore human-authored documents without a canonical UUID filename.
/// Never follow report symlinks or expose the private revision archive.
pub fn list(store: &LocalStore) -> Result<Vec<Versioned<Report>>, Error> {
    let reports = folder(store)?;
    if !reports.exists() {
        return Ok(Vec::new());
    }
    let mut drafts = Vec::new();
    for item in fs::read_dir(reports).map_err(|_| Error::Internal)? {
        let item = item.map_err(|_| Error::Internal)?;
        let path = item.path();
        if path.extension().is_none_or(|ext| ext != "md") {
            continue;
        }
        let Some(id) = path
            .file_stem()
            .and_then(|s| s.to_str())
            .and_then(|s| Uuid::parse_str(s).ok())
        else {
            continue;
        };
        if path.file_name() != Some(format!("{id}.md").as_ref()) {
            continue;
        }
        // One broken draft should not lock the owner out of the workspace.
        // Loading a specific ID still returns the precise error.
        match store.load_report(id) {
            Ok(row) => drafts.push(row),
            Err(Error::InvalidInput | Error::EntryNotFound | Error::PermissionDenied) => continue,
            Err(error) => return Err(error),
        }
    }
    drafts.sort_by_key(|row| std::cmp::Reverse(row.value.id));
    Ok(drafts)
}

impl Reports for LocalStore {
    fn load_report(&self, id: Uuid) -> Result<Versioned<Report>, Error> {
        let path = folder(self)?.join(format!("{id}.md"));
        if path.is_symlink() {
            return Err(Error::PermissionDenied);
        }
        if !path.is_file() {
            return Err(Error::EntryNotFound);
        }
        let raw = String::from_utf8(fs::read(path).map_err(|_| Error::Internal)?)
            .map_err(|_| Error::InvalidInput)?;
        let value: Report = decode(&raw)?;
        if value.id != id || value.schema_version != 1 {
            return Err(Error::InvalidInput);
        }
        Ok(Versioned {
            revision: digest(raw.as_bytes()),
            value,
        })
    }

    fn save_report(&self, report: &Report, expected: Option<&str>) -> Result<(), Error> {
        statements(report)?;
        let _guard = self.lock()?;
        let folder = folder(self)?;
        fs::create_dir_all(&folder).map_err(|_| Error::Internal)?;
        let path = folder.join(format!("{}.md", report.id));
        if path.is_symlink() {
            return Err(Error::PermissionDenied);
        }
        let mut next = report.clone();
        let text = if let Some(expected) = expected {
            let prev = self.load_report(report.id)?;
            if prev.revision != expected {
                return Err(Error::Conflict);
            }
            let archive = folder.join(".history");
            if archive.is_symlink() {
                return Err(Error::PermissionDenied);
            }
            fs::create_dir_all(&archive).map_err(|_| Error::Internal)?;
            let old = fs::read(&path).map_err(|_| Error::Internal)?;
            if digest(&old) != expected {
                return Err(Error::Conflict);
            }
            let prior = archive.join(format!(
                "{}-v{}-{}.md",
                report.id, prev.value.version, prev.revision
            ));
            if prior.is_symlink() {
                return Err(Error::PermissionDenied);
            }
            if prior.exists() {
                if fs::read(&prior).map_err(|_| Error::Internal)? != old {
                    return Err(Error::Conflict);
                }
            } else {
                atomic_write(&prior, &old, false)?;
            }
            next.version = prev.value.version.checked_add(1).ok_or(Error::Conflict)?;
            rewrite(
                std::str::from_utf8(&old).map_err(|_| Error::InvalidInput)?,
                &next,
            )?
        } else {
            next.version = 1;
            encode(&next)?
        };
        atomic_write(&path, text.as_bytes(), expected.is_some())
    }

    fn preview_markdown(&self, report: &Report) -> Result<String, Error> {
        render(self, report, false)
    }
}
