//! Offline JSON backups include private records and raw attachments. They are
//! plaintext and for the workspace owner only. Never use them for reporting.
use crate::{
    entry::WorkspaceConfig,
    ports::Error,
    storage::{LocalStore, atomic_write},
};
use Error::{Conflict, Internal, InvalidInput, PermissionDenied};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    path::{Component, Path},
};
use walkdir::WalkDir;

const CONFIG: &str = ".brago/config.toml";
const DATA: &[&str] = &[
    "entries",
    "reports",
    "projects",
    "people",
    "attachments",
    ".brago/sources",
    ".brago/backfills",
];

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Archive {
    schema_version: u32,
    files: Vec<Item>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Item {
    path: String,
    digest: String,
    data: String,
}

fn allowed(path: &str) -> bool {
    if path == CONFIG {
        return true;
    }
    let Some((dir, _)) = path.split_once('/') else {
        return false;
    };
    let metadata = match path.split('/').collect::<Vec<_>>().as_slice() {
        [".brago", "sources", provider, shard, file] => {
            provider
                .chars()
                .all(|c| c.is_alphanumeric() || matches!(c, '_' | '-'))
                && shard.len() == 2
                && shard.bytes().all(|b| b.is_ascii_hexdigit())
                && file
                    .strip_suffix(".json")
                    .is_some_and(|s| uuid::Uuid::parse_str(s).is_ok())
        }
        [
            ".brago",
            "backfills",
            id,
            "session.json" | "progress.json" | "import-log.jsonl",
        ] => uuid::Uuid::parse_str(id).is_ok(),
        [".brago", "backfills", id, "candidates", file] => {
            uuid::Uuid::parse_str(id).is_ok()
                && file
                    .strip_suffix(".md")
                    .is_some_and(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()))
        }
        _ => false,
    };
    (metadata || DATA.contains(&dir))
        && !path.contains(['\\', ':', '\0'])
        && path.split('/').all(|segment| {
            !segment.is_empty()
                && !segment.ends_with(['.', ' '])
                && matches!(
                    Path::new(segment).components().next(),
                    Some(Component::Normal(_))
                )
        })
        && (metadata || dir == "attachments" || path.ends_with(".md"))
}

impl Item {
    fn new(path: String, bytes: &[u8]) -> Self {
        Self {
            path,
            digest: blake3::hash(bytes).to_hex().to_string(),
            data: STANDARD.encode(bytes),
        }
    }
}

fn metadata_bytes(config: &WorkspaceConfig) -> Result<Vec<u8>, Error> {
    if config.schema_version != 1 || config.name.trim().is_empty() {
        return Err(InvalidInput);
    }
    toml::to_string(config)
        .map(String::into_bytes)
        .map_err(|_| InvalidInput)
}

/// Capture one coherent view across participating Brago processes.
/// Include only recognized metadata, session files, Markdown and attachments.
pub fn export(store: &LocalStore) -> Result<Vec<u8>, Error> {
    let _guard = store.lock()?;
    let config = LocalStore::open(store.root())?.config;
    let mut files = vec![Item::new(CONFIG.into(), &metadata_bytes(&config)?)];
    for dir in DATA {
        let root = store.root().join(dir);
        if root.is_symlink() {
            return Err(PermissionDenied);
        }
        if !root.exists() {
            continue;
        }
        if !root.is_dir() {
            return Err(InvalidInput);
        }
        for item in WalkDir::new(root).follow_root_links(false) {
            let item = item.map_err(|_| Internal)?;
            if item.file_type().is_dir() {
                continue;
            }
            if !item.file_type().is_file() {
                return Err(PermissionDenied);
            }
            let path = item
                .path()
                .strip_prefix(store.root())
                .map_err(|_| InvalidInput)?
                .iter()
                .map(|part| part.to_str().ok_or(InvalidInput))
                .collect::<Result<Vec<_>, _>>()?
                .join("/");
            if !allowed(&path) {
                if *dir == "attachments" || path.ends_with(".md") {
                    return Err(InvalidInput);
                }
                continue;
            }
            files.push(Item::new(
                path,
                &fs::read(item.path()).map_err(|_| Internal)?,
            ));
        }
    }
    files.sort_by(|a, b| a.path.cmp(&b.path));
    serde_json::to_vec(&Archive {
        schema_version: 1,
        files,
    })
    .map_err(|_| Internal)
}

/// Stage on the destination filesystem. Reject non-empty destinations, unsafe
/// names, symlinks, corrupt payloads and duplicate paths before installing.
pub fn restore(dest: &Path, bytes: &[u8]) -> Result<(), Error> {
    if dest.is_symlink() || dest.file_name().is_none() {
        return Err(PermissionDenied);
    }
    if dest.exists()
        && (!dest.is_dir() || fs::read_dir(dest).map_err(|_| Internal)?.next().is_some())
    {
        return Err(Conflict);
    }
    let archive: Archive = serde_json::from_slice(bytes).map_err(|_| InvalidInput)?;
    if archive.schema_version != 1 {
        return Err(InvalidInput);
    }
    let parent = dest
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    fs::create_dir_all(parent).map_err(|_| Internal)?;
    let staged = tempfile::tempdir_in(parent).map_err(|_| Internal)?;
    for dir in [".brago", "entries", "reports"] {
        fs::create_dir(staged.path().join(dir)).map_err(|_| Internal)?;
    }
    for item in archive.files {
        if !allowed(&item.path) {
            return Err(PermissionDenied);
        }
        let mut data = STANDARD.decode(item.data).map_err(|_| InvalidInput)?;
        if blake3::hash(&data).to_hex().as_str() != item.digest {
            return Err(InvalidInput);
        }
        if item.path == CONFIG {
            let config: WorkspaceConfig =
                toml::from_str(std::str::from_utf8(&data).map_err(|_| InvalidInput)?)
                    .map_err(|_| InvalidInput)?;
            data = metadata_bytes(&config)?;
        }
        let path = staged.path().join(item.path);
        fs::create_dir_all(path.parent().ok_or(InvalidInput)?).map_err(|_| InvalidInput)?;
        atomic_write(&path, &data, false)?;
    }
    LocalStore::open(staged.path())?;
    // Windows does not replace an existing directory with rename. remove_dir
    // fails if another writer populated the previously empty destination.
    #[cfg(windows)]
    if dest.is_dir() {
        fs::remove_dir(dest).map_err(|_| Conflict)?;
    }
    fs::rename(staged.path(), dest).map_err(|_| Conflict)?;
    Ok(())
}
