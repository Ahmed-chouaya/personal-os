mod actions;
mod api;
mod autopilots;
mod canary;
mod chat;
mod connectors;
mod db;
mod issues;
mod labels;
mod members;
mod models;
mod ocsandbox;
mod pos;
mod projects;
mod runner;
mod sched;
mod squads;
mod skills;
mod studio;
mod themes;
mod uploads;
mod views;

use db::Db;
use rusqlite::params;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::{Notify, broadcast};

/// Sandbox canary state (spec v5 §6): checked once per engine version, reset on restart.
#[derive(Debug, Default, Clone)]
pub struct Canary {
    pub version: Option<String>,
    pub ok: bool,
    pub reason: String,
}

/// A typed change pushed to every dashboard tab. `kind` is a domain ("issue", "job", …); a page
/// that can patch its cached row claims the browser event, so the tab does not refetch everything.
#[derive(Clone, Debug, serde::Serialize)]
pub struct Change {
    pub kind: String,
    pub id: Option<i64>,
    pub data: Option<serde_json::Value>,
}

pub struct App {
    pub db: Db,
    pub data: PathBuf,
    pub changed: broadcast::Sender<Change>,
    /// The running job and its cancel signal.
    pub running: Mutex<Option<(i64, Arc<Notify>)>>,
    pub claude: String,
    pub db_path: PathBuf,
    /// Reply text pieces from running chat jobs: (job id, text).
    pub deltas: broadcast::Sender<(i64, String)>,
    /// Discovered Claude and OpenCode models, with when they were probed (spec v4.3).
    pub models: tokio::sync::Mutex<Option<(std::time::Instant, models::Catalog)>>,
    pub opencode: Option<String>,
    /// Live run step batches: (job id, steps), as v5 §3 pushes them over the WebSocket.
    pub steps: broadcast::Sender<(i64, serde_json::Value)>,
    /// The workspace sandbox canary (v5 §6); `ok` starts true until a check proves otherwise.
    pub canary: Mutex<Canary>,
    /// v5 desktop: the per-install API token. `X-POS` must equal it (not the old constant "1"),
    /// so another local process cannot impersonate the dashboard.
    pub token: String,
}

impl App {
    /// A typed event alongside the generic change. The dashboard may patch instead of refetch.
    pub fn publish(&self, kind: &str, id: Option<i64>, data: serde_json::Value) {
        let _ = self.changed.send(Change { kind: kind.into(), id, data: Some(data) });
    }

    /// The model catalog, probed at most every 10 minutes (or now, with `refresh`).
    pub async fn catalog(&self, refresh: bool) -> models::Catalog {
        let mut g = self.models.lock().await;
        if refresh || g.as_ref().is_none_or(|(t, _)| t.elapsed() > Duration::from_secs(600)) {
            *g = Some((std::time::Instant::now(), models::discover(&self.claude).await));
        }
        g.as_ref().unwrap().1.clone()
    }

    pub fn notify(&self) {
        let _ = self.changed.send(Change { kind: "change".into(), id: None, data: None });
    }
    /// The two author-edited files: "goals" or "memory".
    pub fn file_path(&self, name: &str) -> PathBuf {
        self.data.join(format!("{name}.md"))
    }
    pub fn file(&self, name: &str) -> String {
        std::fs::read_to_string(self.file_path(name)).unwrap_or_default()
    }
    pub fn goals(&self) -> String {
        self.file("goals")
    }
    pub fn projects_root(&self, c: &rusqlite::Connection) -> PathBuf {
        // A test harness can point the whole feature at a temporary folder.
        if let Ok(p) = std::env::var("POS_PROJECTS_ROOT") {
            if !p.trim().is_empty() {
                return PathBuf::from(p.trim());
            }
        }
        let s = db::setting(c, "projects_root");
        if s.trim().is_empty() { home().join("Projects") } else { PathBuf::from(s.trim()) }
    }
}

/// The API token: 32 random hex characters in a 0600 file in the data folder. Stable across
/// restarts; the dashboard learns it from the served index page and the desktop shell reads it.
pub fn api_token(data: &Path) -> String {
    use std::io::Read;
    let path = data.join("api-token");
    if let Ok(md) = std::fs::symlink_metadata(&path) {
        if md.file_type().is_file() && !md.file_type().is_symlink() {
            if let Ok(t) = std::fs::read_to_string(&path) {
                let t = t.trim().to_string();
                if t.len() >= 16 && t.chars().all(|c| c.is_ascii_hexdigit()) {
                    return t;
                }
            }
        }
    }
    let mut buf = [0u8; 32];
    let ok = std::fs::File::open("/dev/urandom").and_then(|mut f| f.read_exact(&mut buf)).is_ok();
    let token: String = buf.iter().map(|b| format!("{b:02x}")).collect();
    let token = if ok { token } else { format!("{:x}", chrono::Utc::now().timestamp().rotate_left(3)) };
    let tmp = data.join("api-token.tmp");
    let _ = std::fs::write(&tmp, &token);
    let _ = std::fs::set_permissions(&tmp, std::os::unix::fs::PermissionsExt::from_mode(0o600));
    let _ = std::fs::rename(&tmp, &path);
    token
}

fn home() -> PathBuf {
    PathBuf::from(std::env::var("HOME").unwrap_or_else(|_| "/".into()))
}

/// The canary's settings need the data folder; it runs before an App is in scope there.
pub fn data_dir_for_canary() -> String {
    std::env::var("POS_DATA_DIR").map(|d| d.to_string()).unwrap_or_else(|_| data_dir().to_string_lossy().to_string())
}

fn data_dir() -> PathBuf {
    if let Ok(d) = std::env::var("POS_DATA_DIR") {
        return d.into();
    }
    std::env::var("XDG_DATA_HOME").map(PathBuf::from).unwrap_or_else(|_| home().join(".local/share")).join("personal-os")
}

fn open_db(data: &Path) -> rusqlite::Connection {
    std::fs::create_dir_all(data.join("jobs")).expect("create data dir");
    match db::open_owner(&data.join("posd.db")) {
        Ok(c) => c,
        Err(e) => {
            let _ = std::fs::write(data.join("last-error"), &e);
            eprintln!("{e}");
            std::process::exit(78);
        }
    }
}

#[tokio::main]
async fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let data = data_dir();
    match args.first().map(String::as_str) {
        Some("serve") => serve(data).await,
        Some("restore") if args.len() >= 2 => match restore(&data, Path::new(&args[1])) {
            Ok(()) => println!("restored {} into {}", args[1], data.display()),
            Err(e) => {
                let _ = std::fs::write(data.join("last-error"), &e);
                eprintln!("{e}");
                std::process::exit(78);
            }
        },
        Some("add") if args.len() >= 2 => {
            let urgent = args.iter().any(|a| a == "--urgent");
            let text = args[1..].iter().filter(|a| *a != "--urgent").cloned().collect::<Vec<_>>().join(" ");
            let c = open_db(&data);
            let title: String = text.chars().take(80).collect();
            let id = db::add_job(&c, "user", "task", None, &title, &text, if urgent { 0 } else { 1 }).expect("add job");
            println!("queued job {id}");
        }
        _ => eprintln!("usage: posd serve | posd add \"<task>\" [--urgent] | posd restore <backup>"),
    }
}

async fn serve(data: PathBuf) {
    let c = open_db(&data);
    // Recovery before the workspace sweep: a run that finished just before a crash still has its files.
    db::recover(&c, &data).expect("recover jobs");
    studio::sweep();
    // v5 fold: the studio card is replaced by issues for the built-in Studio agent (spec §8).
    {
        let n = c.execute("UPDATE proposals SET state='dismissed', reason='Replaced by issues; ask again' WHERE kind='studio' AND state='pending'", []).unwrap_or(0);
        let m = c.execute("UPDATE jobs SET state='failed', error='Replaced by issues; ask again', finished_at=?1 WHERE kind='studio' AND state='queued'", [db::now()]).unwrap_or(0);
        if n + m > 0 {
            db::event(&c, None, "studio_folded", &format!("{n} studio card(s) replaced by issues, {m} queued studio job(s) stopped"));
        }
    }
    db::event(&c, None, "daemon", "started");
    actions::recover(&c);
    for (name, template) in [("goals.md", sched::GOALS_TEMPLATE), ("memory.md", sched::MEMORY_TEMPLATE)] {
        if !data.join(name).exists() {
            std::fs::write(data.join(name), template).expect("write starter file");
        }
    }
    // claude_path is config-only (env), never writable through the API.
    let claude = std::env::var("POS_CLAUDE").unwrap_or_else(|_| "claude".into());
    let db_path = data.join("posd.db");
    let token = api_token(&data);
    let app = Arc::new(App { db: Arc::new(Mutex::new(c)), data, changed: broadcast::channel(64).0, running: Mutex::new(None), claude, db_path, deltas: broadcast::channel(1024).0, models: tokio::sync::Mutex::new(None), opencode: models::opencode_bin(), steps: broadcast::channel(256).0, canary: Mutex::new(Canary { version: None, ok: true, reason: String::new() }), token });
    tokio::spawn(worker(app.clone()));
    // POS_SCHEDULER=off: no auto jobs at all (isolated test daemons; schedules are also settable per kind).
    if std::env::var("POS_SCHEDULER").as_deref() != Ok("off") {
        tokio::spawn(scheduler(app.clone()));
    }
    tokio::spawn(actions::executor(app.clone()));
    api::serve(app).await;
}

/// Restores a backup: refuses while posd runs or a sidecar exists, removes the sidecars first,
/// then opens (migrating an older backup forward) and records it. The manual documents this
/// command instead of a hand copy, because a surviving newer WAL would replay over the file.
fn restore(data: &Path, src: &Path) -> Result<(), String> {
    if !src.is_file() {
        return Err(format!("no such backup: {}", src.display()));
    }
    let running = std::process::Command::new("pgrep").args(["-f", "posd serve"]).status().map(|s| s.success()).unwrap_or(false);
    if running {
        return Err("posd is running; stop it first (systemctl --user stop posd)".into());
    }
    let db = data.join("posd.db");
    for f in ["posd.db-wal", "posd.db-shm", "posd.db-journal"] {
        let p = data.join(f);
        if p.exists() {
            std::fs::remove_file(&p).map_err(|e| format!("cannot remove {}: {e}", p.display()))?;
        }
    }
    std::fs::copy(src, &db).map_err(|e| format!("cannot copy the backup: {e}"))?;
    std::fs::File::open(&db).and_then(|f| f.sync_all()).map_err(|e| format!("cannot sync the database: {e}"))?;
    let c = db::open_owner(&db)?;
    let (v, target) = db::schema_version(&c);
    if v != target {
        return Err(format!("the restored database is v{v} but this build needs v{target}"));
    }
    db::event(&c, None, "restored", &format!("restored {}", src.display()));
    Ok(())
}

/// Enqueue at most one due auto job when the gate is open. Idle otherwise.
async fn scheduler(app: Arc<App>) {
    // Own connection: git calls below are slow and must not hold the API's lock (SQLite WAL allows this).
    let c = db::open_checked(&app.db_path).unwrap_or_else(|e| { eprintln!("{e}"); std::process::exit(78) });
    let mut last_idle = String::new();
    // GitHub connection status, rechecked at most hourly so an idle scheduler doesn't call the CLI every minute.
    let gh = std::cell::Cell::new((0i64, false));
    loop {
        {
            let now = db::now();
            let busy: i64 = c
                .query_row("SELECT count(*) FROM jobs WHERE source='auto' AND state IN ('queued','running')", [], |r| r.get(0))
                .unwrap_or(1);
            if busy == 0 {
                let gate = sched::gate_reason(&c, now);
                let idle = match gate {
                    Some(r) => format!("paused: {r}"),
                    None => {
                        let gh = || {
                            if now - gh.get().0 > 3600 {
                                let ok = connectors::connections().map(|v| v["github"]["connected"] == true).unwrap_or(false);
                                gh.set((now, ok));
                            }
                            gh.get().1
                        };
                        let public = sched::section(&app.goals(), "Public profile");
                        let mut launched = false;
                        let mut reason = "idle: nothing due".to_string();
                        // At most one job per pass; preconditions that fail advance the row and the next one gets a turn.
                        for _ in 0..autopilots::KINDS.len() {
                            let Some(a) = autopilots::due(&c, now).ok().flatten() else { break };
                            // An eng_review autopilot with a project does not wait for a live repo:
                            // its run works in the project's checkout.
                            let d = if a.kind == "eng_review" && a.project_id.is_some() {
                                Some(sched::Due { kind: "eng_review", title: "Engineering review".into(), topic: None })
                            } else {
                                sched::candidate(&c, &a.kind, now, &app.goals(), &app.projects_root(&c), &gh)
                            };
                            let Some(d) = d else {
                                autopilots::skip(&c, &a, now);
                                continue;
                            };
                            match a.agent_id {
                                None => {
                                    if let Ok(id) = db::add_job(&c, "auto", d.kind, d.topic.as_deref(), &d.title, "", 5) {
                                        let _ = c.execute("UPDATE jobs SET autopilot_id=?1 WHERE id=?2", params![a.id, id]);
                                        autopilots::started(&c, &a, id);
                                        launched = true;
                                    }
                                }
                                Some(agent_id) => {
                                    let Some(agent) = db::get_agent(&c, agent_id).ok().flatten() else {
                                        let _ = c.execute("UPDATE autopilots SET enabled=0, paused_reason='its agent was deleted', updated_at=?1 WHERE id=?2", params![now, a.id]);
                                        continue;
                                    };
                                    if agent.profile == "workspace" && !app.canary.lock().unwrap().ok {
                                        reason = "paused: the sandbox check failed".into();
                                        autopilots::skip(&c, &a, now);
                                        continue;
                                    }
                                    // One rolling issue per autopilot; never private, never the department prompt.
                                    let title = format!("{}: ongoing", sched::department(&a.kind));
                                    let issue: Option<i64> = c.query_row("SELECT id FROM issues WHERE title=?1 AND status NOT IN ('done','cancelled') ORDER BY id DESC LIMIT 1", [&title], |r| r.get(0)).ok();
                                    let issue = match issue {
                                        Some(i) => i,
                                        None => {
                                            let short = format!("Autopilot run for the {} department. Its brief is the run's focus.", sched::department(&a.kind));
                                            c.execute("INSERT INTO issues(title,description,status,priority,assignee_agent,project_id,created_at,updated_at) VALUES(?1,?2,'todo','none',?3,?4,?5,?5)", params![title, short, agent.id, a.project_id, now]).map(|_| c.last_insert_rowid()).unwrap_or(0)
                                        }
                                    };
                                    if issue == 0 { continue; }
                                    // The autopilot's current project is what the run reviews.
                                    let _ = c.execute("UPDATE issues SET project_id=?1 WHERE id=?2", params![a.project_id, issue]);
                                    match issues::enqueue_run(&c, issue, "auto", app.canary.lock().unwrap().ok) {
                                        Ok(job) => {
                                            let focus = format!("Autopilot: {}\n\n{public}", d.title);
                                            let _ = c.execute("UPDATE jobs SET autopilot_id=?1, prompt=?2 WHERE id=?3", params![a.id, focus, job]);
                                            autopilots::started(&c, &a, job);
                                            launched = true;
                                        }
                                        // A cap or refusal would otherwise retry this autopilot every minute
                                        // without an event, because `next_at` never advances.
                                        Err(e) => {
                                            // A scheduled run holds the rolling issue for a while;
                                            // retry next pass instead of skipping the cadence.
                                            if e.contains("scheduled") {
                                                reason = format!("waiting: {e}");
                                            } else {
                                                autopilots::skip(&c, &a, now);
                                                reason = format!("paused: {e}");
                                            }
                                        }
                                    }
                                }
                            }
                            reason = String::new();
                            break;
                        }
                        let _ = launched;
                        reason
                    }
                };
                // Log idle reasons only when they change, so the event log stays readable.
                if !idle.is_empty() && idle != last_idle {
                    db::event(&c, None, "scheduler", &idle);
                    app.notify();
                }
                last_idle = idle;
            }
        }
        tokio::time::sleep(Duration::from_secs(60)).await;
    }
}

/// The worker's pick condition (spec v4.6 §6). Under a Claude rate limit only jobs whose own
/// model is an OpenCode id may run; under the weekly-usage gate, only user jobs (as before).
pub fn pick_cond(rate_limited: bool) -> &'static str {
    if rate_limited {
        "state='queued' AND (not_before IS NULL OR not_before <= unixepoch()) AND model LIKE '%/%' ORDER BY priority, id LIMIT 1"
    } else {
        "state='queued' AND (not_before IS NULL OR not_before <= unixepoch()) AND source='user' ORDER BY priority, id LIMIT 1"
    }
}

/// One worker: the subscription is a single rate-limited resource.
async fn worker(app: Arc<App>) {
    let c = db::open_checked(&app.db_path).unwrap_or_else(|e| { eprintln!("{e}"); std::process::exit(78) });
    loop {
        // Subscribe before looking, so a job queued during the lookup still wakes us.
        let mut woke = app.changed.subscribe();
        let picked = {
            let now = db::now();
            // A Claude rate limit only stops jobs that resolve to a Claude model; a job's own
            // OpenCode pick wins over the setting (spec v4.6 §6), so those still run.
            let rate_limited = now < db::setting_i64(&c, "rejected_until");
            // User jobs first. Budget and cap were checked at enqueue; usage is rechecked here.
            let cond = if rate_limited {
                Some(pick_cond(true))
            } else if sched::usage_reason(&c, now).is_some() {
                Some(pick_cond(false))
            } else {
                Some("state='queued' AND (not_before IS NULL OR not_before <= unixepoch()) ORDER BY priority, id LIMIT 1")
            };
            cond.and_then(|q| db::jobs_where(&c, q, []).ok()).and_then(|v| v.into_iter().next()).and_then(|job| {
                let built = match job.kind.as_str() {
                    "chat" => {
                        let cx = chat::Context {
                            goals: &app.goals(),
                            memory: &app.file("memory"),
                            status: sched::gate_reason(&c, now).map(|r| format!("Background work paused: {r}")).unwrap_or_else(|| "Background work allowed.".into()),
                            connected: connectors::connections()
                                .map(|v| v.as_object().map(|o| o.iter().filter(|(_, x)| x["connected"] == true).map(|(k, _)| k.clone()).collect::<Vec<_>>().join(", ")).unwrap_or_default())
                                .unwrap_or_default(),
                        };
                        Some(chat::prompt(&c, &job, &cx))
                    }
                    "creative" => Some(chat::creative_prompt(&job.prompt)),
                    // v5 fold: studio jobs are history only; queued ones were failed at startup.
                    "studio" => None,
                    // v5: the real brief is built at run time from the issue, comments and agent; the
                    // picker only needs a placeholder to update sent_prompt with.
                    "agent_run" => Some(job.prompt.clone()),
                    _ => sched::build_prompt(&c, &job, &app.goals(), &app.file("memory"), &app.projects_root(&c), now),
                };
                let Some(prompt) = built else {
                    let _ = c.execute("UPDATE jobs SET state='failed', error='unknown job kind' WHERE id=?1 AND state='queued'", [job.id]);
                    db::event(&c, Some(job.id), "failed", "unknown job kind");
                    return None;
                };
                let n = c
                    .execute(
                        "UPDATE jobs SET state='running', started_at=?1, attempts=attempts+1, sent_prompt=?2, error=NULL WHERE id=?3 AND state='queued'",
                        params![now, prompt, job.id],
                    )
                    .unwrap_or(0);
                (n == 1).then(|| {
                    db::event(&c, Some(job.id), "running", &job.title);
                    (job, prompt)
                })
            })
        };
        let Some((mut job, mut prompt)) = picked else {
            // Every enqueue calls app.notify(); the sleep only catches due retries and gate changes.
            tokio::select! { _ = tokio::time::sleep(Duration::from_secs(3)) => {}, _ = woke.recv() => {} }
            continue;
        };
        app.notify();
        let cancel = Arc::new(Notify::new());
        *app.running.lock().unwrap() = Some((job.id, cancel.clone()));
        let dir = app.data.join("jobs").join(job.id.to_string());
        let _ = std::fs::create_dir_all(&dir);
        // A chat message may pick its own model and effort; a job uses the `model` setting (spec v4.5).
        // Either may be a Claude model or an OpenCode `provider/model`, already validated when saved or queued.
        let setting = db::setting(&c, "model");
        let chosen = job.model.clone().unwrap_or(setting);
        let model = if model_arg(&chosen) { chosen } else { "sonnet".into() };
        let oc = model.contains('/');
        let effort = job.effort.as_deref().filter(|e| if oc { safe_arg(e) } else { valid_effort(e) });

        // v5: an agent run starts from its issue and agent. The permissions were copied at queue time.
        let mut issue_ctx: Option<(db::Issue, db::Agent)> = None;
        if job.kind == "agent_run" {
            let issue = job.issue_id.and_then(|id| db::get_issue(&c, id).ok().flatten());
            let agent = job.agent_id.and_then(|id| db::get_agent(&c, id).ok().flatten());
            let (issue, agent) = match (issue, agent) {
                (Some(i), Some(a)) => (i, a),
                (Some(_), None) => {
                    *app.running.lock().unwrap() = None;
                    finish(&app, &job, runner::Outcome::Crashed("Agent unavailable: the agent was deleted".into(), runner::RunResult::default()));
                    app.notify();
                    continue;
                }
                _ => {
                    *app.running.lock().unwrap() = None;
                    finish(&app, &job, runner::Outcome::Crashed("Interrupted; press Try again".into(), runner::RunResult::default()));
                    app.notify();
                    continue;
                }
            };
            // Closed while queued: cancelled, never run (spec §2.6).
            if issue.status == "done" || issue.status == "cancelled" {
                *app.running.lock().unwrap() = None;
                let _ = c.execute("UPDATE jobs SET state='cancelled', error='issue closed', finished_at=?1 WHERE id=?2", params![db::now(), job.id]);
                autopilots::revoke(&c, job.id);
                if job.source == "auto" {
                    autopilots::finished(&c, &job, false);
                }
                db::event(&c, Some(job.id), "cancelled", "the issue was closed before the run started");
                app.notify();
                continue;
            }
            // The taint rule at run time too, against the job's snapshot (not a live agent edit).
            if issues::blocks_private(issue.private == 1, job.profile.as_deref().unwrap_or("none")) {
                *app.running.lock().unwrap() = None;
                finish(&app, &job, runner::Outcome::Crashed("This issue holds private context; open a new issue for a tool agent".into(), runner::RunResult::default()));
                app.notify();
                continue;
            }
            // A scheduled run was approved against the issue as it was; a later edit fails closed.
            if let Some(fp) = job.scheduled_fingerprint.as_deref() {
                if issues::fingerprint(&c, &issue) != fp {
                    *app.running.lock().unwrap() = None;
                    finish(&app, &job, runner::Outcome::Crashed("The issue changed since it was scheduled; press Run later again.".into(), runner::RunResult::default()));
                    app.notify();
                    continue;
                }
            }
            if let Err(e) = issues::start_run(&c, &job) {
                *app.running.lock().unwrap() = None;
                finish(&app, &job, runner::Outcome::Crashed(e.to_string(), runner::RunResult::default()));
                app.notify();
                continue;
            }
            if job.private_context == Some(1) {
                issues::taint(&c, issue.id);
            }
            app.publish("issue", Some(issue.id), serde_json::json!({"run_state": "running", "status": "in_progress"}));
            // The comments' attachments, newest first, at most 20, freshly named in this job.
            match issues::pickup_attachments(&c, &app.data, issue.id, &dir) {
                Ok(atts) => {
                    let json = (!atts.is_empty()).then(|| serde_json::to_string(&atts).unwrap());
                    let _ = c.execute("UPDATE jobs SET attachments=?1 WHERE id=?2", params![json, job.id]);
                    job.attachments = json;
                }
                Err(e) => db::event(&c, Some(job.id), "attachments", &e),
            }
            issue_ctx = Some((issue, agent));
        }

        // Runs that need the workspace sandbox: agent runs with the workspace profile.
        let workspace_run = job.kind == "agent_run" && job.profile.as_deref() == Some("workspace");
        // Model gates before any workspace is prepared (spec v4.6 §5): no wasted auth copy.
        // The provider gate is part of the sandbox stack (the allowlist only covers OpenCode
        // providers), so it is skipped under the e2e gate like everything else in ocsandbox.
        if oc && workspace_run && studio::sandbox_on() && !ocsandbox::provider_ok(&model) {
            *app.running.lock().unwrap() = None;
            finish(&app, &job, runner::Outcome::Crashed(format!("Studio on OpenCode supports the OpenCode providers; {model} is not one. Pick an opencode model or a Claude model."), runner::RunResult::default()));
            app.notify();
            continue;
        }
        // A model that cannot call tools cannot do the kinds that need them; refuse before spending a run.
        let needs_tools = runner::needs_tools(&job.kind, job.profile.as_deref());
        if oc && needs_tools && app.catalog(false).await.find(&model).is_some_and(|m| !m.tools) {
            *app.running.lock().unwrap() = None;
            finish(&app, &job, runner::Outcome::Crashed(format!("{} cannot use tools; pick another model for {} jobs", model, job.kind), runner::RunResult::default()));
            app.notify();
            continue;
        }
        // Every agent run gets the full brief (any profile): the issue, comments and earlier output.
        // The workspace, skills and pos client stay workspace-only.
        let (mut brief, skills) = match (&issue_ctx, job.kind.as_str()) {
            (Some((issue, agent)), "agent_run") => {
                let private = if job.private_context == Some(1) && job.profile.as_deref() == Some("none") {
                    let status = sched::gate_reason(&c, db::now()).map(|r| format!("Background work paused: {r}")).unwrap_or_else(|| "Background work allowed.".into());
                    let connected = connectors::connections()
                        .map(|v| v.as_object().map(|o| o.iter().filter(|(_, x)| x["connected"] == true).map(|(k, _)| k.clone()).collect::<Vec<_>>().join(", ")).unwrap_or_default())
                        .unwrap_or_default();
                    Some(issues::private_context(&app.goals(), &app.file("memory"), &status, &connected))
                } else {
                    None
                };
                let public = sched::section(&app.goals(), "Public profile");
                // A project issue gets its checkout named in the brief; a missing mirror fails
                // the run before anything is prepared.
                let project = match job.project_id {
                    Some(id) => match db::project(&c, id) {
                        Ok(Some(p)) => match projects::resolve(&app.data, &p) {
                            Ok(sha) => Some((p.name, sha)),
                            Err(e) => {
                                *app.running.lock().unwrap() = None;
                                finish(&app, &job, runner::Outcome::Crashed(e, runner::RunResult::default()));
                                app.notify();
                                continue;
                            }
                        },
                        _ => None,
                    },
                    None => None,
                };
                let mention = issues::last_mention(&c, issue.id, &agent.slug, job.created_at);
                let skills = if workspace_run { issues::expand_skills(agent, &studio::enabled_skill_slugs(&app.data)) } else { Vec::new() };
                (issues::brief_for(&c, issue, agent, &job, &public, private.as_deref(), project, mention), skills)
            }
            _ => (String::new(), Vec::new()),
        };
        if job.kind == "agent_run" {
            // An autopilot's focus text survives as a section, so its per-run ask reaches the agent.
            if job.source == "auto" && !job.prompt.trim().is_empty() && job.prompt.trim() != issue_ctx.as_ref().map(|(i, _)| i.description.as_str()).unwrap_or("") {
                brief.push_str(&format!("\n## This run's focus\n\n{}\n", job.prompt.trim()));
            }
            prompt = brief.clone();
            let _ = c.execute("UPDATE jobs SET sent_prompt=?1 WHERE id=?2", params![prompt, job.id]);
        }
        // v5 §6: prove the Claude sandbox before the first workspace run of a version. The canary
        // writes its own probes; a leak or a canary that did not run fails the run closed.
        if workspace_run && !oc && studio::sandbox_on() && canary::enabled() {
            let version = canary::version_of(&app.claude);
            let checked = app.canary.lock().unwrap().clone();
            let needs = version.as_deref().is_some_and(|v| checked.version.as_deref() != Some(v) || !checked.ok);
            if needs {
                let bin = app.claude.clone();
                let data = app.data.clone();
                let cache = studio::cache_dir();
                let res = tokio::task::spawn_blocking(move || canary::check(&bin, &data, &cache)).await;
                let res = res.unwrap_or_else(|e| Canary { version, ok: false, reason: format!("the canary crashed: {e}") });
                let why = res.reason.clone();
                *app.canary.lock().unwrap() = res.clone();
                if !res.ok {
                    *app.running.lock().unwrap() = None;
                    finish(&app, &job, runner::Outcome::Crashed(format!("Agent unavailable: {why}"), runner::RunResult::default()));
                    app.notify();
                    continue;
                }
            }
        }
        // A fresh sandboxed workspace, or a plain failure before anything runs.
        let sandbox = if workspace_run {
            match studio::prepare(&app.data, &c, &job, &brief, &skills, oc) {
                Ok(s) => Some(s),
                Err(e) => {
                    *app.running.lock().unwrap() = None;
                    studio::cleanup(job.id);
                    finish(&app, &job, runner::Outcome::Crashed(e, runner::RunResult::default()));
                    app.notify();
                    continue;
                }
            }
        } else {
            None
        };
        // v5 phase 2: the agent's pos channel (unix socket in the workspace), fail closed.
        let pos_server = match (&sandbox, job.kind.as_str(), job.issue_id) {
            (Some(_), "agent_run", Some(_)) => match pos::start(app.clone(), &job).await {
                Ok(s) => Some(s),
                Err(e) => {
                    *app.running.lock().unwrap() = None;
                    studio::cleanup(job.id);
                    finish(&app, &job, runner::Outcome::Crashed(e, runner::RunResult::default()));
                    app.notify();
                    continue;
                }
            },
            _ => None,
        };
        // A project run works in its sanitized checkout, never the author's tree; eng_review
        // (agentless, the legacy path) works inside its repo; everything else in its job folder.
        let cwd = if job.project_id.is_some() {
            sandbox.as_ref().map(|s| s.workspace.join("repo")).unwrap_or_else(|| dir.clone())
        } else {
            match (job.kind.as_str(), job.topic.as_deref()) {
                ("eng_review", Some(r)) if Path::new(r).join(".git").exists() => PathBuf::from(r),
                _ => sandbox.as_ref().map(|s| s.workspace.clone()).unwrap_or_else(|| dir.clone()),
            }
        };
        // Record what actually ran, so the job page shows the engine and model for background jobs too.
        let _ = c.execute("UPDATE jobs SET model=?1, effort=?2 WHERE id=?3", params![model, effort, job.id]);
        let atts: Vec<uploads::Attachment> = job.attachments.as_deref().and_then(|a| serde_json::from_str(a).ok()).unwrap_or_default();
        // Workspace files go to the workspace's inputs/ instead of the prompt.
        let mut content = (!atts.is_empty() && sandbox.is_none()).then(|| uploads::content(&prompt, &dir, &atts));
        // OpenCode takes the text (attached text files already inlined) on stdin and images or PDFs as --file;
        // a workspace run's inputs are already in its sandbox, so it never passes host paths (spec v4.6 §5).
        let files: Vec<PathBuf> = if oc && sandbox.is_none() { atts.iter().filter(|a| a.kind != "text").map(|a| dir.join("attachments").join(&a.file)).collect() } else { vec![] };
        if oc {
            if let Some(t) = content.take().and_then(|c| c[0]["text"].as_str().map(String::from)) {
                prompt = t;
            }
        }
        let bin = if oc { app.opencode.clone().unwrap_or_else(|| "opencode".into()) } else { app.claude.clone() };
        let tx = app.deltas.clone();
        let jid = job.id;
        let send = move |d: String| { let _ = tx.send((jid, d)); };
        let stream: Option<&(dyn Fn(String) + Send + Sync)> = if job.kind == "chat" { Some(&send) } else { None };
        // Live run steps (v5 §3) go to the WebSocket, not the chat stream.
        let tx_steps = app.steps.clone();
        let send_steps = move |v: serde_json::Value| { let _ = tx_steps.send((jid, v)); };
        let steps_cb: Option<&(dyn Fn(serde_json::Value) + Send + Sync)> = if job.kind == "agent_run" { Some(&send_steps) } else { None };
        let outcome = runner::run(&bin, &model, effort, &job.kind, job.profile.as_deref(), &prompt, content.as_deref(), &files, sandbox.as_ref(), &cwd, &dir, &cancel, stream, steps_cb).await;
        drop(pos_server);
        *app.running.lock().unwrap() = None;
        // Sandbox proxy denials become job events (spec v4.6 §4.3): an injection attempt is visible.
        if let runner::Outcome::Finished(ref r) | runner::Outcome::Crashed(_, ref r) = outcome {
            for why in &r.denials {
                db::event(&c, Some(job.id), "sandbox", why);
            }
        }
        finish(&app, &job, outcome);
        if sandbox.is_some() {
            studio::cleanup(job.id);
        }
        app.notify();
    }
}

fn finish(app: &App, job: &db::Job, outcome: runner::Outcome) {
    use runner::Outcome::*;
    let c = app.db.lock().unwrap();
    autopilots::revoke(&c, job.id);
    let now = db::now();
    let attempts = job.attempts + 1;
    let res = match &outcome {
        Finished(r) | Crashed(_, r) => Some(r),
        Cancelled => None,
    };
    if let Some(r) = res {
        if let Some((u, t)) = r.usage {
            let _ = db::set_setting(&c, "usage_json", &serde_json::json!({"utilization": u, "resets_at": t, "observed_at": now}).to_string());
        }
        if let Some(until) = r.rejected_until {
            let _ = db::set_setting(&c, "rejected_until", &until.to_string());
            if job.kind == "studio" || job.kind == "agent_run" {
                // Never requeued: a rerun spends real time (v4.4 §9 B6, v5 §2.6).
                let msg = "Claude's usage limit was reached; press Try again later";
                let _ = c.execute("UPDATE jobs SET state='failed', finished_at=?1, error=?2, failure_reason='usage_limit' WHERE id=?3 AND state='running'", params![now, msg, job.id]);
                db::event(&c, Some(job.id), "failed", msg);
                if job.kind == "agent_run" {
                    issues::finish_run(&c, job, "failed");
                }
                if job.source == "auto" {
                    autopilots::finished(&c, job, false);
                }
                return;
            }
            // A rejection is not the job's fault: requeue without using an attempt.
            let _ = c.execute("UPDATE jobs SET state='queued', attempts=attempts-1, error='rate limited' WHERE id=?1 AND state='running'", [job.id]);
            db::event(&c, Some(job.id), "rate_limited", &format!("requeued; paused until {}", sched::fmt_ts(until)));
            return;
        }
    }
    // Every transition checks state='running' so a cancel and a finish cannot both win.
    let (state, msg) = match outcome {
        Cancelled => ("cancelled", "cancelled by user".to_string()),
        Finished(r) => {
            let ok = !r.is_error && r.subtype == "success";
            let err = (!ok).then(|| error_text(&r));
            let reason = err.as_deref().map(runner::failure_reason);
            let _ = c.execute(
                "UPDATE jobs SET state=?1, finished_at=?2, output=?3, error=?4, num_turns=?5, cost_usd=?6, session_id=?7, failure_reason=?8 WHERE id=?9 AND state='running'",
                params![
                    if ok { "succeeded" } else { "failed" },
                    now,
                    r.output,
                    err,
                    r.num_turns,
                    r.cost_usd,
                    r.session_id,
                    reason,
                    job.id
                ],
            );
            db::event(&c, Some(job.id), if ok { "succeeded" } else { "failed" }, &job.title);
            if ok {
                after_success(app, &c, job, r.output.as_deref().unwrap_or(""));
            }
            if job.kind == "agent_run" {
                issues::finish_run(&c, job, if ok { "succeeded" } else { "failed" });
            }
            if job.source == "auto" {
                autopilots::finished(&c, job, ok);
            }
            return;
        }
        Crashed(e, _) if attempts < 2 && job.kind != "studio" && job.kind != "agent_run" => {
            let _ = c.execute("UPDATE jobs SET state='queued', error=?1 WHERE id=?2 AND state='running'", params![e, job.id]);
            db::event(&c, Some(job.id), "retry", &e);
            return;
        }
        // A studio run that hit the wall keeps whatever it had published to outputs/ (v4.6): the
        // workspace is about to be deleted, so salvage the partial cut instead of losing the run.
        Crashed(e, r) if job.kind == "agent_run" && r.timed_out => {
            let names = studio::collect(&app.data, &c, job.id, &studio::workspace(job.id));
            if names.is_empty() {
                ("failed", format!("{e}. Try again with a longer Studio time limit in Settings, or pick a stronger model."))
            } else {
                db::event(&c, Some(job.id), "deliverables", &names.join(", "));
                ("failed", format!("{e}; the files it had finished are saved (partial). Try again with a longer Studio time limit in Settings, or pick a stronger model."))
            }
        }
        Crashed(e, _) => ("failed", e),
    };
    let reason = (state == "failed").then(|| runner::failure_reason(&msg));
    let _ = c.execute("UPDATE jobs SET state=?1, finished_at=?2, error=?3, failure_reason=?4 WHERE id=?5 AND state='running'", params![state, now, msg, reason, job.id]);
    db::event(&c, Some(job.id), state, &msg);
    if job.kind == "agent_run" {
        issues::finish_run(&c, job, state);
    }
    if job.source == "auto" {
        autopilots::finished(&c, job, state == "succeeded");
    }
    app.publish("job", Some(job.id), serde_json::json!({"state": state}));
    if let Some(iid) = job.issue_id {
        if let Ok(Some(i)) = db::get_issue(&c, iid) {
            app.publish("issue", Some(iid), serde_json::json!({"status": i.status, "run_state": "none"}));
        }
    }
}

/// Chat replies become proposal cards; creatives become PNGs.
fn after_success(app: &App, c: &rusqlite::Connection, job: &db::Job, output: &str) {
    match job.kind.as_str() {
        "chat" => {
            let (props, errs) = chat::parse_proposals(output);
            for p in props {
                let payload = match &p {
                    chat::Proposal::Research { query } => serde_json::json!({"query": query}),
                    chat::Proposal::Read { slug, args } => serde_json::json!({"slug": slug, "args": args}),
                    chat::Proposal::Post { platform, text, title, subreddit, creative_job_id } => {
                        serde_json::json!({"platform": platform, "text": text, "title": title, "subreddit": subreddit, "creative_job_id": creative_job_id})
                    }
                    chat::Proposal::Memory { text } => serde_json::json!({"text": text}),
                    chat::Proposal::Creative { brief } => serde_json::json!({"brief": brief}),
                    chat::Proposal::Studio { brief } => serde_json::json!({"brief": brief}),
                    chat::Proposal::CreateIssue { title, description, agent_slug } => serde_json::json!({"title": title, "description": description, "agent_slug": agent_slug}),
                };
                let _ = c.execute(
                    "INSERT INTO proposals(thread_id,job_id,kind,payload,created_at) VALUES(?1,?2,?3,?4,?5)",
                    params![job.thread_id.unwrap_or(0), job.id, p.kind(), payload.to_string(), db::now()],
                );
            }
            for e in errs {
                db::event(c, Some(job.id), "proposal_rejected", &e);
            }
        }
        // A workspace agent run may legitimately write no files (spec §2.4); any it did write are kept.
        "agent_run" => {
            if job.profile.as_deref() == Some("workspace") {
                let names = studio::collect(&app.data, c, job.id, &studio::workspace(job.id));
                if !names.is_empty() {
                    db::event(c, Some(job.id), "deliverables", &names.join(", "));
                }
            }
        }
        "creative" => {
            let res = chat::extract_svg(output)
                .ok_or_else(|| "no <svg> in the reply".to_string())
                .and_then(|svg| chat::render_png(svg, &actions::creative_path(&app.data, job.id)));
            if let Err(e) = res {
                let _ = c.execute("UPDATE jobs SET state='failed', error=?1 WHERE id=?2", params![format!("creative: {e}"), job.id]);
                db::event(c, Some(job.id), "failed", &format!("creative: {e}"));
            }
        }
        _ => {}
    }
}

/// Model names only: no leading dash, so a setting can never become a CLI flag.
/// Why a finished run failed. Claude Code can report `is_error` with subtype "success" (an expired login, for example):
/// then its result text is the real reason, not the subtype (work review finding 7).
pub fn error_text(r: &runner::RunResult) -> String {
    // The CLI's own message (the result) explains failures best; the subtype is the fallback.
    match r.output.as_deref().map(str::trim).filter(|o| !o.is_empty()) {
        Some(o) => o.chars().take(400).collect(),
        None => format!("agent error: {}", if r.subtype.is_empty() { "unknown" } else { &r.subtype }),
    }
}

/// A value passed as one CLI argument: no leading dash, no spaces or shell-ish characters.
pub fn safe_arg(s: &str) -> bool {
    !s.is_empty() && s.len() <= 120 && !s.starts_with('-') && s.chars().all(|c| c.is_ascii_alphanumeric() || "/._:-".contains(c))
}

/// A model a job may run on: a Claude name, or an OpenCode `provider/model` (spec v4.5).
pub fn model_arg(m: &str) -> bool {
    valid_model(m) || (m.contains('/') && safe_arg(m))
}

/// The `claude --effort` levels (Claude Code 2.1.333); anything else is refused.
pub fn valid_effort(e: &str) -> bool {
    matches!(e, "low" | "medium" | "high" | "xhigh" | "max")
}

pub fn valid_model(m: &str) -> bool {
    !m.is_empty() && m.len() <= 40 && m.starts_with(|ch: char| ch.is_ascii_lowercase() || ch.is_ascii_digit()) && m.chars().all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == '.' || ch == '-')
}

#[cfg(test)]
mod tests {
    #[test]
    fn pick_conditions_gate_by_the_jobs_own_engine() {
        // Under a Claude rate limit, only jobs whose own model is an OpenCode id run (spec v4.6 §6).
        assert!(super::pick_cond(true).contains("model LIKE '%/%'"));
        assert!(!super::pick_cond(true).contains("source='user'"), "an OpenCode auto job is not Claude's to block");
        // Under the weekly-usage gate, user jobs only, as before.
        assert!(super::pick_cond(false).contains("source='user'") && !super::pick_cond(false).contains("LIKE"));
    }

    #[test]
    fn error_text_prefers_the_result_when_subtype_says_success() {
        let r = crate::runner::RunResult { is_error: true, subtype: "success".into(), output: Some("Failed to authenticate: run claude auth login".into()), ..Default::default() };
        assert_eq!(crate::error_text(&r), "Failed to authenticate: run claude auth login");
        let m = crate::runner::RunResult { is_error: true, subtype: "error_max_turns".into(), output: None, ..Default::default() };
        assert_eq!(crate::error_text(&m), "agent error: error_max_turns");
    }

    #[test]
    fn model_names() {
        assert!(super::valid_model("sonnet") && super::valid_model("claude-opus-5-5"));
        assert!(!super::valid_model("--dangerously-skip-permissions") && !super::valid_model("a b") && !super::valid_model(""));
        assert!(super::model_arg("testprov/test-free") && super::model_arg("openrouter/anthropic/claude-sonnet-5.5"));
        assert!(!super::model_arg("--danger") && !super::model_arg("a b/c"));
    }
}
