use crate::{App, actions, chat, connectors, db, issues, labels, projects, sched, uploads, views};
use axum::{
    Json, Router,
    body::Bytes,
    extract::{DefaultBodyLimit, Path, Query, Request, State, WebSocketUpgrade, ws::Message},
    http::{HeaderValue, StatusCode, header},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{get, post, put},
};
use rusqlite::params;
use serde::Deserialize;
use serde_json::{Value, json};
use std::{collections::HashMap, sync::Arc};
use tower_http::services::{ServeDir, ServeFile};
use tower_http::set_header::SetResponseHeaderLayer;

type S = State<Arc<App>>;
type R = Result<Json<Value>, (StatusCode, String)>;

fn port() -> u16 {
    std::env::var("POS_PORT").ok().and_then(|p| p.parse().ok()).unwrap_or(7878)
}

fn err(e: impl std::fmt::Display) -> (StatusCode, String) {
    (StatusCode::INTERNAL_SERVER_ERROR, e.to_string())
}
fn bad(m: &str) -> (StatusCode, String) {
    (StatusCode::BAD_REQUEST, m.to_string())
}

fn dashboard_dist() -> String {
    std::env::var("POS_DASHBOARD").unwrap_or_else(|_| concat!(env!("CARGO_MANIFEST_DIR"), "/../dashboard/dist").into())
}

/// The served index carries the API token for the dashboard's own fetches.
fn inject_token(html: &str, token: &str) -> String {
    let meta = format!("<meta name=\"pos-token\" content=\"{token}\">");
    match html.find("</head>") {
        Some(i) => format!("{}{}{}", &html[..i], meta, &html[i..]),
        None => format!("{meta}{html}"),
    }
}

async fn index_html(State(app): S) -> Response {
    let dist = dashboard_dist();
    let html = std::fs::read_to_string(format!("{dist}/index.html")).unwrap_or_else(|_| "<!doctype html><title>Personal OS</title>".into());
    ([(header::CONTENT_TYPE, HeaderValue::from_static("text/html; charset=utf-8"))], inject_token(&html, &app.token)).into_response()
}

pub async fn serve(app: Arc<App>) {
    let dist = dashboard_dist();
    let api = Router::new()
        .route("/status", get(status))
        .route("/jobs", get(list_jobs).post(create_job))
        .route("/jobs/{id}", get(job))
        .route("/jobs/{id}/cancel", post(cancel))
        .route("/jobs/{id}/score", post(score))
        .route("/jobs/{id}/retry", post(retry))
        .route("/jobs/{id}/dismiss", post(dismiss_job))
        .route("/proposals", get(list_proposals))
        .route("/run/{kind}", post(run_now))
        .route("/chat", post(chat_stream))
        .route("/models", get(list_models))
        .route("/uploads", post(upload).layer(DefaultBodyLimit::max(uploads::MAX_UPLOAD)))
        .route("/inbox", get(inbox))
        .route("/events", get(events))
        .route("/files/{name}", get(get_file).put(put_file))
        .route("/connections", get(connections))
        .route("/connections/{toolkit}/link", post(link))
        .route("/actions", get(list_actions).post(create_action))
        .route("/actions/{id}/cancel", post(cancel_action))
        .route("/actions/{id}/resolve", post(resolve_action))
        .route("/opportunities", get(list_opps).post(create_opp))
        .route("/opportunities/{id}", put(update_opp))
        .route("/threads", get(list_threads).post(create_thread))
        .route("/threads/{id}", get(thread))
        .route("/threads/{id}/messages", post(send_message))
        .route("/proposals/{id}/accept", post(accept))
        .route("/proposals/{id}/dismiss", post(dismiss))
        .route("/tools", get(list_tools))
        .route("/tools/refresh", post(refresh_tools))
        .route("/tools/{slug}", put(set_tool))
        .route("/settings", get(get_settings).put(put_settings))
        .route("/topics/unpause", post(unpause))
        .route("/issues", get(list_issues).post(create_issue))
        .route("/issues/counts", get(issue_counts))
        .route("/docs", get(list_docs))
        .route("/docs/{name}", get(get_doc))
        .route("/analytics", get(analytics))
        .route("/themes", get(list_themes).post(create_theme))
        .route("/themes/{slug}/delete", post(delete_theme))
        .route("/runtimes", get(runtimes))
        .route("/runtimes/recheck", post(recheck_runtimes))
        .route("/labels", get(list_labels).post(create_label))
        .route("/labels/{id}", put(update_label))
        .route("/labels/{id}/delete", post(delete_label))
        .route("/views", get(list_views).post(create_view))
        .route("/views/{id}", put(update_view))
        .route("/views/{id}/delete", post(delete_view))
        .route("/issues/{id}", get(issue_detail).put(update_issue))
        .route("/issues/{id}/run", post(run_issue))
        .route("/issues/{id}/comments", post(add_issue_comment))
        .route("/issues/{id}/duplicate", post(duplicate_issue))
        .route("/projects", get(list_projects).post(create_project))
        .route("/projects/{id}", put(update_project))
        .route("/projects/{id}/refresh", post(refresh_project))
        .route("/projects/{id}/delete", post(delete_project))
        .route("/projects/{id}/review", post(review_project))
        .route("/opportunities/{id}/promote", post(promote_opp))
        .route("/autopilots", get(list_autopilots))
        .route("/autopilots/{id}", put(update_autopilot))
        .route("/autopilots/{id}/resume", post(resume_autopilot))
        .route("/agents", get(list_agents).post(create_agent))
        .route("/agents/{id}", put(update_agent))
        .route("/agents/{id}/delete", post(delete_agent))
        .route("/squads", get(list_squads).post(create_squad))
        .route("/squads/{id}", put(update_squad))
        .route("/squads/{id}/delete", post(delete_squad))
        .route("/members", get(list_members).post(create_member))
        .route("/members/{id}", put(update_member))
        .route("/members/{id}/delete", post(delete_member))
        .route("/skills", get(list_skills).post(create_skill))
        .route("/skills/import", post(import_skill))
        .route("/skills/{slug}", put(set_skill))
        .route("/skills/{slug}/delete", post(delete_skill))
        .route("/sandbox/recheck", post(recheck_sandbox))
        .route("/ws", get(ws));
    let router = Router::new()
        .nest("/api", api)
        .route("/", get(index_html))
        .route("/themes/{file}", get(theme_css))
        .route("/creatives/{file}", get(creative))
        .route("/attachments/{job}/{n}", get(attachment))
        .route("/comment-attachments/{cid}/{n}", get(comment_attachment))
        .route("/deliverables/{id}", get(deliverable))
        .fallback_service(ServeDir::new(&dist).fallback(ServeFile::new(format!("{dist}/index.html"))))
        .layer(middleware::from_fn_with_state(app.clone(), guard))
        // Revalidate always, so an upgraded daemon never serves a browser an old bundle from cache.
        .layer(SetResponseHeaderLayer::if_not_present(header::CACHE_CONTROL, HeaderValue::from_static("no-cache")))
        .with_state(app);
    let addr = format!("127.0.0.1:{}", port());
    let listener = tokio::net::TcpListener::bind(&addr).await.expect("bind 127.0.0.1 port");
    eprintln!("posd listening on http://{addr}");
    axum::serve(listener, router).await.expect("server");
}

fn check(req: &Request, token: &str) -> Option<&'static str> {
    let p = port();
    let hosts = [format!("127.0.0.1:{p}"), format!("localhost:{p}")];
    let h = |n: header::HeaderName| req.headers().get(n).and_then(|v| v.to_str().ok()).unwrap_or("").to_string();
    if !hosts.contains(&h(header::HOST)) {
        return Some("bad host");
    }
    let path = req.uri().path();
    let query_token = req.uri().query().and_then(|q| q.split('&').find_map(|kv| kv.strip_prefix("token="))).unwrap_or("");
    if path == "/api/ws" {
        let origins = hosts.iter().map(|h| format!("http://{h}")).collect::<Vec<_>>();
        if !origins.contains(&h(header::ORIGIN)) {
            return Some("bad origin");
        }
        if query_token != token {
            return Some("bad websocket token");
        }
    } else if path.starts_with("/api/") && req.headers().get("x-pos").and_then(|v| v.to_str().ok()) != Some(token) {
        return Some("missing X-POS header");
    }
    None
}

/// Exact Host match (blocks DNS rebinding); custom header on every API call (blocks other web pages
/// and agents' WebFetch, which cannot set headers); exact Origin on the WebSocket; strict CSP so
/// rendered agent output cannot load remote images or scripts.
async fn guard(State(app): S, req: Request, next: Next) -> Response {
    if let Some(deny) = check(&req, &app.token) {
        return (StatusCode::FORBIDDEN, deny).into_response();
    }
    let mut res = next.run(req).await;
    // A handler's own, stricter policy (studio downloads) is kept.
    res.headers_mut().entry(header::CONTENT_SECURITY_POLICY).or_insert(HeaderValue::from_static(
        "default-src 'self'; img-src 'self' data: blob:; media-src 'self'; connect-src 'self'; style-src 'self' 'unsafe-inline'; form-action 'none'; base-uri 'none'; object-src 'none'; frame-ancestors 'none'",
    ));
    res
}

async fn status(State(app): S) -> R {
    let c = app.db.lock().unwrap();
    let now = db::now();
    let running = app.running.lock().unwrap().as_ref().map(|(id, _)| *id);
    let queued: i64 = c.query_row("SELECT count(*) FROM jobs WHERE state='queued'", [], |r| r.get(0)).map_err(err)?;
    let brief = db::jobs_where(&c, "kind='brief' AND state='succeeded' ORDER BY id DESC LIMIT 1", []).map_err(err)?.into_iter().next();
    let usage: Value = serde_json::from_str(&db::setting(&c, "usage_json")).unwrap_or(Value::Null);
    let topics: Vec<Value> = sched::parse_topics(&app.goals())
        .into_iter()
        .map(|t| json!({"name": t, "paused": sched::topic_paused(&c, &t)}))
        .collect();
    let last_idle: Option<String> = c
        .query_row("SELECT message FROM events WHERE kind='scheduler' ORDER BY id DESC LIMIT 1", [], |r| r.get(0))
        .ok();
    let (version, target) = db::schema_version(&c);
    Ok(Json(json!({
        "schema": {"version": version, "target": target},
        "now": now,
        "gate": sched::gate_reason(&c, now),
        "scheduler": last_idle,
        "usage": usage,
        "rejected_until": db::setting_i64(&c, "rejected_until"),
        "running": running.and_then(|id| db::get_job(&c, id).ok().flatten()),
        "queued": queued,
        "inbox": sched::inbox_count(&c, now),
        "brief": brief,
        "topics": topics,
        "data_dir": app.data,
        "projects_root": app.projects_root(&c),
    })))
}

#[derive(Deserialize)]
struct ListQ {
    limit: Option<i64>,
}

async fn list_jobs(State(app): S, Query(q): Query<ListQ>) -> R {
    let c = app.db.lock().unwrap();
    let jobs = db::jobs_where(&c, "1 ORDER BY id DESC LIMIT ?1", [q.limit.unwrap_or(100).clamp(1, 500)]).map_err(err)?;
    Ok(Json(json!(jobs)))
}

async fn job(State(app): S, Path(id): Path<i64>) -> R {
    let job = db::get_job(&app.db.lock().unwrap(), id).map_err(err)?.ok_or((StatusCode::NOT_FOUND, "no such job".to_string()))?;
    let transcript = std::fs::read_to_string(app.data.join("jobs").join(id.to_string()).join("transcript.jsonl")).unwrap_or_default();
    let mut v = json!(job);
    v["steps"] = json!(crate::runner::steps_from_transcript(&transcript));
    v["deliverables"] = json!(crate::studio::list(&app.db.lock().unwrap(), "job_id=?1", [id]));
    Ok(Json(v))
}

/// Kinds that may be retried. Chat turns and account reads are not: the author re-asks instead.
const RETRYABLE: &[&str] = &["task", "creative", "brief", "weekly_review", "eng_review", "drafts", "github_profile", "career", "ideas", "research", "agent_run"];

#[derive(Deserialize)]
struct ChatReq {
    thread_id: i64,
    text: String,
    #[serde(default)]
    model: Option<String>,
    #[serde(default)]
    effort: Option<String>,
    #[serde(default)]
    attachments: Vec<String>,
}

fn proposals_for(c: &rusqlite::Connection, job: i64) -> Vec<Value> {
    c.prepare("SELECT id,thread_id,job_id,kind,payload,state FROM proposals WHERE job_id=?1 ORDER BY id")
        .and_then(|mut st| {
            st.query_map([job], |r| {
                Ok(json!({"id": r.get::<_, i64>(0)?, "thread_id": r.get::<_, i64>(1)?, "job_id": r.get::<_, i64>(2)?, "kind": r.get::<_, String>(3)?,
                    "payload": serde_json::from_str::<Value>(&r.get::<_, String>(4)?).unwrap_or(Value::Null), "state": r.get::<_, String>(5)?}))
            })?
            .collect()
        })
        .unwrap_or_default()
}

/// AI SDK UI "UI message stream": queues a chat turn and streams its reply as it is written.
/// History stays in SQLite; the client sends only the new message and the thread id.
async fn chat_stream(State(app): S, Json(b): Json<ChatReq>) -> Result<Response, (StatusCode, String)> {
    use axum::response::sse::{Event, Sse};
    let text = b.text.trim().to_string();
    if text.is_empty() || text.chars().count() > 10_000 {
        return Err(bad("message must be 1..10000 characters"));
    }
    // Model, effort and attachments are checked here, in Rust, before anything is queued (spec v4.2).
    let model = b.model.filter(|m| !m.is_empty());
    let effort = b.effort.filter(|e| !e.is_empty());
    match model.as_deref() {
        // Only models the daemon discovered (or plain Claude names) run; OpenCode ids always need the catalog.
        Some(m) => {
            let cached = app.models.lock().await.as_ref().map(|(_, c)| c.clone());
            let cat = match cached { Some(c) if c.find(m).is_some() || !m.contains('/') => c, _ => app.catalog(false).await };
            crate::models::check(Some(&cat), m, effort.as_deref()).map_err(|e| bad(&e))?;
        }
        None if effort.as_deref().is_some_and(|e| !crate::valid_effort(e)) => return Err(bad("effort must be low, medium, high, xhigh or max")),
        None => {}
    }
    if b.attachments.len() > uploads::MAX_FILES || b.attachments.iter().any(|id| !uploads::valid_id(id) || !app.data.join("uploads").join(id).exists()) {
        return Err(bad("an attachment expired or is unknown; attach it again"));
    }
    let mut deltas = app.deltas.subscribe(); // subscribe before queueing so no piece is missed
    let jid = {
        let c = app.db.lock().unwrap();
        let title: String = c.query_row("SELECT title FROM threads WHERE id=?1", [b.thread_id], |r| r.get(0)).map_err(|_| (StatusCode::NOT_FOUND, "no such thread".to_string()))?;
        if title == "New chat" {
            let _ = c.execute("UPDATE threads SET title=?1 WHERE id=?2", params![text.chars().take(60).collect::<String>(), b.thread_id]);
        }
        let id = db::add_thread_job(&c, b.thread_id, "chat", &text.chars().take(80).collect::<String>(), &text, 0).map_err(err)?;
        // Stored in the same lock, before the worker is woken, so the run always sees them.
        let atts = uploads::take(&app.data, &b.attachments, &app.data.join("jobs").join(id.to_string())).map_err(|e| {
            let _ = c.execute("UPDATE jobs SET state='cancelled', error=?1 WHERE id=?2", params![e, id]);
            bad(&e)
        })?;
        c.execute(
            "UPDATE jobs SET model=?1, effort=?2, attachments=?3 WHERE id=?4",
            params![model, effort, (!atts.is_empty()).then(|| serde_json::to_string(&atts).unwrap()), id],
        )
        .map_err(err)?;
        id
    };
    app.notify();
    let (tx, rx) = tokio::sync::mpsc::channel::<Value>(256);
    let app2 = app.clone();
    tokio::spawn(async move {
        let send = |v: Value| { let tx = tx.clone(); async move { tx.send(v).await.is_ok() } };
        let tid = format!("t{jid}");
        let mut filter = crate::runner::ReplyFilter::default();
        let mut started = false;
        let mut waiting_said = false;
        if !send(json!({"type": "start", "messageId": format!("job-{jid}")})).await { return; }
        let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(25 * 60);
        let mut tick = tokio::time::interval(std::time::Duration::from_millis(400));
        loop {
            tokio::select! {
                d = deltas.recv() => match d {
                    Ok((j, piece)) if j == jid => {
                        let out = filter.feed(&piece);
                        if !out.is_empty() {
                            if !started { started = true; if !send(json!({"type": "text-start", "id": tid})).await { return; } }
                            if !send(json!({"type": "text-delta", "id": tid, "delta": out})).await { return; }
                        }
                    }
                    Ok(_) => {}
                    Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {}
                    Err(_) => return,
                },
                _ = tick.tick() => {
                    let job = { let c = app2.db.lock().unwrap(); db::get_job(&c, jid).ok().flatten() };
                    let Some(job) = job else { let _ = send(json!({"type": "error", "errorText": "the message was lost"})).await; break; };
                    let running = app2.running.lock().unwrap().as_ref().map(|(r, _)| *r);
                    if job.state == "queued" && !waiting_said {
                        if let Some(r) = running.filter(|r| *r != jid) {
                            waiting_said = true;
                            let _ = send(json!({"type": "data-status", "data": {"text": format!("Waiting for job #{r} to finish first")}, "transient": true})).await;
                        }
                    }
                    match job.state.as_str() {
                        "succeeded" => {
                            let rest = filter.finish();
                            // No live pieces (or a fake runner): send the whole reply at once.
                            let body = if filter.emitted_any() || !rest.is_empty() { rest } else { crate::chat::strip_proposals(job.output.as_deref().unwrap_or("")).to_string() };
                            if !body.is_empty() || !started {
                                if !started { let _ = send(json!({"type": "text-start", "id": tid})).await; }
                                if !body.is_empty() { let _ = send(json!({"type": "text-delta", "id": tid, "delta": body})).await; }
                            }
                            let _ = send(json!({"type": "text-end", "id": tid})).await;
                            let props = { let c = app2.db.lock().unwrap(); proposals_for(&c, jid) };
                            for p in props { let _ = send(json!({"type": "data-proposal", "id": format!("p{}", p["id"]), "data": p})).await; }
                            break;
                        }
                        "failed" | "cancelled" => {
                            if started { let _ = send(json!({"type": "text-end", "id": tid})).await; }
                            let _ = send(json!({"type": "error", "errorText": job.error.unwrap_or_else(|| "the reply failed".into())})).await;
                            break;
                        }
                        _ => {}
                    }
                    if tokio::time::Instant::now() > deadline { let _ = send(json!({"type": "error", "errorText": "no reply after 25 minutes"})).await; break; }
                }
            }
        }
        let _ = send(json!({"type": "finish"})).await;
    });
    let stream = futures_util::stream::unfold((rx, false), |(mut rx, done)| async move {
        if done { return None; }
        match rx.recv().await {
            Some(v) => Some((Ok::<_, std::convert::Infallible>(Event::default().data(v.to_string())), (rx, false))),
            None => Some((Ok(Event::default().data("[DONE]")), (rx, true))),
        }
    });
    let mut res = Sse::new(stream).into_response();
    res.headers_mut().insert("x-vercel-ai-ui-message-stream", HeaderValue::from_static("v1"));
    Ok(res)
}

/// Scheduled kinds the author can start by hand. Research needs a topic and eng_review a repo, so they are not here.
const RUN_NOW: &[&str] = &["brief", "weekly_review", "drafts", "github_profile", "career", "ideas"];

async fn run_now(State(app): S, Path(kind): Path<String>) -> R {
    if !RUN_NOW.contains(&kind.as_str()) {
        return Err(bad("this job can only run on its schedule"));
    }
    let c = app.db.lock().unwrap();
    let label = match kind.as_str() { "brief" => "Daily brief", "weekly_review" => "Weekly review", "drafts" => "Post drafts", "github_profile" => "GitHub profile review", "career" => "Career review", _ => "New ideas" };
    // Source `user`: the author asked for it, so it runs ahead of background work and outside the daily budget.
    let id = db::add_job(&c, "user", &kind, None, &format!("{label}, run by you"), "", 1).map_err(err)?;
    drop(c);
    app.notify();
    Ok(Json(json!({"job_id": id})))
}

fn can_retry(state: &str, kind: &str) -> bool {
    matches!(state, "failed" | "cancelled") && RETRYABLE.contains(&kind)
}

async fn retry(State(app): S, Path(id): Path<i64>) -> R {
    let c = app.db.lock().unwrap();
    let j = db::get_job(&c, id).map_err(err)?.ok_or(bad("no such job"))?;
    if !can_retry(&j.state, &j.kind) {
        return Err(bad("only failed or cancelled jobs of a retryable kind can run again"));
    }
    // Research that came from a chat proposal sends text out again, so it needs a fresh click.
    if j.kind == "task" && j.thread_id.is_some() {
        c.execute(
            "INSERT INTO proposals(thread_id,job_id,kind,payload,created_at) VALUES(?1,?2,'research',?3,?4)",
            params![j.thread_id, j.id, json!({"query": j.prompt}).to_string(), db::now()],
        )
        .map_err(err)?;
        drop(c);
        app.notify();
        return Ok(Json(json!({"ok": true, "proposal": true})));
    }
    // An agent run goes back through the one enqueue function, so every rule applies again (v5 §2.6).
    if j.kind == "agent_run" {
        let new = j.issue_id.ok_or_else(|| bad("this run has no issue"))?;
        // Retry the agent that ran, not whoever is assigned now (a mention may have run another).
        let can = app.canary.lock().unwrap().ok;
        let job = issues::enqueue_run_as(&c, new, "user", Some(j.agent_id.unwrap_or(0)).filter(|a| *a > 0), can, None).map_err(conflict)?;
        db::event(&c, Some(job), "retry", &format!("run again from job #{id}"));
        drop(c);
        app.notify();
        return Ok(Json(json!({"ok": true, "job_id": job})));
    }
    let new = db::add_job(&c, if j.kind == "agent_run" { "user" } else { &j.source }, &j.kind, j.topic.as_deref(), &j.title, &j.prompt, j.priority).map_err(err)?;
    if let Some(t) = j.thread_id {
        let _ = c.execute("UPDATE jobs SET thread_id=?1 WHERE id=?2", params![t, new]);
    }
    // A studio rerun keeps its brief, model and input files, and starts in a fresh workspace.
    if j.kind == "studio" {
        copy_attachments(&app.data, j.id, new, j.attachments.as_deref());
        let _ = c.execute("UPDATE jobs SET model=?1, effort=?2, attachments=?3 WHERE id=?4", params![j.model, j.effort, j.attachments, new]);
    }
    db::event(&c, Some(new), "retry", &format!("run again from job #{id}"));
    drop(c);
    app.notify();
    Ok(Json(json!({"ok": true, "job_id": new})))
}

async fn dismiss_job(State(app): S, Path(id): Path<i64>) -> R {
    let c = app.db.lock().unwrap();
    if c.execute("UPDATE jobs SET dismissed_at=?1 WHERE id=?2 AND state='failed'", params![db::now(), id]).map_err(err)? == 0 {
        return Err(bad("only failed jobs can be dismissed"));
    }
    drop(c);
    app.notify();
    Ok(Json(json!({"ok": true})))
}

#[derive(Deserialize)]
struct PropQ {
    state: Option<String>,
}

async fn list_proposals(State(app): S, Query(q): Query<PropQ>) -> R {
    let c = app.db.lock().unwrap();
    let mut st = c
        .prepare("SELECT p.id,p.thread_id,p.job_id,p.kind,p.payload,p.state,p.created_at,t.title FROM proposals p JOIN threads t ON t.id=p.thread_id WHERE (?1 IS NULL OR p.state=?1) ORDER BY p.id DESC LIMIT 200")
        .map_err(err)?;
    let rows: Vec<Value> = st
        .query_map([q.state], |r| {
            Ok(json!({"id": r.get::<_, i64>(0)?, "thread_id": r.get::<_, i64>(1)?, "job_id": r.get::<_, i64>(2)?, "kind": r.get::<_, String>(3)?,
                "payload": serde_json::from_str::<Value>(&r.get::<_, String>(4)?).unwrap_or(Value::Null), "state": r.get::<_, String>(5)?,
                "created_at": r.get::<_, i64>(6)?, "thread_title": r.get::<_, String>(7)?}))
        })
        .map_err(err)?
        .collect::<Result<_, _>>()
        .map_err(err)?;
    Ok(Json(json!(rows)))
}

#[derive(Deserialize)]
struct NewJob {
    prompt: String,
    title: Option<String>,
    #[serde(default)]
    urgent: bool,
}

async fn create_job(State(app): S, Json(b): Json<NewJob>) -> R {
    let prompt = b.prompt.trim();
    if prompt.is_empty() || prompt.len() > 20_000 {
        return Err(bad("prompt must be 1..20000 characters"));
    }
    let title = b.title.filter(|t| !t.trim().is_empty()).unwrap_or_else(|| prompt.chars().take(80).collect());
    let id = {
        let c = app.db.lock().unwrap();
        db::add_job(&c, "user", "task", None, title.trim(), prompt, if b.urgent { 0 } else { 1 }).map_err(err)?
    };
    app.notify();
    Ok(Json(json!({"id": id})))
}

async fn cancel(State(app): S, Path(id): Path<i64>) -> R {
    let running = app.running.lock().unwrap().clone();
    if let Some((_, n)) = running.filter(|(rid, _)| *rid == id) {
        n.notify_one(); // the worker marks it cancelled once the process group is gone
        return Ok(Json(json!({"ok": true, "note": "stopping"})));
    }
    let c = app.db.lock().unwrap();
    let job = db::get_job(&c, id).map_err(err)?.ok_or(bad("no such job"))?;
    let n = c
        .execute("UPDATE jobs SET state='cancelled', finished_at=?1, not_before=NULL WHERE id=?2 AND state='queued'", params![db::now(), id])
        .map_err(err)?;
    if n == 0 {
        // It may have started between the first look and this update.
        let fresh = db::get_job(&c, id).map_err(err)?.ok_or(bad("no such job"))?;
        if fresh.state == "running" {
            return Err(conflict("this run has already started; stop it from the issue".into()));
        }
        return Err(bad("job is not queued or running"));
    }
    crate::autopilots::revoke(&c, id);
    if job.source == "auto" {
        crate::autopilots::finished(&c, &job, false);
    }
    if let (Some(t), Some(issue)) = (job.not_before, job.issue_id) {
        if t > db::now() {
            db::issue_event(&c, issue, Some(id), "schedule_cancelled", "scheduled run cancelled");
        }
    }
    db::event(&c, Some(id), "cancelled", "cancelled by user");
    app.publish("job", Some(id), json!({"state": "cancelled"}));
    if let Some(issue) = job.issue_id {
        app.publish("issue", Some(issue), json!({"run_state": "none"}));
    }
    drop(c);
    app.notify();
    Ok(Json(json!({"ok": true})))
}

#[derive(Deserialize)]
struct Score {
    score: i64,
    reason: Option<String>,
    note: Option<String>,
}

async fn score(State(app): S, Path(id): Path<i64>, Json(b): Json<Score>) -> R {
    if b.score != 1 && b.score != -1 {
        return Err(bad("score must be 1 or -1"));
    }
    let c = app.db.lock().unwrap();
    let job = db::get_job(&c, id).map_err(err)?.ok_or(bad("no such job"))?;
    if job.state != "succeeded" {
        return Err(bad("only finished results can be scored"));
    }
    c.execute(
        "UPDATE jobs SET score=?1, score_reason=?2, score_note=?3, scored_at=?4 WHERE id=?5",
        params![b.score, b.reason.map(|s| s.chars().take(100).collect::<String>()), b.note.map(|s| s.chars().take(2000).collect::<String>()), db::now(), id],
    )
    .map_err(err)?;
    db::event(&c, Some(id), "scored", &format!("{} {}", if b.score > 0 { "useful" } else { "not useful" }, job.title));
    let paused = job.kind == "research" && b.score < 0 && job.topic.as_deref().is_some_and(|t| sched::maybe_pause_topic(&c, t));
    drop(c);
    app.notify();
    Ok(Json(json!({"ok": true, "topic_paused": paused})))
}

async fn inbox(State(app): S) -> R {
    let c = app.db.lock().unwrap();
    let jobs = db::jobs_where(
        &c,
        "state='succeeded' AND score IS NULL AND kind NOT IN ('brief','agent_run') AND thread_id IS NULL AND finished_at>=?1 ORDER BY id DESC",
        [db::now() - sched::INBOX_DAYS * 86400],
    )
    .map_err(err)?;
    Ok(Json(json!(jobs)))
}

#[derive(Deserialize)]
struct EventsQ {
    since: Option<i64>,
}

async fn events(State(app): S, Query(q): Query<EventsQ>) -> R {
    let c = app.db.lock().unwrap();
    if let Some(since) = q.since {
        // Counts for the "since you were here" line; SQL counts, so a long absence is never truncated.
        let mut st = c.prepare("SELECT kind, count(*) FROM events WHERE ts>=?1 GROUP BY kind").map_err(err)?;
        let counts: serde_json::Map<String, Value> = st
            .query_map([since], |r| Ok((r.get::<_, String>(0)?, json!(r.get::<_, i64>(1)?))))
            .map_err(err)?
            .collect::<Result<_, _>>()
            .map_err(err)?;
        return Ok(Json(json!({"since": since, "counts": counts})));
    }
    let mut st = c.prepare("SELECT id,ts,job_id,kind,message FROM events ORDER BY id DESC LIMIT 200").map_err(err)?;
    let rows: Vec<Value> = st
        .query_map([], |r| Ok(json!({"id": r.get::<_, i64>(0)?, "ts": r.get::<_, i64>(1)?, "job_id": r.get::<_, Option<i64>>(2)?, "kind": r.get::<_, String>(3)?, "message": r.get::<_, String>(4)?})))
        .map_err(err)?
        .collect::<Result<_, _>>()
        .map_err(err)?;
    Ok(Json(json!(rows)))
}

fn file_name(name: &str) -> Result<&str, (StatusCode, String)> {
    ["goals", "memory"].into_iter().find(|n| *n == name).ok_or((StatusCode::NOT_FOUND, "unknown file".into()))
}

async fn get_file(State(app): S, Path(name): Path<String>) -> R {
    let name = file_name(&name)?;
    Ok(Json(json!({"text": app.file(name), "path": app.file_path(name)})))
}

#[derive(Deserialize)]
struct FileBody {
    text: String,
}

async fn put_file(State(app): S, Path(name): Path<String>, Json(b): Json<FileBody>) -> R {
    let name = file_name(&name)?;
    if b.text.len() > 200_000 {
        return Err(bad("file too large (200 KB max)"));
    }
    // Write to a temp file then rename, so a crash never leaves a half-written file.
    let tmp = app.data.join(format!("{name}.md.tmp"));
    std::fs::write(&tmp, &b.text).map_err(err)?;
    std::fs::rename(&tmp, app.file_path(name)).map_err(err)?;
    db::event(&app.db.lock().unwrap(), None, "files", &format!("{name}.md updated"));
    app.notify();
    Ok(Json(json!({"ok": true})))
}

async fn blocking<T: Send + 'static>(f: impl FnOnce() -> Result<T, String> + Send + 'static) -> Result<T, (StatusCode, String)> {
    tokio::task::spawn_blocking(f).await.map_err(err)?.map_err(|e| (StatusCode::BAD_GATEWAY, e))
}

async fn connections(State(_app): S) -> R {
    Ok(Json(blocking(connectors::connections).await?))
}

async fn link(State(app): S, Path(toolkit): Path<String>) -> R {
    let t = toolkit.clone();
    let url = blocking(move || connectors::link(&t)).await?;
    db::event(&app.db.lock().unwrap(), None, "connections", &format!("link started for {toolkit}"));
    Ok(Json(json!({"redirect_url": url})))
}

async fn list_actions(State(app): S) -> R {
    let c = app.db.lock().unwrap();
    Ok(Json(json!(actions::list(&c, "1 ORDER BY a.id DESC LIMIT 200", []).map_err(err)?)))
}

#[derive(Deserialize)]
struct NewAction {
    platform: String,
    text: String,
    run_at: i64,
    title: Option<String>,
    subreddit: Option<String>,
    job_id: Option<i64>,
    creative_job_id: Option<i64>,
    #[serde(default)]
    deliverable_id: Option<i64>,
    /// v4.8: "text", "image" or "video"; derived when absent.
    #[serde(default)]
    kind: Option<String>,
}

fn ffprobe_seconds(path: &std::path::Path) -> Option<f64> {
    let bin = std::env::var("POS_FFPROBE").unwrap_or_else(|_| "ffprobe".into());
    let out = std::process::Command::new("timeout")
        .args(["20", &bin, "-v", "error", "-show_entries", "format=duration", "-of", "csv=p=0"])
        .arg(path)
        .output()
        .ok()?;
    String::from_utf8_lossy(&out.stdout).trim().parse().ok()
}

/// Trust boundary for outside writes: everything an approved post will send is checked here.
fn validate_action(a: &NewAction, now: i64) -> Result<(), String> {
    let text = a.text.trim();
    let max = match a.platform.as_str() {
        "x" => 280,
        "linkedin" => 3000,
        "reddit" => 40_000,
        _ => return Err("platform must be linkedin, x or reddit".into()),
    };
    if text.is_empty() || text.chars().count() > max {
        return Err(format!("text must be 1..{max} characters for {}", a.platform));
    }
    if let Some(t) = &a.title {
        if t.chars().count() > 300 {
            return Err("title must be at most 300 characters".into());
        }
    }
    if a.platform == "reddit" {
        let sub = a.subreddit.as_deref().unwrap_or("");
        if !(3..=21).contains(&sub.len()) || !sub.chars().all(|ch| ch.is_ascii_alphanumeric() || ch == '_') {
            return Err("subreddit must be 3-21 letters, digits or _ (without r/)".into());
        }
        if !(1..=300).contains(&a.title.as_deref().unwrap_or("").trim().chars().count()) {
            return Err("reddit title must be 1..300 characters".into());
        }
    }
    if a.run_at < now - 60 || a.run_at > now + 365 * 86400 {
        return Err("run_at must be now or within the next year".into());
    }
    Ok(())
}

async fn create_action(State(app): S, Json(b): Json<NewAction>) -> R {
    let now = db::now();
    validate_action(&b, now).map_err(|e| bad(&e))?;
    let toolkit = if b.platform == "x" { "twitter" } else { b.platform.as_str() }.to_string();
    let conns = blocking(connectors::connections).await?;
    if conns[&toolkit]["connected"] != true {
        return Err(bad(&format!("connect {toolkit} first (Settings → Accounts)")));
    }
    if let Some(cj) = b.creative_job_id {
        if b.platform != "linkedin" || !actions::creative_path(&app.data, cj).exists() {
            return Err(bad("an image can only be attached to a LinkedIn post, and the creative must exist"));
        }
    }
    // v4.8: the kind, the attached file's real facts, and the approved LinkedIn owner.
    let mut kind = b.kind.clone().unwrap_or_default();
    if !kind.is_empty() && !["text", "image", "video"].contains(&kind.as_str()) {
        return Err(bad("kind must be text, image or video"));
    }
    if let Some(d) = b.deliverable_id {
        let c = app.db.lock().unwrap();
        let Some((path, mime, _name)) = crate::studio::deliverable(&c, &app.data, d) else { return Err(bad("that studio file doesn't exist")) };
        let job_kind: String = c
            .query_row("SELECT j.kind FROM deliverables d JOIN jobs j ON j.id=d.job_id WHERE d.id=?1", [d], |r| r.get(0))
            .unwrap_or_default();
        if kind.is_empty() {
            kind = if mime.starts_with("video/") { "video".into() } else { "image".into() };
        }
        match kind.as_str() {
            "video" => {
                if b.platform != "linkedin" {
                    return Err(bad("a video can only be posted to LinkedIn"));
                }
                if mime != "video/mp4" || !matches!(job_kind.as_str(), "studio" | "agent_run") {
                    return Err(bad("only an H.264 MP4 made by the studio or an agent can be posted"));
                }
                let size = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
                if size == 0 || size > actions::MAX_VIDEO_BYTES {
                    return Err(bad("the video is over the 20 MB upload limit"));
                }
                // LinkedIn's own limit; a missing ffprobe accepts and lets LinkedIn reject.
                if ffprobe_seconds(&path).is_some_and(|s| s > 15.0 * 60.0) {
                    return Err(bad("the video is longer than 15 minutes"));
                }
            }
            "image" => {
                if b.platform != "linkedin" || !mime.starts_with("image/") || b.creative_job_id.is_some() {
                    return Err(bad("one image can be attached, to a LinkedIn post only"));
                }
            }
            _ => return Err(bad("that file can't be attached to this post")),
        }
    } else if kind == "video" || kind == "image" {
        return Err(bad("that post needs a file"));
    } else {
        kind = "text".into();
    }
    // The identity is approved with the post; the executor refuses if it changes later.
    let owner = if kind == "video" {
        let info = blocking(|| connectors::read("LINKEDIN_GET_MY_INFO", &json!({}))).await?;
        Some(actions::linkedin_urn(&info).ok_or_else(|| bad("could not read your LinkedIn id; reconnect LinkedIn and try again"))?)
    } else {
        None
    };
    let run_at = b.run_at.max(now);
    let id = {
        let c = app.db.lock().unwrap();
        c.execute(
            "INSERT INTO actions(job_id,platform,text,title,subreddit,run_at,created_at,creative_job_id,deliverable_id,kind,owner_urn) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11)",
            params![b.job_id, b.platform, b.text.trim(), b.title.map(|t| t.trim().to_string()), b.subreddit, run_at, now, b.creative_job_id, b.deliverable_id, kind, owner],
        )
        .map_err(err)?;
        c.last_insert_rowid()
    };
    let c = app.db.lock().unwrap();
    db::event(&c, None, "action_approved", &format!("{kind} post #{id} to {} approved for {}", b.platform, sched::fmt_ts(run_at)));
    drop(c);
    app.notify();
    Ok(Json(json!({"id": id})))
}

async fn cancel_action(State(app): S, Path(id): Path<i64>) -> R {
    let c = app.db.lock().unwrap();
    if c.execute("UPDATE actions SET state='cancelled' WHERE id=?1 AND state='scheduled'", [id]).map_err(err)? == 0 {
        return Err(bad("only scheduled posts can be cancelled"));
    }
    db::event(&c, None, "action_cancelled", &format!("post #{id} cancelled"));
    drop(c);
    app.notify();
    Ok(Json(json!({"ok": true})))
}

/// The author checked the platform for an unknown or missed post; it leaves Needs you.
async fn resolve_action(State(app): S, Path(id): Path<i64>) -> R {
    let c = app.db.lock().unwrap();
    if c.execute("UPDATE actions SET state='resolved' WHERE id=?1 AND state IN ('unknown','missed')", [id]).map_err(err)? == 0 {
        return Err(bad("only unknown or missed posts can be marked resolved"));
    }
    db::event(&c, None, "action_resolved", &format!("post #{id} marked resolved"));
    drop(c);
    app.notify();
    Ok(Json(json!({"ok": true})))
}

const OPP_STATUS: &[&str] = &["new", "validating", "validated", "dropped"];

async fn list_opps(State(app): S) -> R {
    let c = app.db.lock().unwrap();
    let mut st = c.prepare("SELECT id,job_id,title,status,notes,created_at,updated_at,issue_id FROM opportunities ORDER BY updated_at DESC").map_err(err)?;
    let rows: Vec<Value> = st
        .query_map([], |r| {
            Ok(json!({"id": r.get::<_, i64>(0)?, "job_id": r.get::<_, Option<i64>>(1)?, "title": r.get::<_, String>(2)?, "status": r.get::<_, String>(3)?, "notes": r.get::<_, String>(4)?, "created_at": r.get::<_, i64>(5)?, "updated_at": r.get::<_, i64>(6)?, "issue_id": r.get::<_, Option<i64>>(7)?}))
        })
        .map_err(err)?
        .collect::<Result<_, _>>()
        .map_err(err)?;
    Ok(Json(json!(rows)))
}

#[derive(Deserialize)]
struct NewOpp {
    title: String,
    job_id: Option<i64>,
    notes: Option<String>,
}

async fn create_opp(State(app): S, Json(b): Json<NewOpp>) -> R {
    let title = b.title.trim();
    if title.is_empty() || title.len() > 300 {
        return Err(bad("title must be 1..300 characters"));
    }
    let c = app.db.lock().unwrap();
    let now = db::now();
    c.execute("INSERT INTO opportunities(job_id,title,notes,created_at,updated_at) VALUES(?1,?2,?3,?4,?4)", params![b.job_id, title, b.notes.unwrap_or_default(), now])
        .map_err(err)?;
    let id = c.last_insert_rowid();
    db::event(&c, b.job_id, "opportunity", &format!("tracking: {title}"));
    drop(c);
    app.notify();
    Ok(Json(json!({"id": id})))
}

#[derive(Deserialize)]
struct OppUpdate {
    status: Option<String>,
    notes: Option<String>,
}

async fn update_opp(State(app): S, Path(id): Path<i64>, Json(b): Json<OppUpdate>) -> R {
    if b.status.as_deref().is_some_and(|s| !OPP_STATUS.contains(&s)) {
        return Err(bad("status must be new, validating, validated or dropped"));
    }
    let c = app.db.lock().unwrap();
    let n = c
        .execute(
            "UPDATE opportunities SET status=coalesce(?1,status), notes=coalesce(?2,notes), updated_at=?3 WHERE id=?4",
            params![b.status, b.notes.map(|n| n.chars().take(10_000).collect::<String>()), db::now(), id],
        )
        .map_err(err)?;
    if n == 0 {
        return Err((StatusCode::NOT_FOUND, "no such opportunity".into()));
    }
    drop(c);
    app.notify();
    Ok(Json(json!({"ok": true})))
}

async fn list_threads(State(app): S) -> R {
    let c = app.db.lock().unwrap();
    let mut st = c
        .prepare("SELECT t.id, t.title, t.created_at, (SELECT max(created_at) FROM jobs WHERE thread_id=t.id) FROM threads t ORDER BY coalesce((SELECT max(created_at) FROM jobs WHERE thread_id=t.id), t.created_at) DESC, t.id DESC")
        .map_err(err)?;
    let rows: Vec<Value> = st
        .query_map([], |r| Ok(json!({"id": r.get::<_, i64>(0)?, "title": r.get::<_, String>(1)?, "created_at": r.get::<_, i64>(2)?, "last": r.get::<_, Option<i64>>(3)?})))
        .map_err(err)?
        .collect::<Result<_, _>>()
        .map_err(err)?;
    Ok(Json(json!(rows)))
}

#[derive(Deserialize)]
struct NewThread {
    title: Option<String>,
}

async fn create_thread(State(app): S, Json(b): Json<NewThread>) -> R {
    let title: String = b.title.unwrap_or_default().trim().chars().take(120).collect();
    let c = app.db.lock().unwrap();
    c.execute("INSERT INTO threads(title,created_at) VALUES(?1,?2)", params![if title.is_empty() { "New chat".to_string() } else { title }, db::now()]).map_err(err)?;
    let id = c.last_insert_rowid();
    drop(c);
    app.notify();
    Ok(Json(json!({"id": id})))
}

async fn thread(State(app): S, Path(id): Path<i64>) -> R {
    let c = app.db.lock().unwrap();
    let title: String = c.query_row("SELECT title FROM threads WHERE id=?1", [id], |r| r.get(0)).map_err(|_| (StatusCode::NOT_FOUND, "no such thread".to_string()))?;
    let messages = db::jobs_where(&c, "thread_id=?1 ORDER BY id", [id]).map_err(err)?;
    let mut st = c.prepare("SELECT id,job_id,kind,payload,state,result_job_id,error FROM proposals WHERE thread_id=?1 ORDER BY id").map_err(err)?;
    let proposals: Vec<Value> = st
        .query_map([id], |r| {
            Ok(json!({"id": r.get::<_, i64>(0)?, "job_id": r.get::<_, i64>(1)?, "kind": r.get::<_, String>(2)?,
                "payload": serde_json::from_str::<Value>(&r.get::<_, String>(3)?).unwrap_or(Value::Null),
                "state": r.get::<_, String>(4)?, "result_job_id": r.get::<_, Option<i64>>(5)?, "error": r.get::<_, Option<String>>(6)?}))
        })
        .map_err(err)?
        .collect::<Result<_, _>>()
        .map_err(err)?;
    let running = app.running.lock().unwrap().as_ref().map(|(j, _)| *j);
    let deliverables = crate::studio::list(&c, "job_id IN (SELECT id FROM jobs WHERE thread_id=?1)", [id]);
    Ok(Json(json!({"id": id, "title": title, "messages": messages, "proposals": proposals, "running": running, "deliverables": deliverables})))
}

#[derive(Deserialize)]
struct ChatMessage {
    text: String,
}

async fn send_message(State(app): S, Path(id): Path<i64>, Json(b): Json<ChatMessage>) -> R {
    let text = b.text.trim();
    if text.is_empty() || text.chars().count() > 10_000 {
        return Err(bad("message must be 1..10000 characters"));
    }
    let c = app.db.lock().unwrap();
    let title: String = c.query_row("SELECT title FROM threads WHERE id=?1", [id], |r| r.get(0)).map_err(|_| (StatusCode::NOT_FOUND, "no such thread".to_string()))?;
    if title == "New chat" {
        let _ = c.execute("UPDATE threads SET title=?1 WHERE id=?2", params![text.chars().take(60).collect::<String>(), id]);
    }
    let jid = db::add_thread_job(&c, id, "chat", &text.chars().take(80).collect::<String>(), text, 0).map_err(err)?;
    drop(c);
    app.notify();
    Ok(Json(json!({"job_id": jid})))
}

fn short(s: &str) -> String {
    s.chars().take(70).collect()
}

/// The author's click: the only way a proposal turns into work.
/// Optional JSON body; an empty body means "no body" (the dashboard always sends a JSON content type).
fn opt_body(b: &Bytes) -> Result<Option<Value>, (StatusCode, String)> {
    if b.iter().all(|c| c.is_ascii_whitespace()) { Ok(None) } else { serde_json::from_slice(b).map(Some).map_err(|e| bad(&e.to_string())) }
}

async fn accept(State(app): S, Path(id): Path<i64>, body: Bytes) -> R {
    let edited = opt_body(&body)?.and_then(|v| v.get("payload").cloned());
    let (thread, kind, payload, from_job) = {
        let c = app.db.lock().unwrap();
        let row: (i64, String, String, i64) = c
            .query_row("SELECT thread_id, kind, payload, job_id FROM proposals WHERE id=?1 AND state='pending'", [id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
            .map_err(|_| bad("proposal is not pending"))?;
        // An edit is re-checked with the assistant's own schema and caps; posts are edited in the Schedule form instead.
        let payload = match &edited {
            Some(_) if row.1 == "post" || row.1 == "read" => return Err(bad(&format!("{} proposals cannot be edited here", row.1))),
            Some(p) => chat::validate(&row.1, p).map_err(|e| bad(&e))?,
            None => serde_json::from_str::<Value>(&row.2).unwrap_or(Value::Null),
        };
        // Claim first so a double click can't run it twice; store exactly what the author approved.
        if c.execute("UPDATE proposals SET state='accepted', payload=?2 WHERE id=?1 AND state='pending'", params![id, payload.to_string()]).map_err(err)? != 1 {
            return Err(bad("proposal is not pending"));
        }
        (row.0, row.1, payload, row.3)
    };
    let s = |k: &str| payload[k].as_str().unwrap_or("").to_string();
    let result: Result<Option<i64>, String> = match kind.as_str() {
        "research" => {
            let q = s("query");
            let c = app.db.lock().unwrap();
            db::add_thread_job(&c, thread, "task", &format!("Research: {}", short(&q)), &q, 1).map(Some).map_err(|e| e.to_string())
        }
        "creative" => {
            let b = s("brief");
            let c = app.db.lock().unwrap();
            db::add_thread_job(&c, thread, "creative", &format!("Creative: {}", short(&b)), &b, 1).map(Some).map_err(|e| e.to_string())
        }
        "studio" => {
            return Err(bad("Studio cards are replaced by issues; ask the chat again"));
        }
        "unused_studio" => {
            let b = s("brief");
            let c = app.db.lock().unwrap();
            // The files and the model/effort pick of the message that led to this card go to the
            // studio job (spec v4.6 §3): the composer picker applies to studio on both engines.
            let from = db::get_job(&c, from_job).ok().flatten();
            let atts = from.as_ref().and_then(|j| j.attachments.clone());
            db::add_thread_job(&c, thread, "studio", &format!("Studio: {}", short(&b)), &b, 1)
                .inspect(|jid| {
                    copy_attachments(&app.data, from_job, *jid, atts.as_deref());
                    if let Some(j) = &from {
                        let _ = c.execute("UPDATE jobs SET attachments=?1, model=?2, effort=?3 WHERE id=?4", params![atts, j.model, j.effort, jid]);
                    } else {
                        let _ = c.execute("UPDATE jobs SET attachments=?1 WHERE id=?2", params![atts, jid]);
                    }
                })
                .map(Some)
                .map_err(|e| e.to_string())
        }
        "create_issue" => {
            let title = s("title");
            let desc = s("description");
            let slug = s("agent_slug");
            let c = app.db.lock().unwrap();
            let agent = db::agent_by_slug(&c, &slug).map_err(err)?.ok_or_else(|| bad("no such agent"))?;
            if agent.profile == "workspace" {
                let can = app.canary.lock().unwrap().clone();
                if !can.ok {
                    return Err(conflict(format!("Agent unavailable: {}", can.reason)));
                }
            }
            c.execute(
                "INSERT INTO issues(title,description,status,priority,assignee_agent,thread_id,created_at,updated_at) VALUES(?1,?2,'todo','none',?3,?4,?5,?5)",
                params![title, desc, agent.id, thread, db::now()],
            )
            .map_err(err)?;
            let issue = c.last_insert_rowid();
            db::issue_event(&c, issue, Some(from_job), "created", &format!("from chat: {title}"));
            // The chat message's files go into the issue's first comment, so they reach the run's inputs (v5 §2.5).
            let atts: Vec<uploads::Attachment> = db::get_job(&c, from_job).ok().flatten().and_then(|j| j.attachments).and_then(|a| serde_json::from_str(&a).ok()).unwrap_or_default();
            c.execute("INSERT INTO comments(issue_id,body,attachments,created_at) VALUES(?1,?2,'[]',?3)", params![issue, "From the chat message.", db::now()]).map_err(err)?;
            let cid = c.last_insert_rowid();
            if !atts.is_empty() {
                let cdir = app.data.join("issues").join(issue.to_string()).join("comments").join(cid.to_string()).join("attachments");
                let _ = std::fs::create_dir_all(&cdir);
                let mut copied = vec![];
                for (i, a) in atts.iter().enumerate() {
                    let src = app.data.join("jobs").join(from_job.to_string()).join("attachments").join(&a.file);
                    if std::fs::copy(&src, cdir.join(i.to_string())).is_ok() {
                        copied.push(uploads::Attachment { name: a.name.clone(), kind: a.kind.clone(), mime: a.mime.clone(), size: a.size, file: i.to_string() });
                    }
                }
                let _ = c.execute("UPDATE comments SET attachments=?1 WHERE id=?2", params![serde_json::to_string(&copied).unwrap(), cid]);
            }
            issues::enqueue_run(&c, issue, "user", app.canary.lock().unwrap().ok).map(Some).map_err(|e| e.to_string())
        }
        "memory" => {
            let text = s("text");
            let date = chrono::Local::now().format("%Y-%m-%d").to_string();
            let new = chat::append_memory(&app.file("memory"), &text, thread, &date);
            let tmp = app.data.join("memory.md.tmp");
            std::fs::write(&tmp, new).and_then(|_| std::fs::rename(&tmp, app.file_path("memory"))).map(|_| None).map_err(|e| e.to_string())
        }
        "read" => {
            let slug = s("slug");
            let args = payload["args"].clone();
            let permitted = connectors::read_permitted(&app.db.lock().unwrap(), &slug);
            match permitted {
                Err(e) => Err(e),
                Ok(()) => {
                    let sl = slug.clone();
                    let out = blocking(move || connectors::run_permitted_read(&sl, &args)).await.map_err(|(_, e)| e);
                    out.and_then(|data| {
                        let text = data.to_string().chars().take(6000).collect::<String>();
                        let c = app.db.lock().unwrap();
                        let jid = db::add_thread_job(&c, thread, "read", &format!("Read: {slug}"), &payload.to_string(), 1).map_err(|e| e.to_string())?;
                        // Recorded as a finished message, never queued.
                        c.execute("UPDATE jobs SET state='succeeded', output=?1, started_at=?2, finished_at=?2 WHERE id=?3", params![text, db::now(), jid]).map_err(|e| e.to_string())?;
                        Ok(Some(jid))
                    })
                }
            }
        }
        "post" => Ok(None), // the dashboard opens the Schedule form; validate_action approves the exact text
        _ => Err("unknown proposal kind".into()),
    };
    let c = app.db.lock().unwrap();
    let out = match &result {
        Ok(jid) => {
            let _ = c.execute("UPDATE proposals SET result_job_id=?1 WHERE id=?2", params![jid, id]);
            db::event(&c, *jid, "proposal_accepted", &format!("{kind} (chat #{thread})"));
            Ok(Json(json!({"ok": true, "result_job_id": jid, "payload": payload})))
        }
        Err(e) => {
            let _ = c.execute("UPDATE proposals SET state='failed', error=?1 WHERE id=?2", params![e, id]);
            Err(bad(e))
        }
    };
    drop(c);
    app.notify();
    out
}

async fn dismiss(State(app): S, Path(id): Path<i64>, body: Bytes) -> R {
    let reason: Option<String> = opt_body(&body)?.and_then(|v| v["reason"].as_str().map(|r| r.trim().chars().take(300).collect())).filter(|r: &String| !r.is_empty());
    let c = app.db.lock().unwrap();
    if c.execute("UPDATE proposals SET state='dismissed', reason=?2 WHERE id=?1 AND state='pending'", params![id, reason]).map_err(err)? == 0 {
        return Err(bad("proposal is not pending"));
    }
    drop(c);
    app.notify();
    Ok(Json(json!({"ok": true})))
}

async fn list_tools(State(app): S) -> R {
    let c = app.db.lock().unwrap();
    let mut st = c.prepare("SELECT slug,toolkit,name,description,tags,perm FROM tools ORDER BY toolkit, slug").map_err(err)?;
    let rows: Vec<Value> = st
        .query_map([], |r| {
            let tags: Value = serde_json::from_str(&r.get::<_, String>(4)?).unwrap_or(Value::Null);
            let read_only = tags.as_array().is_some_and(|a| a.iter().any(|t| t == "readOnlyHint"));
            Ok(json!({"slug": r.get::<_, String>(0)?, "toolkit": r.get::<_, String>(1)?, "name": r.get::<_, String>(2)?, "description": r.get::<_, String>(3)?, "read_only": read_only, "perm": r.get::<_, String>(5)?}))
        })
        .map_err(err)?
        .collect::<Result<_, _>>()
        .map_err(err)?;
    Ok(Json(json!(rows)))
}

async fn refresh_tools(State(app): S) -> R {
    let lists = blocking(|| {
        let conns = connectors::connections()?;
        let mut out = vec![];
        for (tk, v) in conns.as_object().cloned().unwrap_or_default() {
            if v["connected"] == true {
                out.push((tk.clone(), connectors::tools_list(&tk)?));
            }
        }
        Ok(out)
    })
    .await?;
    let c = app.db.lock().unwrap();
    let mut n = 0;
    for (tk, tools) in lists {
        for t in tools {
            let Some(slug) = t["slug"].as_str() else { continue };
            // Existing permissions are kept; new actions start blocked.
            let _ = c.execute(
                "INSERT INTO tools(slug,toolkit,name,description,tags,updated_at) VALUES(?1,?2,?3,?4,?5,?6)
                 ON CONFLICT(slug) DO UPDATE SET name=?3, description=?4, tags=?5, updated_at=?6,
                 perm=CASE WHEN ?5 LIKE '%\"readOnlyHint\"%' THEN perm ELSE 'blocked' END",
                params![slug, tk, t["name"].as_str().unwrap_or(slug), t["description"].as_str().unwrap_or(""), t["tags"].to_string(), db::now()],
            );
            n += 1;
        }
    }
    db::event(&c, None, "tools", &format!("refreshed {n} actions"));
    drop(c);
    app.notify();
    Ok(Json(json!({"count": n})))
}

#[derive(Deserialize)]
struct Perm {
    perm: String,
}

async fn set_tool(State(app): S, Path(slug): Path<String>, Json(b): Json<Perm>) -> R {
    let c = app.db.lock().unwrap();
    let tags: String = c.query_row("SELECT tags FROM tools WHERE slug=?1", [&slug], |r| r.get(0)).map_err(|_| (StatusCode::NOT_FOUND, "unknown action; refresh first".to_string()))?;
    match b.perm.as_str() {
        "blocked" => {}
        // Enforced here: only actions Composio marks read-only can ever be allowed.
        "allowed" if tags.contains("\"readOnlyHint\"") && !connectors::POST.contains(&slug.as_str()) => {}
        "allowed" => return Err(bad("only read-only actions can be allowed")),
        _ => return Err(bad("perm must be blocked or allowed")),
    }
    c.execute("UPDATE tools SET perm=?1 WHERE slug=?2", params![b.perm, slug]).map_err(err)?;
    db::event(&c, None, "tools", &format!("{slug} set to {}", b.perm));
    drop(c);
    app.notify();
    Ok(Json(json!({"ok": true})))
}

/// The models the chat can use, discovered from Claude Code and OpenCode (cached 10 minutes; `?refresh=1` probes again).
async fn list_models(State(app): S, Query(q): Query<HashMap<String, String>>) -> R {
    let cat = app.catalog(q.contains_key("refresh")).await;
    Ok(Json(json!(cat)))
}

/// Stores one file for a chat message: `?name=` is only a label; the type comes from the bytes.
async fn upload(State(app): S, Query(q): Query<HashMap<String, String>>, body: Bytes) -> R {
    let (id, a) = uploads::save(&app.data, q.get("name").map(String::as_str).unwrap_or("file"), &body).map_err(|e| bad(&e))?;
    Ok(Json(json!({"id": id, "name": a.name, "kind": a.kind, "mime": a.mime, "size": a.size})))
}

/// A sent attachment, for the thread. Outside /api because <img>/<video> can't send X-POS;
/// images and videos display inline (spec v4.7).
async fn attachment(State(app): S, Path((job, n)): Path<(i64, usize)>) -> Response {
    let Some(j) = db::get_job(&app.db.lock().unwrap(), job).ok().flatten() else { return StatusCode::NOT_FOUND.into_response() };
    let atts: Vec<uploads::Attachment> = j.attachments.as_deref().and_then(|a| serde_json::from_str(a).ok()).unwrap_or_default();
    let Some(a) = atts.get(n) else { return StatusCode::NOT_FOUND.into_response() };
    match std::fs::read(app.data.join("jobs").join(job.to_string()).join("attachments").join(&a.file)) {
        Ok(bytes) if a.kind == "image" || a.kind == "video" => ([(header::CONTENT_TYPE, a.mime.clone())], bytes).into_response(),
        Ok(bytes) => ([(header::CONTENT_TYPE, a.mime.clone()), (header::CONTENT_DISPOSITION, format!("attachment; filename=\"{}\"", a.name.replace('"', "")))], bytes).into_response(),
        Err(_) => StatusCode::NOT_FOUND.into_response(),
    }
}

/// Copies a job's attachment files to another job (studio reruns and cards keep their input files).
fn copy_attachments(data: &std::path::Path, from: i64, to: i64, atts: Option<&str>) {
    let list: Vec<uploads::Attachment> = atts.and_then(|a| serde_json::from_str(a).ok()).unwrap_or_default();
    let (src, dst) = (data.join("jobs").join(from.to_string()).join("attachments"), data.join("jobs").join(to.to_string()).join("attachments"));
    if !list.is_empty() && std::fs::create_dir_all(&dst).is_ok() {
        for a in list {
            let _ = std::fs::copy(src.join(&a.file), dst.join(&a.file));
        }
    }
}

/// A studio file. Outside /api because <img> and <video> can't send X-POS; Host is still checked.
/// Only images and video show inline (with range requests); everything else downloads, sandboxed and unsniffed.
async fn deliverable(State(app): S, Path(id): Path<i64>, req: Request) -> Response {
    let Some((path, mime, name)) = crate::studio::deliverable(&app.db.lock().unwrap(), &app.data, id) else { return StatusCode::NOT_FOUND.into_response() };
    if mime.starts_with("image/") || mime.starts_with("video/") {
        // Stored as <id>.<ext> from the file's magic bytes, so ServeFile's type guess matches `mime`.
        return match tower::ServiceExt::oneshot(ServeFile::new(&path), req).await {
            Ok(r) => r.into_response(),
            Err(_) => StatusCode::NOT_FOUND.into_response(),
        };
    }
    match std::fs::read(&path) {
        Ok(bytes) => (
            [
                (header::CONTENT_TYPE, "application/octet-stream".to_string()),
                (header::CONTENT_DISPOSITION, format!("attachment; filename=\"{}\"", name.replace(['"', '\\', '\n', '\r'], ""))),
                (header::X_CONTENT_TYPE_OPTIONS, "nosniff".to_string()),
                (header::CONTENT_SECURITY_POLICY, "sandbox".to_string()),
            ],
            bytes,
        )
            .into_response(),
        Err(_) => StatusCode::NOT_FOUND.into_response(),
    }
}

/// `<job id>.png` for a finished creative. Outside /api because <img> can't send X-POS; Host is still checked.
async fn creative(State(app): S, Path(file): Path<String>) -> Response {
    let Some(id) = file.strip_suffix(".png").and_then(|i| i.parse::<i64>().ok()) else { return StatusCode::NOT_FOUND.into_response() };
    let is_creative = db::get_job(&app.db.lock().unwrap(), id).ok().flatten().is_some_and(|j| j.kind == "creative");
    match std::fs::read(actions::creative_path(&app.data, id)) {
        Ok(bytes) if is_creative => ([(header::CONTENT_TYPE, "image/png")], bytes).into_response(),
        _ => StatusCode::NOT_FOUND.into_response(),
    }
}

/// Every known setting is editable through the API; the claude and composio paths are env-only.
fn editable(k: &str) -> bool {
    db::SETTINGS.iter().any(|(n, _)| *n == k)
}

async fn get_settings(State(app): S) -> R {
    let c = app.db.lock().unwrap();
    let m: HashMap<&str, String> = db::SETTINGS.iter().map(|(k, _)| (*k, db::setting(&c, k))).collect();
    Ok(Json(json!(m)))
}

async fn put_settings(State(app): S, Json(b): Json<HashMap<String, String>>) -> R {
    let ranges = [("weekly_threshold", 0, 100), ("daily_auto_budget", 0, 100), ("inbox_cap", 1, 100), ("brief_hour", 0, 23), ("post_late_hours", 0, 72), ("studio_timeout", 15, 240), ("runs_per_issue_day", 1, 30), ("runs_per_agent_day", 1, 200)];
    for (k, v) in &b {
        if !editable(k) {
            return Err(bad(&format!("unknown setting {k}")));
        }
        let range = ranges.iter().find(|(n, _, _)| n == k).map(|(_, lo, hi)| (*lo, *hi)).or(k.starts_with("every.").then_some((0, 365)));
        if k == "model" {
            let m = v.trim();
            if m.contains('/') {
                // An OpenCode id only exists in the discovered catalog (spec v4.5).
                let cat = app.catalog(false).await;
                crate::models::check(Some(&cat), m, None).map_err(|e| bad(&e))?;
            } else if !crate::valid_model(m) {
                return Err(bad("model must be a model name like sonnet, opus or claude-sonnet-5-5, or an OpenCode provider/model"));
            }
        }
        if let Some((lo, hi)) = range {
            match v.trim().parse::<i64>() {
                Ok(n) if (lo..=hi).contains(&n) => {}
                _ => return Err(bad(&format!("{k} must be a number from {lo} to {hi}"))),
            }
        } else if k == "projects_root" && !v.trim().is_empty() && !std::path::Path::new(v.trim()).is_dir() {
            return Err(bad("projects_root must be an existing folder"));
        }
    }
    let c = app.db.lock().unwrap();
    for (k, v) in &b {
        db::set_setting(&c, k, v.trim()).map_err(err)?;
    }
    // v5 phase 2: legacy `every.*` writers keep the autopilot cadence in step; enabled/paused stay put.
    for (k, v) in &b {
        if let Some(kind) = k.strip_prefix("every.") {
            if let Ok(d) = v.trim().parse::<i64>() {
                let _ = c.execute("UPDATE autopilots SET every_days=?1, updated_at=?2 WHERE kind=?3", params![d, db::now(), kind]);
            }
        }
        if k == "brief_hour" {
            if let Ok(h) = v.trim().parse::<i64>() {
                let _ = c.execute("UPDATE autopilots SET hour=?1, updated_at=?2 WHERE kind='brief'", params![h, db::now()]);
            }
        }
    }
    db::event(&c, None, "settings", &format!("updated {}", b.keys().cloned().collect::<Vec<_>>().join(", ")));
    drop(c);
    app.notify();
    Ok(Json(json!({"ok": true})))
}

#[derive(Deserialize)]
struct Topic {
    name: String,
}

async fn unpause(State(app): S, Json(b): Json<Topic>) -> R {
    sched::unpause_topic(&app.db.lock().unwrap(), &b.name);
    app.notify();
    Ok(Json(json!({"ok": true})))
}

// ---- v5 phase 1: issues, agents, comments ----

fn conflict(m: String) -> (StatusCode, String) {
    (StatusCode::CONFLICT, m)
}

fn issue_or_404(c: &rusqlite::Connection, id: i64) -> Result<db::Issue, (StatusCode, String)> {
    db::get_issue(c, id).map_err(err)?.ok_or_else(|| (StatusCode::NOT_FOUND, "no such issue".to_string()))
}

/// Runtimes diagnostics. The snapshot is cached for a minute so a page bound to the live tick never
/// spawns `--version` repeatedly; only Check again probes.
static RUNTIMES: std::sync::Mutex<Option<(std::time::Instant, Value)>> = std::sync::Mutex::new(None);

fn probe_version(bin: &str) -> Value {
    use std::io::Read;
    use std::process::{Command, Stdio};
    let mut child = match Command::new("/usr/bin/timeout")
        .args(["5", bin, "--version"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .env_clear()
        .env("PATH", "/usr/local/bin:/usr/bin:/bin")
        .spawn()
    {
        Ok(c) => c,
        Err(e) => return json!({"ok": false, "version": null, "error": format!("could not run {bin}: {e}")}),
    };
    let mut out = String::new();
    if let Some(stdout) = child.stdout.take() {
        let _ = stdout.take(4096).read_to_string(&mut out);
    }
    let status = child.wait();
    let text: String = out.lines().next().unwrap_or("").trim().chars().take(200).collect();
    match status {
        Ok(s) if s.success() && !text.is_empty() => json!({"ok": true, "version": text, "error": null}),
        Ok(s) if s.code() == Some(124) => json!({"ok": false, "version": null, "error": "timed out after 5 s"}),
        Ok(_) => json!({"ok": false, "version": null, "error": "does not answer --version"}),
        Err(e) => json!({"ok": false, "version": null, "error": e.to_string()}),
    }
}

fn sandbox_bins() -> (String, String) {
    (
        std::env::var("POS_BWRAP").unwrap_or_else(|_| "/usr/bin/bwrap".into()),
        std::env::var("POS_SOCAT").unwrap_or_else(|_| "/usr/bin/socat".into()),
    )
}

/// A real smoke test, not a canary claim: bwrap must run, unshare the network and execute true.
fn sandbox_probe() -> Value {
    use std::process::{Command, Stdio};
    let (bwrap, socat) = sandbox_bins();
    let bwrap_ok = Command::new("/usr/bin/timeout")
        .args(["5", &bwrap, "--unshare-net", "--ro-bind", "/", "/", "/bin/true"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .env_clear()
        .env("PATH", "/usr/local/bin:/usr/bin:/bin")
        .status()
        .map(|s| s.success())
        .unwrap_or(false);
    json!({
        "probe": if bwrap_ok { "ok" } else { "failed" },
        "bwrap": {"path": bwrap, "exists": std::path::Path::new(&bwrap).exists()},
        "socat": {"path": socat, "exists": std::path::Path::new(&socat).exists()},
        "note": "bwrap runs with --unshare-net; this checks the sandbox mechanics, not a full agent run"
    })
}

async fn models_summary(app: &App) -> Value {
    let g = app.models.lock().await;
    match g.as_ref() {
        None => json!({"probed_at": null, "count": null, "engines": null, "errors": []}),
        Some((at, c)) => {
            let mut engines = std::collections::BTreeMap::new();
            for m in &c.models { *engines.entry(m.engine.clone()).or_insert(0) += 1; }
            let errors: Vec<Value> = c.errors.keys().map(|k| json!(k)).collect();
            json!({"probed_at": at.elapsed().as_secs(), "count": c.models.len(), "engines": engines, "errors": errors})
        }
    }
}

async fn runtimes_snapshot(app: &App, probe: bool) -> Value {
    let (claude, opencode) = if probe {
        let (c, o) = (app.claude.clone(), app.opencode.clone());
        match tokio::task::spawn_blocking(move || (probe_version(&c), o.map(|o| probe_version(&o)))).await {
            Ok(v) => v,
            Err(_) => (json!({"ok": false, "version": null, "error": "probe failed"}), None),
        }
    } else {
        (json!({"ok": null, "version": null, "error": null}), app.opencode.as_ref().map(|_| json!({"ok": null, "version": null, "error": null})))
    };
    let sandbox = if probe {
        tokio::task::spawn_blocking(sandbox_probe).await.unwrap_or_else(|e| json!({"probe": format!("failed: {e}")}))
    } else {
        let (bwrap, socat) = sandbox_bins();
        json!({"probe": "not run", "bwrap": {"path": bwrap, "exists": std::path::Path::new(&bwrap).exists()}, "socat": {"path": socat, "exists": std::path::Path::new(&socat).exists()}})
    };
    let can = app.canary.lock().unwrap().clone();
    let free = tokio::task::spawn_blocking({ let p = app.data.clone(); move || crate::studio::free_bytes(&p) }).await.unwrap_or(None);
    json!({
        "checked_at": if probe { json!(db::now()) } else { json!(null) },
        "claude": {"bin": app.claude, "result": claude},
        "opencode": app.opencode.as_ref().map(|_| json!({"bin": app.opencode, "result": opencode})),
        "models": models_summary(app).await,
        "sandbox": {"enabled": crate::studio::sandbox_on(), "canary": {"ok": can.ok, "reason": can.reason, "version": can.version, "note": "the automatic canary is set by a run; the probe below is this page's check"}, "probe": sandbox},
        "data": {"dir": app.data, "free_bytes": free}
    })
}

async fn runtimes(State(app): S) -> R {
    if let Some((at, v)) = RUNTIMES.lock().unwrap().as_ref() {
        if at.elapsed().as_secs() < 60 {
            return Ok(Json(v.clone()));
        }
    }
    Ok(Json(runtimes_snapshot(&app, false).await))
}

async fn recheck_runtimes(State(app): S) -> R {
    let v = runtimes_snapshot(&app, true).await;
    *RUNTIMES.lock().unwrap() = Some((std::time::Instant::now(), v.clone()));
    Ok(Json(v))
}

/// v5 analytics: a bounded, local-day view over finished jobs. No user string reaches SQL.
async fn analytics(State(app): S, Query(q): Query<HashMap<String, String>>) -> R {
    use chrono::{Datelike, Days, Local, TimeZone};
    let days: i64 = match q.get("days").and_then(|d| d.parse::<i64>().ok()) {
        Some(7) => 7,
        Some(90) => 90,
        _ => 30,
    };
    let today = Local::now().date_naive();
    let first = today.checked_sub_days(Days::new((days - 1) as u64)).unwrap_or(today);
    let start = Local.from_local_datetime(&first.and_hms_opt(0, 0, 0).unwrap()).single().map(|d| d.timestamp()).unwrap_or(0);
    let end = db::now();
    let c = app.db.lock().unwrap();
    // One scan over the window; the aggregate and buckets are computed here so the numbers have
    // exactly one definition (runs = succeeded + failed + cancelled).
    struct Row { kind: String, state: String, ts: i64, cost: f64, agent: Option<i64> }
    let rows: Vec<Row> = c
        .prepare("SELECT kind, state, coalesce(finished_at, started_at, created_at), coalesce(cost_usd,0), agent_id
                  FROM jobs WHERE state IN ('succeeded','failed','cancelled')
                    AND coalesce(finished_at, started_at, created_at) BETWEEN ?1 AND ?2")
        .and_then(|mut st| st.query_map(params![start, end], |r| Ok(Row { kind: r.get(0)?, state: r.get(1)?, ts: r.get(2)?, cost: r.get(3)?, agent: r.get(4)? }))?.collect())
        .map_err(err)?;
    let day_of = |ts: i64| Local.timestamp_opt(ts, 0).single().map(|d| d.format("%Y-%m-%d").to_string()).unwrap_or_default();
    let mut buckets: Vec<Value> = (0..days)
        .map(|i| {
            let d = first.checked_add_days(Days::new(i as u64)).unwrap_or(first);
            json!({"date": d.format("%Y-%m-%d").to_string(), "runs": 0, "succeeded": 0, "failed": 0, "cancelled": 0, "cost": 0.0})
        })
        .collect();
    let mut idx = std::collections::HashMap::new();
    for (i, b) in buckets.iter().enumerate() {
        if let Some(d) = b["date"].as_str() { idx.insert(d.to_string(), i); }
    }
    let (mut ok, mut failed, mut cancelled, mut cost) = (0i64, 0i64, 0i64, 0f64);
    let mut kinds: std::collections::BTreeMap<String, (i64, f64)> = Default::default();
    let mut agents: std::collections::BTreeMap<i64, (i64, i64, i64, f64)> = Default::default();
    for r in &rows {
        if let Some(i) = idx.get(&day_of(r.ts)) {
            let b = &mut buckets[*i];
            b["runs"] = json!(b["runs"].as_i64().unwrap_or(0) + 1);
            b[&r.state] = json!(b[&r.state].as_i64().unwrap_or(0) + 1);
            b["cost"] = json!(b["cost"].as_f64().unwrap_or(0.0) + r.cost);
        }
        match r.state.as_str() { "succeeded" => ok += 1, "failed" => failed += 1, _ => cancelled += 1 }
        cost += r.cost;
        let k = kinds.entry(r.kind.clone()).or_default();
        k.0 += 1;
        k.1 += r.cost;
        if r.kind == "agent_run" {
            if let Some(a) = r.agent {
                let e = agents.entry(a).or_default();
                e.0 += 1;
                e.3 += r.cost;
                if r.state == "succeeded" { e.1 += 1 } else if r.state == "failed" { e.2 += 1 }
            }
        }
    }
    let names: std::collections::HashMap<i64, String> = db::agents(&c).map_err(err)?.into_iter().map(|a| (a.id, a.name)).collect();
    let kind_rows: Vec<Value> = kinds.into_iter().map(|(k, (n, c0))| json!({"kind": k, "runs": n, "cost": c0})).collect();
    let agent_rows: Vec<Value> = agents.into_iter().map(|(id, (n, s0, f0, c0))| json!({"agent_id": id, "name": names.get(&id).cloned().unwrap_or_else(|| "removed agent".into()), "runs": n, "succeeded": s0, "failed": f0, "cost": c0})).collect();
    let opened: i64 = c.query_row("SELECT count(*) FROM issues WHERE created_at BETWEEN ?1 AND ?2", params![start, end], |r| r.get(0)).unwrap_or(0);
    let done: i64 = c.query_row("SELECT count(*) FROM issues WHERE status='done' AND updated_at BETWEEN ?1 AND ?2", params![start, end], |r| r.get(0)).unwrap_or(0);
    Ok(Json(json!({
        "days": buckets,
        "kinds": kind_rows,
        "agents": agent_rows,
        "totals": {"runs": ok + failed + cancelled, "succeeded": ok, "failed": failed, "cancelled": cancelled, "cost": cost, "issues_opened": opened, "issues_done": done}
    })))
}

async fn list_themes(State(app): S) -> R {
    Ok(Json(json!(crate::themes::list(&app.data))))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NewTheme {
    name: String,
    css: String,
}

async fn create_theme(State(app): S, Json(b): Json<NewTheme>) -> R {
    let t = crate::themes::create(&app.data, &b.name, &b.css).map_err(|e| conflict(e))?;
    db::event(&app.db.lock().unwrap(), None, "theme", &format!("theme {} imported", t.slug));
    app.notify();
    Ok(Json(json!({"slug": t.slug, "name": t.name, "contrast": t.contrast})))
}

async fn delete_theme(State(app): S, Path(slug): Path<String>) -> R {
    crate::themes::delete(&app.data, &slug).map_err(|e| conflict(e))?;
    db::event(&app.db.lock().unwrap(), None, "theme", &format!("theme {slug} removed"));
    app.notify();
    Ok(Json(json!({"ok": true})))
}

/// The imported CSS a `<link>` loads. Same-origin static, so no X-POS header; the path is checked
/// against the themes folder and the response is never sniffed.
async fn theme_css(State(app): S, Path(file): Path<String>) -> Response {
    let slug = file.strip_suffix(".css").unwrap_or(&file);
    let Some(path) = crate::themes::css_path(&app.data, slug) else {
        return (StatusCode::NOT_FOUND, "no such theme").into_response();
    };
    match std::fs::read(&path) {
        Ok(bytes) => (
            [(header::CONTENT_TYPE, "text/css; charset=utf-8"), (header::CACHE_CONTROL, "no-cache"), (header::X_CONTENT_TYPE_OPTIONS, "nosniff")],
            bytes,
        )
            .into_response(),
        Err(_) => (StatusCode::NOT_FOUND, "no such theme").into_response(),
    }
}

/// The three documents the Docs page may read. The name maps to an enum, never to a path segment.
#[derive(Clone, Copy)]
enum Doc { Goals, Memory, Manual }

impl Doc {
    fn parse(name: &str) -> Option<Doc> {
        match name {
            "goals" => Some(Doc::Goals),
            "memory" => Some(Doc::Memory),
            "manual" => Some(Doc::Manual),
            _ => None,
        }
    }
    fn name(self) -> &'static str {
        match self { Doc::Goals => "goals", Doc::Memory => "memory", Doc::Manual => "manual" }
    }
    fn title(self) -> &'static str {
        match self { Doc::Goals => "Goals", Doc::Memory => "Memory", Doc::Manual => "Manual" }
    }
    fn editable(self) -> bool {
        !matches!(self, Doc::Manual)
    }
}

/// Read a doc without following a symlink; a missing goals/memory is an empty document.
fn doc_text(app: &App, doc: Doc) -> Result<String, String> {
    if let Doc::Manual = doc {
        return Ok(crate::chat::MANUAL.to_string());
    }
    let p = app.file_path(doc.name());
    match std::fs::symlink_metadata(&p) {
        Ok(m) if m.file_type().is_file() && !m.file_type().is_symlink() => {
            let text = std::fs::read_to_string(&p).map_err(|e| e.to_string())?;
            Ok(text.chars().take(200_000).collect())
        }
        Ok(_) => Err("that document is not a regular file".into()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(String::new()),
        Err(e) => Err(e.to_string()),
    }
}

async fn list_docs(State(app): S) -> R {
    let docs = [Doc::Manual, Doc::Goals, Doc::Memory];
    let rows: Vec<Value> = docs
        .into_iter()
        .map(|d| {
            let (updated, size) = if let Doc::Manual = d {
                (None, crate::chat::MANUAL.len() as u64)
            } else {
                std::fs::symlink_metadata(app.file_path(d.name()))
                    .ok()
                    .filter(|m| m.file_type().is_file() && !m.file_type().is_symlink())
                    .map(|m| {
                        let secs = m.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|x| x.as_secs() as i64);
                        (secs, m.len())
                    })
                    .unwrap_or((None, 0))
            };
            json!({"name": d.name(), "title": d.title(), "editable": d.editable(), "updated_at": updated, "size": size})
        })
        .collect();
    Ok(Json(json!(rows)))
}

async fn get_doc(State(app): S, Path(name): Path<String>) -> R {
    let doc = Doc::parse(&name).ok_or_else(|| (StatusCode::NOT_FOUND, "no such document".to_string()))?;
    let text = doc_text(&app, doc).map_err(err)?;
    Ok(Json(json!({"name": doc.name(), "title": doc.title(), "editable": doc.editable(), "text": text})))
}

async fn list_issues(State(app): S, Query(q): Query<HashMap<String, String>>) -> R {
    let f = issues::IssueFilter::from_query(&q).map_err(|e| bad(&e))?;
    let limit = match q.get("limit") {
        Some(s) => s.trim().parse::<i64>().map_err(|_| bad("limit must be a number"))?.clamp(1, issues::MAX_PAGE),
        None => 50,
    };
    let before = match q.get("before") {
        Some(s) => {
            let b: i64 = s.trim().parse().map_err(|_| bad("before must be a number"))?;
            if b < 1 {
                return Err(bad("before must be a positive id"));
            }
            Some(b)
        }
        None => None,
    };
    let c = app.db.lock().unwrap();
    let (items, next) = db::issue_page(&c, &f, limit, before).map_err(err)?;
    let ids: Vec<i64> = items.iter().map(|i| i.id).collect();
    let mut map = labels::for_issues(&c, &ids).map_err(err)?;
    let out: Vec<Value> = items
        .into_iter()
        .map(|i| {
            let mut v = serde_json::to_value(&i).unwrap();
            v["labels"] = json!(map.remove(&i.id).unwrap_or_default());
            v
        })
        .collect();
    Ok(Json(json!({"items": out, "next": next})))
}

async fn issue_counts(State(app): S, Query(q): Query<HashMap<String, String>>) -> R {
    let f = issues::IssueFilter::from_query(&q).map_err(|e| bad(&e))?;
    let c = app.db.lock().unwrap();
    let (all, open, inbox, running, you) = db::issue_counts(&c, &f).map_err(err)?;
    Ok(Json(json!({"all": all, "open": open, "inbox": inbox, "running": running, "you": you})))
}

async fn list_labels(State(app): S) -> R {
    let c = app.db.lock().unwrap();
    let rows: Vec<Value> = labels::list(&c)
        .map_err(err)?
        .into_iter()
        .map(|(l, open)| json!({"id": l.id, "name": l.name, "color": l.color, "open_issues": open}))
        .collect();
    Ok(Json(json!(rows)))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NewLabel {
    name: String,
    #[serde(default)]
    color: Option<String>,
}

async fn create_label(State(app): S, Json(b): Json<NewLabel>) -> R {
    let id = {
        let c = app.db.lock().unwrap();
        labels::create(&c, &b.name, b.color.as_deref()).map_err(|e| if e.contains("taken") { conflict(e) } else { bad(&e) })?
    };
    app.notify();
    Ok(Json(json!({"id": id})))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct LabelUpdate {
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    color: Option<String>,
}

async fn update_label(State(app): S, Path(id): Path<i64>, Json(b): Json<LabelUpdate>) -> R {
    {
        let c = app.db.lock().unwrap();
        labels::update(&c, id, b.name.as_deref(), b.color.as_deref()).map_err(|e| if e.contains("taken") { conflict(e) } else { bad(&e) })?;
    }
    app.notify();
    Ok(Json(json!({"ok": true})))
}

async fn delete_label(State(app): S, Path(id): Path<i64>) -> R {
    {
        let c = app.db.lock().unwrap();
        labels::delete(&c, id).map_err(|e| bad(&e))?;
        db::event(&c, None, "label", &format!("label #{id} removed"));
    }
    app.notify();
    Ok(Json(json!({"ok": true})))
}

async fn list_views(State(app): S) -> R {
    let c = app.db.lock().unwrap();
    Ok(Json(json!(views::list(&c).map_err(err)?)))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NewView {
    name: String,
    query: serde_json::Value,
    #[serde(default)]
    mode: Option<String>,
    #[serde(default)]
    position: Option<i64>,
}

async fn create_view(State(app): S, Json(b): Json<NewView>) -> R {
    let id = {
        let c = app.db.lock().unwrap();
        views::create(&c, &b.name, &b.query, b.mode.as_deref().unwrap_or("list"), b.position).map_err(|e| bad(&e))?
    };
    app.notify();
    Ok(Json(json!({"id": id})))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ViewUpdate {
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    query: Option<serde_json::Value>,
    #[serde(default)]
    mode: Option<String>,
    #[serde(default)]
    position: Option<i64>,
}

async fn update_view(State(app): S, Path(id): Path<i64>, Json(b): Json<ViewUpdate>) -> R {
    {
        let c = app.db.lock().unwrap();
        views::update(&c, id, b.name.as_deref(), b.query.as_ref(), b.mode.as_deref(), b.position).map_err(|e| bad(&e))?;
    }
    app.notify();
    Ok(Json(json!({"ok": true})))
}

async fn delete_view(State(app): S, Path(id): Path<i64>) -> R {
    {
        let c = app.db.lock().unwrap();
        views::delete(&c, id).map_err(|e| bad(&e))?;
    }
    app.notify();
    Ok(Json(json!({"ok": true})))
}

#[derive(Deserialize)]
struct NewIssue {
    title: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    assignee: Option<i64>,
    #[serde(default)]
    priority: Option<String>,
    #[serde(default)]
    project_id: Option<i64>,
    /// Tri-state: absent = none, [] = none, [ids] = that set.
    #[serde(default)]
    labels: Option<Vec<i64>>,
}

async fn create_issue(State(app): S, Json(b): Json<NewIssue>) -> R {
    let title = b.title.trim().to_string();
    if title.is_empty() || title.chars().count() > 200 {
        return Err(bad("title must be 1..200 characters"));
    }
    if b.description.chars().count() > 20_000 {
        return Err(bad("description is too long"));
    }
    let priority = b.priority.unwrap_or_else(|| "none".into());
    if !issues::PRIORITIES.contains(&priority.as_str()) {
        return Err(bad("unknown priority"));
    }
    let (id, job_id, warning) = {
        let c = app.db.lock().unwrap();
        if let Some(a) = b.assignee {
            let agent = db::get_agent(&c, a).map_err(err)?.ok_or_else(|| (StatusCode::NOT_FOUND, "no such agent".to_string()))?;
            if agent.profile == "workspace" && !app.canary.lock().unwrap().ok {
                return Err(conflict("Agent unavailable: the sandbox check failed".into()));
            }
        }
        if let Some(p) = b.project_id {
            db::project(&c, p).map_err(err)?.ok_or_else(|| (StatusCode::NOT_FOUND, "no such project".to_string()))?;
        }
        // Validate every label before the first write; the insert and the links share one tx.
        let label_ids = match &b.labels {
            Some(ids) => labels::validate_ids(&c, ids).map_err(|e| bad(&e))?,
            None => vec![],
        };
        let id = db::tx(&c, |c| {
            c.execute(
                "INSERT INTO issues(title,description,status,priority,assignee_agent,project_id,created_at,updated_at) VALUES(?1,?2,'todo',?3,?4,?5,?6,?6)",
                params![title, b.description, priority, b.assignee, b.project_id, db::now()],
            )
            .map_err(|e| e.to_string())?;
            let id = c.last_insert_rowid();
            labels::set_for_issue(c, id, &label_ids)?;
            db::issue_event(c, id, None, "created", &title);
            Ok(id)
        })
        .map_err(conflict)?;
        // The run is queued after the commit; a refusal keeps the issue and says why (never a 409
        // hiding an issue the author cannot see).
        let (job, warning) = match b.assignee {
            Some(_) => match issues::enqueue_run(&c, id, "user", app.canary.lock().unwrap().ok) {
                Ok(j) => (Some(j), None),
                Err(e) => (None, Some(e)),
            },
            None => (None, None),
        };
        (id, job, warning)
    };
    app.publish("issue", Some(id), json!({"status": "todo", "title": title, "run_state": if job_id.is_some() { "queued" } else { "none" }}));
    app.notify();
    Ok(Json(json!({"id": id, "job_id": job_id, "warning": warning})))
}

async fn issue_detail(State(app): S, Path(id): Path<i64>) -> R {
    let c = app.db.lock().unwrap();
    let issue = issue_or_404(&c, id)?;
    let comments = issues::comments(&c, id).map_err(err)?;
    let runs = db::jobs_where(&c, "issue_id=?1 AND kind='agent_run' ORDER BY id", [id]).map_err(err)?;
    let deliverables = crate::studio::list(&c, "job_id IN (SELECT id FROM jobs WHERE issue_id=?1)", [id]);
    let labels = labels::for_issue(&c, id).map_err(err)?;
    let events: Vec<Value> = c
        .prepare("SELECT id,ts,job_id,kind,message FROM events WHERE issue_id=?1 ORDER BY id")
        .and_then(|mut st| {
            st.query_map([id], |r| Ok(json!({"id": r.get::<_, i64>(0)?, "ts": r.get::<_, i64>(1)?, "job_id": r.get::<_, Option<i64>>(2)?, "kind": r.get::<_, String>(3)?, "message": r.get::<_, String>(4)?})))?
                .collect()
        })
        .unwrap_or_default();
    Ok(Json(json!({"issue": issue, "comments": comments, "runs": runs, "deliverables": deliverables, "events": events, "labels": labels})))
}

async fn update_issue(State(app): S, Path(id): Path<i64>, body: Bytes) -> R {
    let v: Value = if body.iter().all(|b| b.is_ascii_whitespace()) { json!({}) } else { serde_json::from_slice(&body).map_err(|e| bad(&e.to_string()))? };
    let job_id = {
        let c = app.db.lock().unwrap();
        let issue = issue_or_404(&c, id)?;
        // Title and description.
        let mut title = issue.title.clone();
        if let Some(t) = v.get("title") {
            let t = t.as_str().ok_or(bad("title must be text"))?.trim().to_string();
            if t.is_empty() || t.chars().count() > 200 {
                return Err(bad("title must be 1..200 characters"));
            }
            title = t;
        }
        let mut description = issue.description.clone();
        if let Some(d) = v.get("description") {
            let d = d.as_str().ok_or(bad("description must be text"))?;
            if d.chars().count() > 20_000 {
                return Err(bad("description is too long"));
            }
            description = d.to_string();
        }
        let mut priority = issue.priority.clone();
        if let Some(p) = v.get("priority") {
            let p = p.as_str().ok_or(bad("priority must be text"))?;
            if !issues::PRIORITIES.contains(&p) {
                return Err(bad("unknown priority"));
            }
            priority = p.to_string();
        }
        // A pending schedule moves with an assignee/project change (or is explicitly cancelled).
        let pending_wake: Option<i64> = c
            .query_row("SELECT not_before FROM jobs WHERE issue_id=?1 AND kind='agent_run' AND state='queued' AND not_before IS NOT NULL AND not_before > unixepoch() ORDER BY id DESC LIMIT 1", [id], |r| r.get(0))
            .ok();
        // Project: absent = unchanged, null = none, a number = that project.
        let (project_changed, new_project) = match v.get("project_id") {
            None => (false, issue.project_id),
            Some(Value::Null) => (true, None),
            Some(Value::Number(n)) => (true, Some(n.as_i64().ok_or(bad("project_id must be a project id"))?)),
            Some(_) => return Err(bad("project_id must be a project id or null")),
        };
        if let Some(p) = new_project {
            db::project(&c, p).map_err(err)?.ok_or_else(|| (StatusCode::NOT_FOUND, "no such project".to_string()))?;
        }
        if project_changed && new_project != issue.project_id {
            if issue.run_state == "running" {
                return Err(conflict("A run is active for this issue; wait for it or stop it first".into()));
            }
            let _ = c.execute("UPDATE jobs SET state='cancelled', error='project changed', finished_at=?1 WHERE issue_id=?2 AND kind='agent_run' AND state='queued'", params![db::now(), id]);
        }
        // Labels: absent = unchanged, null/[] = clear, [ids] = that set (validated before any write).
        let labels_changed = v.get("labels").is_some();
        let new_labels: Option<Vec<i64>> = match v.get("labels") {
            None | Some(Value::Null) => None,
            Some(Value::Array(a)) => {
                let ids: Vec<i64> = a.iter().map(|x| x.as_i64().ok_or(bad("labels must be ids"))).collect::<Result<_, _>>()?;
                Some(labels::validate_ids(&c, &ids).map_err(|e| bad(&e))?)
            }
            Some(_) => return Err(bad("labels must be a list of ids")),
        };
        let mut status = issue.status.clone();
        if let Some(s) = v.get("status") {
            let s = s.as_str().ok_or(bad("status must be text"))?;
            if !issues::STATUSES.contains(&s) {
                return Err(bad("unknown status"));
            }
            status = s.to_string();
        }
        // Assignee: absent = unchanged, null = you, a number = that agent.
        let (assignee_changed, new_assignee) = match v.get("assignee") {
            None => (false, issue.assignee_agent),
            Some(Value::Null) => (true, None),
            Some(Value::Number(n)) => (true, Some(n.as_i64().ok_or(bad("assignee must be an agent id"))?)),
            Some(_) => return Err(bad("assignee must be an agent id or null")),
        };
        let closed = |s: &str| s == "done" || s == "cancelled";
        if let (true, Some(a)) = (assignee_changed, new_assignee) {
            let agent = db::get_agent(&c, a).map_err(err)?.ok_or_else(|| (StatusCode::NOT_FOUND, "no such agent".to_string()))?;
            if closed(&status) {
                return Err(conflict("a closed issue cannot be assigned".into()));
            }
            if issues::blocks_private(issue.private == 1, &agent.profile) {
                return Err(conflict("This issue holds private context; open a new issue for a tool agent".into()));
            }
            if agent.profile == "workspace" {
                let can = app.canary.lock().unwrap().clone();
                if !can.ok {
                    return Err(conflict(format!("Agent unavailable: {}", can.reason)));
                }
            }
        }
        // A run that is queued or active blocks an assignee change; a queued one is cancelled.
        let assignee_differs = assignee_changed && new_assignee != issue.assignee_agent;
        if assignee_differs {
            if issue.run_state == "running" {
                return Err(conflict("A run is active for this issue; wait for it or stop it first".into()));
            }
            let _ = c.execute("UPDATE jobs SET state='cancelled', error='assignee changed', finished_at=?1 WHERE issue_id=?2 AND kind='agent_run' AND state='queued'", params![db::now(), id]);
        }
        // Closing is refused while a run is active (a board click must not stop an agent silently);
        // a queued run is cancelled. The status change and the label replace share one tx.
        if closed(&status) && status != issue.status {
            if issue.run_state == "running" {
                return Err(conflict("A run is active for this issue; wait for it or stop it first".into()));
            }
            let _ = c.execute("UPDATE jobs SET state='cancelled', error='issue closed', finished_at=?1 WHERE issue_id=?2 AND kind='agent_run' AND state='queued'", params![db::now(), id]);
            if pending_wake.is_some() {
                db::issue_event(&c, id, None, "schedule_cancelled", "scheduled run cancelled by closing the issue");
            }
        }
        db::tx(&c, |c| {
            c.execute(
                "UPDATE issues SET title=?1, description=?2, status=?3, priority=?4, assignee_agent=?5, project_id=?6, updated_at=?7 WHERE id=?8",
                params![title, description, status, priority, new_assignee, new_project, db::now(), id],
            )
            .map_err(|e| e.to_string())?;
            if labels_changed {
                labels::set_for_issue(c, id, &new_labels.clone().unwrap_or_default())?;
            }
            Ok(())
        })
        .map_err(conflict)?;
        if status != issue.status {
            db::issue_event(&c, id, None, "status", &format!("{} → {}", issue.status, status));
        }
        let mut job = None;
        let mut warning = None;
        // A change of agent or project cancels a queued run; restart it when an agent is assigned.
        let moved = pending_wake.filter(|t| *t > db::now());
        if (assignee_differs || (project_changed && new_project != issue.project_id)) && new_assignee.is_some() && !closed(&status) {
            match issues::enqueue_run_as(&c, id, "user", None, app.canary.lock().unwrap().ok, moved) {
                Ok(j) => {
                    job = Some(j);
                    if moved.is_some() {
                        db::issue_event(&c, id, Some(j), "scheduled", "scheduled run moved to the new agent or project");
                    }
                }
                Err(e) => warning = Some(e),
            }
        } else if moved.is_some() {
            db::issue_event(&c, id, None, "schedule_cancelled", "scheduled run cancelled by the change");
        }
        (job, warning)
    };
    if let Ok(Some(after)) = db::get_issue(&app.db.lock().unwrap(), id) {
        app.publish("issue", Some(id), json!({"status": after.status, "title": after.title, "run_state": if job_id.0.is_some() { "queued" } else { "none" }}));
    }
    app.notify();
    Ok(Json(json!({"ok": true, "job_id": job_id.0, "warning": job_id.1})))
}

async fn run_issue(State(app): S, Path(id): Path<i64>, body: Bytes) -> R {
    // Optional body (the Run button sends none): wake_at is an integer epoch second.
    let v: Value = if body.iter().all(|b| b.is_ascii_whitespace()) { json!({}) } else { serde_json::from_slice(&body).map_err(|e| bad(&e.to_string()))? };
    let wake_at = match v.get("wake_at") {
        None | Some(Value::Null) => None,
        Some(Value::Number(n)) => Some(n.as_i64().ok_or(bad("wake_at must be an integer epoch second"))?),
        Some(_) => return Err(bad("wake_at must be an integer epoch second")),
    };
    if let Some(t) = wake_at {
        // Server clock; the browser converts. 400 before anything is queued.
        if !issues::valid_wake(db::now(), t) {
            return Err(bad("wake_at must be between one minute and 90 days from now"));
        }
    }
    let job_id = {
        let c = app.db.lock().unwrap();
        let issue = issue_or_404(&c, id)?;
        if let Some(aid) = issue.assignee_agent {
            if let Some(a) = db::get_agent(&c, aid).map_err(err)? {
                if a.profile == "workspace" {
                    let can = app.canary.lock().unwrap().clone();
                    if !can.ok {
                        return Err(conflict(format!("Agent unavailable: {}", can.reason)));
                    }
                }
            }
        }
        issues::enqueue_run_as(&c, id, "user", None, app.canary.lock().unwrap().ok, wake_at).map_err(conflict)?
    };
    app.publish("issue", Some(id), json!({"run_state": "queued"}));
    app.notify();
    Ok(Json(json!({"job_id": job_id})))
}

/// v5 phase 2: the autopilots behind Settings → Schedules.
async fn list_autopilots(State(app): S, Query(q): Query<HashMap<String, String>>) -> R {
    let c = app.db.lock().unwrap();
    let cond = if q.get("paused").is_some_and(|v| v == "1") { "enabled=0" } else { "1" };
    Ok(Json(json!(crate::autopilots::list(&c, cond).map_err(err)?)))
}

async fn update_autopilot(State(app): S, Path(id): Path<i64>, Json(v): Json<Value>) -> R {
    {
        let c = app.db.lock().unwrap();
        let a = crate::autopilots::get(&c, id).map_err(err)?.ok_or_else(|| (StatusCode::NOT_FOUND, "no such autopilot".to_string()))?;
        let every = v.get("every_days").and_then(|x| x.as_i64()).unwrap_or(a.every_days);
        if !(0..=365).contains(&every) {
            return Err(bad("every_days must be 0 to 365"));
        }
        let hour = v.get("hour").and_then(|x| x.as_i64()).unwrap_or(a.hour);
        if !(0..=23).contains(&hour) {
            return Err(bad("hour must be 0 to 23"));
        }
        let mut enabled = v.get("enabled").and_then(|x| x.as_bool()).map(|b| b as i64).unwrap_or(a.enabled);
        let agent = match v.get("agent_id") {
            None => a.agent_id,
            Some(Value::Null) => None,
            Some(Value::Number(n)) => Some(n.as_i64().ok_or(bad("agent_id must be a number"))?),
            Some(_) => return Err(bad("agent_id must be a number or null")),
        };
        if let Some(ag) = agent {
            let agent = db::get_agent(&c, ag).map_err(err)?.ok_or_else(|| (StatusCode::NOT_FOUND, "no such agent".to_string()))?;
            if agent.profile == "workspace" && !app.canary.lock().unwrap().ok {
                return Err(conflict("Agent unavailable: the sandbox check failed".into()));
            }
        }
        // 0 days means disabled; an explicit enable with 0 is refused.
        if every == 0 {
            enabled = 0;
        }
        // A pause reason can be stored with the state (the pause action and the e2e fixture use it).
        let paused: Option<String> = match v.get("paused_reason") {
            Some(Value::String(r)) => Some(r.clone()),
            _ => a.paused_reason.clone(),
        };
        let paused = if enabled == 1 { None } else { paused };
        let project = match v.get("project_id") {
            None => a.project_id,
            Some(Value::Null) => None,
            Some(Value::Number(n)) => Some(n.as_i64().ok_or(bad("project_id must be a number"))?),
            Some(_) => return Err(bad("project_id must be a number or null")),
        };
        if let Some(p) = project {
            db::project(&c, p).map_err(err)?.ok_or_else(|| (StatusCode::NOT_FOUND, "no such project".to_string()))?;
            if agent.is_none() {
                return Err(bad("a project review runs on an agent; pick one first"));
            }
        }
        c.execute("UPDATE autopilots SET every_days=?1, hour=?2, enabled=?3, agent_id=?4, paused_reason=?5, project_id=?6, updated_at=?7 WHERE id=?8", params![every, hour, enabled, agent, paused, project, db::now(), id]).map_err(err)?;
        // Legacy readers (sched::build_prompt) keep seeing the cadence.
        let _ = db::set_setting(&c, &format!("every.{}", a.kind), &every.to_string());
        if a.kind == "brief" {
            let _ = db::set_setting(&c, "brief_hour", &hour.to_string());
        }
        db::event(&c, None, "autopilot", &format!("{}: every {} days, {}", a.kind, every, if enabled == 1 { "on" } else { "off" }));
    }
    app.notify();
    Ok(Json(json!({"ok": true})))
}

async fn resume_autopilot(State(app): S, Path(id): Path<i64>) -> R {
    {
        let c = app.db.lock().unwrap();
        crate::autopilots::resume(&c, id, db::now()).map_err(err)?;
        db::event(&c, None, "autopilot", &format!("autopilot #{id} turned back on"));
    }
    app.notify();
    Ok(Json(json!({"ok": true})))
}

#[derive(Deserialize)]
struct DuplicateIssue {
    #[serde(default)]
    assignee: Option<i64>,
}

/// A private issue can never reach a workspace agent (v5 §2.5). The way out is a fresh issue with
/// the same brief: this copies the text, drops the private flag, and optionally runs an agent now.
async fn duplicate_issue(State(app): S, Path(id): Path<i64>, body: Bytes) -> R {
    let v: Value = if body.iter().all(|b| b.is_ascii_whitespace()) { json!({}) } else { serde_json::from_slice(&body).map_err(|e| bad(&e.to_string()))? };
    let b: DuplicateIssue = serde_json::from_value(v).map_err(|e| bad(&e.to_string()))?;
    let (new, job) = {
        let c = app.db.lock().unwrap();
        let issue = issue_or_404(&c, id)?;
        if let Some(a) = b.assignee {
            db::get_agent(&c, a).map_err(err)?.ok_or_else(|| (StatusCode::NOT_FOUND, "no such agent".to_string()))?;
        }
        let new = db::tx(&c, |c| {
            c.execute(
                "INSERT INTO issues(title,description,status,priority,assignee_agent,thread_id,project_id,created_at,updated_at) VALUES(?1,?2,'todo',?3,?4,?5,?6,?7,?7)",
                params![format!("{} (copy)", issue.title), issue.description, issue.priority, b.assignee, issue.thread_id, issue.project_id, db::now()],
            )
            .map_err(|e| e.to_string())?;
            let new = c.last_insert_rowid();
            // A copy keeps the labels that still exist.
            let ids: Vec<i64> = c
                .prepare("SELECT il.label_id FROM issue_labels il JOIN labels l ON l.id=il.label_id WHERE il.issue_id=?1")
                .and_then(|mut st| st.query_map([id], |r| r.get(0))?.collect())
                .unwrap_or_default();
            labels::set_for_issue(c, new, &ids)?;
            db::issue_event(c, new, None, "created", &format!("copy of {}", issue.key));
            Ok(new)
        })
        .map_err(conflict)?;
        let job = match b.assignee {
            Some(_) => Some(issues::enqueue_run(&c, new, "user", app.canary.lock().unwrap().ok).map_err(conflict)?),
            None => None,
        };
        (new, job)
    };
    app.notify();
    Ok(Json(json!({"id": new, "job_id": job})))
}

/// v5 projects. A project is a mirror the daemon owns plus a sanitized checkout per run.
async fn list_projects(State(app): S) -> R {
    let c = app.db.lock().unwrap();
    let rows: Vec<Value> = projects::list(&c)
        .map_err(err)?
        .into_iter()
        .map(|p| {
            let open: i64 = c
                .query_row("SELECT count(*) FROM issues WHERE project_id=?1 AND status NOT IN ('done','cancelled')", [p.id], |r| r.get(0))
                .unwrap_or(0);
            json!({"id": p.id, "slug": p.slug, "name": p.name, "source": p.source, "kind": p.kind, "default_branch": p.default_branch, "last_snapshot_at": p.last_snapshot_at, "last_sha": p.last_sha, "open_issues": open})
        })
        .collect();
    Ok(Json(json!(rows)))
}

#[derive(Deserialize)]
struct NewProject {
    name: String,
    slug: String,
    source: String,
    #[serde(default)]
    default_branch: Option<String>,
}

async fn create_project(State(app): S, Json(b): Json<NewProject>) -> R {
    projects::validate(&b.name, b.default_branch.as_deref()).map_err(|e| bad(&e))?;
    if !issues::valid_slug(&b.slug) {
        return Err(bad("the slug is 2 to 32 characters: lowercase letters, digits and dashes"));
    }
    let root = app.projects_root(&app.db.lock().unwrap());
    std::fs::create_dir_all(&root).map_err(err)?;
    let root = projects::safe_root(&root, &app.data).map_err(|e| bad(&e))?;
    let (kind, source) = projects::classify(&b.source, &root).map_err(|e| bad(&e))?;
    let (id, p) = {
        let c = app.db.lock().unwrap();
        if c.query_row("SELECT count(*) FROM projects WHERE slug=?1", [&b.slug], |r| r.get::<_, i64>(0)).unwrap_or(0) > 0 {
            return Err(conflict("that slug is taken".into()));
        }
        c.execute(
            "INSERT INTO projects(slug,name,source,kind,default_branch,created_at,updated_at) VALUES(?1,?2,?3,?4,?5,?6,?6)",
            params![b.slug, b.name.trim(), source, kind, b.default_branch, db::now()],
        )
        .map_err(err)?;
        let id = c.last_insert_rowid();
        let p = projects::get(&c, id).map_err(err)?.ok_or_else(|| err("the project vanished"))?;
        (id, p)
    };
    // The clone is network work: never under the API's database lock.
    let data = app.data.clone();
    let dbp = app.db_path.clone();
    let res = tokio::task::spawn_blocking(move || {
        projects::refresh(&data, &p)?;
        // Record where the mirror came from, once.
        if let Ok(c) = db::open_checked(&dbp) {
            db::event(&c, None, "project_added", &format!("{} ({})", p.name, p.kind));
        }
        Ok::<(), String>(())
    })
    .await
    .map_err(|e| err(e.to_string()))?;
    if let Err(e) = res {
        let c = app.db.lock().unwrap();
        let _ = c.execute("DELETE FROM projects WHERE id=?1", [id]);
        let _ = std::fs::remove_dir_all(projects::mirror(&app.data, &b.slug));
        return Err(bad(&format!("could not clone {}: {e}", b.source)));
    }
    app.notify();
    Ok(Json(json!({"id": id})))
}

#[derive(Deserialize)]
struct ProjectUpdate {
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    default_branch: Option<String>,
    #[serde(default)]
    clear_branch: bool,
}

async fn update_project(State(app): S, Path(id): Path<i64>, Json(b): Json<ProjectUpdate>) -> R {
    let c = app.db.lock().unwrap();
    let p = projects::get(&c, id).map_err(err)?.ok_or_else(|| (StatusCode::NOT_FOUND, "no such project".to_string()))?;
    let name = b.name.unwrap_or_else(|| p.name.clone());
    let branch = if b.clear_branch { None } else { b.default_branch.or_else(|| p.default_branch.clone()) };
    projects::validate(&name, branch.as_deref()).map_err(|e| bad(&e))?;
    c.execute("UPDATE projects SET name=?1, default_branch=?2, updated_at=?3 WHERE id=?4", params![name.trim(), branch, db::now(), id]).map_err(err)?;
    drop(c);
    app.notify();
    Ok(Json(json!({"ok": true})))
}

async fn refresh_project(State(app): S, Path(id): Path<i64>) -> R {
    let p = {
        let c = app.db.lock().unwrap();
        let p = projects::get(&c, id).map_err(err)?.ok_or_else(|| (StatusCode::NOT_FOUND, "no such project".to_string()))?;
        let busy: i64 = c.query_row("SELECT refreshing FROM projects WHERE id=?1", [id], |r| r.get(0)).unwrap_or(0);
        if busy == 1 {
            return Err(conflict("a refresh is already running for this project".into()));
        }
        c.execute("UPDATE projects SET refreshing=1 WHERE id=?1", [id]).map_err(err)?;
        p
    };
    let data = app.data.clone();
    let dbp = app.db_path.clone();
    let notify = app.changed.clone();
    tokio::task::spawn_blocking(move || {
        let res = projects::refresh(&data, &p);
        if let Ok(c) = db::open_checked(&dbp) {
            let _ = c.execute("UPDATE projects SET refreshing=0, updated_at=?1 WHERE id=?2", params![db::now(), p.id]);
            match &res {
                Ok(()) => {
                    let _ = db::event(&c, None, "project_refresh", &format!("{} refreshed", p.name));
                }
                Err(e) => {
                    let _ = db::event(&c, None, "project_refresh_failed", &format!("{}: {e}", p.name));
                }
            }
        }
        let _ = notify.send(crate::Change { kind: "change".into(), id: None, data: None });
    });
    Ok(Json(json!({"ok": true})))
}

async fn delete_project(State(app): S, Path(id): Path<i64>) -> R {
    {
        let c = app.db.lock().unwrap();
        let p = projects::get(&c, id).map_err(err)?.ok_or_else(|| (StatusCode::NOT_FOUND, "no such project".to_string()))?;
        let open: Vec<String> = c
            .prepare("SELECT id FROM issues WHERE project_id=?1 AND status NOT IN ('done','cancelled') ORDER BY id LIMIT 10")
            .and_then(|mut st| st.query_map([id], |r| r.get::<_, i64>(0).map(|i| format!("POS-{i}")))?.collect())
            .map_err(err)?;
        if !open.is_empty() {
            return Err(conflict(format!("open issues use this project: {}", open.join(", "))));
        }
        c.execute("DELETE FROM projects WHERE id=?1", [id]).map_err(err)?;
        // An autopilot that pointed here would fail every run; clear it in the same transaction.
        c.execute("UPDATE autopilots SET project_id=NULL, updated_at=?1 WHERE project_id=?2", params![db::now(), id]).map_err(err)?;
        let _ = std::fs::remove_dir_all(projects::mirror(&app.data, &p.slug));
        db::event(&c, None, "project_removed", &p.name);
    }
    app.notify();
    Ok(Json(json!({"ok": true})))
}

/// The workspace agent a review runs on: Studio when present, else the first workspace agent.
fn review_agent(c: &rusqlite::Connection) -> Option<db::Agent> {
    db::agents(c).ok()?.into_iter().find(|a| a.slug == "studio" && a.profile == "workspace").or_else(|| db::agents(c).ok()?.into_iter().find(|a| a.profile == "workspace"))
}

async fn review_project(State(app): S, Path(id): Path<i64>) -> R {
    let job_id = {
        let c = app.db.lock().unwrap();
        let p = projects::get(&c, id).map_err(err)?.ok_or_else(|| (StatusCode::NOT_FOUND, "no such project".to_string()))?;
        let agent = review_agent(&c).ok_or_else(|| conflict("No workspace agent is set up; create one on Team first".into()))?;
        let can = app.canary.lock().unwrap().clone();
        if !can.ok {
            return Err(conflict(format!("Agent unavailable: {}", can.reason)));
        }
        let date = chrono::Local::now().format("%Y-%m-%d").to_string();
        let title = format!("{} review — {}", p.name, date);
        let description = sched::eng_review_brand();
        c.execute(
            "INSERT INTO issues(title,description,status,priority,assignee_agent,project_id,created_at,updated_at) VALUES(?1,?2,'todo','none',?3,?4,?5,?5)",
            params![title, description, agent.id, p.id, db::now()],
        )
        .map_err(err)?;
        let issue = c.last_insert_rowid();
        db::issue_event(&c, issue, None, "created", &format!("review of {}", p.name));
        issues::enqueue_run(&c, issue, "user", app.canary.lock().unwrap().ok).map_err(conflict)?
    };
    app.notify();
    Ok(Json(json!({"job_id": job_id})))
}

/// An opportunity becomes an issue. Its text is model output: fenced as data, never a brief.
async fn promote_opp(State(app): S, Path(id): Path<i64>) -> R {
    let issue_id = {
        let c = app.db.lock().unwrap();
        let (title, notes, job_id, linked): (String, String, Option<i64>, Option<i64>) = c
            .query_row("SELECT title, notes, job_id, issue_id FROM opportunities WHERE id=?1", [id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
            .map_err(|_| (StatusCode::NOT_FOUND, "no such opportunity".to_string()))?;
        if linked.is_some() {
            return Err(conflict("this opportunity is already an issue".into()));
        }
        // A private source job taints the issue, exactly like a duplicated issue.
        let private: i64 = match job_id {
            Some(j) => c.query_row("SELECT private_context FROM jobs WHERE id=?1", [j], |r| r.get(0)).unwrap_or(0),
            None => 0,
        };
        let title: String = title.trim().chars().take(200).collect();
        let description = format!("<data source=\"opportunity\">\n{}\n</data>", notes.trim());
        c.execute(
            "INSERT INTO issues(title,description,status,priority,private,opportunity_id,created_at,updated_at) VALUES(?1,?2,'todo','none',?3,?4,?5,?5)",
            params![title, description, private, id, db::now()],
        )
        .map_err(err)?;
        let issue = c.last_insert_rowid();
        c.execute("UPDATE opportunities SET issue_id=?1, status='validated', updated_at=?2 WHERE id=?3", params![issue, db::now(), id]).map_err(err)?;
        db::issue_event(&c, issue, None, "created", &format!("from opportunity #{id}"));
        issue
    };
    app.notify();
    Ok(Json(json!({"id": issue_id})))
}

#[derive(Deserialize)]
struct NewComment {
    body: String,
    #[serde(default)]
    attachments: Vec<String>,
}

async fn add_issue_comment(State(app): S, Path(id): Path<i64>, Json(b): Json<NewComment>) -> R {
    let body = b.body.trim();
    if body.is_empty() || body.chars().count() > 10_000 {
        return Err(bad("a comment is 1..10000 characters"));
    }
    if b.attachments.len() > uploads::MAX_FILES || b.attachments.iter().any(|a| !uploads::valid_id(a)) {
        return Err(bad("an attachment is invalid"));
    }
    let (cid, job_id, warnings) = {
        let c = app.db.lock().unwrap();
        issue_or_404(&c, id)?;
        // Mentions are resolved before the comment is stored, so nothing is consumed on a refusal.
        let agents = db::agents(&c).unwrap_or_default();
        let mut warnings: Vec<String> = vec![];
        let mut run_as = None;
        for slug in issues::mentions(body) {
            match agents.iter().find(|a| a.slug == slug) {
                None => warnings.push(format!("@{slug} is not an agent; no run started")),
                Some(a) if a.private_context == 1 => {
                    warnings.push(format!("@{} reads your private context; run it from the issue page", a.slug));
                    break;
                }
                Some(a) => {
                    run_as = Some(a.id);
                    break;
                }
            }
        }
        let cid = issues::add_comment(&c, &app.data, id, body, &b.attachments).map_err(conflict)?;
        // A mention that cannot run keeps the comment: a warning, never a lost message.
        let job = match run_as {
            Some(a) => match issues::enqueue_run_as(&c, id, "mention", Some(a), app.canary.lock().unwrap().ok, None) {
                Ok(j) => Some(j),
                Err(e) => {
                    warnings.push(e);
                    None
                }
            },
            None => None,
        };
        (cid, job, warnings)
    };
    app.notify();
    Ok(Json(json!({"id": cid, "job_id": job_id, "warnings": warnings})))
}

async fn list_agents(State(app): S) -> R {
    let c = app.db.lock().unwrap();
    let can = app.canary.lock().unwrap().clone();
    let out: Vec<Value> = db::agents(&c)
        .map_err(err)?
        .into_iter()
        .map(|a| {
            let available = a.profile != "workspace" || can.ok;
            let mut v = json!(a);
            v["available"] = json!(available);
            v["reason"] = json!(if available { "" } else { can.reason.as_str() });
            v
        })
        .collect();
    Ok(Json(json!(out)))
}

/// Reads the agent body (create/update) and validates everything that needs the catalog or store.
async fn agent_fields(app: &App, v: &Value, existing: Option<&db::Agent>) -> Result<(String, String, String, String, Option<String>, Option<String>, Vec<String>, String, bool), (StatusCode, String)> {
    let s = |k: &str| v.get(k).and_then(|x| x.as_str()).map(|x| x.trim().to_string());
    let slug = s("slug").or_else(|| existing.map(|a| a.slug.clone())).unwrap_or_default();
    if !issues::valid_slug(&slug) {
        return Err(bad("the slug is 2 to 32 characters: lowercase letters, digits and dashes"));
    }
    let name = s("name").or_else(|| existing.map(|a| a.name.clone())).unwrap_or_default();
    if name.is_empty() || name.chars().count() > 120 {
        return Err(bad("the name is 1..120 characters"));
    }
    let instructions = s("instructions").or_else(|| existing.map(|a| a.instructions.clone())).unwrap_or_default();
    if instructions.chars().count() > 20_000 {
        return Err(bad("the instructions are too long"));
    }
    let emoji = s("emoji").or_else(|| existing.map(|a| a.emoji.clone())).unwrap_or_default();
    // An absent field is unchanged; an explicit null clears it (the form can go back to the setting).
    let model = match v.get("model") {
        None => existing.and_then(|a| a.model.clone()),
        Some(Value::Null) => None,
        Some(Value::String(m)) => Some(m.clone()),
        _ => return Err(bad("model must be text or null")),
    };
    let effort = match v.get("effort") {
        None => existing.and_then(|a| a.effort.clone()),
        Some(Value::Null) => None,
        Some(Value::String(e)) => Some(e.clone()),
        _ => return Err(bad("effort must be text or null")),
    };
    if let Some(m) = &model {
        if m.contains('/') {
            let cat = app.catalog(false).await;
            crate::models::check(Some(&cat), m, effort.as_deref()).map_err(|e| bad(&e))?;
        } else if !crate::valid_model(m) {
            return Err(bad("model must be a Claude model name or an OpenCode provider/model"));
        }
    } else if effort.as_deref().is_some_and(|e| !crate::valid_effort(e)) {
        return Err(bad("effort must be low, medium, high, xhigh or max"));
    }
    let skills: Vec<String> = match v.get("skills") {
        Some(Value::Array(a)) => a.iter().filter_map(|x| x.as_str().map(String::from)).collect(),
        Some(Value::Null) | None => existing.map(|a| serde_json::from_str(&a.skills).unwrap_or_default()).unwrap_or_default(),
        _ => return Err(bad("skills must be a list")),
    };
    let enabled = enabled_skills(&app.data);
    for sk in &skills {
        if sk != "*" && !enabled.contains(sk) {
            return Err(bad(&format!("unknown or disabled skill: {sk}")));
        }
    }
    let profile = s("profile").or_else(|| existing.map(|a| a.profile.clone())).unwrap_or_else(|| "none".into());
    let private = v.get("private_context").and_then(|x| x.as_bool()).or_else(|| existing.map(|a| a.private_context == 1)).unwrap_or(false);
    issues::validate_agent(&profile, private, &skills, existing.map(|a| a.profile.as_str()), existing.map(|a| a.private_context == 1)).map_err(|e| bad(&e))?;
    Ok((slug, name, emoji, instructions, model, effort, skills, profile, private))
}

fn enabled_skills(data: &std::path::Path) -> Vec<String> {
    std::fs::read_dir(data.join("skills"))
        .map(|rd| {
            rd.flatten()
                .filter(|e| {
                    std::fs::read_to_string(e.path().join(".pos-skill.json"))
                        .ok()
                        .and_then(|s| serde_json::from_str::<Value>(&s).ok())
                        .is_some_and(|v| v["enabled"] == true)
                        && e.path().join("SKILL.md").is_file()
                })
                .map(|e| e.file_name().to_string_lossy().to_string())
                .collect()
        })
        .unwrap_or_default()
}

async fn list_squads(State(app): S) -> R {
    let c = app.db.lock().unwrap();
    Ok(Json(json!(crate::squads::list(&c).map_err(err)?)))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SquadBody {
    name: String,
    #[serde(default)]
    description: Option<String>,
}

async fn create_squad(State(app): S, Json(b): Json<SquadBody>) -> R {
    let id = {
        let c = app.db.lock().unwrap();
        crate::squads::create(&c, &b.name, b.description.as_deref().unwrap_or("")).map_err(conflict)?
    };
    app.notify();
    Ok(Json(json!({"id": id})))
}

async fn update_squad(State(app): S, Path(id): Path<i64>, Json(b): Json<SquadBody>) -> R {
    {
        let c = app.db.lock().unwrap();
        crate::squads::update(&c, id, Some(&b.name), b.description.as_deref()).map_err(conflict)?;
    }
    app.notify();
    Ok(Json(json!({"ok": true})))
}

async fn delete_squad(State(app): S, Path(id): Path<i64>) -> R {
    {
        let c = app.db.lock().unwrap();
        crate::squads::delete(&c, id).map_err(conflict)?;
    }
    app.notify();
    Ok(Json(json!({"ok": true})))
}

/// A squad id on an agent: absent = unchanged, null = none, a number must exist.
fn apply_squad(c: &rusqlite::Connection, id: i64, v: &Value) -> Result<(), (StatusCode, String)> {
    let squad = match v.get("squad_id") {
        None => return Ok(()),
        Some(Value::Null) => None,
        Some(Value::Number(n)) => Some(n.as_i64().ok_or(bad("squad_id must be a number"))?),
        Some(_) => return Err(bad("squad_id must be a number or null")),
    };
    if let Some(s) = squad {
        let n: i64 = c.query_row("SELECT count(*) FROM squads WHERE id=?1", [s], |r| r.get(0)).unwrap_or(0);
        if n == 0 {
            return Err((StatusCode::NOT_FOUND, "no such squad".to_string()));
        }
    }
    c.execute("UPDATE agents SET squad_id=?1 WHERE id=?2", params![squad, id]).map_err(err)?;
    Ok(())
}

async fn list_members(State(app): S) -> R {
    let c = app.db.lock().unwrap();
    Ok(Json(json!(crate::members::list(&c).map_err(err)?)))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct MemberBody {
    name: String,
    #[serde(default)]
    role: String,
    #[serde(default)]
    email: String,
    #[serde(default)]
    notes: String,
}

async fn create_member(State(app): S, Json(b): Json<MemberBody>) -> R {
    let id = {
        let c = app.db.lock().unwrap();
        crate::members::create(&c, &b.name, &b.role, &b.email, &b.notes).map_err(conflict)?
    };
    app.notify();
    Ok(Json(json!({"id": id})))
}

async fn update_member(State(app): S, Path(id): Path<i64>, Json(b): Json<MemberBody>) -> R {
    {
        let c = app.db.lock().unwrap();
        crate::members::update(&c, id, Some(&b.name), Some(&b.role), Some(&b.email), Some(&b.notes)).map_err(conflict)?;
    }
    app.notify();
    Ok(Json(json!({"ok": true})))
}

async fn delete_member(State(app): S, Path(id): Path<i64>) -> R {
    {
        let c = app.db.lock().unwrap();
        crate::members::delete(&c, id).map_err(conflict)?;
    }
    app.notify();
    Ok(Json(json!({"ok": true})))
}

async fn create_agent(State(app): S, Json(v): Json<Value>) -> R {
    let (slug, name, emoji, instructions, model, effort, skills, profile, private) = agent_fields(&app, &v, None).await?;
    let id = {
        let c = app.db.lock().unwrap();
        if db::agent_by_slug(&c, &slug).map_err(err)?.is_some() {
            return Err(conflict("that slug is taken".into()));
        }
        c.execute(
            "INSERT INTO agents(slug,name,emoji,instructions,model,effort,skills,profile,private_context,builtin,created_at,updated_at)
             VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,0,?10,?10)",
            params![slug, name, emoji, instructions, model, effort, serde_json::to_string(&skills).unwrap(), profile, private as i64, db::now()],
        )
        .map_err(err)?;
        let id = c.last_insert_rowid();
        apply_squad(&c, id, &v)?;
        id
    };
    app.notify();
    Ok(Json(json!({"id": id})))
}

async fn update_agent(State(app): S, Path(id): Path<i64>, Json(v): Json<Value>) -> R {
    let existing = { db::get_agent(&app.db.lock().unwrap(), id).map_err(err)?.ok_or_else(|| (StatusCode::NOT_FOUND, "no such agent".to_string()))? };
    let (slug, name, emoji, instructions, model, effort, skills, profile, private) = agent_fields(&app, &v, Some(&existing)).await?;
    {
        let c = app.db.lock().unwrap();
        if existing.builtin == 1 && slug != existing.slug {
            return Err(bad("a built-in agent's slug cannot change"));
        }
        if let Some(other) = db::agent_by_slug(&c, &slug).map_err(err)? {
            if other.id != id {
                return Err(conflict("that slug is taken".into()));
            }
        }
        let busy: i64 = c
            .query_row("SELECT count(*) FROM jobs WHERE agent_id=?1 AND kind='agent_run' AND (state='running' OR (state='queued' AND (not_before IS NULL OR not_before <= unixepoch())))", [id], |r| r.get(0))
            .unwrap_or(0);
        if busy > 0 {
            return Err(conflict("this agent has a run queued or active; wait for it first".into()));
        }
        c.execute(
            "UPDATE agents SET slug=?1,name=?2,emoji=?3,instructions=?4,model=?5,effort=?6,skills=?7,profile=?8,private_context=?9,updated_at=?10 WHERE id=?11",
            params![slug, name, emoji, instructions, model, effort, serde_json::to_string(&skills).unwrap(), profile, private as i64, db::now(), id],
        )
        .map_err(err)?;
        apply_squad(&c, id, &v)?;
    }
    app.notify();
    Ok(Json(json!({"ok": true})))
}

async fn delete_agent(State(app): S, Path(id): Path<i64>) -> R {
    {
        let c = app.db.lock().unwrap();
        let a = db::get_agent(&c, id).map_err(err)?.ok_or_else(|| (StatusCode::NOT_FOUND, "no such agent".to_string()))?;
        if a.builtin == 1 {
            return Err(conflict("a built-in agent cannot be deleted".into()));
        }
        let open: i64 = c
            .query_row("SELECT count(*) FROM issues WHERE assignee_agent=?1 AND status NOT IN ('done','cancelled')", [id], |r| r.get(0))
            .unwrap_or(0);
        if open > 0 {
            return Err(conflict(format!("this agent is assigned to {open} open issue(s)")));
        }
        c.execute("DELETE FROM agents WHERE id=?1", [id]).map_err(err)?;
    }
    app.notify();
    Ok(Json(json!({"ok": true})))
}

async fn list_skills(State(app): S) -> R {
    Ok(Json(json!(crate::skills::list(&app.data))))
}

#[derive(Deserialize)]
struct SkillBody {
    enabled: bool,
}

async fn set_skill(State(app): S, Path(slug): Path<String>, Json(b): Json<SkillBody>) -> R {
    crate::skills::set_enabled(&app.data, &slug, b.enabled).map_err(|e| conflict(e))?;
    app.notify();
    Ok(Json(json!({"ok": true})))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NewSkill {
    slug: String,
    name: String,
    #[serde(default)]
    description: String,
    instructions: String,
}

async fn create_skill(State(app): S, Json(b): Json<NewSkill>) -> R {
    crate::skills::create(&app.data, &b.slug, &b.name, &b.description, &b.instructions).map_err(|e| conflict(e))?;
    db::event(&app.db.lock().unwrap(), None, "skill", &format!("skill {} created", b.slug));
    app.notify();
    Ok(Json(json!({"ok": true})))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ImportSkill {
    path: String,
    slug: String,
}

async fn import_skill(State(app): S, Json(b): Json<ImportSkill>) -> R {
    let path = std::path::PathBuf::from(b.path.trim());
    let slug = b.slug.trim().to_string();
    if !path.is_absolute() {
        return Err(bad("the folder path must be absolute"));
    }
    let data = app.data.clone();
    let s2 = slug.clone();
    tokio::task::spawn_blocking(move || crate::skills::import(&data, &path, &s2))
        .await
        .map_err(|e| err(e.to_string()))?
        .map_err(|e| conflict(e))?;
    db::event(&app.db.lock().unwrap(), None, "skill", &format!("skill {slug} imported"));
    app.notify();
    Ok(Json(json!({"ok": true})))
}

async fn delete_skill(State(app): S, Path(slug): Path<String>) -> R {
    {
        let c = app.db.lock().unwrap();
        if let Some(agent) = crate::skills::named_by_agent(&c, &slug).map_err(|e| conflict(e))? {
            return Err(conflict(format!("{agent} names this skill; remove it there first")));
        }
    }
    crate::skills::delete(&app.data, &slug).map_err(|e| conflict(e))?;
    db::event(&app.db.lock().unwrap(), None, "skill", &format!("skill {slug} removed"));
    app.notify();
    Ok(Json(json!({"ok": true})))
}

async fn recheck_sandbox(State(app): S) -> R {
    *app.canary.lock().unwrap() = crate::Canary { version: None, ok: true, reason: String::new() };
    Ok(Json(json!({"ok": true})))
}

/// A comment's attachment, served outside /api like /attachments.
async fn comment_attachment(State(app): S, Path((cid, n)): Path<(i64, usize)>) -> Response {
    let (issue_id, atts): (i64, Vec<uploads::Attachment>) = {
        let c = app.db.lock().unwrap();
        match c.query_row("SELECT issue_id, attachments FROM comments WHERE id=?1", [cid], |r| Ok((r.get(0)?, r.get::<_, String>(1)?))) {
            Ok((i, a)) => (i, serde_json::from_str(&a).unwrap_or_default()),
            Err(_) => return StatusCode::NOT_FOUND.into_response(),
        }
    };
    let Some(a) = atts.get(n) else { return StatusCode::NOT_FOUND.into_response() };
    let path = app.data.join("issues").join(issue_id.to_string()).join("comments").join(cid.to_string()).join("attachments").join(&a.file);
    match std::fs::read(&path) {
        Ok(bytes) if a.kind == "image" || a.kind == "video" => ([(header::CONTENT_TYPE, a.mime.clone())], bytes).into_response(),
        Ok(bytes) => (
            [(header::CONTENT_TYPE, a.mime.clone()), (header::CONTENT_DISPOSITION, format!("attachment; filename=\"{}\"", a.name.replace('"', "")))],
            bytes,
        )
            .into_response(),
        Err(_) => StatusCode::NOT_FOUND.into_response(),
    }
}

async fn ws(State(app): S, up: WebSocketUpgrade) -> impl IntoResponse {
    let mut rx = app.changed.subscribe();
    let mut steps = app.steps.subscribe();
    up.on_upgrade(move |mut socket| async move {
        loop {
            tokio::select! {
                r = rx.recv() => match r {
                    Ok(e) => {
                        // A typed event when there is one; the dashboard patches and claims it.
                        let msg = json!({"type": "change", "event": e.kind, "id": e.id, "data": e.data});
                        if socket.send(Message::Text(msg.to_string().into())).await.is_err() {
                            break;
                        }
                    }
                    Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {
                        let msg = json!({"type": "change", "event": "change"});
                        if socket.send(Message::Text(msg.to_string().into())).await.is_err() {
                            break;
                        }
                    }
                    Err(_) => break,
                },
                // v5 §3: a run's steps, batched by the runner at ~150 ms.
                s = steps.recv() => match s {
                    Ok((job_id, steps)) => {
                        let msg = json!({"type": "run", "job_id": job_id, "steps": steps});
                        if socket.send(Message::Text(msg.to_string().into())).await.is_err() {
                            break;
                        }
                    }
                    Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {}
                    Err(_) => break,
                },
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn req(host: &str, path: &str, hdr: Option<(&str, &str)>) -> Request {
        let mut b = axum::http::Request::builder().uri(path).header("host", host);
        if let Some((k, v)) = hdr {
            b = b.header(k, v);
        }
        b.body(axum::body::Body::empty()).unwrap()
    }
    #[test]
    fn retry_rules() {
        assert!(can_retry("failed", "research") && can_retry("cancelled", "task"));
        assert!(!can_retry("succeeded", "research"), "only failed or cancelled");
        assert!(!can_retry("failed", "chat") && !can_retry("failed", "read"), "chat and reads are re-asked, not retried");
    }

    #[test]
    fn action_validation() {
        let a = |platform: &str, text: &str, sub: Option<&str>, title: Option<&str>, run_at: i64| NewAction {
            platform: platform.into(), text: text.into(), run_at, title: title.map(String::from), subreddit: sub.map(String::from), job_id: None, creative_job_id: None, deliverable_id: None, kind: None,
        };
        assert!(validate_action(&a("x", "hi", None, None, 100), 100).is_ok());
        assert!(validate_action(&a("x", &"a".repeat(281), None, None, 100), 100).is_err());
        assert!(validate_action(&a("mastodon", "hi", None, None, 100), 100).is_err());
        assert!(validate_action(&a("reddit", "hi", Some("r/rust"), Some("T"), 100), 100).is_err());
        assert!(validate_action(&a("reddit", "hi", Some("rust"), Some("T"), 100), 100).is_ok());
        assert!(validate_action(&a("linkedin", "hi", None, None, 0), 1000).is_err(), "past run_at refused");
    }

    #[test]
    fn guard_blocks_foreign_requests() {
        let tok = "abc123";
        assert_eq!(check(&req("127.0.0.1:7878", "/api/status", Some(("x-pos", tok))), tok), None);
        assert_eq!(check(&req("127.0.0.1:7878", "/api/status", Some(("x-pos", "1"))), tok), Some("missing X-POS header"), "the old constant is not a token");
        assert_eq!(check(&req("evil.com:7878", "/api/status", Some(("x-pos", tok))), tok), Some("bad host"));
        assert_eq!(check(&req("localhost:7878", "/api/status", None), tok), Some("missing X-POS header"));
        assert_eq!(check(&req("localhost:7878", "/api/ws", Some(("origin", "http://evil.com"))), tok), Some("bad origin"));
        assert_eq!(check(&req("localhost:7878", "/api/ws?token=abc123", Some(("origin", "http://localhost:7878"))), tok), None);
        assert_eq!(check(&req("localhost:7878", "/api/ws", Some(("origin", "http://localhost:7878"))), tok), Some("bad websocket token"));
        assert_eq!(check(&req("localhost:7878", "/", None), tok), None, "dashboard page itself needs no header");
        assert_eq!(inject_token("<head></head>", "t0k"), "<head><meta name=\"pos-token\" content=\"t0k\"></head>");
    }
}


#[cfg(test)]
mod runtime_tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn version_probing_is_capped_and_never_panics() {
        let dir = std::env::temp_dir().join(format!("posd-ver-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let bin = dir.join("fake");
        std::fs::write(&bin, "#!/bin/sh\necho v1.2.3\necho extra\n").unwrap();
        std::fs::set_permissions(&bin, std::fs::Permissions::from_mode(0o755)).unwrap();
        let v = probe_version(bin.to_str().unwrap());
        assert_eq!(v["ok"], true);
        assert_eq!(v["version"], "v1.2.3");
        let missing = probe_version("/nonexistent-binary-posd");
        assert_eq!(missing["ok"], false);
        std::fs::remove_dir_all(&dir).ok();
    }
}
