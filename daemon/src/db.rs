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
CREATE TABLE IF NOT EXISTS run_tokens(
  id INTEGER PRIMARY KEY AUTOINCREMENT, job_id INTEGER NOT NULL, issue_id INTEGER NOT NULL,
  token_sha256 TEXT NOT NULL, calls INTEGER NOT NULL DEFAULT 0, bytes INTEGER NOT NULL DEFAULT 0,
  chars INTEGER NOT NULL DEFAULT 0, created_at INTEGER NOT NULL);
CREATE INDEX IF NOT EXISTS run_tokens_job ON run_tokens(job_id);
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
    // v4.8: action kinds, the persisted pipeline step, and the approved LinkedIn owner.
    let _ = c.execute("ALTER TABLE actions ADD COLUMN kind TEXT", []);
    let _ = c.execute("ALTER TABLE actions ADD COLUMN step TEXT", []);
    let _ = c.execute("ALTER TABLE actions ADD COLUMN owner_urn TEXT", []);
    // Backfill: rows with a studio file were images; everything else was text. Explicit, once.
    let _ = c.execute("UPDATE actions SET kind='image' WHERE kind IS NULL AND (deliverable_id IS NOT NULL OR creative_job_id IS NOT NULL)", []);
    let _ = c.execute("UPDATE actions SET kind='text' WHERE kind IS NULL", []);
    // v5 phase 1: a run is a job; its issue, agent and the permissions copied at queue time.
    let _ = c.execute("ALTER TABLE jobs ADD COLUMN issue_id INTEGER", []);
    let _ = c.execute("ALTER TABLE jobs ADD COLUMN agent_id INTEGER", []);
    let _ = c.execute("ALTER TABLE jobs ADD COLUMN profile TEXT", []);
    let _ = c.execute("ALTER TABLE jobs ADD COLUMN private_context INTEGER", []);
    let _ = c.execute("ALTER TABLE jobs ADD COLUMN prev_status TEXT", []);
    let _ = c.execute("ALTER TABLE jobs ADD COLUMN failure_reason TEXT", []);
    let _ = c.execute("CREATE INDEX IF NOT EXISTS jobs_issue ON jobs(issue_id)", []);
    let _ = c.execute("ALTER TABLE events ADD COLUMN issue_id INTEGER", []);
    // v5 phase 2: comment authorship and the autopilot that caused a run.
    let _ = c.execute("ALTER TABLE comments ADD COLUMN source TEXT NOT NULL DEFAULT 'author'", []);
    let _ = c.execute("ALTER TABLE comments ADD COLUMN author_run_id INTEGER", []);
    let _ = c.execute("ALTER TABLE jobs ADD COLUMN autopilot_id INTEGER", []);
    // The autopilots are seeded once and then own their schedule (settings only mirror outwards).
    let seeded: String = c.query_row("SELECT value FROM settings WHERE key='autopilots_seeded'", [], |r| r.get(0)).unwrap_or_default();
    if seeded.is_empty() {
        let now = now();
        let hour = setting_i64(c, "brief_hour").clamp(0, 23);
        for (i, kind) in ["brief", "weekly_review", "eng_review", "drafts", "github_profile", "career", "ideas", "research"].iter().enumerate() {
            let e: i64 = setting(c, &format!("every.{kind}")).trim().parse().unwrap_or(0);
            let next = if *kind == "brief" { next_brief_slot(now, hour) } else { now + e.max(1) * 86400 + i as i64 * 86400 };
            let _ = c.execute(
                "INSERT OR IGNORE INTO autopilots(kind,every_days,hour,enabled,next_at,created_at,updated_at) VALUES(?1,?2,?3,?4,?5,?6,?6)",
                params![kind, e, hour, (e > 0) as i64, next, now],
            );
        }
        let _ = set_setting(c, "autopilots_seeded", "1");
    }
    // The built-in agents (spec §1): neither can be deleted; their profile and private flag are fixed.
    let now = now();
    let _ = c.execute(
        "INSERT OR IGNORE INTO agents(slug,name,emoji,instructions,model,effort,skills,profile,private_context,builtin,created_at,updated_at)
         VALUES('chief','Chief of staff','',?,NULL,NULL,'[]','none',1,1,?,?)",
        params![CHIEF_INSTRUCTIONS, now, now],
    );
    let _ = c.execute(
        "INSERT OR IGNORE INTO agents(slug,name,emoji,instructions,model,effort,skills,profile,private_context,builtin,created_at,updated_at)
         VALUES('studio','Studio','🎬',?,NULL,NULL,'[\"*\"]','workspace',0,1,?,?)",
        params![STUDIO_INSTRUCTIONS, now, now],
    );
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
}

pub const JOB_COLS: &str = "id,source,kind,topic,title,prompt,priority,state,created_at,started_at,finished_at,attempts,error,output,session_id,num_turns,cost_usd,score,score_reason,score_note,scored_at,thread_id,sent_prompt,dismissed_at,model,effort,attachments,issue_id,agent_id,profile,private_context,prev_status,failure_reason,autopilot_id";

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
    pub created_at: i64,
    pub updated_at: i64,
}

pub const AGENT_COLS: &str = "id,slug,name,emoji,instructions,model,effort,skills,profile,private_context,builtin,created_at,updated_at";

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
        created_at: r.get(11)?,
        updated_at: r.get(12)?,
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
}

const ISSUE_SELECT: &str = "SELECT i.id, i.title, i.description, i.status, i.priority, i.assignee_agent, i.private, i.thread_id,
  i.created_at, i.updated_at,
  (SELECT state FROM jobs WHERE issue_id=i.id AND kind='agent_run' AND state IN ('queued','running') ORDER BY id DESC LIMIT 1),
  (SELECT id FROM jobs WHERE issue_id=i.id AND kind='agent_run' ORDER BY id DESC LIMIT 1)";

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
    })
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
        recover(&c, std::env::temp_dir().as_path()).unwrap();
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
