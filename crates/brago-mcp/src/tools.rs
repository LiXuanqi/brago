use brago_core::{
    entry::Status,
    evidence::{EvidenceInput, Material},
    ports::{Error, Journal, Query},
    service::{Profile, Service},
    sources::SourceInput,
    storage::LocalStore,
};
use rmcp::model::Tool;
use serde::{Deserialize, de::DeserializeOwned};
use serde_json::{Value, json};
use uuid::Uuid;

fn tool(
    name: &'static str,
    description: &'static str,
    properties: Value,
    required: &[&str],
) -> Tool {
    let schema = json!({"type":"object","properties":properties,"required":required,"additionalProperties":false});
    Tool::new(name, description, schema.as_object().unwrap().clone())
}

pub(super) fn catalog(profile: Profile, mode: &str) -> Vec<Tool> {
    let mut tools = vec![tool(
        "get_workspace_info",
        "Show granted capabilities and visible classifications.",
        json!({}),
        &[],
    )];
    let text = json!({"type":"string","minLength":1});
    let strings = json!({"type":"array","items":text});
    let uuid = json!({"type":"string","format":"uuid"});
    let date = json!({"type":"string","format":"date"});
    let mut evidence = json!({"type":"object","additionalProperties":false,
        "properties":{
            "kind":{"enum":["link","text"]},"url":{"type":"string","format":"uri"},
            "excerpt":text,"note":text,"date":date,"title":text,"provider":text,
            "supports":{"type":"array","items":{"enum":["context","contribution","impact","feedback","collaboration","decision"]}}
        },
        "oneOf":[{"properties":{"kind":{"const":"link"}},"required":["kind","url"]},
                 {"properties":{"kind":{"const":"text"}},"required":["kind","excerpt"]}]});
    let smart = mode == "smart";
    let staging = mode == "backfill" && profile == Profile::ReadOnly;
    let refs = json!({"type":"array","items":uuid,"uniqueItems":true});
    if profile != Profile::Capture {
        evidence["properties"]["source_ref"] = uuid.clone();
    }
    let mut entry = json!({"content":text,"title":text,"date":date,"end_date":date,"projects":strings,"tags":strings,
            "evidence":{"type":"array","items":evidence}});
    if profile != Profile::Capture {
        entry["source_refs"] = refs.clone();
    }
    if staging {
        tools.extend(backfill_tools(entry.clone()));
    }
    if profile != Profile::ReadOnly {
        let mut fields = entry;
        fields["request_id"] = text.clone();
        if profile == Profile::Assistant && !smart {
            fields["sources"] = json!({"type":"array","items":uuid});
        }
        let required = if smart {
            fields["repository"] = text.clone();
            &["content", "repository", "projects", "request_id"][..]
        } else {
            &["content"][..]
        };
        tools.push(tool("add_entry","Submit an unreviewed work record. Supply request_id for safe retries. Never include secrets.",fields,required));
    }
    if profile != Profile::Capture {
        tools.push(tool(
            "resolve_context",
            "Resolve a sanitized host/owner/repo to a unique linked project.",
            json!({"repository":text}),
            &["repository"],
        ));
        let source = json!({"type":"object","additionalProperties":false,
           "properties":{"provider":text,"kind":text,"external_id":text,"url":text,"projects":strings,
           "title":text,"summary":text,"role":text,"source_status":text,"occurred_at":text,"source_updated_at":text},
           "required":["provider","kind","projects"]});
        let mut batch =
            json!({"sources":{"type":"array","items":source,"minItems":1,"maxItems":100}});
        tools.push(tool("resolve_sources","Look up stable IDs, linked entries and pending candidates for permitted source identities. Read only.",batch.clone(),&["sources"]));
        if profile == Profile::Assistant || staging {
            let mut required = vec!["sources"];
            if smart {
                batch["repository"] = text.clone();
                required.push("repository");
            }
            tools.push(tool("upsert_sources","Register authorized external objects. Include a stable external ID or canonical URL per source.",batch,&required));
        }
        tools.push(tool("find_related_entries","Find visible evidence URL matches and ranked title or keyword candidates within a project.",json!({"project":text,"title":text,"keywords":strings,"references":strings,"source_refs":refs}),&["project"]));
        let filters = json!({"since":date,"until":date,"project":text,"tag":text,
            "status":{"enum":["confirmed","unreviewed"]},"highlight":{"type":"boolean"},"limit":{"type":"integer","minimum":1}});
        tools.push(tool(
            "list_entries",
            "List matching visible summaries by work date, newest first.",
            filters.clone(),
            &[],
        ));
        let mut search = filters;
        search["keyword"] = text.clone();
        tools.push(tool(
            "search_entries",
            "Search titles and bodies, returning only visible summaries.",
            search,
            &["keyword"],
        ));
        tools.push(tool(
            "get_entry",
            "Read one visible entry, its revision and authorized evidence.",
            json!({"id":uuid}),
            &["id"],
        ));
    }
    if profile == Profile::Assistant {
        let mut attach =
            json!({"entry_id":uuid,"revision":text,"source_refs":refs,"request_id":text});
        let mut required = vec!["entry_id", "revision", "source_refs", "request_id"];
        if smart {
            attach["repository"] = text.clone();
            required.push("repository");
        }
        tools.push(tool("attach_sources","Associate new sources with an existing contribution by revision. Does not add evidence.",attach,&required));
        let mut fields =
            json!({"entry_id":uuid,"revision":text,"evidence":evidence,"request_id":text});
        let mut required = vec!["entry_id", "revision", "evidence"];
        if smart {
            fields["repository"] = text;
            required.extend(["repository", "request_id"]);
        }
        tools.push(tool("add_evidence","Append unreviewed evidence to the matching contribution using the latest get_entry revision.",
            fields,&required));
    }
    tools
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Get {
    id: Uuid,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AddEvidence {
    entry_id: Uuid,
    revision: String,
    evidence: EvidenceInput,
    request_id: Option<String>,
}

fn parse<T: DeserializeOwned>(input: Value) -> Result<T, Error> {
    serde_json::from_value(input).map_err(|_| Error::InvalidInput)
}

pub(super) fn invoke(
    journal: &Service<LocalStore>,
    workspace: &str,
    mode: &str,
    name: &str,
    args: Value,
) -> Result<Value, Error> {
    if !catalog(journal.profile(), mode)
        .iter()
        .any(|t| t.name == name)
    {
        return Err(Error::PermissionDenied);
    }
    let dispatch = || dispatch(journal, workspace, mode, name, args);
    if matches!(
        name,
        "add_entry" | "add_evidence" | "attach_sources" | "upsert_sources"
    ) {
        // Resolve bindings, register identities and check for concurrent captures under one workspace lock.
        journal.store().transaction(dispatch)
    } else {
        dispatch()
    }
}

fn dispatch(
    journal: &Service<LocalStore>,
    workspace: &str,
    mode: &str,
    name: &str,
    mut args: Value,
) -> Result<Value, Error> {
    let binding = if mode == "smart"
        && matches!(
            name,
            "add_entry" | "add_evidence" | "attach_sources" | "upsert_sources"
        ) {
        if name != "upsert_sources"
            && args["request_id"]
                .as_str()
                .is_none_or(|s| s.trim().is_empty() || s.len() > 256)
        {
            return Err(Error::InvalidInput);
        }
        let repo = args
            .as_object_mut()
            .and_then(|o| o.remove("repository"))
            .ok_or(Error::InvalidInput)?;
        Some(
            journal
                .resolve_repository(repo.as_str().ok_or(Error::InvalidInput)?)?
                .ok_or(Error::PermissionDenied)?,
        )
    } else {
        None
    };
    match name {
        "resolve_sources" | "upsert_sources" => {
            #[derive(Deserialize)]
            #[serde(deny_unknown_fields)]
            struct Batch {
                sources: Vec<SourceInput>,
            }
            let rows = parse::<Batch>(args)?.sources;
            if rows.is_empty() || rows.len() > 100 {
                return Err(Error::InvalidInput);
            }
            if let Some(id) = &binding
                && rows
                    .iter()
                    .any(|s| s.projects.as_slice() != std::slice::from_ref(id))
            {
                return Err(Error::PermissionDenied);
            }
            let via = (name == "upsert_sources").then_some(if mode == "backfill" {
                "backfill"
            } else {
                "smart_capture"
            });
            // A smart write may only affect the single linked project,
            // including when an alias already exists in a different one.
            let scope = binding.map(|id| std::collections::BTreeSet::from([id]));
            let sources = journal.store().resolve_sources(
                &rows,
                via,
                scope.as_ref().or(journal.project_allowlist()),
            )?;
            Ok(json!({"sources":sources}))
        }
        "attach_sources" => {
            #[derive(Deserialize)]
            #[serde(deny_unknown_fields)]
            struct Attach {
                entry_id: Uuid,
                revision: String,
                source_refs: Vec<Uuid>,
                request_id: String,
            }
            let a: Attach = parse(args)?;
            if let Some(id) = binding
                && journal.get(a.entry_id)?.value.projects != [id]
            {
                return Err(Error::PermissionDenied);
            }
            Ok(json!(journal.attach_sources(
                a.entry_id,
                &a.revision,
                a.source_refs,
                &a.request_id
            )?))
        }
        "resolve_context" => {
            #[derive(Deserialize)]
            #[serde(deny_unknown_fields)]
            struct Context {
                repository: String,
            }
            let project = journal.resolve_repository(&parse::<Context>(args)?.repository)?;
            Ok(
                json!({"workspace":workspace,"mode":mode,"capture_enabled":mode=="smart"&&project.is_some()&&journal.profile()==Profile::Assistant,"project":project}),
            )
        }
        "find_related_entries" => journal.related(parse(args)?),
        "get_workspace_info" => {
            if args != json!({}) {
                return Err(Error::InvalidInput);
            }
            let read = journal.profile() != Profile::Capture;
            let create = journal.profile() != Profile::ReadOnly;
            let mut response = json!({
                "name": workspace,"capture_mode":mode,
                "permissions": {
                    "read": read,
                    "backfill":mode=="backfill",
                    "register_sources":mode=="backfill"||journal.profile()==Profile::Assistant,
                    "create": create,
                    "append_evidence": read && create,
                    "project_allowlist": journal.project_allowlist()
                }
            });
            if read {
                let (projects, tags) = journal.classifications()?;
                response["projects"] = json!(projects);
                response["tags"] = json!(tags);
            }
            Ok(response)
        }
        "add_entry" => {
            let mut input: brago_core::ports::CreateEntry = parse(args)?;
            if journal.profile() == Profile::Capture
                && (!input.source_refs.is_empty()
                    || input.evidence.iter().any(|e| e.source_ref.is_some()))
            {
                return Err(Error::PermissionDenied);
            }
            if let Some(id) = binding {
                if input.projects != [id] || !input.sources.is_empty() {
                    return Err(Error::PermissionDenied);
                }
                register_links(journal, &input.projects, &mut input.evidence)?;
            }
            Ok(json!(journal.create(input)?))
        }
        "get_entry" => Ok(json!(journal.get(parse::<Get>(args)?.id)?)),
        "list_entries" | "search_entries" => {
            let query: Query = parse(args)?;
            if (name == "list_entries" && query.keyword.is_some())
                || query.limit == Some(0)
                || query.status == Some(Status::Dismissed)
                || (name == "search_entries"
                    && query.keyword.as_ref().is_none_or(|s| s.trim().is_empty()))
            {
                return Err(Error::InvalidInput);
            }
            Ok(json!({"entries":journal.list(query)?}))
        }
        "add_evidence" => {
            let mut input: AddEvidence = parse(args)?;
            if let Some(id) = binding {
                let projects = journal.get(input.entry_id)?.value.projects;
                if projects != [id] {
                    return Err(Error::PermissionDenied);
                }
                register_links(
                    journal,
                    &projects,
                    std::slice::from_mut(&mut input.evidence),
                )?;
            }
            Ok(json!(journal.append_evidence(
                input.entry_id,
                &input.revision,
                input.evidence,
                input.request_id.as_deref()
            )?))
        }
        _ if mode == "backfill" => {
            brago_core::backfill::invoke(journal.store(), Some(journal), name, args)
        }
        _ => Err(Error::InvalidInput),
    }
}

/// Older Smart clients send links without a source identity. Register only
/// unbound links. An explicit source can be a whole thread with a reply URL.
fn register_links(
    journal: &Service<LocalStore>,
    projects: &[String],
    evidence: &mut [EvidenceInput],
) -> Result<(), Error> {
    let mut links = vec![];
    let mut targets = vec![];
    for item in evidence {
        if item.source_ref.is_none()
            && let Material::Link { url, .. } = &item.material
        {
            links.push(SourceInput::link(url, projects.to_vec())?);
            targets.push(item);
        }
    }
    if links.is_empty() {
        return Ok(());
    }
    let scope = projects.iter().cloned().collect();
    let registered =
        journal
            .store()
            .resolve_sources(&links, Some("smart_capture"), Some(&scope))?;
    if registered.len() != targets.len() {
        return Err(Error::Internal);
    }
    for (item, row) in targets.into_iter().zip(registered) {
        item.source_ref = Some(row.id.ok_or(Error::Conflict)?);
    }
    Ok(())
}

fn backfill_tools(entry: Value) -> Vec<Tool> {
    let text = json!({"type":"string","minLength":1});
    let strings = json!({"type":"array","items":text});
    let date = json!({"type":"string","format":"date"});
    let uuid = json!({"type":"string","format":"uuid"});
    let progress = json!({"type":"object","additionalProperties":false,
        "properties":{"provider":text,"month":text,"status":text,"detail":text,"cursor":text},
        "required":["provider","month","status"]});
    let draft = json!({"type":"object","additionalProperties":false,"properties":entry,"required":["content","date"]});
    let participant = json!({"type":"object","additionalProperties":false,
        "properties":{"source_ref":uuid,"name":text,"email":text,"role":{"enum":["author","reviewer","commenter","coauthor","respondent","feedback"]},"contribution":text,
        "account":{"type":"object","additionalProperties":false,"properties":{
            "provider":{"enum":["github","slack"]},"value":{"type":"string","description":"GitHub numeric ID or Slack member ID. Empty string only if only handle is known."},
            "workspace":text,"handle":text},"required":["provider","value"]}},
        "required":["source_ref","account","role","contribution"]});
    let candidate = json!({"type":"object","additionalProperties":false,
        "properties":{"key":text,"action":{"enum":["create","enrich","review","skip"]},
            "draft":draft,"participants":{"type":"array","items":participant,"maxItems":100},"target_entry":uuid,"target_revision":text,"match_reasons":strings},
        "required":["key","action","draft"]});
    let mut tools = vec![
        tool(
            "create_backfill",
            "Start an explicitly requested local review session. Use inclusive working dates and authorized scopes.",
            json!({"from":date,"to":date,"timezone":text,"providers":strings,"projects":strings,"context":text}),
            &["from", "to", "providers"],
        ),
        tool(
            "update_backfill_progress",
            "Checkpoint a provider and month after its proposals are persisted.",
            json!({"id":uuid,"progress":progress}),
            &["id", "progress"],
        ),
        tool(
            "upsert_candidates",
            "Stage proposals for owner review. Include source-backed GitHub and Slack participants. Keep keys stable across pages and retries.",
            json!({"id":uuid,"candidates":{"type":"array","items":candidate}}),
            &["id", "candidates"],
        ),
    ];
    for (name, description) in [
        (
            "get_backfill",
            "Read authorized scope, checkpoint and staged proposals.",
        ),
        (
            "list_candidates",
            "Inspect proposals in one authorized session.",
        ),
        (
            "finish_backfill",
            "Mark proposals ready for local review. Does not import.",
        ),
    ] {
        tools.push(tool(name, description, json!({"id":uuid}), &["id"]));
    }
    tools
}
