use rusqlite::{Connection, OptionalExtension, params};
use serde::Serialize;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

pub type Db = Arc<Mutex<Connection>>;

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS jobs(
  id INTEGER PRIMARY KEY,
  source TEXT NOT NULL,            -- user | auto
  kind TEXT NOT NULL,              -- task | brief | research | drafts
  topic TEXT,
  title TEXT NOT NULL,
  prompt TEXT NOT NULL DEFAULT '',
  priority INTEGER NOT NULL,
  state TEXT NOT NULL DEFAULT 'queued',
  created_at INTEGER NOT NULL,
  started_at INTEGER,
  finished_at INTEGER,
  attempts INTEGER NOT NULL DEFAULT 0,
  error TEXT,
  output TEXT,
  session_id TEXT,
  num_turns INTEGER,
  cost_usd REAL,
  score INTEGER,
  score_reason TEXT,
  score_note TEXT,
  scored_at INTEGER
);
CREATE INDEX IF NOT EXISTS jobs_state ON jobs(state, priority, id);
CREATE TABLE IF NOT EXISTS events(
  id INTEGER PRIMARY KEY, ts INTEGER NOT NULL, job_id INTEGER, kind TEXT NOT NULL, message TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS settings(key TEXT PRIMARY KEY, value TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS topics(name TEXT PRIMARY KEY, paused INTEGER NOT NULL DEFAULT 0, since INTEGER NOT NULL DEFAULT 0);
CREATE TABLE IF NOT EXISTS actions(
  id INTEGER PRIMARY KEY, job_id INTEGER, platform TEXT NOT NULL, text TEXT NOT NULL, title TEXT, subreddit TEXT,
  run_at INTEGER NOT NULL,
  state TEXT NOT NULL DEFAULT 'scheduled', -- scheduled|executing|done|failed|cancelled|missed|unknown
  result TEXT, error TEXT, created_at INTEGER NOT NULL, executed_at INTEGER);
CREATE TABLE IF NOT EXISTS threads(id INTEGER PRIMARY KEY, title TEXT NOT NULL, created_at INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS proposals(
  id INTEGER PRIMARY KEY, thread_id INTEGER NOT NULL, job_id INTEGER NOT NULL, kind TEXT NOT NULL, payload TEXT NOT NULL,
  state TEXT NOT NULL DEFAULT 'pending', -- pending|accepted|dismissed|failed
  result_job_id INTEGER, error TEXT, created_at INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS tools(
  slug TEXT PRIMARY KEY, toolkit TEXT NOT NULL, name TEXT NOT NULL, description TEXT NOT NULL, tags TEXT NOT NULL,
  perm TEXT NOT NULL DEFAULT 'blocked', -- blocked|allowed (allowed only for readOnlyHint)
  updated_at INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS opportunities(
  id INTEGER PRIMARY KEY, job_id INTEGER, title TEXT NOT NULL,
  status TEXT NOT NULL DEFAULT 'new', -- new|validating|validated|dropped
  notes TEXT NOT NULL DEFAULT '', created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS deliverables(
  id INTEGER PRIMARY KEY AUTOINCREMENT, job_id INTEGER NOT NULL, name TEXT NOT NULL, mime TEXT NOT NULL,
  size INTEGER NOT NULL, file TEXT NOT NULL DEFAULT '', created_at INTEGER NOT NULL);
CREATE INDEX IF NOT EXISTS deliverables_job ON deliverables(job_id);
-- v5 phase 1: issues, agents and comments.
CREATE TABLE IF NOT EXISTS issues(
  id INTEGER PRIMARY KEY AUTOINCREMENT, title TEXT NOT NULL, description TEXT NOT NULL DEFAULT '',
  status TEXT NOT NULL DEFAULT 'todo', priority TEXT NOT NULL DEFAULT 'none',
  assignee_agent INTEGER,                 -- NULL = you
  private INTEGER NOT NULL DEFAULT 0,
  thread_id INTEGER,                      -- the chat thread whose card created it
  created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL);
CREATE INDEX IF NOT EXISTS issues_status ON issues(status, id);
CREATE TABLE IF NOT EXISTS agents(
  id INTEGER PRIMARY KEY AUTOINCREMENT, slug TEXT NOT NULL UNIQUE, name TEXT NOT NULL, emoji TEXT NOT NULL DEFAULT '',
  instructions TEXT NOT NULL DEFAULT '', model TEXT, effort TEXT, skills TEXT NOT NULL DEFAULT '[]',
  profile TEXT NOT NULL DEFAULT 'none', private_context INTEGER NOT NULL DEFAULT 0,
  builtin INTEGER NOT NULL DEFAULT 0, created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS comments(
  id INTEGER PRIMARY KEY, issue_id INTEGER NOT NULL, body TEXT NOT NULL,
  attachments TEXT NOT NULL DEFAULT '[]', created_at INTEGER NOT NULL,
  source TEXT NOT NULL DEFAULT 'author', author_run_id INTEGER);
CREATE INDEX IF NOT EXISTS comments_issue ON comments(issue_id);
-- v5 phase 2: autopilots and the per-run agent tokens (pos CLI).
CREATE TABLE IF NOT EXISTS autopilots(
  id INTEGER PRIMARY KEY AUTOINCREMENT, kind TEXT NOT NULL UNIQUE, agent_id INTEGER,
  every_days INTEGER NOT NULL DEFAULT 7, hour INTEGER NOT NULL DEFAULT 8,
  enabled INTEGER NOT NULL DEFAULT 1, next_at INTEGER NOT NULL,
  fail_streak INTEGER NOT NULL DEFAULT 0, last_run_id INTEGER, paused_reason TEXT,
  created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS projects(
  id INTEGER PRIMARY KEY AUTOINCREMENT, slug TEXT NOT NULL UNIQUE, name TEXT NOT NULL,
  source TEXT NOT NULL, kind TEXT NOT NULL DEFAULT 'local', default_branch TEXT,
  last_snapshot_at INTEGER, last_sha TEXT, refreshing INTEGER NOT NULL DEFAULT 0,
  created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS run_tokens(
  id INTEGER PRIMARY KEY AUTOINCREMENT, job_id INTEGER NOT NULL, issue_id INTEGER NOT NULL,
  token_sha256 TEXT NOT NULL, calls INTEGER NOT NULL DEFAULT 0, bytes INTEGER NOT NULL DEFAULT 0,
  chars INTEGER NOT NULL DEFAULT 0, created_at INTEGER NOT NULL);
CREATE INDEX IF NOT EXISTS run_tokens_job ON run_tokens(job_id);
";

/// Migration v4 (additive): labels, their links, and saved views. One copy, executed by v1's
/// baseline and by the v4 step, so a fresh install and an upgrade cannot drift.
pub const V4_SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS labels(
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  name TEXT NOT NULL,
  name_key TEXT NOT NULL UNIQUE,
  color TEXT NOT NULL DEFAULT 'gray'
    CHECK(color IN ('gray','red','orange','yellow','green','blue','purple','pink')),
  created_at INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS issue_labels(
  issue_id INTEGER NOT NULL REFERENCES issues(id) ON DELETE CASCADE,
  label_id INTEGER NOT NULL REFERENCES labels(id) ON DELETE CASCADE,
  PRIMARY KEY(issue_id, label_id));
CREATE INDEX IF NOT EXISTS issue_labels_label ON issue_labels(label_id);
CREATE TABLE IF NOT EXISTS views(
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  name TEXT NOT NULL,
  query TEXT NOT NULL,
  mode TEXT NOT NULL DEFAULT 'list' CHECK(mode IN ('list','board')),
  position INTEGER NOT NULL DEFAULT 0,
  created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL);
";

/// Migration v6 (additive): squads, the agents' squad link, and the local member roster.
pub const V6_SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS squads(
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  name TEXT NOT NULL,
  name_key TEXT NOT NULL UNIQUE,
  description TEXT NOT NULL DEFAULT '',
  created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS members(
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  name TEXT NOT NULL,
  role TEXT NOT NULL DEFAULT '',
  email TEXT NOT NULL DEFAULT '',
  notes TEXT NOT NULL DEFAULT '',
  created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL);
";

/// User-editable settings with defaults. Values are stored as text.
pub const SETTINGS: &[(&str, &str)] = &[
    ("weekly_threshold", "30"),
    ("daily_auto_budget", "6"),
    ("inbox_cap", "5"),
    ("brief_hour", "8"),
    ("projects_root", ""), // empty = ~/Projects
    ("post_late_hours", "6"),
    ("model", "sonnet"),
    // Folder of the author's local kokoro-tts project, used by studio narration (empty = no narration).
    ("kokoro_dir", ""),
    // How long a studio run may take, in minutes (v4.6 fix: a 30 s narrated promo outgrew 45).
    ("studio_timeout", "90"),
    // Agent runs per issue and per agent in a rolling 24 hours (v5 mentions/web). A stored 0 or junk
    // clamps to 1, so the cap can never be disabled by accident.
    ("runs_per_issue_day", "6"),
    ("runs_per_agent_day", "30"),
    // Cadence per job kind in days; 0 disables it. For the brief any value above 0 means daily.
    ("every.brief", "1"),
    ("every.weekly_review", "7"),
    ("every.eng_review", "7"),
    ("every.drafts", "3"),
    ("every.github_profile", "14"),
    ("every.career", "14"),
    ("every.ideas", "7"),
    ("every.research", "7"),
];

// ---- v5 versioned migration ----
//
// `user_version` holds the schema version. Every step is one `BEGIN IMMEDIATE` around the whole
// run, with the version re-read inside it, so two processes can never apply a step twice. Only
// `open_owner` migrates; everything else uses `open_checked` and refuses an unknown version.

pub enum Step {
    Sql(&'static str),
    Fn(fn(&Connection) -> rusqlite::Result<()>),
}

/// (version, step, touches data). Versions are strictly increasing from 1.
pub const MIGRATIONS: &[(i64, Step, bool)] = &[
    (1, Step::Fn(v1), true),
    (2, Step::Fn(v2), true),
    (3, Step::Fn(v3), false),
    (4, Step::Fn(v4), false),
    (5, Step::Fn(v5), false),
    (6, Step::Fn(v6), false),
];

pub fn target_version() -> i64 {
    MIGRATIONS.last().map(|m| m.0).unwrap_or(0)
}

fn pragmas(c: &Connection) {
    // Foreign keys are off by default in SQLite; labels-only links should never dangle.
    let _ = c.execute_batch("PRAGMA journal_mode=WAL; PRAGMA busy_timeout=30000; PRAGMA foreign_keys=ON;");
}

fn version(c: &Connection) -> i64 {
    c.query_row("PRAGMA user_version", [], |r| r.get(0)).unwrap_or(0)
}

fn has_tables(c: &Connection) -> bool {
    c.query_row("SELECT count(*) FROM sqlite_master WHERE type='table'", [], |r| r.get::<_, i64>(0)).map(|n| n > 0).unwrap_or(false)
}

/// Adds a column only when the table does not have it yet.
fn add_column(c: &Connection, table: &str, column: &str, decl: &str) -> rusqlite::Result<()> {
    let exists = c
        .prepare(&format!("PRAGMA table_info({table})"))
        .and_then(|mut st| st.query_map([], |r| r.get::<_, String>(1)).and_then(|cols| cols.collect::<Result<Vec<_>, _>>()))
        .map(|cols| cols.iter().any(|x| x == column))
        .unwrap_or(false);
    if !exists {
        c.execute_batch(&format!("ALTER TABLE {table} ADD COLUMN {column} {decl};"))?;
    }
    Ok(())
}

/// v1: the schema (frozen here) plus every pre-v5 column and the idempotent seeds.
fn v1(c: &Connection) -> rusqlite::Result<()> {
    c.execute_batch(SCHEMA)?;
    c.execute_batch(V4_SCHEMA)?;
    c.execute_batch(V6_SCHEMA)?;
    for (table, column, decl) in [
        ("jobs", "thread_id", "INTEGER"),
        ("actions", "creative_job_id", "INTEGER"),
        ("jobs", "sent_prompt", "TEXT"),
        ("jobs", "dismissed_at", "INTEGER"),
        ("proposals", "reason", "TEXT"),
        ("jobs", "model", "TEXT"),
        ("jobs", "effort", "TEXT"),
        ("jobs", "attachments", "TEXT"),
        ("actions", "deliverable_id", "INTEGER"),
        ("actions", "kind", "TEXT"),
        ("actions", "step", "TEXT"),
        ("actions", "owner_urn", "TEXT"),
        ("jobs", "issue_id", "INTEGER"),
        ("jobs", "agent_id", "INTEGER"),
        ("jobs", "profile", "TEXT"),
        ("jobs", "private_context", "INTEGER"),
        ("jobs", "prev_status", "TEXT"),
        ("jobs", "failure_reason", "TEXT"),
        ("comments", "source", "TEXT NOT NULL DEFAULT 'author'"),
        ("comments", "author_run_id", "INTEGER"),
        ("jobs", "autopilot_id", "INTEGER"),
        ("jobs", "not_before", "INTEGER"),
        ("jobs", "scheduled_fingerprint", "TEXT"),
        ("events", "issue_id", "INTEGER"),
        ("jobs", "project_id", "INTEGER"),
        ("issues", "project_id", "INTEGER"),
        ("issues", "opportunity_id", "INTEGER"),
        ("opportunities", "issue_id", "INTEGER"),
        ("autopilots", "project_id", "INTEGER"),
        ("agents", "squad_id", "INTEGER REFERENCES squads(id) ON DELETE SET NULL"),
    ] {
        add_column(c, table, column, decl)?;
    }
    let _ = c.execute("CREATE INDEX IF NOT EXISTS jobs_issue ON jobs(issue_id)", []);
    // The built-in agents.
    let now = now();
    let _ = c.execute(
        "INSERT OR IGNORE INTO agents(slug,name,emoji,instructions,model,effort,skills,profile,private_context,builtin,created_at,updated_at)
         VALUES('chief','Chief of staff','',?,NULL,NULL,'[]','none',1,1,?,?)",
        params![CHIEF_INSTRUCTIONS, now, now],
    )?;
    let _ = c.execute(
        "INSERT OR IGNORE INTO agents(slug,name,emoji,instructions,model,effort,skills,profile,private_context,builtin,created_at,updated_at)
         VALUES('studio','Studio','🎬',?,NULL,NULL,'[\"*\"]','workspace',0,1,?,?)",
        params![STUDIO_INSTRUCTIONS, now, now],
    )?;
    // The autopilots, once. A database with history seeds them disabled: a restore must not
    // silently re-enable autonomous work.
    let seeded: String = c.query_row("SELECT value FROM settings WHERE key='autopilots_seeded'", [], |r| r.get(0)).unwrap_or_default();
    if seeded.is_empty() {
        let jobs: i64 = c.query_row("SELECT count(*) FROM jobs", [], |r| r.get(0)).unwrap_or(0);
        let hour = setting_i64(c, "brief_hour").clamp(0, 23);
        for (i, kind) in ["brief", "weekly_review", "eng_review", "drafts", "github_profile", "career", "ideas", "research"].iter().enumerate() {
            let e: i64 = setting(c, &format!("every.{kind}")).trim().parse().unwrap_or(0);
            let next = if *kind == "brief" { next_brief_slot(now, hour) } else { now + e.max(1) * 86400 + i as i64 * 86400 };
            let enabled = if jobs > 0 { 0 } else { (e > 0) as i64 };
            let _ = c.execute(
                "INSERT OR IGNORE INTO autopilots(kind,every_days,hour,enabled,next_at,created_at,updated_at) VALUES(?1,?2,?3,?4,?5,?6,?6)",
                params![kind, e, hour, enabled, next, now],
            );
        }
        let _ = set_setting(c, "autopilots_seeded", "1");
        event(c, None, "migrated", "seeded the autopilots");
    }
    Ok(())
}

/// v2: the action-kind backfill (data), moved out of v1 so a pre-backfill restore still gets it.
fn v2(c: &Connection) -> rusqlite::Result<()> {
    c.execute("UPDATE actions SET kind='image' WHERE kind IS NULL AND (deliverable_id IS NOT NULL OR creative_job_id IS NOT NULL)", [])?;
    c.execute("UPDATE actions SET kind='text' WHERE kind IS NULL", [])?;
    Ok(())
}

pub const CHIEF_INSTRUCTIONS: &str = "You are the author's chief of staff. Turn rough asks into clear, small issues with a concrete outcome. You have no tools: work only from what you are given.";
pub const STUDIO_INSTRUCTIONS: &str = "You are the author's studio agent. Work only inside your working folder, follow BRIEF.md, and use your skills to make the files the brief asks for.";

/// The next local occurrence of `hour` (the brief slot), or tomorrow when it has passed.
fn next_brief_slot(now: i64, hour: i64) -> i64 {
    use chrono::{Datelike, Local, TimeZone};
    let Some(dt) = Local.timestamp_opt(now, 0).single() else { return now + 3600 };
    let Some(today) = Local.with_ymd_and_hms(dt.year(), dt.month(), dt.day(), hour.clamp(0, 23) as u32, 0, 0).single() else { return now + 3600 };
    if today.timestamp() > now { today.timestamp() } else { today.timestamp() + 86400 }
}

/// v3: projects and the columns that link an issue, a run, an autopilot and an opportunity to one.
/// Schema-only (the objects are also in v1's baseline), so it takes no backup.
fn v3(c: &Connection) -> rusqlite::Result<()> {
    c.execute_batch(SCHEMA)?;
    for (table, column, decl) in [
        ("jobs", "project_id", "INTEGER"),
        ("issues", "project_id", "INTEGER"),
        ("issues", "opportunity_id", "INTEGER"),
        ("opportunities", "issue_id", "INTEGER"),
        ("autopilots", "project_id", "INTEGER"),
    ] {
        add_column(c, table, column, decl)?;
    }
    Ok(())
}

/// v6: squads, the agents' squad link and the local member roster (schema only; also in v1).
fn v6(c: &Connection) -> rusqlite::Result<()> {
    c.execute_batch(V6_SCHEMA)?;
    add_column(c, "agents", "squad_id", "INTEGER REFERENCES squads(id) ON DELETE SET NULL")
}

/// v5: a due-time lower bound and the brief fingerprint captured when a run is scheduled.
fn v5(c: &Connection) -> rusqlite::Result<()> {
    add_column(c, "jobs", "not_before", "INTEGER")?;
    add_column(c, "jobs", "scheduled_fingerprint", "TEXT")?;
    Ok(())
}

/// v4: labels, issue labels and saved views (schema only; also in v1's baseline).
fn v4(c: &Connection) -> rusqlite::Result<()> {
    c.execute_batch(V4_SCHEMA)
}

/// A rollback-safe unit on the shared connection. A bare BEGIN that returns early would leave the
/// one long-lived connection inside a transaction, silently losing every later write; a savepoint
/// rolls back on any error and releases on success.
pub fn tx<T>(c: &Connection, f: impl FnOnce(&Connection) -> Result<T, String>) -> Result<T, String> {
    c.execute_batch("SAVEPOINT pos_tx").map_err(|e| e.to_string())?;
    match f(c) {
        Ok(v) => {
            c.execute_batch("RELEASE pos_tx").map_err(|e| e.to_string())?;
            Ok(v)
        }
        Err(e) => {
            let _ = c.execute_batch("ROLLBACK TO pos_tx; RELEASE pos_tx");
            Err(e)
        }
    }
}

/// Runs the steps above `from`. The caller holds the write transaction.
fn apply(c: &Connection, from: i64) -> rusqlite::Result<()> {
    for (v, step, _) in MIGRATIONS {
        if *v <= from {
            continue;
        }
        match step {
            Step::Sql(sql) => c.execute_batch(sql)?,
            Step::Fn(f) => f(c)?,
        }
        c.execute_batch(&format!("PRAGMA user_version = {v};"))?;
    }
    Ok(())
}

fn chmod_private(path: &Path) {
    let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600));
}

/// The data folder holds the DB and its private content: 0700, and the DB files 0600.
fn secure(data: &Path) {
    let _ = std::fs::set_permissions(data, std::fs::Permissions::from_mode(0o700));
    for f in ["posd.db", "posd.db-wal", "posd.db-shm", "posd.db-journal"] {
        let p = data.join(f);
        if p.exists() {
            chmod_private(&p);
        }
    }
}

/// The project a row names, when it still exists.
pub fn project(c: &Connection, id: i64) -> rusqlite::Result<Option<crate::projects::Project>> {
    crate::projects::get(c, id)
}

/// Reads `user_version` without writing, for the API and tests.
pub fn schema_version(c: &Connection) -> (i64, i64) {
    (version(c), target_version())
}

/// The owner connection: migrates under the write lock, after a `VACUUM INTO` backup. Used once at
/// startup and by `posd add`/`posd restore`; everything else uses `open_checked`.
pub fn open_owner(path: &Path) -> Result<Connection, String> {
    let data = path.parent().unwrap_or(Path::new("."));
    std::fs::create_dir_all(data).map_err(|e| format!("cannot create the data folder: {e}"))?;
    let c = Connection::open(path).map_err(|e| format!("cannot open the database: {e}"))?;
    pragmas(&c);
    let v = version(&c);
    let target = target_version();
    if v > target {
        return Err(format!("This database was written by a newer Personal OS (v{v}); update the app or run `posd restore <backup>`."));
    }
    if v == target {
        secure(data);
        return Ok(c);
    }
    let fresh = !has_tables(&c);
    // Back up before the first step that actually rewrites data. An additive step (v3) needs none.
    if !fresh && MIGRATIONS.iter().any(|(vv, _, data)| *vv > v && *data) {
        backup(path, v, target)?;
    }
    // One write transaction for the whole run; the version is re-read inside it so a process that
    // raced us applies nothing twice.
    c.execute_batch("BEGIN IMMEDIATE").map_err(|e| format!("cannot lock the database: {e}"))?;
    let now_v = version(&c);
    if now_v >= target {
        let _ = c.execute_batch("ROLLBACK");
        secure(data);
        return Ok(c);
    }
    // A fresh install jumps to the target (never replays old data steps); a legacy one runs all.
    let steps: Vec<&(i64, Step, bool)> = if fresh { MIGRATIONS.iter().take(1).collect() } else { MIGRATIONS.iter().filter(|(vv, _, _)| *vv > now_v).collect() };
    let mut failed: Option<rusqlite::Error> = None;
    for (vv, step, _) in steps {
        let r = match step {
            Step::Sql(sql) => c.execute_batch(sql),
            Step::Fn(f) => f(&c),
        };
        match r {
            Ok(()) => {
                let _ = c.execute_batch(&format!("PRAGMA user_version = {vv};"));
            }
            Err(e) => {
                failed = Some(e);
                break;
            }
        }
    }
    match failed {
        None => {
            if fresh {
                let _ = c.execute_batch(&format!("PRAGMA user_version = {};", target_version()));
            }
            let _ = c.execute_batch("COMMIT");
            event(&c, None, "migrated", &format!("database now v{}", target_version()));
            clear_attempts(path);
            secure(data);
            Ok(c)
        }
        Some(e) => {
            let _ = c.execute_batch("ROLLBACK");
            let _ = std::fs::write(data.join("last-error"), format!("migration failed: {e}"));
            Err(format!("migration failed: {e}; the database was left unchanged"))
        }
    }
}

/// Opens without migrating; refuses a version it does not know.
pub fn open_checked(path: &Path) -> Result<Connection, String> {
    let c = Connection::open(path).map_err(|e| format!("cannot open the database: {e}"))?;
    pragmas(&c);
    let (v, target) = schema_version(&c);
    if v != target {
        return Err(format!("the database is at v{v}, this build needs v{target}; start posd to migrate it"));
    }
    Ok(c)
}

/// A consistent copy of the source before a data step. `VACUUM INTO` reads through the pager, so
/// committed WAL frames are included; the copy is a plain file.
fn backup(path: &Path, from: i64, to: i64) -> Result<PathBuf, String> {
    let data = path.parent().unwrap_or(Path::new("."));
    let dir = data.join("backups");
    std::fs::create_dir_all(&dir).map_err(|e| format!("cannot create the backup folder: {e}"))?;
    let _ = std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700));
    prune(&dir, 3);
    // Three failed attempts for this version pair: refuse instead of a copy every restart.
    let attempt = dir.join(format!(".attempts-v{from}-to-v{to}"));
    let n: i64 = std::fs::read_to_string(&attempt).ok().and_then(|s| s.trim().parse().ok()).unwrap_or(0);
    if n >= 3 {
        return Err(format!("the migration to v{to} failed {n} times; look at the backups in {}", dir.display()));
    }
    let _ = std::fs::write(&attempt, (n + 1).to_string());
    // A verified copy for the same pair is reused.
    let prefix = format!("posd-");
    if let Ok(rd) = std::fs::read_dir(&dir) {
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().to_string();
            if name.starts_with(&prefix) && name.contains(&format!("-v{from}-to-v{to}.db")) {
                // A real copy of this version, not a lazy open of any file.
                let ok = Connection::open(e.path())
                    .and_then(|b| b.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0)))
                    .map(|v| v == from)
                    .unwrap_or(false);
                if ok {
                    return Ok(e.path());
                }
            }
        }
    }
    // The source must be readable.
    let ro = Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY).map_err(|e| format!("cannot read the database for a backup: {e}"))?;
    if ro.query_row("PRAGMA quick_check(1)", [], |r| r.get::<_, String>(0)).map(|s| s != "ok").unwrap_or(true) {
        return Err("the database did not pass its integrity check; nothing was migrated".into());
    }
    let ms = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0);
    let dest = dir.join(format!("posd-{ms}-v{from}-to-v{to}.db"));
    let _ = std::fs::remove_file(&dest);
    // Pre-create 0600 so VACUUM INTO cannot make it world-readable.
    std::fs::File::create(&dest).and_then(|f| f.set_permissions(std::fs::Permissions::from_mode(0o600))).map_err(|e| format!("cannot create the backup: {e}"))?;
    ro.execute("VACUUM INTO ?1", [dest.to_string_lossy().to_string()]).map_err(|e| format!("the backup failed: {e}; nothing was migrated"))?;
    let check = Connection::open(&dest).map_err(|e| format!("the backup cannot be opened: {e}"))?;
    if check.query_row("PRAGMA integrity_check(1)", [], |r| r.get::<_, String>(0)).map(|s| s != "ok").unwrap_or(true) {
        let _ = std::fs::remove_file(&dest);
        return Err("the backup failed its integrity check; nothing was migrated".into());
    }
    Ok(dest)
}

fn clear_attempts(path: &Path) {
    if let Some(dir) = path.parent() {
        if let Ok(rd) = std::fs::read_dir(dir.join("backups")) {
            for e in rd.flatten() {
                if e.file_name().to_string_lossy().starts_with(".attempts") {
                    let _ = std::fs::remove_file(e.path());
                }
            }
        }
    }
}

fn prune(dir: &Path, keep: usize) {
    let mut files: Vec<_> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().starts_with("posd-") && e.file_name().to_string_lossy().ends_with(".db"))
        .map(|e| e.path())
        .collect();
    files.sort();
    while files.len() > keep {
        let _ = std::fs::remove_file(files.remove(0));
    }
}

pub fn now() -> i64 {
    chrono::Utc::now().timestamp()
}

#[derive(Serialize, Clone, Debug)]
pub struct Job {
    pub id: i64,
    pub source: String,
    pub kind: String,
    pub topic: Option<String>,
    pub title: String,
    pub prompt: String,
    pub priority: i64,
    pub state: String,
    pub created_at: i64,
    pub started_at: Option<i64>,
    pub finished_at: Option<i64>,
    pub attempts: i64,
    pub error: Option<String>,
    pub output: Option<String>,
    pub session_id: Option<String>,
    pub num_turns: Option<i64>,
    pub cost_usd: Option<f64>,
    pub score: Option<i64>,
    pub score_reason: Option<String>,
    pub score_note: Option<String>,
    pub scored_at: Option<i64>,
    pub thread_id: Option<i64>,
    pub sent_prompt: Option<String>,
    pub dismissed_at: Option<i64>,
    pub model: Option<String>,
    pub effort: Option<String>,
    pub attachments: Option<String>,
    /// v5: the issue this run belongs to, the agent, and the permissions copied at queue time.
    pub issue_id: Option<i64>,
    pub agent_id: Option<i64>,
    pub profile: Option<String>,
    pub private_context: Option<i64>,
    pub prev_status: Option<String>,
    pub failure_reason: Option<String>,
    /// v5 phase 2: the autopilot that caused this auto run, when one did.
    pub autopilot_id: Option<i64>,
    /// v5 projects: the project this run works on, copied at enqueue.
    pub project_id: Option<i64>,
    /// v5 wakeups: the run may not start before this epoch second (None = due now).
    pub not_before: Option<i64>,
    /// v5 wakeups: the issue fingerprint at scheduling time; a later edit fails the run closed.
    pub scheduled_fingerprint: Option<String>,
}

pub const JOB_COLS: &str = "id,source,kind,topic,title,prompt,priority,state,created_at,started_at,finished_at,attempts,error,output,session_id,num_turns,cost_usd,score,score_reason,score_note,scored_at,thread_id,sent_prompt,dismissed_at,model,effort,attachments,issue_id,agent_id,profile,private_context,prev_status,failure_reason,autopilot_id,project_id,not_before,scheduled_fingerprint";

pub fn row_job(r: &rusqlite::Row) -> rusqlite::Result<Job> {
    Ok(Job {
        id: r.get(0)?,
        source: r.get(1)?,
        kind: r.get(2)?,
        topic: r.get(3)?,
        title: r.get(4)?,
        prompt: r.get(5)?,
        priority: r.get(6)?,
        state: r.get(7)?,
        created_at: r.get(8)?,
        started_at: r.get(9)?,
        finished_at: r.get(10)?,
        attempts: r.get(11)?,
        error: r.get(12)?,
        output: r.get(13)?,
        session_id: r.get(14)?,
        num_turns: r.get(15)?,
        cost_usd: r.get(16)?,
        score: r.get(17)?,
        score_reason: r.get(18)?,
        score_note: r.get(19)?,
        scored_at: r.get(20)?,
        thread_id: r.get(21)?,
        sent_prompt: r.get(22)?,
        dismissed_at: r.get(23)?,
        model: r.get(24)?,
        effort: r.get(25)?,
        attachments: r.get(26)?,
        issue_id: r.get(27)?,
        agent_id: r.get(28)?,
        profile: r.get(29)?,
        private_context: r.get(30)?,
        prev_status: r.get(31)?,
        failure_reason: r.get(32)?,
        autopilot_id: r.get(33)?,
        project_id: r.get(34)?,
        not_before: r.get(35)?,
        scheduled_fingerprint: r.get(36)?,
    })
}

pub fn jobs_where(c: &Connection, cond: &str, p: impl rusqlite::Params) -> rusqlite::Result<Vec<Job>> {
    let mut st = c.prepare(&format!("SELECT {JOB_COLS} FROM jobs WHERE {cond}"))?;
    st.query_map(p, row_job)?.collect()
}

pub fn get_job(c: &Connection, id: i64) -> rusqlite::Result<Option<Job>> {
    Ok(jobs_where(c, "id=?1", [id])?.into_iter().next())
}

/// v5: an event tied to an issue as well as the run that caused it.
pub fn issue_event(c: &Connection, issue_id: i64, job_id: Option<i64>, kind: &str, msg: &str) {
    let _ = c.execute("INSERT INTO events(ts,job_id,kind,message,issue_id) VALUES(?1,?2,?3,?4,?5)", params![now(), job_id, kind, msg, issue_id]);
}

#[derive(Serialize, Clone, Debug)]
pub struct Agent {
    pub id: i64,
    pub slug: String,
    pub name: String,
    pub emoji: String,
    pub instructions: String,
    pub model: Option<String>,
    pub effort: Option<String>,
    /// JSON list of skill slugs; `["*"]` means every enabled skill.
    pub skills: String,
    /// "none" or "workspace".
    pub profile: String,
    pub private_context: i64,
    pub builtin: i64,
    /// v6 squads: the agent's squad, when it is in one.
    pub squad_id: Option<i64>,
    pub created_at: i64,
    pub updated_at: i64,
}

pub const AGENT_COLS: &str = "id,slug,name,emoji,instructions,model,effort,skills,profile,private_context,builtin,squad_id,created_at,updated_at";

pub fn row_agent(r: &rusqlite::Row) -> rusqlite::Result<Agent> {
    Ok(Agent {
        id: r.get(0)?,
        slug: r.get(1)?,
        name: r.get(2)?,
        emoji: r.get(3)?,
        instructions: r.get(4)?,
        model: r.get(5)?,
        effort: r.get(6)?,
        skills: r.get(7)?,
        profile: r.get(8)?,
        private_context: r.get(9)?,
        builtin: r.get(10)?,
        squad_id: r.get(11)?,
        created_at: r.get(12)?,
        updated_at: r.get(13)?,
    })
}

pub fn agents(c: &Connection) -> rusqlite::Result<Vec<Agent>> {
    let mut st = c.prepare(&format!("SELECT {AGENT_COLS} FROM agents ORDER BY builtin DESC, name"))?;
    st.query_map([], row_agent)?.collect()
}

pub fn get_agent(c: &Connection, id: i64) -> rusqlite::Result<Option<Agent>> {
    let mut st = c.prepare(&format!("SELECT {AGENT_COLS} FROM agents WHERE id=?1"))?;
    let mut it = st.query_map([id], row_agent)?;
    it.next().transpose()
}

pub fn agent_by_slug(c: &Connection, slug: &str) -> rusqlite::Result<Option<Agent>> {
    let mut st = c.prepare(&format!("SELECT {AGENT_COLS} FROM agents WHERE slug=?1"))?;
    let mut it = st.query_map([slug], row_agent)?;
    it.next().transpose()
}

#[derive(Serialize, Clone, Debug)]
pub struct Issue {
    pub id: i64,
    pub key: String,
    pub title: String,
    pub description: String,
    pub status: String,
    pub priority: String,
    pub assignee_agent: Option<i64>,
    pub private: i64,
    pub thread_id: Option<i64>,
    pub created_at: i64,
    pub updated_at: i64,
    /// "none" | "queued" | "running": whether an agent run is queued or active for this issue.
    pub run_state: String,
    pub last_run_id: Option<i64>,
    /// v5 projects: the project a run on this issue works on.
    pub project_id: Option<i64>,
    /// v5 projects: the opportunity this issue was promoted from, when it was.
    pub opportunity_id: Option<i64>,
    /// v5 wakeups: the queued run's due time, and its job (for Cancel), when it is in the future.
    pub scheduled_for: Option<i64>,
    pub scheduled_job_id: Option<i64>,
}

const ISSUE_SELECT: &str = "SELECT i.id, i.title, i.description, i.status, i.priority, i.assignee_agent, i.private, i.thread_id,
  i.created_at, i.updated_at,
  (SELECT state FROM jobs WHERE issue_id=i.id AND kind='agent_run' AND state IN ('queued','running') ORDER BY id DESC LIMIT 1),
  (SELECT id FROM jobs WHERE issue_id=i.id AND kind='agent_run' ORDER BY id DESC LIMIT 1),
  i.project_id, i.opportunity_id,
  (SELECT not_before FROM jobs WHERE issue_id=i.id AND kind='agent_run' AND state='queued' AND not_before IS NOT NULL AND not_before > unixepoch() ORDER BY id DESC LIMIT 1),
  (SELECT id FROM jobs WHERE issue_id=i.id AND kind='agent_run' AND state='queued' AND not_before IS NOT NULL AND not_before > unixepoch() ORDER BY id DESC LIMIT 1)";

pub fn row_issue(r: &rusqlite::Row) -> rusqlite::Result<Issue> {
    let id: i64 = r.get(0)?;
    let run_state: Option<String> = r.get(10)?;
    Ok(Issue {
        id,
        key: format!("POS-{id}"),
        title: r.get(1)?,
        description: r.get(2)?,
        status: r.get(3)?,
        priority: r.get(4)?,
        assignee_agent: r.get(5)?,
        private: r.get(6)?,
        thread_id: r.get(7)?,
        created_at: r.get(8)?,
        updated_at: r.get(9)?,
        run_state: run_state.unwrap_or_else(|| "none".into()),
        last_run_id: r.get(11)?,
        project_id: r.get(12)?,
        opportunity_id: r.get(13)?,
        scheduled_for: r.get(14)?,
        scheduled_job_id: r.get(15)?,
    })
}

/// One keyset page of issues, `limit + 1` fetched so `next` is exact. Labels are filled by the API.
pub fn issue_page(c: &Connection, f: &crate::issues::IssueFilter, limit: i64, before: Option<i64>) -> rusqlite::Result<(Vec<Issue>, Option<i64>)> {
    let mut args: Vec<rusqlite::types::Value> = vec![];
    let mut cond = f.where_sql(&mut args);
    if let Some(b) = before {
        cond.push_str(&format!(" AND i.id < ?{}", args.len() + 1));
        args.push(rusqlite::types::Value::Integer(b));
    }
    let lim = limit.clamp(1, crate::issues::MAX_PAGE);
    let sql = format!("{ISSUE_SELECT} FROM issues i WHERE {cond} ORDER BY i.id DESC LIMIT ?{}", args.len() + 1);
    args.push(rusqlite::types::Value::Integer(lim + 1));
    let mut st = c.prepare(&sql)?;
    let mut items: Vec<Issue> = st.query_map(rusqlite::params_from_iter(args), row_issue)?.collect::<Result<_, _>>()?;
    let next = if items.len() as i64 > lim {
        items.pop();
        items.last().map(|i| i.id)
    } else {
        None
    };
    Ok((items, next))
}

/// The sidebar's numbers, over the whole table (with the filter applied).
pub fn issue_counts(c: &Connection, f: &crate::issues::IssueFilter) -> rusqlite::Result<(i64, i64, i64, i64, i64)> {
    let mut args: Vec<rusqlite::types::Value> = vec![];
    let cond = f.where_sql(&mut args);
    let sql = format!(
        "SELECT count(*),
                coalesce(sum(i.status NOT IN ('done','cancelled')),0),
                coalesce(sum(i.status='in_review'),0),
                coalesce(sum(EXISTS (SELECT 1 FROM jobs j WHERE j.issue_id=i.id AND j.kind='agent_run' AND (j.state='running' OR (j.state='queued' AND (j.not_before IS NULL OR j.not_before <= unixepoch()))))),0),
                coalesce(sum(i.assignee_agent IS NULL AND i.status NOT IN ('done','cancelled')),0)
         FROM issues i WHERE {cond}"
    );
    c.query_row(&sql, rusqlite::params_from_iter(args), |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)))
}

pub fn issues(c: &Connection, cond: &str, p: impl rusqlite::Params) -> rusqlite::Result<Vec<Issue>> {
    let mut st = c.prepare(&format!("{ISSUE_SELECT} FROM issues i WHERE {cond} ORDER BY i.id DESC"))?;
    st.query_map(p, row_issue)?.collect()
}

pub fn get_issue(c: &Connection, id: i64) -> rusqlite::Result<Option<Issue>> {
    let mut st = c.prepare(&format!("{ISSUE_SELECT} FROM issues i WHERE i.id=?1"))?;
    let mut it = st.query_map([id], row_issue)?;
    it.next().transpose()
}


pub fn add_job(c: &Connection, source: &str, kind: &str, topic: Option<&str>, title: &str, prompt: &str, priority: i64) -> rusqlite::Result<i64> {
    c.execute(
        "INSERT INTO jobs(source,kind,topic,title,prompt,priority,created_at) VALUES(?1,?2,?3,?4,?5,?6,?7)",
        params![source, kind, topic, title, prompt, priority, now()],
    )?;
    let id = c.last_insert_rowid();
    event(c, Some(id), "queued", &format!("{source} {kind}: {title}"));
    Ok(id)
}

/// A job that belongs to a chat thread (chat turn, research from chat, creative, read result).
pub fn add_thread_job(c: &Connection, thread: i64, kind: &str, title: &str, prompt: &str, priority: i64) -> rusqlite::Result<i64> {
    let id = add_job(c, "user", kind, None, title, prompt, priority)?;
    c.execute("UPDATE jobs SET thread_id=?1 WHERE id=?2", params![thread, id])?;
    Ok(id)
}

pub fn event(c: &Connection, job_id: Option<i64>, kind: &str, msg: &str) {
    // Logging must never take the daemon down.
    let _ = c.execute(
        "INSERT INTO events(ts,job_id,kind,message) VALUES(?1,?2,?3,?4)",
        params![now(), job_id, kind, msg],
    );
}

pub fn setting(c: &Connection, key: &str) -> String {
    let v: Option<String> = c
        .query_row("SELECT value FROM settings WHERE key=?1", [key], |r| r.get(0))
        .optional()
        .ok()
        .flatten();
    v.unwrap_or_else(|| SETTINGS.iter().find(|(k, _)| *k == key).map(|(_, d)| d.to_string()).unwrap_or_default())
}

pub fn setting_i64(c: &Connection, key: &str) -> i64 {
    setting(c, key).trim().parse().unwrap_or_else(|_| {
        SETTINGS.iter().find(|(k, _)| *k == key).and_then(|(_, d)| d.parse().ok()).unwrap_or(0)
    })
}

/// A clamped numeric setting. The clamp is the point: a stored 0, -1 or "abc" must not turn a cap
/// into "refuse everything" or a limit into "unlimited".
pub fn capped(c: &Connection, key: &str, lo: i64, hi: i64, default: i64) -> i64 {
    let raw = setting(c, key);
    raw.trim().parse::<i64>().unwrap_or(default).clamp(lo, hi)
}

pub fn set_setting(c: &Connection, key: &str, value: &str) -> rusqlite::Result<()> {
    c.execute("INSERT INTO settings(key,value) VALUES(?1,?2) ON CONFLICT(key) DO UPDATE SET value=?2", params![key, value])?;
    Ok(())
}

/// On startup: jobs left `running` by a crash or reboot are requeued, or failed after 2 attempts.
/// Studio and agent runs never requeue: their workspace is gone and a rerun spends real time.
/// A finished agent run survives a crash: its transcript's last result is trusted (v5 §2.6).
pub fn recover(c: &Connection, data: &Path) -> rusqlite::Result<()> {
    for j in jobs_where(c, "state='running'", [])? {
        crate::autopilots::revoke(c, j.id);
        if j.kind == "agent_run" {
            if let Some((output, ok)) = transcript_result(data, j.id) {
                if ok {
                    // The run finished just before the crash: keep its work, collect its files.
                    let names = crate::studio::collect(data, c, j.id, &crate::studio::workspace(j.id));
                    c.execute("UPDATE jobs SET state='succeeded', output=?1, error=NULL, finished_at=?2 WHERE id=?3", params![output, now(), j.id])?;
                    event(c, Some(j.id), "recovered", "finished before the restart; kept as succeeded");
                    if !names.is_empty() {
                        event(c, Some(j.id), "deliverables", &names.join(", "));
                    }
                    crate::issues::finish_run(c, &j, "succeeded");
                    continue;
                }
            }
        }
        let (state, msg) = if j.kind == "studio" || j.kind == "agent_run" {
            ("failed", "Interrupted; press Try again")
        } else if j.attempts < 2 {
            ("queued", "interrupted; requeued")
        } else {
            ("failed", "interrupted; out of attempts")
        };
        c.execute("UPDATE jobs SET state=?1, error=?2 WHERE id=?3", params![state, msg, j.id])?;
        event(c, Some(j.id), "interrupted", msg);
        if j.kind == "agent_run" {
            crate::issues::finish_run(c, &j, "failed");
        }
        if j.source == "auto" {
            crate::autopilots::finished(c, &j, false);
        }
    }
    Ok(())
}

/// The last result event of a transcript: (output, success).
fn transcript_result(data: &Path, job: i64) -> Option<(String, bool)> {
    let text = std::fs::read_to_string(data.join("jobs").join(job.to_string()).join("transcript.jsonl")).ok()?;
    let mut found = None;
    for line in text.lines() {
        let Ok(v) = serde_json::from_str::<serde_json::Value>(line) else { continue };
        if v["type"] == "result" {
            let out = v["result"].as_str().unwrap_or("").to_string();
            let ok = v["is_error"].as_bool() == Some(false) && v["subtype"].as_str() == Some("success");
            found = Some((out, ok));
        }
    }
    found
}

#[cfg(test)]
pub fn mem() -> Connection {
    let c = Connection::open_in_memory().unwrap();
    pragmas(&c);
    let _ = c.execute_batch("PRAGMA user_version = 0;");
    // The real steps, so tests see the same schema and version as a fresh install.
    let _ = apply(&c, 0);
    let _ = c.execute_batch(&format!("PRAGMA user_version = {};", target_version()));
    c
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn recover_requeues_then_fails() {
        let c = mem();
        let a = add_job(&c, "user", "task", None, "a", "p", 1).unwrap();
        let b = add_job(&c, "user", "task", None, "b", "p", 1).unwrap();
        c.execute("UPDATE jobs SET state='running', attempts=1 WHERE id=?1", [a]).unwrap();
        c.execute("UPDATE jobs SET state='running', attempts=2 WHERE id=?1", [b]).unwrap();
        let s = add_job(&c, "user", "studio", None, "s", "p", 1).unwrap();
        c.execute("UPDATE jobs SET state='running', attempts=1 WHERE id=?1", [s]).unwrap();
        recover(&c, std::env::temp_dir().as_path()).unwrap();
        assert_eq!(get_job(&c, a).unwrap().unwrap().state, "queued");
        assert_eq!(get_job(&c, b).unwrap().unwrap().state, "failed");
        assert_eq!(get_job(&c, s).unwrap().unwrap().state, "failed", "studio jobs never requeue");
    }
    #[test]
    fn v3_is_in_the_baseline_and_upgrades_a_v2_file_without_a_backup() {
        let dir = std::env::temp_dir().join(format!("posd-v3-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("posd.db");
        {
            // A v2 file: the schema as it was before projects, built from today's SCHEMA and
            // stripped back down.
            let c = Connection::open(&p).unwrap();
            c.execute_batch(SCHEMA).unwrap();
            c.execute_batch("DROP TABLE projects; PRAGMA user_version = 2;").unwrap();
        }
        let c = open_owner(&p).unwrap();
        assert_eq!(schema_version(&c), (target_version(), target_version()));
        for (t, col) in [("jobs", "project_id"), ("issues", "project_id"), ("issues", "opportunity_id"), ("opportunities", "issue_id"), ("autopilots", "project_id")] {
            let has: bool = c
                .prepare(&format!("PRAGMA table_info({t})"))
                .and_then(|mut st| st.query_map([], |r| r.get::<_, String>(1)).and_then(|x| x.collect::<Result<Vec<_>, _>>()))
                .map(|cols| cols.iter().any(|c| c == col))
                .unwrap_or(false);
            assert!(has, "{t}.{col} exists after v3");
        }
        let projects: i64 = c.query_row("SELECT count(*) FROM projects", [], |r| r.get(0)).unwrap();
        assert_eq!(projects, 0);
        assert!(!dir.join("backups").exists(), "an additive step needs no backup");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn v4_restores_tables_a_v3_file_lacks() {
        let dir = std::env::temp_dir().join(format!("posd-v4-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("posd.db");
        {
            let c = Connection::open(&p).unwrap();
            c.execute_batch(SCHEMA).unwrap();
            c.execute_batch(V4_SCHEMA).unwrap();
            // Exactly what a real v3 file has: no labels, links or views.
            c.execute_batch("DROP TABLE views; DROP TABLE issue_labels; DROP TABLE labels; PRAGMA user_version=3;").unwrap();
        }
        let c = open_owner(&p).unwrap();
        assert_eq!(schema_version(&c), (target_version(), target_version()));
        for t in ["labels", "issue_labels", "views"] {
            let n: i64 = c.query_row(&format!("SELECT count(*) FROM sqlite_master WHERE type='table' AND name='{t}'"), [], |r| r.get(0)).unwrap();
            assert_eq!(n, 1, "{t} exists after v4");
        }
        assert!(!dir.join("backups").exists(), "v4 is additive: no backup");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn v6_adds_squads_members_and_the_agent_link_to_a_v5_file() {
        let dir = std::env::temp_dir().join(format!("posd-v6-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("posd.db");
        {
            let c = open_owner(&p).unwrap();
            c.execute_batch("DROP TABLE members; DROP TABLE squads; ALTER TABLE agents DROP COLUMN squad_id; PRAGMA user_version=5;").unwrap();
        }
        let c = open_owner(&p).unwrap();
        assert_eq!(schema_version(&c), (target_version(), target_version()));
        for t in ["squads", "members"] {
            let n: i64 = c.query_row(&format!("SELECT count(*) FROM sqlite_master WHERE type='table' AND name='{t}'"), [], |r| r.get(0)).unwrap();
            assert_eq!(n, 1, "{t} exists after v6");
        }
        let has: bool = c
            .prepare("PRAGMA table_info(agents)")
            .and_then(|mut st| st.query_map([], |r| r.get::<_, String>(1)).and_then(|x| x.collect::<Result<Vec<_>, _>>()))
            .map(|cols| cols.iter().any(|x| x == "squad_id"))
            .unwrap_or(false);
        assert!(has, "agents.squad_id after v6");
        assert!(!dir.join("backups").exists(), "an additive step needs no backup");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn v5_adds_the_wakeup_columns_to_a_v4_file_once() {
        let dir = std::env::temp_dir().join(format!("posd-v5-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("posd.db");
        {
            let c = open_owner(&p).unwrap();
            c.execute_batch("ALTER TABLE jobs DROP COLUMN not_before; ALTER TABLE jobs DROP COLUMN scheduled_fingerprint; PRAGMA user_version=4;").unwrap();
        }
        let c = open_owner(&p).unwrap();
        assert_eq!(schema_version(&c), (target_version(), target_version()));
        for col in ["not_before", "scheduled_fingerprint"] {
            let has: bool = c
                .prepare("PRAGMA table_info(jobs)")
                .and_then(|mut st| st.query_map([], |r| r.get::<_, String>(1)).and_then(|x| x.collect::<Result<Vec<_>, _>>()))
                .map(|cols| cols.iter().any(|x| x == col))
                .unwrap_or(false);
            assert!(has, "jobs.{col} after v5");
        }
        assert!(!dir.join("backups").exists(), "an additive step needs no backup");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn issue_pages_counts_and_filters_are_exact() {
        let c = mem();
        c.execute("INSERT INTO agents(slug,name,profile,created_at,updated_at) VALUES('a','A','none',1,1)", []).unwrap();
        let agent = c.last_insert_rowid();
        // 120 issues: every 3rd in_review, every 5th assigned to the agent.
        for i in 0..120 {
            let status = if i % 3 == 0 { "in_review" } else { "todo" };
            let assignee = if i % 5 == 0 { Some(agent) } else { None };
            c.execute("INSERT INTO issues(title,description,status,assignee_agent,created_at,updated_at) VALUES(?1,'',?2,?3,1,1)", params![format!("issue {i}"), status, assignee]).unwrap();
        }
        let id = crate::labels::create(&c, "Ops", None).unwrap();
        let first: i64 = c.query_row("SELECT min(id) FROM issues", [], |r| r.get(0)).unwrap();
        crate::labels::set_for_issue(&c, first, &[id]).unwrap();

        let f = crate::issues::IssueFilter::default();
        let (page, next) = issue_page(&c, &f, 50, None).unwrap();
        assert_eq!(page.len(), 50);
        assert!(next.is_some());
        let (page2, next2) = issue_page(&c, &f, 50, next).unwrap();
        assert_eq!(page2.len(), 50);
        assert!(page2[0].id < page[49].id, "the second page starts strictly below");
        let (page3, next3) = issue_page(&c, &f, 50, next2).unwrap();
        assert_eq!(page3.len(), 20);
        assert_eq!(next3, None, "the last page has no cursor");
        // Exactly `limit` matches never yields an empty next page.
        let fx = crate::issues::IssueFilter { status: vec!["in_review".into()], ..Default::default() };
        let (p40, n40) = issue_page(&c, &fx, 40, None).unwrap();
        assert_eq!((p40.len(), n40), (40, None));
        // Filters and counts.
        let fl = crate::issues::IssueFilter { label: Some(id), ..Default::default() };
        assert_eq!(issue_page(&c, &fl, 50, None).unwrap().0.len(), 1);
        let fy = crate::issues::IssueFilter { assignee: Some("you".into()), ..Default::default() };
        let (all, open, inbox, running, you) = issue_counts(&c, &f).unwrap();
        assert_eq!((all, open, you), (120, 120, issue_page(&c, &fy, 200, None).unwrap().0.len() as i64));
        assert_eq!(inbox, 40);
        assert_eq!(running, 0);
        // A deleted label filters to an empty page rather than an error.
        crate::labels::delete(&c, id).unwrap();
        assert_eq!(issue_page(&c, &fl, 50, None).unwrap().0.len(), 0);
    }

    #[test]
    fn tx_rolls_back_every_statement_on_an_error() {
        let c = mem();
        c.execute("INSERT INTO issues(title,created_at,updated_at) VALUES('x',1,1)", []).unwrap();
        let issue = c.last_insert_rowid();
        let label = crate::labels::create(&c, "Ops", None).unwrap();
        let e = tx(&c, |c| {
            c.execute("UPDATE issues SET status='blocked' WHERE id=?1", [issue]).unwrap();
            crate::labels::set_for_issue(c, issue, &[label]).unwrap();
            Err::<(), String>("boom".into())
        })
        .unwrap_err();
        assert_eq!(e, "boom");
        assert_eq!(get_issue(&c, issue).unwrap().unwrap().status, "todo", "the update rolled back");
        assert!(crate::labels::for_issue(&c, issue).unwrap().is_empty(), "the link rolled back");
        // The connection is usable and not stuck in a transaction.
        c.execute("UPDATE issues SET status='done' WHERE id=?1", [issue]).unwrap();
        assert_eq!(get_issue(&c, issue).unwrap().unwrap().status, "done");
    }

    #[test]
    fn versions_are_ordered_and_target_is_derived() {
        let mut last = 0;
        for (i, (v, _, _)) in MIGRATIONS.iter().enumerate() {
            assert_eq!(*v as usize, i + 1, "versions are 1..n");
            assert!(*v > last);
            last = *v;
        }
        assert_eq!(target_version(), last);
    }

    #[test]
    fn a_newer_database_is_refused_and_left_alone() {
        let dir = std::env::temp_dir().join(format!("posd-newer-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("posd.db");
        {
            let c = Connection::open(&p).unwrap();
            c.execute_batch(&format!("CREATE TABLE marker(x INTEGER); PRAGMA user_version = {};", target_version() + 1)).unwrap();
        }
        let e = open_owner(&p).unwrap_err();
        assert!(e.contains("newer Personal OS"), "{e}");
        let c = Connection::open(&p).unwrap();
        assert_eq!(version(&c), target_version() + 1, "no write at all");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_fresh_install_jumps_to_target_and_is_private() {
        let dir = std::env::temp_dir().join(format!("posd-fresh-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("posd.db");
        let c = open_owner(&p).unwrap();
        assert_eq!(schema_version(&c), (target_version(), target_version()));
        assert!(!dir.join("backups").exists(), "nothing to back up on an empty file");
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(std::fs::metadata(&p).unwrap().permissions().mode() & 0o777, 0o600, "the DB is private");
        assert_eq!(std::fs::metadata(&dir).unwrap().permissions().mode() & 0o777, 0o700);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_legacy_database_gets_a_private_verified_backup() {
        let dir = std::env::temp_dir().join(format!("posd-legacy-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("posd.db");
        {
            let c = Connection::open(&p).unwrap();
            c.execute_batch(
                "CREATE TABLE actions(id INTEGER PRIMARY KEY, job_id INTEGER, platform TEXT NOT NULL, text TEXT NOT NULL, title TEXT, subreddit TEXT, run_at INTEGER NOT NULL, state TEXT NOT NULL DEFAULT 'scheduled', result TEXT, error TEXT, created_at INTEGER NOT NULL, executed_at INTEGER);
                 INSERT INTO actions(platform,text,run_at,created_at) VALUES('x','kept',0,0);",
            )
            .unwrap();
        }
        let c = open_owner(&p).unwrap();
        assert_eq!(schema_version(&c).0, target_version());
        let bdir = dir.join("backups");
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(std::fs::metadata(&bdir).unwrap().permissions().mode() & 0o777, 0o700);
        let files: Vec<_> = std::fs::read_dir(&bdir).unwrap().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "db")).collect();
        assert_eq!(files.len(), 1, "one backup for the upgrade");
        assert_eq!(std::fs::metadata(&files[0]).unwrap().permissions().mode() & 0o777, 0o600);
        let b = Connection::open(&files[0]).unwrap();
        let kept: String = b.query_row("SELECT text FROM actions", [], |r| r.get(0)).unwrap();
        assert_eq!(kept, "kept", "the backup holds the pre-migration row");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn backups_prune_to_three_and_a_failed_backup_blocks_the_migration() {
        let dir = std::env::temp_dir().join(format!("posd-prune-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("backups")).unwrap();
        for i in 0..5 {
            std::fs::write(dir.join("backups").join(format!("posd-{i}-v0-to-v2.db")), "x").unwrap();
        }
        prune(&dir.join("backups"), 3);
        assert_eq!(std::fs::read_dir(dir.join("backups")).unwrap().count(), 3, "the newest three stay");
        let _ = std::fs::remove_dir_all(dir.join("backups"));
        // A read-only backup folder stops the migration before any write.
        let p = dir.join("posd.db");
        {
            let c = Connection::open(&p).unwrap();
            c.execute_batch("CREATE TABLE actions(id INTEGER PRIMARY KEY, platform TEXT, text TEXT, run_at INTEGER, created_at INTEGER);").unwrap();
        }
        // A path where the backups folder should be: the backup cannot be created.
        let _ = std::fs::remove_dir_all(dir.join("backups"));
        std::fs::write(dir.join("backups"), "not a folder").unwrap();
        let e = open_owner(&p).unwrap_err();
        assert!(e.contains("backup"), "{e}");
        let _ = std::fs::remove_file(dir.join("backups"));
        let raw = Connection::open(&p).unwrap();
        assert_eq!(version(&raw), 0, "no migration without a backup");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn settings_default_and_override() {
        let c = mem();
        assert_eq!(setting_i64(&c, "weekly_threshold"), 30);
        set_setting(&c, "weekly_threshold", "20").unwrap();
        assert_eq!(setting_i64(&c, "weekly_threshold"), 20);
    }
}
