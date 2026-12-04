//! v5 phase 2: autopilots (schedules) and the per-run agent tokens of the `pos` CLI.
use crate::db;
use rusqlite::{Connection, params};
use sha2::{Digest, Sha256};

#[derive(serde::Serialize, Clone, Debug)]
pub struct Autopilot {
    pub id: i64,
    pub kind: String,
    pub agent_id: Option<i64>,
    pub every_days: i64,
    pub hour: i64,
    pub enabled: i64,
    pub next_at: i64,
    pub fail_streak: i64,
    pub last_run_id: Option<i64>,
    pub paused_reason: Option<String>,
    /// v5 projects: the project an eng_review autopilot reviews (agent runs only).
    pub project_id: Option<i64>,
    pub created_at: i64,
    pub updated_at: i64,
}

pub const KINDS: &[&str] = &["brief", "weekly_review", "eng_review", "drafts", "github_profile", "career", "ideas", "research"];
pub const PAUSE_AFTER: i64 = 5;
pub const MAX_CALLS: i64 = 60;
pub const MAX_BYTES: i64 = 40 << 20;
pub const MAX_CHARS: i64 = 20_000;

const COLS: &str = "id,kind,agent_id,every_days,hour,enabled,next_at,fail_streak,last_run_id,paused_reason,project_id,created_at,updated_at";

fn row(r: &rusqlite::Row) -> rusqlite::Result<Autopilot> {
    Ok(Autopilot {
        id: r.get(0)?,
        kind: r.get(1)?,
        agent_id: r.get(2)?,
        every_days: r.get(3)?,
        hour: r.get(4)?,
        enabled: r.get(5)?,
        next_at: r.get(6)?,
        fail_streak: r.get(7)?,
        last_run_id: r.get(8)?,
        paused_reason: r.get(9)?,
        project_id: r.get(10)?,
        created_at: r.get(11)?,
        updated_at: r.get(12)?,
    })
}

pub fn list(c: &Connection, cond: &str) -> rusqlite::Result<Vec<Autopilot>> {
    let mut st = c.prepare(&format!("SELECT {COLS} FROM autopilots WHERE {cond} ORDER BY id"))?;
    st.query_map([], row)?.collect()
}

pub fn get(c: &Connection, id: i64) -> rusqlite::Result<Option<Autopilot>> {
    let mut st = c.prepare(&format!("SELECT {COLS} FROM autopilots WHERE id=?1"))?;
    let mut it = st.query_map([id], row)?;
    it.next().transpose()
}

/// The next slot: the brief at its hour, everything else one cadence from now.
fn next_slot(a: &Autopilot, now: i64) -> i64 {
    if a.kind == "brief" {
        db_next_slot(now, a.hour)
    } else {
        now + a.every_days.max(1) * 86400
    }
}

fn db_next_slot(now: i64, hour: i64) -> i64 {
    // Reuse the schema helper's local-time logic through a tiny duplicate (kept private there).
    use chrono::{Datelike, Local, TimeZone};
    let Some(dt) = Local.timestamp_opt(now, 0).single() else { return now + 3600 };
    let Some(t) = Local.with_ymd_and_hms(dt.year(), dt.month(), dt.day(), hour.clamp(0, 23) as u32, 0, 0).single() else { return now + 3600 };
    if t.timestamp() > now { t.timestamp() } else { t.timestamp() + 86400 }
}

/// The earliest enabled row that is due. `every_days = 0` means never due.
pub fn due(c: &Connection, now: i64) -> rusqlite::Result<Option<Autopilot>> {
    Ok(list(c, "enabled=1 AND every_days>0")?.into_iter().filter(|a| a.next_at <= now).min_by_key(|a| a.next_at))
}

/// At enqueue: the slot advances and the run is linked, so a queued run is never picked again.
pub fn started(c: &Connection, a: &Autopilot, job: i64) {
    let now = db::now();
    let _ = c.execute("UPDATE autopilots SET next_at=?1, last_run_id=?2, updated_at=?3 WHERE id=?4", params![next_slot(a, now), job, now, a.id]);
}

/// Advance a row that we tried but could not start (a precondition such as "no commits" was unmet).
pub fn skip(c: &Connection, a: &Autopilot, now: i64) {
    let _ = c.execute("UPDATE autopilots SET next_at=?1, updated_at=?1 WHERE id=?2", params![next_slot(a, now), a.id]);
}

/// Accounting on every terminal path (finish, cancel, closed-at-pickup, recover).
pub fn finished(c: &Connection, job: &db::Job, ok: bool) {
    let Some(aid) = job.autopilot_id else { return };
    let Ok(Some(a)) = get(c, aid) else { return };
    let now = db::now();
    let mut streak = a.fail_streak;
    let (mut enabled, mut reason) = (a.enabled, a.paused_reason.clone());
    if ok {
        streak = 0;
    } else {
        streak += 1;
        if streak >= PAUSE_AFTER && a.enabled == 1 {
            enabled = 0;
            reason = Some(format!("{PAUSE_AFTER} failed runs in a row"));
            db::event(c, Some(job.id), "autopilot_paused", &format!("{} paused: {PAUSE_AFTER} failed runs in a row", a.kind));
        }
    }
    let _ = c.execute(
        "UPDATE autopilots SET next_at=?1, last_run_id=?2, fail_streak=?3, enabled=?4, paused_reason=?5, updated_at=?6 WHERE id=?7",
        params![next_slot(&a, now), job.id, streak, enabled, reason, now, a.id],
    );
}

pub fn resume(c: &Connection, id: i64, now: i64) -> rusqlite::Result<()> {
    c.execute("UPDATE autopilots SET enabled=1, fail_streak=0, paused_reason=NULL, next_at=?1, updated_at=?1 WHERE id=?2", params![now, id])?;
    Ok(())
}

// ---- per-run tokens (pos CLI) ----

pub fn sha_hex(token: &str) -> String {
    Sha256::digest(token.as_bytes()).iter().map(|b| format!("{b:02x}")).collect()
}

/// 32 random bytes from the kernel, hex. Stored hashed; the plain token only exists in the workspace.
pub fn new_token(c: &Connection, job: i64, issue: i64) -> Result<String, String> {
    use std::io::Read;
    let mut b = [0u8; 32];
    std::fs::File::open("/dev/urandom").and_then(|mut f| f.read_exact(&mut b)).map_err(|e| format!("no randomness: {e}"))?;
    let tok: String = b.iter().map(|x| format!("{x:02x}")).collect();
    c.execute("INSERT INTO run_tokens(job_id,issue_id,token_sha256,created_at) VALUES(?1,?2,?3,?4)", params![job, issue, sha_hex(&tok), db::now()]).map_err(|e| e.to_string())?;
    Ok(tok)
}

/// The run a token belongs to, if it is live and bound to this issue.
pub fn check_token(c: &Connection, token: &str, issue: i64) -> Result<(i64, i64), String> {
    let h = sha_hex(token);
    let (job, tok_issue): (i64, i64) = c
        .query_row("SELECT job_id, issue_id FROM run_tokens WHERE token_sha256=?1", [h], |r| Ok((r.get(0)?, r.get(1)?)))
        .map_err(|_| "unknown token".to_string())?;
    if tok_issue != issue {
        return Err("this token is for another issue".into());
    }
    let state: String = c.query_row("SELECT state FROM jobs WHERE id=?1", [job], |r| r.get(0)).map_err(|_| "unknown run".to_string())?;
    if state != "running" {
        return Err("the run has ended".into());
    }
    Ok((job, tok_issue))
}

/// Counts one call; fails when the call, byte or character budget is spent.
pub fn spend(c: &Connection, token: &str, bytes: i64, chars: i64) -> Result<(), String> {
    let h = sha_hex(token);
    let (calls, used_b, used_c): (i64, i64, i64) = c
        .query_row("SELECT calls, bytes, chars FROM run_tokens WHERE token_sha256=?1", [h.clone()], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
        .map_err(|_| "unknown token".to_string())?;
    if calls + 1 > MAX_CALLS {
        return Err(format!("this run has used its {MAX_CALLS} pos calls"));
    }
    if used_b + bytes > MAX_BYTES || used_c + chars > MAX_CHARS {
        return Err("this run has used its pos budget".into());
    }
    c.execute("UPDATE run_tokens SET calls=calls+1, bytes=bytes+?1, chars=chars+?2 WHERE token_sha256=?3", params![bytes, chars, h]).map_err(|e| e.to_string())?;
    Ok(())
}

pub fn revoke(c: &Connection, job: i64) {
    let _ = c.execute("DELETE FROM run_tokens WHERE job_id=?1", [job]);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seeding_is_idempotent_and_staggered() {
        let dir = std::env::temp_dir().join(format!("posd-ap-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("posd.db");
        for _ in 0..3 {
            let c = db::open_owner(&p).unwrap();
            assert_eq!(list(&c, "1").unwrap().len(), 8, "three opens still seed eight rows");
        }
        let c = db::open_owner(&p).unwrap();
        let due = list(&c, "next_at<=?1 AND enabled=1").map(|v| v.iter().filter(|a| a.next_at <= db::now()).count()).unwrap_or(0);
        assert!(due <= 1, "an upgrade must not fire every department at once");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn five_failures_pause_and_resume_runs_soon() {
        let c = db::mem();
        let a = &list(&c, "kind='career'").unwrap()[0];
        let id = db::add_job(&c, "auto", "career", None, "t", "p", 1).unwrap();
        let _ = c.execute("UPDATE jobs SET autopilot_id=?1 WHERE id=?2", params![a.id, id]);
        let job = db::get_job(&c, id).unwrap().unwrap();
        for _ in 0..4 {
            finished(&c, &job, false);
        }
        assert_eq!(get(&c, a.id).unwrap().unwrap().enabled, 1, "four is not five");
        finished(&c, &job, false);
        let g = get(&c, a.id).unwrap().unwrap();
        assert_eq!((g.enabled, g.fail_streak, g.paused_reason.is_some()), (0, 5, true));
        resume(&c, a.id, 1000).unwrap();
        let r = get(&c, a.id).unwrap().unwrap();
        assert_eq!((r.enabled, r.fail_streak, r.next_at, r.paused_reason.is_none()), (1, 0, 1000, true));
        finished(&c, &job, true);
        assert_eq!(get(&c, a.id).unwrap().unwrap().fail_streak, 0, "a success clears the streak");
    }

    #[test]
    fn tokens_are_scoped_hashed_and_capped() {
        let c = db::mem();
        c.execute("INSERT INTO issues(title,created_at,updated_at) VALUES('i',1,1)", []).unwrap();
        let iid = c.last_insert_rowid();
        let jid = db::add_job(&c, "user", "agent_run", None, "t", "p", 1).unwrap();
        let tok = new_token(&c, jid, iid).unwrap();
        let stored: String = c.query_row("SELECT token_sha256 FROM run_tokens", [], |r| r.get(0)).unwrap();
        assert_ne!(stored, tok, "only the hash is stored");
        assert_eq!(stored, sha_hex(&tok));
        c.execute("UPDATE jobs SET state='running' WHERE id=?1", [jid]).unwrap();
        assert_eq!(check_token(&c, &tok, iid).unwrap(), (jid, iid));
        assert!(check_token(&c, &tok, iid + 1).is_err(), "another issue is refused");
        assert!(check_token(&c, "nope", iid).is_err());
        for _ in 0..MAX_CALLS {
            spend(&c, &tok, 0, 1).unwrap();
        }
        assert!(spend(&c, &tok, 0, 1).is_err(), "the call cap holds");
        revoke(&c, jid);
        assert!(check_token(&c, &tok, iid).is_err(), "revoked at the end");
    }
}