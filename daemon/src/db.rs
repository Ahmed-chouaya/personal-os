use rusqlite::{Connection, OptionalExtension, params};
use serde::Serialize;
use std::path::Path;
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

pub fn open(path: &Path) -> rusqlite::Result<Connection> {
    let c = Connection::open(path)?;
    c.execute_batch("PRAGMA journal_mode=WAL; PRAGMA busy_timeout=5000;")?;
    c.execute_batch(SCHEMA)?;
    migrate(&c);
    Ok(c)
}

/// Columns added after v1. ALTER fails harmlessly when the column already exists.
fn migrate(c: &Connection) {
    let _ = c.execute("ALTER TABLE jobs ADD COLUMN thread_id INTEGER", []);
    let _ = c.execute("ALTER TABLE actions ADD COLUMN creative_job_id INTEGER", []);
    // `prompt` keeps the author's input; the full prompt sent to Claude goes here.
    let _ = c.execute("ALTER TABLE jobs ADD COLUMN sent_prompt TEXT", []);
    let _ = c.execute("ALTER TABLE jobs ADD COLUMN dismissed_at INTEGER", []);
    let _ = c.execute("ALTER TABLE proposals ADD COLUMN reason TEXT", []);
    // v4.2: per-message model, effort and attachments (JSON list) for chat jobs.
    let _ = c.execute("ALTER TABLE jobs ADD COLUMN model TEXT", []);
    let _ = c.execute("ALTER TABLE jobs ADD COLUMN effort TEXT", []);
    let _ = c.execute("ALTER TABLE jobs ADD COLUMN attachments TEXT", []);
    // v4.4: a studio file attached to a post.
    let _ = c.execute("ALTER TABLE actions ADD COLUMN deliverable_id INTEGER", []);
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
}

pub const JOB_COLS: &str = "id,source,kind,topic,title,prompt,priority,state,created_at,started_at,finished_at,attempts,error,output,session_id,num_turns,cost_usd,score,score_reason,score_note,scored_at,thread_id,sent_prompt,dismissed_at,model,effort,attachments";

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
    })
}

pub fn jobs_where(c: &Connection, cond: &str, p: impl rusqlite::Params) -> rusqlite::Result<Vec<Job>> {
    let mut st = c.prepare(&format!("SELECT {JOB_COLS} FROM jobs WHERE {cond}"))?;
    st.query_map(p, row_job)?.collect()
}

pub fn get_job(c: &Connection, id: i64) -> rusqlite::Result<Option<Job>> {
    Ok(jobs_where(c, "id=?1", [id])?.into_iter().next())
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

pub fn set_setting(c: &Connection, key: &str, value: &str) -> rusqlite::Result<()> {
    c.execute("INSERT INTO settings(key,value) VALUES(?1,?2) ON CONFLICT(key) DO UPDATE SET value=?2", params![key, value])?;
    Ok(())
}

/// On startup: jobs left `running` by a crash or reboot are requeued, or failed after 2 attempts.
/// Studio jobs never requeue: their workspace is gone and a rerun spends real time (v4.4 §9 B6).
pub fn recover(c: &Connection) -> rusqlite::Result<()> {
    for j in jobs_where(c, "state='running'", [])? {
        let (state, msg) = if j.kind == "studio" {
            ("failed", "interrupted; press Try again")
        } else if j.attempts < 2 {
            ("queued", "interrupted; requeued")
        } else {
            ("failed", "interrupted; out of attempts")
        };
        c.execute("UPDATE jobs SET state=?1, error=?2 WHERE id=?3", params![state, msg, j.id])?;
        event(c, Some(j.id), "interrupted", msg);
    }
    Ok(())
}

#[cfg(test)]
pub fn mem() -> Connection {
    let c = Connection::open_in_memory().unwrap();
    c.execute_batch(SCHEMA).unwrap();
    migrate(&c);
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
        recover(&c).unwrap();
        assert_eq!(get_job(&c, a).unwrap().unwrap().state, "queued");
        assert_eq!(get_job(&c, b).unwrap().unwrap().state, "failed");
        assert_eq!(get_job(&c, s).unwrap().unwrap().state, "failed", "studio jobs never requeue");
    }
    #[test]
    fn settings_default_and_override() {
        let c = mem();
        assert_eq!(setting_i64(&c, "weekly_threshold"), 30);
        set_setting(&c, "weekly_threshold", "20").unwrap();
        assert_eq!(setting_i64(&c, "weekly_threshold"), 20);
    }
}
