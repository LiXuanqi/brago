use Error::{Internal, InvalidInput, WorkspaceNotFound};
use brago_core::{
    ports::Error,
    storage::{LocalStore, acquire, atomic_write},
};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    env, fs,
    path::{Path, PathBuf},
};

#[derive(Default, Serialize, Deserialize)]
pub struct Registry {
    pub default_workspace: Option<String>,
    pub workspaces: BTreeMap<String, PathBuf>,
}

fn home() -> Result<PathBuf, Error> {
    if let Some(dir) = env::var_os("BRAGO_CONFIG_DIR") {
        return Ok(dir.into());
    }
    let base = env::var_os("XDG_CONFIG_HOME")
        .or_else(|| env::var_os("APPDATA"))
        .map(PathBuf::from)
        .or_else(|| env::var_os("HOME").map(|dir| PathBuf::from(dir).join(".config")))
        .ok_or(Internal)?;
    Ok(base.join("brago"))
}

impl Registry {
    pub fn read() -> Result<Self, Error> {
        match fs::read_to_string(home()?.join("config.toml")) {
            Ok(text) => toml::from_str(&text).map_err(|_| InvalidInput),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            _ => Err(Internal),
        }
    }

    pub fn update(change: impl FnOnce(&mut Self) -> Result<(), Error>) -> Result<Self, Error> {
        let dir = home()?;
        fs::create_dir_all(&dir).map_err(|_| Internal)?;
        let _guard = acquire(&dir.join("config.lock"))?;
        let mut r = Self::read()?;
        change(&mut r)?;
        atomic_write(
            &dir.join("config.toml"),
            toml::to_string(&r).map_err(|_| Internal)?.as_bytes(),
            true,
        )?;
        Ok(r)
    }

    pub fn register(&mut self, name: String, path: &Path) -> Result<(), Error> {
        if name.is_empty()
            || !name
                .chars()
                .all(|c| c.is_alphanumeric() || "-_".contains(c))
        {
            return Err(InvalidInput);
        }
        if self.workspaces.get(&name).is_some_and(|old| old != path) {
            return Err(Error::Conflict);
        }
        self.default_workspace.get_or_insert(name.clone());
        self.workspaces.insert(name, path.to_owned());
        Ok(())
    }

    pub fn resolve(&self, selector: Option<&str>) -> Result<(String, LocalStore), Error> {
        let cwd = env::current_dir().map_err(|_| Internal)?;
        let path = if let Some(name) = selector {
            if name.trim().is_empty() {
                return Err(InvalidInput);
            }
            self.workspaces
                .get(name)
                .cloned()
                .unwrap_or_else(|| PathBuf::from(name))
        } else if let Some(root) = cwd
            .ancestors()
            .find(|p| p.join(".brago/config.toml").is_file())
        {
            root.to_owned()
        } else {
            self.workspaces
                .get(self.default_workspace.as_ref().ok_or(WorkspaceNotFound)?)
                .ok_or(WorkspaceNotFound)?
                .clone()
        };
        let s = LocalStore::open(&path)?;
        let alias = self
            .workspaces
            .iter()
            .find(|(_, p)| p.as_path() == s.root())
            .map(|(a, _)| a.clone())
            .unwrap_or_else(|| s.root().display().to_string());
        Ok((alias, s))
    }
}
