//! Loopback-only owner UI. No arbitrary workspace path is accepted over HTTP.
//!
//! This internal Brago API is unstable and may change in any release.
//! Install the CLI with `cargo install brago`.
use axum::{
    Json, Router,
    body::Body,
    extract::{DefaultBodyLimit, Query, Request, State},
    http::{HeaderValue, StatusCode, header},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use base64::{Engine, engine::general_purpose::STANDARD};
use brago_core::{
    entry::{Project, Status},
    ports::{CreateEntry, Curation, Error, Journal, Reports, Store},
    report::Report,
    reviews,
    service::Service,
    storage::LocalStore,
};
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use std::{collections::BTreeMap, sync::Arc};
use uuid::Uuid;

#[derive(Clone)]
struct App {
    demo: bool,
    current: String,
    stores: Arc<BTreeMap<String, LocalStore>>,
}
type Params = BTreeMap<String, String>;
type Result<T> = std::result::Result<T, Error>;

fn lookup(app: &App, q: &Params) -> Result<LocalStore> {
    app.stores
        .get(q.get("workspace").ok_or(Error::InvalidInput)?)
        .cloned()
        .ok_or(Error::WorkspaceNotFound)
}
fn parse<T: DeserializeOwned>(v: Value) -> Result<T> {
    serde_json::from_value(v).map_err(|_| Error::InvalidInput)
}
fn fail(e: Error) -> Response {
    let (status, msg) = match e {
        Error::InvalidInput => (400, "Check the dates, required fields and sources."),
        Error::PermissionDenied => (403, "Not allowed in this workspace."),
        Error::WorkspaceNotFound => (404, "Workspace not found."),
        Error::EntryNotFound => (404, "Entry or attachment not found."),
        Error::Conflict => (412, "The data changed. Reload and try again."),
        Error::Locked => (423, "Workspace is busy. Retry in a moment."),
        _ => (
            500,
            "Could not complete the operation. Check the workspace files.",
        ),
    };
    (
        StatusCode::from_u16(status).unwrap(),
        Json(json!({"error":{"code":e,"message":msg}})),
    )
        .into_response()
}

async fn io(f: impl FnOnce() -> Result<Response> + Send + 'static) -> Response {
    tokio::task::spawn_blocking(f)
        .await
        .unwrap_or(Err(Error::Internal))
        .unwrap_or_else(fail)
}

async fn state(State(app): State<App>, Query(mut q): Query<Params>) -> Response {
    io(move || {
        q.entry("workspace".into()).or_insert(app.current.clone());
        let s = lookup(&app, &q)?;
        let mut index = s.scan()?;
        let mut entries: Vec<_> = index
            .entries
            .into_values()
            .map(|(_, mut row)| {
                row.value.request_history.clear();
                row
            })
            .collect();
        entries.sort_by_key(|e| std::cmp::Reverse((e.value.date, e.value.created_at)));
        let provenance=entries.iter().flat_map(|e|&e.value.collaborators).flat_map(|link|link.source_refs.iter().copied()).collect::<std::collections::BTreeSet<_>>();
        let collaborator_sources=if provenance.is_empty(){vec![]}else{brago_core::sources::summaries(&s,&provenance)?};
        let docs = s.scan_projects(&mut index.warnings)?;
        let revisions: BTreeMap<_, _> = docs.iter().map(|d| (&d.value.id, &d.revision)).collect();
        Ok(Json(json!({
            "demo":app.demo,"workspace":q["workspace"],"workspaces":app.stores.keys().collect::<Vec<_>>(),
            "collaborator_sources":collaborator_sources,"people":s.people(&mut index.warnings)?, "entries":entries,"projects":docs.iter().map(|d|&d.value).collect::<Vec<_>>(),
            "project_revisions":revisions,"reports":reviews::list(&s)?,"warnings":index.warnings,
        }))
        .into_response())
    })
    .await
}

fn change(api: &Service<LocalStore>, id: Uuid, v: &Value) -> Result<()> {
    let rev = v["revision"].as_str().ok_or(Error::InvalidInput)?;
    let action = v["action"].as_str().ok_or(Error::InvalidInput)?;
    match action {
        "confirm" => api.set_status(id, rev, Status::Confirmed),
        "dismiss" => api.set_status(id, rev, Status::Dismissed),
        "unreview" => api.set_status(id, rev, Status::Unreviewed),
        "highlight" | "unhighlight" => api.set_highlight(id, rev, action == "highlight"),
        "edit" => api.edit(id, rev, parse(v["input"].clone())?),
        "evidence" => api
            .append_evidence(id, rev, parse(v["evidence"].clone())?, None)
            .map(|_| ()),
        "review_evidence" => api.review_evidence(
            id,
            parse(v["evidence_id"].clone())?,
            rev,
            parse(v.get("status").cloned().unwrap_or(json!("confirmed")))?,
        ),
        "share_evidence" => api.share_evidence(
            id,
            parse(v["evidence_id"].clone())?,
            rev,
            parse(v["access"].clone())?,
            parse(v["export"].clone())?,
        ),
        _ => Err(Error::InvalidInput),
    }
}

fn mutate(store: LocalStore, route: &str, mut v: Value, q: Params) -> Result<Value> {
    let api = Service::owner(store.clone());
    match route {
        "backfill/set_source_preference" => return brago_core::sources::preference(&store, v),
        x if x.starts_with("backfill/") => {
            let mut session =
                brago_core::backfill::invoke(&store, None, &x["backfill/".len()..], v)?;
            if let Some(candidates) = session["candidates"].as_array() {
                let ids = candidates
                    .iter()
                    .flat_map(|c| c["draft"]["source_refs"].as_array().into_iter().flatten())
                    .filter_map(|id| id.as_str()?.parse::<Uuid>().ok())
                    .collect();
                session["sources"] = json!(brago_core::sources::summaries(&store, &ids)?);
            }
            return Ok(session);
        }
        "entries" => {
            let highlight = v
                .as_object_mut()
                .and_then(|m| m.remove("highlight"))
                .map(parse::<bool>)
                .transpose()?
                .unwrap_or(false);
            let result = api.create_with_highlight(parse::<CreateEntry>(v)?, highlight)?;
            return Ok(json!(result));
        }
        x if x.starts_with("entries/") => {
            change(&api, x[8..].parse().map_err(|_| Error::InvalidInput)?, &v)?
        }
        "people" => {
            let person: brago_core::people::Person = parse(v)?;
            store.save_person(&person, q.get("expected").map(String::as_str))?;
            return Ok(json!({"id":person.id}));
        }
        "projects" => {
            store.save_project(&parse::<Project>(v)?, q.get("expected").map(String::as_str))?
        }
        "attachments" => {
            let bytes = STANDARD
                .decode(v["base64"].as_str().ok_or(Error::InvalidInput)?)
                .map_err(|_| Error::InvalidInput)?;
            return Ok(
                json!({"path":store.import_file(v["filename"].as_str().ok_or(Error::InvalidInput)?,&bytes)?}),
            );
        }
        "reports/generate" => return Ok(json!(reviews::generate(&store, parse(v)?)?)),
        x if x.starts_with("reports/") => {
            let mut report: Report = parse(v["report"].take())?;
            return match x {
                "reports/review" => {
                    let token = v["review_token"].as_str().ok_or(Error::Conflict)?;
                    reviews::review(&store, &mut report, token)?;
                    Ok(json!(report))
                }
                "reports/preview" => Ok(
                    json!({"markdown":reviews::render(&store,&report,v["include_evidence"]==true)?}),
                ),
                "reports/check" => Ok(json!(reviews::check(&store, &report)?)),
                "reports/save" => {
                    store.save_report(&report, v["revision"].as_str())?;
                    Ok(json!(store.load_report(report.id)?))
                }
                _ => Err(Error::InvalidInput),
            };
        }
        _ => return Err(Error::InvalidInput),
    }
    Ok(json!({}))
}

async fn write(
    State(app): State<App>,
    axum::extract::Path(route): axum::extract::Path<String>,
    Query(q): Query<Params>,
    Json(v): Json<Value>,
) -> Response {
    io(move || Ok(Json(mutate(lookup(&app, &q)?, &route, v, q)?).into_response())).await
}

async fn attachment(State(app): State<App>, Query(q): Query<Params>) -> Response {
    io(move || {
        let path = q.get("path").ok_or(Error::InvalidInput)?;
        let bytes = lookup(&app, &q)?.attachment(path)?;
        if q.get("digest")
            .is_some_and(|expected| !reviews::attachment_matches(&bytes, expected))
        {
            return Err(Error::Conflict);
        }
        let mime = mime_guess::from_path(path)
            .first_raw()
            .filter(|m| matches!(*m, "image/png" | "image/jpeg" | "image/gif" | "image/webp"))
            .unwrap_or("application/octet-stream");
        Ok(([(header::CONTENT_TYPE, mime)], Body::from(bytes)).into_response())
    })
    .await
}

#[cfg(feature = "ui")]
async fn assets(req: Request) -> Response {
    #[derive(rust_embed::RustEmbed)]
    #[folder = "dist/"]
    struct Assets;
    let path = req.uri().path().trim_start_matches('/');
    let path = if path.is_empty()
        || path == "backfill"
        || path
            .strip_prefix("backfill/")
            .is_some_and(|id| id.parse::<Uuid>().is_ok())
    {
        "index.html"
    } else {
        path
    };
    match Assets::get(path) {
        Some(a) => (
            [(
                header::CONTENT_TYPE,
                mime_guess::from_path(path)
                    .first_or_octet_stream()
                    .to_string(),
            )],
            a.data.into_owned(),
        )
            .into_response(),
        None => StatusCode::NOT_FOUND.into_response(),
    }
}
#[cfg(not(feature = "ui"))]
async fn assets() -> &'static str {
    "Brago API only. Build the web app and enable --features ui."
}

async fn protect(req: Request, next: Next) -> Response {
    let headers = req.headers();
    let host = headers
        .get(header::HOST)
        .and_then(|h| h.to_str().ok())
        .unwrap_or_default();
    let local = matches!(host.split(':').next(), Some("localhost" | "127.0.0.1"));
    let foreign = headers
        .get(header::ORIGIN)
        .is_some_and(|v| v.to_str().ok() != Some(&format!("http://{host}")));
    if !local
        || foreign
        || (req.method() == "POST" && headers.get("x-brago").is_none_or(|v| v != "1"))
    {
        return fail(Error::PermissionDenied);
    }
    let mut res = next.run(req).await;
    let headers = res.headers_mut();
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    headers.insert(header::CONTENT_SECURITY_POLICY,HeaderValue::from_static("default-src 'self'; img-src 'self' data: blob:; style-src 'self' 'unsafe-inline'; frame-ancestors 'none'; object-src 'none'; base-uri 'none'"));
    res
}

pub async fn serve(
    port: u16,
    current: String,
    stores: BTreeMap<String, LocalStore>,
) -> std::io::Result<()> {
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", port)).await?;
    eprintln!("Brago is running at http://{}", listener.local_addr()?);
    serve_bound(listener, current, stores, false).await
}

pub async fn serve_demo(
    listener: tokio::net::TcpListener,
    store: LocalStore,
) -> std::io::Result<()> {
    if !listener.local_addr()?.ip().is_loopback() {
        return Err(std::io::ErrorKind::PermissionDenied.into());
    }
    serve_bound(
        listener,
        "demo".into(),
        BTreeMap::from([("demo".into(), store)]),
        true,
    )
    .await
}

async fn serve_bound(
    listener: tokio::net::TcpListener,
    current: String,
    stores: BTreeMap<String, LocalStore>,
    demo: bool,
) -> std::io::Result<()> {
    let routes = Router::new()
        .route("/api/v1/state", get(state))
        .route(
            "/api/v1/attachments",
            get(attachment).post(
                |state: State<App>, query: Query<Params>, body: Json<Value>| {
                    write(
                        state,
                        axum::extract::Path("attachments".to_owned()),
                        query,
                        body,
                    )
                },
            ),
        )
        .route("/api/v1/{*route}", post(write))
        .fallback(assets)
        .layer(DefaultBodyLimit::max(24 * 1024 * 1024))
        .layer(middleware::from_fn(protect))
        .with_state(App {
            demo,
            current,
            stores: Arc::new(stores),
        });
    axum::serve(listener, routes).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn owner_reviews_are_bound_to_workspace_and_revision() {
        let root = std::env::temp_dir().join(format!("brago-{}", Uuid::now_v7()));
        let work = LocalStore::init(&root.join("work"), "work").unwrap();
        let other = LocalStore::init(&root.join("other"), "other").unwrap();
        let fixture: Value = serde_json::from_str(brago_core::demo::BACKFILL_FIXTURE).unwrap();
        let post = |route: &str, body: Value| mutate(work.clone(), route, body, Params::new());
        let session = post("backfill/create_backfill", fixture["scope"].clone()).unwrap();
        let id = &session["id"];
        let wrong_workspace = mutate(
            other,
            "backfill/get_backfill",
            json!({"id":id}),
            Params::new(),
        );
        assert_eq!(wrong_workspace, Err(Error::EntryNotFound));
        let proposal =
            json!({"id":id,"revision":session["revision"],"candidates":[fixture["candidate"]]});
        let preview = post("backfill/upsert_candidates", proposal.clone()).unwrap();
        assert!(preview["sources"].as_array().unwrap().is_empty());
        assert_eq!(
            post("backfill/upsert_candidates", proposal),
            Err(Error::Conflict)
        );
        assert!(work.entries().unwrap().is_empty());
        std::fs::remove_dir_all(root).unwrap();
    }
}
