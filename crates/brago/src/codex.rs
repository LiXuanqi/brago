use super::*;
use brago_core::{capture::repository, entry::Project, ports::Error::Conflict};
use std::{env, io::IsTerminal};

pub fn link(store: &LocalStore, id: String, raw: Option<String>) -> Result<Value, Error> {
    let raw = match raw {
        Some(s) => s,
        None => {
            let output = std::process::Command::new("git")
                .args(["config", "--local", "--get", "remote.origin.url"])
                .output()
                .map_err(|_| InvalidInput)?;
            if !output.status.success() {
                return Err(InvalidInput);
            }
            String::from_utf8(output.stdout).map_err(|_| InvalidInput)?
        }
    };
    let key = repository(&raw)?;
    let mut project = Project {
        id: id.clone(),
        name: None,
        status: None,
        start_date: None,
        end_date: None,
        repositories: vec![],
        tags: vec![],
        content: String::new(),
    };
    let mut revision = None;
    let mut linked = false;
    for doc in store.project_docs()? {
        let matches = doc
            .value
            .repositories
            .iter()
            .any(|r| repository(r).as_ref() == Ok(&key));
        if doc.value.id == id {
            project = doc.value;
            revision = Some(doc.revision);
            linked = matches;
        } else if matches {
            return Err(Conflict);
        }
    }
    if !linked {
        project.repositories.push(key.clone());
        store.save_project(&project, revision.as_deref())?;
    }
    Ok(json!({"project":id,"repository":key}))
}

pub fn choose(mode: Option<String>, machine: bool) -> Result<String, Error> {
    if let Some(mode) = mode {
        return Ok(mode);
    }
    if machine || !io::stdin().is_terminal() {
        return Ok("manual".into());
    }
    eprintln!(
        "All modes can read agent-visible entries. Choose Codex access:\n1 smart (record linked milestones automatically)\n2 suggest (ask before writing)\n3 manual (only on request) [default]\n4 backfill (stage historical proposals only)"
    );
    let mut line = String::new();
    io::stdin().read_line(&mut line).map_err(|_| Internal)?;
    Ok(match line.trim() {
        "1" | "smart" => "smart",
        "2" | "suggest" => "suggest",
        "3" | "manual" | "" => "manual",
        "4" | "backfill" => "backfill",
        _ => return Err(InvalidInput),
    }
    .into())
}

macro_rules! assets {
    ($($path:literal),*) => { [$(($path,include_str!(concat!("../../../skills/brago/",$path)))),*] };
}

fn read(path: &Path) -> Result<Option<String>, Error> {
    if path.is_symlink() {
        return Err(PermissionDenied);
    }
    match fs::read_to_string(path) {
        Ok(s) => Ok(Some(s)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(_) => Err(Internal),
    }
}

type Manifest = BTreeMap<String, String>;

/// Preflight all edits. Only previously installed bytes can be replaced.
pub fn configure(setup: Option<(&Path, &str)>) -> Result<Value, Error> {
    let home = env::var_os("HOME")
        .or_else(|| env::var_os("USERPROFILE"))
        .map(PathBuf::from)
        .ok_or(InvalidInput)?;
    let dir = env::var_os("CODEX_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| home.join(".codex"));
    if !home.is_absolute() || !dir.is_absolute() {
        return Err(InvalidInput);
    }
    let skill = home.join(".agents/skills/brago");
    let state = dir.join("brago-install.json");
    fs::create_dir_all(&dir).map_err(|_| Internal)?;
    let _lock = storage::acquire(&dir.join("brago-install.lock"))?;
    let saved = read(&state)?;
    let old: Manifest =
        serde_json::from_str(saved.as_deref().unwrap_or("{}")).map_err(|_| Conflict)?;
    if setup.is_none() && saved.is_none() {
        return Ok(json!("Brago is not installed"));
    }
    let mut next = Manifest::new();
    let mut changes = vec![];
    for (key, path) in [
        ("config.toml", dir.join("config.toml")),
        ("AGENTS.md", dir.join("AGENTS.md")),
    ] {
        let before = read(&path)?;
        let mut base = before.clone().unwrap_or_default();
        if let Some(block) = old.get(key) {
            if block.is_empty() || base.matches(block).count() != 1 {
                return Err(Conflict);
            }
            let separator = if block.starts_with('\n') && !base.ends_with(block) {
                "\n"
            } else {
                ""
            };
            base = base.replacen(block, separator, 1);
        }
        if base.contains("brago:start") || base.contains("brago:end") {
            return Err(Conflict);
        }
        let config = key == "config.toml";
        if config {
            let t = base.parse::<toml::Table>().map_err(|_| InvalidInput)?;
            if t.get("mcp_servers").and_then(|v| v.get("brago")).is_some() {
                return Err(Conflict);
            }
        }
        if let Some((root, mode)) = setup {
            let mut block = if config {
                let exe = env::current_exe().map_err(|_| Internal)?;
                let command = exe.to_str().ok_or(InvalidInput)?;
                let mut args = vec![
                    "-w",
                    root.to_str().ok_or(InvalidInput)?,
                    "--agent",
                    "codex",
                    "mcp",
                    "--access",
                    if mode == "backfill" {
                        "backfill"
                    } else {
                        "assistant"
                    },
                ];
                if mode != "backfill" {
                    args.extend(["--capture-mode", mode]);
                }
                let body = toml::to_string(&json!({"command":command,"args":args}))
                    .map_err(|_| Internal)?;
                format!("# brago:start\n[mcp_servers.brago]\n{body}# brago:end\n")
            } else {
                let rule = match mode {
                    "backfill" => {
                        "Invoke $brago only for explicit historical requests. Stage candidates for local review. Never create or change entries directly."
                    }
                    "smart" => {
                        "At a meaningful completed milestone, invoke $brago before the final reply. Auto-record only clear contributions in a uniquely linked repository. Skip routine work. Briefly report saves."
                    }
                    "suggest" => {
                        "At a meaningful completed milestone invoke $brago to propose a record. Wait for explicit approval before writing."
                    }
                    _ => "Use $brago only on explicit user request.",
                };
                format!(
                    "<!-- brago:start -->\nBrago mode {mode}. {rule} Historical backfill always requires preview and approval.\n<!-- brago:end -->\n"
                )
            };
            if !base.is_empty() && !base.ends_with('\n') {
                block.insert(0, '\n')
            }
            base.push_str(&block);
            next.insert(key.into(), block);
        }
        if config {
            let t = base.parse::<toml::Table>().map_err(|_| Conflict)?;
            if setup.is_some() && t.get("mcp_servers").and_then(|v| v.get("brago")).is_none() {
                return Err(Conflict);
            }
        }
        changes.push((path, before, Some(base)));
    }
    if skill.is_symlink() || skill.join("references").is_symlink() {
        return Err(PermissionDenied);
    }
    for (key, body) in assets!(
        "SKILL.md",
        "references/capture.md",
        "references/curate.md",
        "references/review.md",
        "references/backfill.md"
    ) {
        let path = skill.join(key);
        let before = read(&path)?;
        if before.is_some() && before.as_ref() != old.get(key) {
            return Err(Conflict);
        }
        if setup.is_some() {
            next.insert(key.into(), body.to_owned());
        }
        changes.push((path, before, next.get(key).cloned()));
    }
    changes.push((state, saved, setup.map(|_| json!(next).to_string())));
    for (i, (path, before, after)) in changes.iter().enumerate() {
        if let Err(error) = apply(path, before, after) {
            // Restore completed edits only if the files still match our bytes.
            for (path, before, after) in changes[..i].iter().rev() {
                if apply(path, after, before).is_err() {
                    return Err(Error::PartialSuccess);
                }
            }
            return Err(error);
        }
    }
    if setup.is_none() {
        let _ = fs::remove_dir(skill.join("references"));
        let _ = fs::remove_dir(&skill);
    }
    Ok(json!({"installed":setup.is_some(),"mode":setup.map(|(_,m)|m),"restart_codex":true}))
}

fn apply(path: &Path, before: &Option<String>, after: &Option<String>) -> Result<(), Error> {
    if before == after {
        return Ok(());
    }
    if &read(path)? != before {
        return Err(Conflict);
    }
    if let Some(body) = after {
        fs::create_dir_all(path.parent().ok_or(Internal)?).map_err(|_| Internal)?;
        storage::atomic_write(path, body.as_bytes(), before.is_some())
    } else {
        fs::remove_file(path).map_err(|_| Internal)
    }
}
