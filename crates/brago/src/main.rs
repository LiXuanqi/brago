mod codex;
#[cfg(feature = "ui")]
mod demo;
mod registry;

use Error::{Internal, InvalidInput, PermissionDenied};
use brago_core::{
    backup,
    entry::{Actor, Status},
    evidence::{EvidenceInput, Material},
    ports::{CreateEntry, Curation, Error, Journal, Query, Reports, Store},
    report::Purpose,
    reviews,
    service::{Profile, Service},
    storage::{self, LocalStore},
};
use chrono::{Days, Local, Months, NaiveDate};
use clap::{Args, Parser, Subcommand, ValueEnum};
use registry::Registry;
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    fs,
    io::{self, Read},
    path::{Path, PathBuf},
    process::ExitCode,
};
use uuid::Uuid;

#[derive(Parser)]
#[command(about = "Brago — a local career journal", disable_version_flag = true)]
struct Cli {
    #[arg(short = 'V', long, exclusive = true)]
    version: bool,
    /// Alias or path. Overrides discovery and the registered default.
    #[arg(short, long, global = true, env = "BRAGO_WORKSPACE")]
    workspace: Option<String>,
    #[arg(long, global = true)]
    json: bool,
    /// Identify a trusted local agent. Use MCP for a restricted interface.
    #[arg(long, global = true)]
    agent: Option<String>,
    #[command(subcommand)]
    command: Option<Cmd>,
}

#[derive(Subcommand)]
enum Cmd {
    /// Install Brago's Codex skill and either daily or staging-only MCP.
    Setup {
        #[arg(value_parser=["codex"])]
        target: String,
        #[arg(long,value_parser=["manual","suggest","smart","backfill"])]
        mode: Option<String>,
    },
    /// Remove Brago-managed Codex settings and skill.
    Uninstall {
        #[arg(value_parser=["codex"])]
        target: String,
    },
    #[command(subcommand)]
    Project(ProjectCmd),
    /// Initialize a local directory and register its alias.
    Init {
        path: PathBuf,
        #[arg(long)]
        name: Option<String>,
    },
    #[command(subcommand)]
    Workspace(Workspace),
    /// Record a contribution. Use - to read stdin.
    Add(Box<Add>),
    /// Browse entries by work date.
    List(Filter),
    Search {
        query: String,
        #[command(flatten)]
        filter: Filter,
    },
    Inbox(Filter),
    Show {
        id: String,
        #[arg(long, conflicts_with = "json")]
        raw: bool,
        #[arg(long)]
        with_sources: bool,
    },
    /// Edit the Markdown body in $EDITOR.
    Edit {
        id: String,
    },
    Confirm {
        #[arg(required = true)]
        ids: Vec<String>,
    },
    Dismiss {
        #[arg(required = true)]
        ids: Vec<String>,
    },
    Highlight {
        #[arg(required = true)]
        ids: Vec<String>,
    },
    Unhighlight {
        #[arg(required = true)]
        ids: Vec<String>,
    },
    #[command(subcommand)]
    Evidence(EvidenceCmd),
    Projects,
    Tags,
    #[command(subcommand)]
    Report(ReportCmd),
    /// Export a checked report to stdout.
    Export {
        id: Uuid,
        #[arg(long)]
        include_evidence: bool,
    },
    /// Save a private backup without overwriting an existing file.
    Backup {
        file: PathBuf,
    },
    /// Restore into an empty directory.
    Restore {
        file: PathBuf,
        destination: PathBuf,
    },
    Doctor,
    Reindex,
    /// Explore a temporary journal with sample entries, reports and backfill.
    #[cfg(feature = "ui")]
    Demo {
        /// Print the local URL without opening a browser.
        #[arg(long)]
        no_open: bool,
        /// Bind a specific local port. By default the OS chooses a free one.
        #[arg(long, default_value_t = 0)]
        port: u16,
    },
    /// Start the local browser UI.
    Serve {
        #[arg(long, default_value_t = 4820)]
        port: u16,
    },
    /// Serve one explicit workspace via MCP stdio.
    Mcp {
        #[arg(long,default_value="manual",value_parser=["manual","suggest","smart"])]
        capture_mode: String,
        #[arg(long, value_enum, default_value = "capture")]
        access: Grant,
        #[arg(short, long)]
        project: Vec<String>,
    },
}
#[derive(Clone, ValueEnum)]
enum Grant {
    Capture,
    ReadOnly,
    Assistant,
    /// Read visible entries and stage backfill proposals without journal writes.
    Backfill,
}
#[derive(Subcommand)]
enum ProjectCmd {
    /// Associate a project with this Git origin or an explicit repository.
    Link {
        id: String,
        #[arg(long)]
        repository: Option<String>,
    },
}
#[derive(Subcommand)]
enum Workspace {
    List,
    Current,
    Use {
        name: String,
    },
    Register {
        path: PathBuf,
        #[arg(long)]
        name: Option<String>,
    },
    Unregister {
        name: String,
    },
}
#[derive(Subcommand)]
enum EvidenceCmd {
    Add {
        id: String,
        #[arg(long,group="material",required_unless_present_any=["file","text"])]
        url: Option<String>,
        #[arg(long, group = "material")]
        file: Option<PathBuf>,
        #[arg(long, group = "material")]
        text: Option<String>,
        #[arg(long)]
        request_id: Option<String>,
        #[arg(long)]
        title: Option<String>,
    },
    Confirm {
        id: String,
        evidence_id: Uuid,
    },
}
#[derive(Subcommand)]
enum ReportCmd {
    List,
    Show {
        id: Uuid,
    },
    Create {
        #[arg(long)]
        from: NaiveDate,
        #[arg(long)]
        to: NaiveDate,
        #[arg(long)]
        promotion: bool,
        /// Draft a peer review from this person's contribution notes.
        #[arg(long, conflicts_with = "promotion")]
        peer: Option<Uuid>,
        #[arg(long)]
        title: Option<String>,
        #[arg(long)]
        entry: Vec<String>,
    },
}
#[derive(Args, Default)]
struct Add {
    content: Option<String>,
    #[arg(long)]
    title: Option<String>,
    #[arg(short, long)]
    project: Vec<String>,
    #[arg(short, long)]
    tag: Vec<String>,
    #[arg(long)]
    source: Vec<String>,
    #[arg(long)]
    evidence: Vec<String>,
    #[arg(long)]
    date: Option<NaiveDate>,
    #[arg(long)]
    end_date: Option<NaiveDate>,
    #[arg(long)]
    highlight: bool,
    #[arg(long)]
    request_id: Option<String>,
    #[arg(long,value_parser=["json"],conflicts_with_all=["content","editor"])]
    input: Option<String>,
    #[arg(long, conflicts_with = "content")]
    editor: bool,
}
#[derive(Args)]
struct Filter {
    /// YYYY-MM-DD, 7d or 6m
    #[arg(long)]
    since: Option<String>,
    #[arg(long)]
    until: Option<NaiveDate>,
    #[arg(short, long)]
    project: Option<String>,
    #[arg(short, long)]
    tag: Option<String>,
    #[arg(long)]
    highlight: bool,
    #[arg(long)]
    status: Option<String>,
    #[arg(long)]
    limit: Option<usize>,
}
fn since(input: &str) -> Result<NaiveDate, Error> {
    let today = Local::now().date_naive();
    if let Some(days) = input.strip_suffix('d') {
        return today
            .checked_sub_days(Days::new(days.parse().map_err(|_| InvalidInput)?))
            .ok_or(InvalidInput);
    }
    if let Some(months) = input.strip_suffix('m') {
        return today
            .checked_sub_months(Months::new(months.parse().map_err(|_| InvalidInput)?))
            .ok_or(InvalidInput);
    }
    input.parse().map_err(|_| InvalidInput)
}

type Api = Service<LocalStore>;
fn resolve(api: &Api, id: &str) -> Result<Uuid, Error> {
    if let Ok(id) = id.parse::<Uuid>() {
        return Ok(id);
    }
    api.resolve_suffix(id)
}
fn evidence(material: Material, title: Option<String>) -> EvidenceInput {
    EvidenceInput {
        source_ref: None,
        title,
        material,
        provider: None,
        date: None,
        note: None,
        supports: vec![],
    }
}
fn edit(body: &str) -> Result<String, Error> {
    let file = tempfile::Builder::new()
        .suffix(".md")
        .tempfile()
        .map_err(|_| Internal)?;
    fs::write(file.path(), body).map_err(|_| Internal)?;
    let editor = std::env::var("EDITOR")
        .unwrap_or_else(|_| if cfg!(windows) { "notepad" } else { "vi" }.to_owned());
    let mut parts = editor.split_whitespace();
    let status = std::process::Command::new(parts.next().ok_or(InvalidInput)?)
        .args(parts)
        .arg(file.path())
        .status()
        .map_err(|_| Internal)?;
    if !status.success() {
        return Err(Internal);
    }
    fs::read_to_string(file.path()).map_err(|_| Internal)
}
fn add(api: &Api, args: Add) -> Result<Value, Error> {
    if !api.is_owner() && (args.highlight || args.editor) {
        return Err(PermissionDenied);
    }
    let input = if args.input.is_some() {
        if args.title.is_some()
            || !args.project.is_empty()
            || !args.tag.is_empty()
            || !args.source.is_empty()
            || !args.evidence.is_empty()
            || args.date.is_some()
            || args.end_date.is_some()
        {
            return Err(InvalidInput);
        }
        let mut input: CreateEntry =
            serde_json::from_reader(io::stdin()).map_err(|_| InvalidInput)?;
        if args.request_id.is_some() {
            input.request_id = args.request_id
        }
        input
    } else {
        let content = if args.editor {
            edit("")?
        } else if args.content.as_deref() == Some("-") {
            let mut text = String::new();
            io::stdin()
                .read_to_string(&mut text)
                .map_err(|_| Internal)?;
            text
        } else {
            args.content.ok_or(InvalidInput)?
        };
        CreateEntry {
            content,
            title: args.title,
            date: args.date,
            end_date: args.end_date,
            projects: args.project,
            tags: args.tag,
            collaborators: None,
            source_refs: vec![],
            sources: args
                .source
                .iter()
                .map(|id| resolve(api, id))
                .collect::<Result<_, _>>()?,
            evidence: args
                .evidence
                .into_iter()
                .map(|url| evidence(Material::Link { url, excerpt: None }, None))
                .collect(),
            request_id: args.request_id,
        }
    };
    Ok(json!(api.create_with_highlight(input, args.highlight)?))
}

fn alias(path: &Path, name: &Option<String>) -> Result<String, Error> {
    if let Some(name) = name {
        return Ok(name.clone());
    }
    let path = path.canonicalize().unwrap_or_else(|_| path.to_owned());
    let leaf = path
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or(InvalidInput)?;
    Ok(leaf
        .split(|c: char| !c.is_alphanumeric() && c != '_')
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join("-"))
}
fn workspace(
    cmd: &Cmd,
    registry: &Registry,
    selector: Option<&str>,
) -> Result<Option<Value>, Error> {
    let out = match cmd {
        Cmd::Init { path, name } | Cmd::Workspace(Workspace::Register { path, name }) => {
            let name = alias(path, name)?;
            Registry::update(|r| {
                if matches!(cmd, Cmd::Init { .. }) {
                    if r.workspaces.contains_key(&name) {
                        return Err(Error::Conflict);
                    }
                    if name.is_empty()
                        || !name
                            .chars()
                            .all(|c| c.is_alphanumeric() || "-_".contains(c))
                    {
                        return Err(InvalidInput);
                    }
                    LocalStore::init(path, &name)?;
                }
                r.register(name.clone(), LocalStore::open(path)?.root())
            })?;
            json!({"name":name,"path":path})
        }
        Cmd::Workspace(Workspace::Use { name }) => {
            Registry::update(|r| {
                LocalStore::open(r.workspaces.get(name).ok_or(Error::WorkspaceNotFound)?)?;
                r.default_workspace = Some(name.clone());
                Ok(())
            })?;
            json!(name)
        }
        Cmd::Workspace(Workspace::Unregister { name }) => {
            Registry::update(|r| {
                r.workspaces.remove(name).ok_or(Error::WorkspaceNotFound)?;
                if r.default_workspace.as_ref() == Some(name) {
                    r.default_workspace = None
                }
                Ok(())
            })?;
            json!(name)
        }
        Cmd::Workspace(Workspace::List) => json!(registry),
        Cmd::Workspace(Workspace::Current) => json!(registry.resolve(selector)?.0),
        Cmd::Restore { file, destination } => {
            backup::restore(destination, &fs::read(file).map_err(|_| InvalidInput)?)?;
            json!({"restored":destination})
        }
        _ => return Ok(None),
    };
    Ok(Some(out))
}

fn output(data: &Value, name: &str, machine: bool) {
    if machine {
        let mut meta = json!({"workspace":name});
        if let Some(list) = data.as_array() {
            meta["total"] = json!(list.len())
        }
        println!("{}", json!({"schema_version":1,"data":data,"meta":meta}));
    } else if let Some(text) = data.as_str() {
        println!("{text}")
    } else if let Some(list) = data.as_array() {
        for item in list {
            if let (Some(id), Some(title)) = (item["id"].as_str(), item["title"].as_str()) {
                println!(
                    "{} {}  {}  {}",
                    if item["highlight"] == true {
                        "★"
                    } else if item["status"] == "unreviewed" {
                        "○"
                    } else {
                        " "
                    },
                    id,
                    item["date"].as_str().unwrap_or_default(),
                    title
                )
            } else if let Some(s) = item.as_str() {
                println!("{s}")
            } else {
                println!("{item}")
            }
        }
    } else {
        println!("{data:#}")
    }
}

fn record(api: &Api, cmd: Cmd) -> Result<Value, Error> {
    let store = api.store();
    let keyword = if let Cmd::Search { query, .. } = &cmd {
        Some(query.clone())
    } else {
        None
    };
    let inbox = matches!(cmd, Cmd::Inbox(_));
    match cmd {
        Cmd::Add(args) => add(api, *args),
        Cmd::List(f) | Cmd::Inbox(f) | Cmd::Search { filter: f, .. } => {
            let query = Query {
                since: f.since.map(|date| since(&date)).transpose()?,
                until: f.until,
                project: f.project,
                tag: f.tag,
                highlight: f.highlight.then_some(true),
                keyword,
                status: f
                    .status
                    .map(|s| serde_json::from_value(json!(s)).map_err(|_| InvalidInput))
                    .transpose()?,
                limit: if inbox { None } else { f.limit },
            };
            let mut items = api.list(query)?;
            if inbox {
                let pending: std::collections::HashSet<_> = store
                    .entries()?
                    .into_iter()
                    .filter(|row| {
                        row.value
                            .evidence
                            .iter()
                            .any(|ev| ev.status == Status::Unreviewed)
                    })
                    .map(|row| row.value.id)
                    .collect();
                items.retain(|item| {
                    item.status != Status::Dismissed
                        && (item.status == Status::Unreviewed || pending.contains(&item.id))
                });
                if let Some(limit) = f.limit {
                    items.truncate(limit)
                }
            }
            Ok(json!(items))
        }
        Cmd::Show {
            id,
            raw,
            with_sources,
        } => {
            let id = resolve(api, &id)?;
            if raw {
                return Ok(json!(store.raw(id)?));
            }
            let entry = api.get(id)?;
            let mut v = json!(entry.value);
            v["revision"] = json!(entry.revision);
            if with_sources {
                let sources = entry
                    .value
                    .sources
                    .iter()
                    .map(|id| api.get(*id))
                    .collect::<Result<Vec<_>, _>>()?;
                v["related"] = json!(sources);
            }
            Ok(v)
        }
        Cmd::Edit { id } => {
            let id = resolve(api, &id)?;
            let old = api.get(id)?;
            let e = old.value;
            api.edit(
                id,
                &old.revision,
                CreateEntry {
                    content: edit(&e.content)?,
                    title: e.title,
                    projects: e.projects,
                    tags: e.tags,
                    collaborators: None,
                    source_refs: e.source_refs,
                    sources: e.sources,
                    date: Some(e.date),
                    end_date: e.end_date,
                    request_id: None,
                    evidence: vec![],
                },
            )?;
            Ok(json!(id))
        }
        Cmd::Evidence(EvidenceCmd::Add {
            id,
            url,
            file,
            text,
            request_id,
            title,
        }) => {
            let id = resolve(api, &id)?;
            let mut current = api.get(id)?;
            let material = if let Some(path) = file {
                if !api.is_owner() {
                    return Err(PermissionDenied);
                }
                let file = store.import_file(
                    path.to_str().ok_or(InvalidInput)?,
                    &fs::read(path.as_path()).map_err(|_| InvalidInput)?,
                )?;
                if ["png", "jpg", "jpeg", "gif", "webp"]
                    .contains(&file.rsplit('.').next().unwrap_or(""))
                {
                    Material::Image {
                        path: file,
                        url: None,
                        excerpt: None,
                    }
                } else {
                    Material::File {
                        path: file,
                        url: None,
                        excerpt: None,
                    }
                }
            } else if let Some(excerpt) = text {
                Material::Text { excerpt, url: None }
            } else {
                Material::Link {
                    url: url.ok_or(InvalidInput)?,
                    excerpt: None,
                }
            };
            let input = evidence(material, title);
            // The CLI owns this read-modify-write. Retry only if a competing
            // append left the contribution and its existing evidence intact.
            for _ in 0..8 {
                match api.append_evidence(
                    id,
                    &current.revision,
                    input.clone(),
                    request_id.as_deref(),
                ) {
                    Err(Error::Conflict) => {
                        let next = api.get(id)?;
                        let mut comparable = next.value.clone();
                        comparable.updated_at = current.value.updated_at;
                        comparable.evidence.truncate(current.value.evidence.len());
                        if next.revision == current.revision
                            || json!(comparable) != json!(current.value)
                        {
                            return Err(Error::Conflict);
                        }
                        current = next;
                    }
                    result => return Ok(json!(result?)),
                }
            }
            Err(Error::Conflict)
        }
        Cmd::Evidence(EvidenceCmd::Confirm { id, evidence_id }) => {
            let id = resolve(api, &id)?;
            api.review_evidence(id, evidence_id, &api.get(id)?.revision, Status::Confirmed)?;
            Ok(json!(evidence_id))
        }
        Cmd::Projects => {
            let (mut projects, _) = api.classifications()?;
            projects.extend(store.projects()?.into_iter().map(|p| p.id));
            Ok(json!(projects))
        }
        Cmd::Tags => Ok(json!(api.classifications()?.1)),
        Cmd::Doctor | Cmd::Reindex => {
            let mut index = store.scan()?;
            store.scan_projects(&mut index.warnings)?;
            Ok(json!({"entries":index.entries.len(),"warnings":index.warnings}))
        }
        Cmd::Backup { file } => {
            let path = std::path::absolute(&file).map_err(|_| InvalidInput)?;
            storage::atomic_write(&path, &backup::export(store)?, false)?;
            Ok(json!({"backup":file}))
        }
        Cmd::Report(ReportCmd::Create {
            from,
            to,
            promotion,
            peer,
            title,
            entry,
        }) => {
            let entry_ids = entry
                .iter()
                .map(|id| resolve(api, id))
                .collect::<Result<_, _>>()?;
            let purpose = if peer.is_some() {
                Purpose::PeerReview
            } else if promotion {
                Purpose::PromotionPacket
            } else {
                Purpose::SelfReview
            };
            let r = reviews::generate(
                store,
                reviews::Generate {
                    peer_id: peer,
                    from,
                    to,
                    purpose,
                    title,
                    entry_ids,
                },
            )?;
            store.save_report(&r, None)?;
            Ok(json!(r))
        }
        Cmd::Report(ReportCmd::List) => Ok(json!(
            reviews::list(store)?
                .into_iter()
                .map(|r| json!({"id":r.value.id,"title":r.value.title}))
                .collect::<Vec<_>>()
        )),
        Cmd::Report(ReportCmd::Show { id }) => Ok(json!(store.load_report(id)?)),
        Cmd::Export {
            id,
            include_evidence,
        } => Ok(json!(reviews::render(
            store,
            &store.load_report(id)?.value,
            include_evidence
        )?)),
        _ => Err(InvalidInput),
    }
}
fn batch(api: &Api, cmd: &Cmd, ids: &[String], name: &str, json_mode: bool) -> Result<(), Error> {
    let mut results = vec![];
    let mut failed = vec![];
    for key in ids {
        let apply = || {
            let id = resolve(api, key)?;
            let rev = api.get(id)?.revision;
            match cmd {
                Cmd::Confirm { .. } => api.set_status(id, &rev, Status::Confirmed),
                Cmd::Dismiss { .. } => api.set_status(id, &rev, Status::Dismissed),
                Cmd::Highlight { .. } => api.set_highlight(id, &rev, true),
                _ => api.set_highlight(id, &rev, false),
            }
        };
        let error = apply().err();
        if let Some(e) = error {
            failed.push(e)
        }
        results.push(json!({"id":key,"error":error}));
    }
    if ids.len() == 1 && !failed.is_empty() {
        return Err(failed[0]);
    }
    output(&json!(results), name, json_mode);
    if !failed.is_empty() {
        return Err(Error::PartialSuccess);
    }
    Ok(())
}
async fn run(cli: Cli) -> Result<(), Error> {
    if cli.version {
        println!("brago {}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }
    let Some(cmd) = cli.command else {
        use clap::CommandFactory;
        Cli::command().print_help().map_err(|_| Internal)?;
        return Ok(());
    };
    if cli.agent.is_some()
        && !matches!(
            cmd,
            Cmd::Mcp { .. }
                | Cmd::Add(_)
                | Cmd::List(_)
                | Cmd::Search { .. }
                | Cmd::Show { raw: false, .. }
                | Cmd::Evidence(EvidenceCmd::Add { .. })
        )
    {
        return Err(PermissionDenied);
    }
    #[cfg(feature = "ui")]
    if let Cmd::Demo { port, no_open } = cmd {
        return demo::run(port, no_open).await;
    }
    if let Cmd::Uninstall { .. } = cmd {
        output(&codex::configure(None)?, "", cli.json);
        return Ok(());
    }
    let registry = Registry::read()?;
    let selector = cli.workspace.as_deref();
    if let Some(result) = workspace(&cmd, &registry, selector)? {
        output(&result, "", cli.json);
        return Ok(());
    }
    let (name, store) = registry.resolve(selector)?;
    if let Cmd::Setup { mode, .. } = cmd {
        if selector.is_none() {
            eprintln!("Select a workspace with -w");
            return Err(InvalidInput);
        }
        let mode = codex::choose(mode, cli.json)?;
        output(
            &codex::configure(Some((store.root(), &mode)))?,
            &name,
            cli.json,
        );
        return Ok(());
    }
    if let Cmd::Project(ProjectCmd::Link { id, repository }) = cmd {
        output(&codex::link(&store, id, repository)?, &name, cli.json);
        return Ok(());
    }
    if let Cmd::Mcp {
        access,
        project,
        capture_mode,
    } = cmd
    {
        if capture_mode == "smart" && !matches!(access, Grant::Assistant) {
            return Err(InvalidInput);
        }
        if selector.is_none() {
            return Err(InvalidInput);
        }
        let capture_mode = if matches!(access, Grant::Backfill) {
            if capture_mode != "manual" {
                return Err(InvalidInput);
            }
            "backfill".into()
        } else {
            capture_mode
        };
        let profile = match access {
            Grant::Capture => Profile::Capture,
            Grant::ReadOnly | Grant::Backfill => Profile::ReadOnly,
            Grant::Assistant => Profile::Assistant,
        };
        let agent = Actor::Agent {
            name: cli.agent.unwrap_or_else(|| "mcp".into()),
        };
        let api = Service::new(store, agent, profile).scope(project);
        return brago_mcp::serve(api, name, capture_mode)
            .await
            .map_err(|_| Internal);
    }
    if let Cmd::Serve { port } = cmd {
        let mut stores: BTreeMap<_, _> = registry
            .workspaces
            .iter()
            .filter_map(|(alias, path)| LocalStore::open(path).ok().map(|s| (alias.clone(), s)))
            .collect();
        stores.insert(name.clone(), store);
        return brago_server::serve(port, name, stores).await.map_err(|e| {
            eprintln!("{e}");
            Internal
        });
    }
    let api = if let Some(name) = cli.agent {
        Service::new(store, Actor::Agent { name }, Profile::Assistant)
    } else {
        Service::owner(store)
    };
    if let Cmd::Confirm { ids }
    | Cmd::Dismiss { ids }
    | Cmd::Highlight { ids }
    | Cmd::Unhighlight { ids } = &cmd
    {
        return batch(&api, &cmd, ids, &name, cli.json);
    }
    let data = record(&api, cmd)?;
    output(&data, &name, cli.json);
    Ok(())
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> ExitCode {
    let machine = std::env::args_os().any(|arg| arg == "--json");
    let cli = match Cli::try_parse() {
        Ok(cli) => cli,
        Err(e) if machine && e.use_stderr() => return failure(InvalidInput, true),
        Err(e) => e.exit(),
    };
    match run(cli).await {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => failure(e, machine),
    }
}
fn failure(e: Error, machine: bool) -> ExitCode {
    let message = match e {
        Error::WorkspaceNotFound => {
            "Workspace not found. Run brago init <path> or specify -w <workspace>."
        }
        Error::EntryNotFound => "Record not found.",
        Error::InvalidInput => {
            "Invalid input. Check fields, dates and references. MCP requires -w <workspace>."
        }
        Error::Conflict => "Conflict. Check the target, request ID or latest revision.",
        Error::PermissionDenied => "Operation is not permitted.",
        Error::Locked => "Workspace busy. Try again.",
        Error::PartialSuccess => "Some items failed. See per-item results.",
        Error::Internal => "Operation failed. Check workspace files and permissions.",
    };
    if machine {
        eprintln!(
            "{}",
            json!({"schema_version":1,"error":{"code":e,"message":message,"retryable":e==Error::Locked}})
        )
    } else {
        eprintln!("brago: {message}")
    }
    ExitCode::from(e.exit_code())
}
