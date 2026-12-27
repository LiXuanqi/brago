use brago_core::{
    entry::Status,
    evidence::EvidenceInput,
    ports::{Error, Journal, Query, Store},
    service::{Profile, Service},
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
    let evidence = json!({"type":"object","additionalProperties":false,
        "properties":{
            "kind":{"enum":["link","text"]},"url":{"type":"string","format":"uri"},
            "excerpt":text,"note":text,"date":date,"title":text,"provider":text,
            "supports":{"type":"array","items":{"enum":["context","contribution","impact","feedback","collaboration","decision"]}}
        },
        "oneOf":[{"properties":{"kind":{"const":"link"}},"required":["kind","url"]},
                 {"properties":{"kind":{"const":"text"}},"required":["kind","excerpt"]}]});
    let smart = mode == "smart";
    if profile != Profile::ReadOnly {
        let mut fields = json!({"content":text,"title":text,"date":date,"end_date":date,"projects":strings,"tags":strings,
            "request_id":text,"evidence":{"type":"array","items":evidence}});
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
        tools.push(tool("find_related_entries","Find visible evidence URL matches and ranked title or keyword candidates within a project.",json!({"project":text,"title":text,"keywords":strings,"references":strings}),&["project"]));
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

pub(super) fn invoke<S: Store>(
    journal: &Service<S>,
    workspace: &str,
    mode: &str,
    name: &str,
    mut args: Value,
) -> Result<Value, Error> {
    let binding = if mode == "smart" && matches!(name, "add_entry" | "add_evidence") {
        if args["request_id"].as_str().is_none() {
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
            let input: brago_core::ports::CreateEntry = parse(args)?;
            if let Some(id) = binding
                && (input.projects != [id] || !input.sources.is_empty())
            {
                return Err(Error::PermissionDenied);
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
            let input: AddEvidence = parse(args)?;
            if let Some(id) = binding
                && journal.get(input.entry_id)?.value.projects != [id]
            {
                return Err(Error::PermissionDenied);
            }
            Ok(json!(journal.append_evidence(
                input.entry_id,
                &input.revision,
                input.evidence,
                input.request_id.as_deref()
            )?))
        }
        _ => Err(Error::InvalidInput),
    }
}
