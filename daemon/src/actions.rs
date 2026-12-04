//! Approved outside actions (posts). The author creating an action is the approval of that exact text.
use crate::{App, connectors, db};
use rusqlite::{Connection, params};
use serde::Serialize;
use serde_json::{Value, json};
use std::sync::Arc;
use std::time::Duration;


#[derive(Serialize, Clone)]
pub struct Action {
    pub id: i64,
    pub job_id: Option<i64>,
    pub platform: String,
    pub text: String,
    pub title: Option<String>,
    pub subreddit: Option<String>,
    pub run_at: i64,
    pub state: String,
    pub result: Option<String>,
    pub error: Option<String>,
    pub created_at: i64,
    pub executed_at: Option<i64>,
    pub creative_job_id: Option<i64>,
    pub deliverable_id: Option<i64>,
    /// v4.8: "text" | "image" | "video", the pipeline step, the approved owner, and the file's facts.
    pub kind: Option<String>,
    pub step: Option<String>,
    pub owner_urn: Option<String>,
    pub deliverable_mime: Option<String>,
    pub deliverable_name: Option<String>,
    pub deliverable_size: Option<i64>,
}

pub fn list(c: &Connection, cond: &str, p: impl rusqlite::Params) -> rusqlite::Result<Vec<Action>> {
    let mut st = c.prepare(&format!(
        "SELECT a.id,a.job_id,a.platform,a.text,a.title,a.subreddit,a.run_at,a.state,a.result,a.error,a.created_at,a.executed_at,a.creative_job_id,a.deliverable_id,
                a.kind,a.step,a.owner_urn,d.mime,d.name,d.size
         FROM actions a LEFT JOIN deliverables d ON d.id=a.deliverable_id WHERE {cond}"
    ))?;
    st.query_map(p, |r| {
        Ok(Action {
            id: r.get(0)?,
            job_id: r.get(1)?,
            platform: r.get(2)?,
            text: r.get(3)?,
            title: r.get(4)?,
            subreddit: r.get(5)?,
            run_at: r.get(6)?,
            state: r.get(7)?,
            result: r.get(8)?,
            error: r.get(9)?,
            created_at: r.get(10)?,
            executed_at: r.get(11)?,
            creative_job_id: r.get(12)?,
            deliverable_id: r.get(13)?,
            kind: r.get(14)?,
            step: r.get(15)?,
            owner_urn: r.get(16)?,
            deliverable_mime: r.get(17)?,
            deliverable_name: r.get(18)?,
            deliverable_size: r.get(19)?,
        })
    })?
    .collect()
}

#[derive(Debug, PartialEq)]
pub enum Due {
    Wait,
    Run,
    Missed,
}

/// A post runs at run_at, or late after sleep if within `late_hours`; otherwise it is missed.
pub fn decide(run_at: i64, now: i64, late_hours: i64) -> Due {
    if now < run_at {
        Due::Wait
    } else if now - run_at <= late_hours * 3600 {
        Due::Run
    } else {
        Due::Missed
    }
}

/// Tool slug and arguments for a platform. LinkedIn needs the author's URN from LINKEDIN_GET_MY_INFO.
/// `image` is a local PNG path (a rendered creative); only LinkedIn posts attach it.
pub fn post_call(a: &Action, linkedin_urn: Option<&str>, image: Option<&str>) -> Result<(&'static str, Value), String> {
    match a.platform.as_str() {
        "linkedin" => {
            let urn = linkedin_urn.ok_or("could not read your LinkedIn id")?;
            let mut args = json!({"author": urn, "commentary": a.text, "visibility": "PUBLIC", "lifecycleState": "PUBLISHED"});
            if let Some(path) = image {
                args["images"] = json!([path]);
            }
            Ok(("LINKEDIN_CREATE_LINKED_IN_POST", args))
        }
        "x" => Ok(("TWITTER_CREATION_OF_A_POST", json!({"text": a.text}))),
        "reddit" => Ok((
            "REDDIT_CREATE_REDDIT_POST",
            json!({"subreddit": a.subreddit.as_deref().unwrap_or(""), "title": a.title.as_deref().unwrap_or(""), "kind": "self", "text": a.text}),
        )),
        p => Err(format!("unknown platform {p}")),
    }
}

/// `urn:li:person:<id>` from a GET_MY_INFO response, whatever its nesting.
pub fn linkedin_urn(info: &Value) -> Option<String> {
    if let Some(u) = connectors::find_str(info, "author_id").filter(|u| u.starts_with("urn:li:")) {
        return Some(u);
    }
    connectors::find_str(info, "sub").or_else(|| connectors::find_str(info, "id")).map(|id| {
        if id.starts_with("urn:li:") { id } else { format!("urn:li:person:{id}") }
    })
}

/// On start: an action that was mid-post when the daemon died may or may not have posted.
/// v4.8: a video action is only ambiguous once it has reached the post call; anything earlier is
/// definitely not posted and safe to try again.
pub fn recover(c: &Connection) {
    let n = c
        .execute("UPDATE actions SET state='failed', error='interrupted before posting; safe to try again' WHERE state='executing' AND kind='video' AND coalesce(step,'') NOT IN ('posting')", [])
        .unwrap_or(0);
    let u = c
        .execute("UPDATE actions SET state='unknown', error='daemon stopped while posting; check the platform before retrying' WHERE state='executing'", [])
        .unwrap_or(0);
    if n + u > 0 {
        db::event(c, None, "action_unknown", &format!("{} post(s) interrupted mid-send", n + u));
    }
}

pub fn creative_path(data: &std::path::Path, job_id: i64) -> std::path::PathBuf {
    data.join("jobs").join(job_id.to_string()).join("creative.png")
}

pub async fn executor(app: Arc<App>) {
    let c = db::open_checked(&app.db_path).unwrap_or_else(|e| { eprintln!("actions: {e}"); std::process::exit(78) });
    loop {
        let late = db::setting_i64(&c, "post_late_hours");
        for a in list(&c, "a.state='scheduled' AND a.run_at<=?1 ORDER BY a.run_at", [db::now()]).unwrap_or_default() {
            // v4.8: per action, so a long pipeline earlier in the list cannot widen the late window.
            let now = db::now();
            match decide(a.run_at, now, late) {
                Due::Wait => {}
                Due::Missed => {
                    let _ = c.execute("UPDATE actions SET state='missed', error='PC was off or asleep past the late window' WHERE id=?1 AND state='scheduled'", [a.id]);
                    db::event(&c, None, "action_missed", &format!("{} post #{} missed", a.platform, a.id));
                }
                Due::Run => {
                    // Claim first; never retried automatically, so a crash cannot double-post.
                    if c.execute("UPDATE actions SET state='executing' WHERE id=?1 AND state='scheduled'", [a.id]).unwrap_or(0) != 1 {
                        continue;
                    }
                    app.notify();
                    // A video pipeline can run for minutes: give it its own task (v4.8).
                    if a.kind.as_deref() == Some("video") {
                        let app2 = app.clone();
                        tokio::spawn(async move { video_task(app2, a).await });
                        continue;
                    }
                    let id = a.id;
                    let studio_image = a.deliverable_id.and_then(|d| crate::studio::deliverable(&c, &app.data, d)).filter(|(_, m, _)| m.starts_with("image/")).map(|(p, _, _)| p);
                    let image = a.creative_job_id.map(|j| creative_path(&app.data, j)).or(studio_image).filter(|p| p.exists()).map(|p| p.to_string_lossy().to_string());
                    let res = tokio::task::spawn_blocking(move || run(&a, image.as_deref())).await.unwrap_or_else(|e| Err(connectors::PostError::Unknown(e.to_string())));
                    let (state, result, error) = outcome(res);
                    let _ = c.execute(
                        "UPDATE actions SET state=?1, result=?2, error=?3, executed_at=?4 WHERE id=?5 AND state='executing'",
                        params![state, result, error, db::now(), id],
                    );
                    db::event(&c, None, &format!("action_{state}"), &format!("post #{id}: {}", result.or(error).unwrap_or_default().chars().take(200).collect::<String>()));
                }
            }
            app.notify();
        }
        tokio::time::sleep(Duration::from_secs(30)).await;
    }
}

/// The video pipeline's own task: runs it to completion, then records the outcome.
async fn video_task(app: Arc<App>, a: Action) {
    let (dbp, data) = (app.db_path.clone(), app.data.clone());
    let id = a.id;
    let res = tokio::task::spawn_blocking(move || run_video(&dbp, &data, &a)).await.unwrap_or_else(|e| Err(connectors::PostError::Unknown(e.to_string())));
    let (state, result, error) = outcome(res);
    // This write is the only record of a post's terminal state; an open error is never swallowed.
    match db::open_checked(&app.db_path) {
        Ok(c) => {
            let _ = c.execute("UPDATE actions SET state=?1, result=?2, error=?3, executed_at=?4 WHERE id=?5 AND state='executing'", params![state, result, error, db::now(), id]);
            db::event(&c, None, &format!("action_{state}"), &format!("post #{id}: {}", result.or(error).unwrap_or_default().chars().take(200).collect::<String>()));
        }
        Err(e) => {
            let _ = std::fs::write(app.data.join("last-error"), format!("post #{id} finished ({state}) but the database could not be opened: {e}"));
            eprintln!("post #{id} finished ({state}) but the database could not be opened: {e}");
        }
    }
    app.notify();
}

/// The largest video the single-part pipeline accepts (the spike-proven envelope).
pub const MAX_VIDEO_BYTES: u64 = 20 << 20;

/// v4.8: init → PUT → finalize → poll → post. Steps 1–5 publish nothing, so every failure there is
/// definite; only the final `LINKEDIN_CREATE_VIDEO_POST` can be ambiguous.
fn run_video(db_path: &std::path::Path, data: &std::path::Path, a: &Action) -> Result<String, connectors::PostError> {
    use connectors::PostError::Failed;
    let c = db::open_checked(db_path).map_err(Failed)?;
    let step = |s: &str| { let _ = c.execute("UPDATE actions SET step=?1 WHERE id=?2", params![s, a.id]); };
    let id = a.deliverable_id.ok_or_else(|| Failed("no video is attached".into()))?;
    let (path, mime, _) = crate::studio::deliverable(&c, data, id).ok_or_else(|| Failed("the video file is missing".into()))?;
    // Re-read the file itself, never the columns: type and size must match what we checked at approval.
    let size = std::fs::metadata(&path).map_err(|_| Failed("the video file is missing".into()))?.len();
    if size == 0 || size > MAX_VIDEO_BYTES {
        return Err(Failed("the video is over the 20 MB upload limit".into()));
    }
    let mut head = [0u8; 16];
    let n = std::io::Read::read(&mut std::fs::File::open(&path).map_err(|_| Failed("the video file is missing".into()))?, &mut head).unwrap_or(0);
    let (kind, _, _) = crate::studio::mime(&head[..n]);
    if mime != "video/mp4" || kind != "video/mp4" {
        return Err(Failed("only an H.264 MP4 can be posted".into()));
    }
    // The approved identity must still be the live one.
    let owner = a.owner_urn.clone().ok_or_else(|| Failed("no LinkedIn identity was approved for this post".into()))?;
    let live = connectors::read("LINKEDIN_GET_MY_INFO", &json!({})).ok().and_then(|i| linkedin_urn(&i));
    if live.as_deref() != Some(owner.as_str()) {
        return Err(Failed("your LinkedIn identity changed since you approved this; schedule it again".into()));
    }
    step("init");
    let up = connectors::video_init(&owner, size)?;
    let _ = c.execute("UPDATE actions SET result=?1 WHERE id=?2", params![format!("uploading {}", up.urn), a.id]);
    step("put");
    let mut etags = vec![];
    for (url, start, end) in &up.parts {
        etags.push(connectors::put_file(url, &path, *start, *end, size)?);
    }
    step("finalized");
    connectors::video_finalize(&up, &etags)?;
    let mut available = false;
    for _ in 0..120 {
        match connectors::video_status(&up.urn) {
            Ok(Some(s)) if s.eq_ignore_ascii_case("AVAILABLE") => { available = true; break; }
            Ok(Some(s)) if s.to_ascii_uppercase().contains("FAIL") || s.eq_ignore_ascii_case("ERROR") => {
                return Err(Failed(format!("LinkedIn rejected the video ({s}); nothing was posted")));
            }
            Ok(_) => std::thread::sleep(Duration::from_secs(5)),
            Err(e) => return Err(Failed(format!("could not read the upload status: {}", e.chars().take(200).collect::<String>()))),
        }
    }
    if !available {
        return Err(Failed("LinkedIn is still processing the video after 10 minutes; nothing was posted".into()));
    }
    step("posting");
    let post = connectors::post("LINKEDIN_CREATE_VIDEO_POST", &json!({"video_urn": up.urn, "commentary": a.text, "visibility": "PUBLIC"}))?;
    Ok(connectors::find_str(&post, "url").or_else(|| connectors::find_str(&post, "id")).unwrap_or_else(|| format!("posted {}", up.urn)))
}

/// Only an explicit rejection is `failed` (safe to retry); anything unclear is `unknown`, so Retry can't double-post.
fn outcome(res: Result<String, connectors::PostError>) -> (&'static str, Option<String>, Option<String>) {
    match res {
        Ok(r) => ("done", Some(r), None),
        Err(connectors::PostError::Failed(e)) => ("failed", None, Some(e)),
        Err(connectors::PostError::Unknown(e)) => ("unknown", None, Some(format!("may have posted; check the platform before retrying: {e}"))),
    }
}

fn run(a: &Action, image: Option<&str>) -> Result<String, connectors::PostError> {
    let urn = if a.platform == "linkedin" { connectors::read("LINKEDIN_GET_MY_INFO", &json!({})).ok().and_then(|i| linkedin_urn(&i)) } else { None };
    let (slug, args) = post_call(a, urn.as_deref(), image).map_err(connectors::PostError::Failed)?;
    let data = connectors::post(slug, &args)?;
    Ok(connectors::find_str(&data, "url")
        .or_else(|| connectors::find_str(&data, "id"))
        .unwrap_or_else(|| data.to_string().chars().take(300).collect()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recover_is_step_aware() {
        let c = db::mem();
        let ins = |kind: &str, step: Option<&str>| {
            c.execute("INSERT INTO actions(platform,text,run_at,created_at,state,kind,step) VALUES('linkedin','hi',0,0,'executing',?1,?2)", params![kind, step]).unwrap();
            c.last_insert_rowid()
        };
        let pre = ins("video", Some("put"));
        let posting = ins("video", Some("posting"));
        let text = ins("text", None);
        recover(&c);
        assert_eq!(list(&c, "a.id=?1", [pre]).unwrap()[0].state, "failed", "an interrupted upload never posted");
        assert_eq!(list(&c, "a.id=?1", [posting]).unwrap()[0].state, "unknown", "only the post call is ambiguous");
        assert_eq!(list(&c, "a.id=?1", [text]).unwrap()[0].state, "unknown");
    }

    #[test]
    fn v2_backfills_a_legacy_action_kind() {
        // A pre-v5 database with no `kind` column and user_version 0, built by hand.
        let dir = std::env::temp_dir().join(format!("posd-kind-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("posd.db");
        {
            let c = rusqlite::Connection::open(&p).unwrap();
            c.execute_batch(
                "CREATE TABLE actions(id INTEGER PRIMARY KEY, job_id INTEGER, platform TEXT NOT NULL, text TEXT NOT NULL, title TEXT, subreddit TEXT, run_at INTEGER NOT NULL, state TEXT NOT NULL DEFAULT 'scheduled', result TEXT, error TEXT, created_at INTEGER NOT NULL, executed_at INTEGER, deliverable_id INTEGER);
                 INSERT INTO actions(platform,text,run_at,created_at,deliverable_id) VALUES('linkedin','hi',0,0,7);
                 INSERT INTO actions(platform,text,run_at,created_at) VALUES('x','hi',0,0);",
            )
            .unwrap();
        }
        let c = db::open_owner(&p).unwrap();
        let kinds: Vec<String> = list(&c, "1 ORDER BY a.id", []).unwrap().into_iter().map(|a| a.kind.unwrap_or_default()).collect();
        assert_eq!(kinds, vec!["image", "text"], "a studio image post keeps its image");
        assert_eq!(db::schema_version(&c).0, db::target_version());
        std::fs::remove_dir_all(&dir).ok();
    }

    use super::*;
    fn action(platform: &str) -> Action {
        Action { id: 1, job_id: None, platform: platform.into(), text: "hi".into(), title: Some("T".into()), subreddit: Some("rust".into()), run_at: 0, state: "scheduled".into(), result: None, error: None, created_at: 0, executed_at: None, creative_job_id: None, deliverable_id: None, kind: None, step: None, owner_urn: None, deliverable_mime: None, deliverable_name: None, deliverable_size: None }
    }
    #[test]
    fn unclear_results_are_unknown() {
        use connectors::PostError::*;
        assert_eq!(outcome(Ok("id".into())).0, "done");
        assert_eq!(outcome(Err(Failed("400".into()))).0, "failed");
        assert_eq!(outcome(Err(Unknown("timeout".into()))).0, "unknown");
    }

    #[test]
    fn late_window() {
        assert_eq!(decide(100, 50, 6), Due::Wait);
        assert_eq!(decide(100, 100 + 6 * 3600, 6), Due::Run);
        assert_eq!(decide(100, 101 + 6 * 3600, 6), Due::Missed);
    }
    #[test]
    fn post_args() {
        assert!(post_call(&action("linkedin"), None, None).is_err());
        let (s, a) = post_call(&action("linkedin"), Some("urn:li:person:abc"), Some("/p/c.png")).unwrap();
        assert_eq!(s, "LINKEDIN_CREATE_LINKED_IN_POST");
        assert_eq!(a["author"], "urn:li:person:abc");
        assert_eq!(a["images"][0], "/p/c.png");
        assert_eq!(post_call(&action("reddit"), None, Some("/p/c.png")).unwrap().1.get("images"), None, "images only on LinkedIn");
    }
    #[test]
    fn urn_from_info() {
        assert_eq!(linkedin_urn(&json!({"response_data": {"sub": "abc"}})).as_deref(), Some("urn:li:person:abc"));
        assert_eq!(linkedin_urn(&json!({"author_id": "urn:li:person:z"})).as_deref(), Some("urn:li:person:z"));
    }
}
