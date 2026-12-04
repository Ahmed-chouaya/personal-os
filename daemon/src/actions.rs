//! Approved outside actions (posts). The author creating an action is the approval of that exact text.
use crate::{App, connectors, db};
use rusqlite::{Connection, params};
use serde::Serialize;
use serde_json::{Value, json};
use std::sync::Arc;
use std::time::Duration;


#[derive(Serialize)]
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
}

pub fn list(c: &Connection, cond: &str, p: impl rusqlite::Params) -> rusqlite::Result<Vec<Action>> {
    let mut st = c.prepare(&format!(
        "SELECT id,job_id,platform,text,title,subreddit,run_at,state,result,error,created_at,executed_at,creative_job_id,deliverable_id FROM actions WHERE {cond}"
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
pub fn recover(c: &Connection) {
    let n = c
        .execute("UPDATE actions SET state='unknown', error='daemon stopped while posting; check the platform before retrying' WHERE state='executing'", [])
        .unwrap_or(0);
    if n > 0 {
        db::event(c, None, "action_unknown", &format!("{n} post(s) interrupted mid-send"));
    }
}

pub fn creative_path(data: &std::path::Path, job_id: i64) -> std::path::PathBuf {
    data.join("jobs").join(job_id.to_string()).join("creative.png")
}

pub async fn executor(app: Arc<App>) {
    let c = db::open(&app.db_path).expect("open database");
    loop {
        let now = db::now();
        let late = db::setting_i64(&c, "post_late_hours");
        for a in list(&c, "state='scheduled' AND run_at<=?1 ORDER BY run_at", [now]).unwrap_or_default() {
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
    fn action(platform: &str) -> Action {
        Action { id: 1, job_id: None, platform: platform.into(), text: "hi".into(), title: Some("T".into()), subreddit: Some("rust".into()), run_at: 0, state: "scheduled".into(), result: None, error: None, created_at: 0, executed_at: None, creative_job_id: None, deliverable_id: None }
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
