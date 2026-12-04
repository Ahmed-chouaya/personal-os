//! Outside accounts through the Composio CLI (already logged in by the author).
//! Only this module calls `composio`, and only for the slugs below and the LinkedIn video endpoints
//! baked into `video_init`/`video_finalize` (v4.8). Agents never can.
use serde_json::{Value, json};
use std::path::Path;
use std::process::Command;

/// Always shown in Accounts; any other connected toolkit is listed too.
pub const TOOLKITS: &[&str] = &["github", "gmail", "googlecalendar", "linkedin", "twitter", "reddit"];

pub fn valid_toolkit(t: &str) -> bool {
    (2..=40).contains(&t.len()) && t.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
}

/// Autonomous: the daemon may call these to build context.
pub const READ: &[&str] = &[
    "GMAIL_FETCH_EMAILS",
    "GOOGLECALENDAR_EVENTS_LIST_ALL_CALENDARS",
    "GITHUB_LIST_REPOSITORIES_FOR_THE_AUTHENTICATED_USER",
    "LINKEDIN_GET_MY_INFO",
    "LINKEDIN_GET_VIDEOS", // v4.8: the upload's processing status
];
/// Approval required: only the action executor, only for an action the author approved.
pub const POST: &[&str] = &["LINKEDIN_CREATE_LINKED_IN_POST", "LINKEDIN_CREATE_VIDEO_POST", "TWITTER_CREATION_OF_A_POST", "REDDIT_CREATE_REDDIT_POST"];

/// Permission check. Anything unlisted is restricted.
fn check(slug: &str, list: &[&str]) -> Result<(), String> {
    if list.contains(&slug) {
        Ok(())
    } else if POST.contains(&slug) {
        Err(format!("{slug} needs an approved action"))
    } else {
        Err(format!("{slug} is restricted"))
    }
}

fn bin() -> String {
    std::env::var("POS_COMPOSIO").unwrap_or_else(|_| "composio".into())
}

/// Run the CLI with a hard time limit and parse its JSON stdout.
fn cli(secs: u32, args: &[&str]) -> Result<Value, String> {
    let out = Command::new("timeout")
        .arg(secs.to_string())
        .arg(bin())
        .args(args)
        .output()
        .map_err(|e| format!("cannot run composio: {e}"))?;
    let stdout = String::from_utf8_lossy(&out.stdout);
    serde_json::from_str(stdout.trim()).map_err(|_| {
        let err = String::from_utf8_lossy(&out.stderr);
        format!("composio failed ({}): {}", out.status, format!("{stdout} {err}").trim().chars().take(400).collect::<String>())
    })
}

/// Autonomous reads for context. Only READ slugs.
pub fn read(slug: &str, args: &Value) -> Result<Value, String> {
    check(slug, READ)?;
    let v = cli(30, &["execute", slug, "-d", &args.to_string()])?;
    if v["successful"].as_bool() == Some(true) { Ok(v["data"].clone()) } else { Err(v["error"].as_str().unwrap_or("unknown composio error").to_string()) }
}

pub enum PostError {
    /// Definitely not sent: safe to retry.
    Failed(String),
    /// May have been sent (timeout, crash, unreadable reply): check the platform first.
    Unknown(String),
}

/// A read the author allowed in the dashboard (Rust only stores `allowed` for readOnlyHint actions).
/// Runs only when the author accepts a chat proposal.
pub fn read_permitted(c: &rusqlite::Connection, slug: &str) -> Result<(), String> {
    let perm: Option<String> = c.query_row("SELECT perm FROM tools WHERE slug=?1 AND tags LIKE '%\"readOnlyHint\"%'", [slug], |r| r.get(0)).ok();
    if POST.contains(&slug) {
        return Err(format!("{slug} is a post action"));
    }
    if perm.as_deref() != Some("allowed") && !READ.contains(&slug) {
        return Err(format!("{slug} is not allowed; allow it in Settings → Accounts"));
    }
    Ok(())
}

/// Call only after `read_permitted` (kept apart so the DB lock isn't held during the CLI call).
pub fn run_permitted_read(slug: &str, args: &Value) -> Result<Value, String> {
    let v = cli(30, &["execute", slug, "-d", &args.to_string()])?;
    if v["successful"].as_bool() == Some(true) { Ok(v["data"].clone()) } else { Err(v["error"].as_str().unwrap_or("unknown composio error").to_string()) }
}

/// Actions a toolkit offers, as `[{slug, name, description, tags}]`.
pub fn tools_list(toolkit: &str) -> Result<Vec<Value>, String> {
    if !valid_toolkit(toolkit) {
        return Err("bad toolkit".into());
    }
    match cli(60, &["tools", "list", toolkit])? {
        Value::Array(a) => Ok(a),
        v => v["items"].as_array().cloned().ok_or_else(|| "unexpected tools list output".into()),
    }
}

/// Approval-required writes. Only the action executor calls this, for an action it has claimed.
pub fn post(slug: &str, args: &Value) -> Result<Value, PostError> {
    check(slug, POST).map_err(PostError::Failed)?;
    match cli(120, &["execute", slug, "-d", &args.to_string()]) {
        Err(e) if e.starts_with("cannot run") => Err(PostError::Failed(e)),
        Err(e) => Err(PostError::Unknown(e)),
        Ok(v) if v["successful"].as_bool() == Some(true) => Ok(v["data"].clone()),
        Ok(v) if v["successful"].as_bool() == Some(false) => Err(PostError::Failed(v["error"].as_str().unwrap_or("rejected").to_string())),
        Ok(v) => Err(PostError::Unknown(v.to_string().chars().take(300).collect())),
    }
}

// ---- v4.8: LinkedIn video posting ----

/// The LinkedIn API version. `202601` (the newest) denies /rest/videos; the spike proved 202611.
/// When LinkedIn rotates it, init fails with NONEXISTENT_VERSION naming this constant.
pub const LINKEDIN_VERSION: &str = "202611";
const LINKEDIN_VIDEOS: &str = "https://api.linkedin.com/rest/videos";

/// A person URN this daemon may upload as. Organization pages are out of scope.
pub fn valid_owner(urn: &str) -> bool {
    urn.strip_prefix("urn:li:person:").is_some_and(|id| (1..=64).contains(&id.len()) && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'))
}

/// The pre-signed upload target: https, LinkedIn's own host, no userinfo or port, under /dms-uploads/.
/// A URL that fails any of these is refused before a byte leaves the machine.
pub fn valid_upload_url(url: &str) -> bool {
    let Some(rest) = url.strip_prefix("https://") else { return false };
    if rest.contains('@') || rest.starts_with('[') {
        return false;
    }
    let (host, path) = rest.split_once('/').unwrap_or((rest, ""));
    let host_ok = (host == "linkedin.com" || host.ends_with(".linkedin.com")) && host.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-');
    host_ok && !host.contains(':') && path.starts_with("dms-uploads/")
}

/// One `composio proxy` call to the videos endpoint. The method, URL and headers are baked in:
/// no caller supplies a URL, so `proxy` cannot be steered into arbitrary authenticated REST.
fn proxy_videos(secs: u32, action: &str, body: &Value) -> Result<Option<Value>, String> {
    if action != "initializeUpload" && action != "finalizeUpload" {
        return Err("refused a LinkedIn action outside the video endpoints".into());
    }
    let url = format!("{LINKEDIN_VIDEOS}?action={action}");
    let ver = format!("LinkedIn-Version: {LINKEDIN_VERSION}");
    let data = body.to_string();
    let out = Command::new("timeout")
        .args([&secs.to_string(), &bin(), "proxy", &url, "--toolkit", "linkedin", "-X", "POST", "-H", "X-Restli-Protocol-Version: 2.0.0", "-H", &ver, "-H", "Content-Type: application/json", "-d", &data])
        .output()
        .map_err(|e| format!("cannot run composio: {e}"))?;
    if !out.status.success() {
        return Err(format!("linkedin {action} failed ({}): {}", out.status, String::from_utf8_lossy(&out.stderr).trim().chars().take(300).collect::<String>()));
    }
    let stdout = String::from_utf8_lossy(&out.stdout);
    let s = stdout.trim();
    if s.is_empty() {
        return Ok(None); // finalizeUpload answers with no body
    }
    serde_json::from_str(s).map(Some).map_err(|_| "linkedin answered with something that is not JSON".to_string())
}

/// What `initializeUpload` returns: the video URN, the finalize token, and the parts to PUT.
pub struct VideoUpload {
    pub urn: String,
    pub token: String,
    /// (url, first byte, last byte) per upload instruction.
    pub parts: Vec<(String, u64, u64)>,
}

pub fn video_init(owner: &str, size: u64) -> Result<VideoUpload, PostError> {
    if !valid_owner(owner) {
        return Err(PostError::Failed("your LinkedIn id is not a person URN; reconnect LinkedIn".into()));
    }
    let v = proxy_videos(90, "initializeUpload", &json!({"initializeUploadRequest": {"owner": owner, "fileSizeBytes": size}})).map_err(PostError::Failed)?;
    let val = v.as_ref().and_then(|v| v.get("value")).or(v.as_ref()).ok_or_else(|| PostError::Failed("LinkedIn returned no upload instructions".into()))?;
    let urn = val["video"].as_str().ok_or_else(|| PostError::Failed("LinkedIn returned no video id".into()))?.to_string();
    if !urn.starts_with("urn:li:video:") {
        return Err(PostError::Failed("LinkedIn returned an unexpected video id".into()));
    }
    let token = val["uploadToken"].as_str().unwrap_or("").to_string();
    let parts: Vec<(String, u64, u64)> = val["uploadInstructions"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|p| Some((p["uploadUrl"].as_str()?.to_string(), p["firstByte"].as_u64().unwrap_or(0), p["lastByte"].as_u64().unwrap_or(size.saturating_sub(1)))))
                .collect()
        })
        .unwrap_or_default();
    if parts.is_empty() {
        return Err(PostError::Failed("LinkedIn returned no upload URL".into()));
    }
    Ok(VideoUpload { urn, token, parts })
}

pub fn video_finalize(upload: &VideoUpload, etags: &[String]) -> Result<(), PostError> {
    proxy_videos(90, "finalizeUpload", &json!({"finalizeUploadRequest": {"video": upload.urn, "uploadToken": upload.token, "uploadedPartIds": etags}})).map(|_| ()).map_err(PostError::Failed)
}

/// The upload's processing state, from the allow-listed GET_VIDEOS tool.
pub fn video_status(urn: &str) -> Result<Option<String>, String> {
    let data = read("LINKEDIN_GET_VIDEOS", &json!({"video_urn": urn}))?;
    let st = data["value"]["status"].as_str().or_else(|| data["status"].as_str()).or_else(|| data["value"].as_array().and_then(|a| a.first()).and_then(|x| x["status"].as_str()));
    Ok(st.map(String::from))
}

/// PUT one part of the video to its pre-signed URL with curl, returning the ETag to finalize with.
/// `-q` ignores a leftover `.curlrc`, `--noproxy '*'` bypasses proxy env, https only, no redirects.
pub fn put_file(url: &str, path: &Path, start: u64, end: u64, size: u64) -> Result<String, PostError> {
    if !valid_upload_url(url) {
        return Err(PostError::Failed("refused an upload address that is not LinkedIn's".into()));
    }
    let curl = std::env::var("POS_CURL").unwrap_or_else(|_| "curl".into());
    let headers = std::env::temp_dir().join(format!("posd-put-{}-{start}.h", std::process::id()));
    let range = format!("Content-Range: bytes {start}-{end}/{size}");
    let out = Command::new(&curl)
        .args(["-q", "--noproxy", "*", "--proto", "=https", "--proto-redir", "=https", "--max-redirs", "0", "-sS", "-X", "PUT", "-H", "Content-Type: video/mp4", "-H", &range, "--upload-file"])
        .arg(path)
        .arg("-D")
        .arg(&headers)
        .args(["-o", "/dev/null", "--max-time", "600", url])
        .output()
        .map_err(|_| PostError::Failed("could not run curl".into()))?;
    let etag = std::fs::read_to_string(&headers).ok().and_then(|h| h.lines().find(|l| l.to_ascii_lowercase().starts_with("etag:")).map(|l| l[5..].trim().to_string()));
    let _ = std::fs::remove_file(&headers);
    if !out.status.success() {
        return Err(PostError::Failed("the video upload failed; nothing was posted".into()));
    }
    etag.filter(|e| !e.is_empty()).ok_or_else(|| PostError::Failed("LinkedIn sent no upload receipt; nothing was posted".into()))
}

/// `{toolkit: {connected, accounts}}` for the offered toolkits.
pub fn connections() -> Result<Value, String> {
    Ok(parse_connections(&cli(30, &["connections", "list"])?))
}

fn active(x: &Value) -> bool {
    x["status"].as_str().is_none_or(|s| s.eq_ignore_ascii_case("active"))
}

/// Accepts either `{toolkit: [accounts]}` or a list of accounts that each name their toolkit.
fn parse_connections(v: &Value) -> Value {
    let list = v.as_array().or_else(|| v["connections"].as_array()).or_else(|| v["items"].as_array());
    let mut names: Vec<String> = TOOLKITS.iter().map(|t| t.to_string()).collect();
    let found: Vec<String> = match list {
        Some(l) => l.iter().filter_map(|x| find_str(x, "toolkit").or_else(|| find_str(x, "slug"))).collect(),
        None => v.as_object().map(|o| o.keys().cloned().collect()).unwrap_or_default(),
    };
    for f in found.into_iter().map(|f| f.to_lowercase()).filter(|f| valid_toolkit(f)) {
        if !names.contains(&f) {
            names.push(f);
        }
    }
    json!(names.iter().map(|t| {
        let t = t.as_str();
        let (connected, accts) = match list {
            Some(l) => {
                let mine: Vec<&Value> = l.iter().filter(|x| find_str(x, "toolkit").or_else(|| find_str(x, "slug")).is_some_and(|s| s.eq_ignore_ascii_case(t))).collect();
                (mine.iter().any(|x| active(x)), json!(mine))
            }
            None => match &v[t] {
                Value::Array(a) => (a.iter().any(active), v[t].clone()),
                Value::Object(o) => (!o.is_empty() && active(&v[t]), v[t].clone()),
                _ => (false, Value::Null),
            },
        };
        (t.to_string(), json!({"connected": connected, "accounts": accts}))
    }).collect::<serde_json::Map<_, _>>())
}

pub fn link(toolkit: &str) -> Result<String, String> {
    if !valid_toolkit(toolkit) {
        return Err("toolkit must be a slug like gmail or notion".into());
    }
    let v = cli(60, &["link", toolkit, "--no-wait", "--no-browser"])?;
    find_str(&v, "redirect_url").ok_or_else(|| format!("no redirect_url in: {}", v.to_string().chars().take(300).collect::<String>()))
}

/// First string value under `key`, searched depth-first (CLI and tool outputs nest differently).
pub fn find_str(v: &Value, key: &str) -> Option<String> {
    match v {
        Value::Object(o) => o.get(key).and_then(|x| x.as_str().map(String::from)).or_else(|| o.values().find_map(|x| find_str(x, key))),
        Value::Array(a) => a.iter().find_map(|x| find_str(x, key)),
        _ => None,
    }
}

// shortcut: context is the raw JSON cut to 6000 chars; pick fields per toolkit if prompts get noisy.
fn summary(name: &str, slug: &str, args: Value) -> String {
    match read(slug, &args) {
        Ok(d) => {
            let s = d.to_string();
            let cut: String = s.chars().take(6000).collect();
            format!("{cut}{}", if s.len() > cut.len() { " …(cut)" } else { "" })
        }
        Err(e) if e.contains("No active connection") => format!("({name}: not connected)"),
        Err(e) => format!("({name}: unavailable: {})", e.chars().take(200).collect::<String>()),
    }
}

pub fn gmail() -> String {
    summary("gmail", "GMAIL_FETCH_EMAILS", json!({"query": "newer_than:2d -category:promotions -category:social", "max_results": 20, "verbose": false}))
}

pub fn calendar(now: i64) -> String {
    use chrono::{Local, TimeZone};
    let start = crate::sched::local_midnight(now);
    let f = |t: i64| Local.timestamp_opt(t, 0).single().map(|d| d.to_rfc3339()).unwrap_or_default();
    summary(
        "calendar",
        "GOOGLECALENDAR_EVENTS_LIST_ALL_CALENDARS",
        json!({"time_min": f(start), "time_max": f(start + 2 * 86400), "single_events": true}),
    )
}

pub fn github() -> String {
    summary("github", "GITHUB_LIST_REPOSITORIES_FOR_THE_AUTHENTICATED_USER", json!({"per_page": 30, "sort": "pushed"}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn upload_targets_are_linkedin_only() {
        assert!(valid_upload_url("https://www.linkedin.com/dms-uploads/mp/v2/x/upload?x=1"));
        assert!(valid_upload_url("https://media.linkedin.com/dms-uploads/a"));
        for bad in [
            "file:///etc/passwd",
            "http://www.linkedin.com/dms-uploads/x",
            "https://evil.tld/dms-uploads/x",
            "https://www.linkedin.com.evil.tld/dms-uploads/x",
            "https://user@www.linkedin.com/dms-uploads/x",
            "https://www.linkedin.com:8443/dms-uploads/x",
            "https://www.linkedin.com/other/x",
            "https://127.0.0.1/dms-uploads/x",
        ] {
            assert!(!valid_upload_url(bad), "{bad} must be refused");
        }
        assert!(valid_owner("urn:li:person:f5nuGLGjIq"));
        assert!(!valid_owner("urn:li:organization:1"), "organization pages are out of scope");
        assert!(!valid_owner("urn:li:person:a/b"));
    }

    #[test]
    fn video_slugs_are_allow_listed() {
        assert!(POST.contains(&"LINKEDIN_CREATE_VIDEO_POST"), "the post slug may be approved");
        assert!(READ.contains(&"LINKEDIN_GET_VIDEOS"), "the status tool is a read");
        assert!(read("LINKEDIN_CREATE_VIDEO_POST", &json!({})).is_err(), "a post slug is never an autonomous read");
        assert!(proxy_videos(5, "deletePost", &json!({})).is_err(), "only the two video actions are baked in");
    }

    #[test]
    fn put_refuses_bad_urls_before_running_curl() {
        // A marker proves curl was never invoked for a refused target.
        let dir = std::env::temp_dir().join(format!("posd-put-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let fake = dir.join("curl");
        std::fs::write(&fake, format!("#!/bin/sh\n touch {}\n", dir.join("ran").display())).unwrap();
        std::fs::set_permissions(&fake, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
        unsafe { std::env::set_var("POS_CURL", &fake) };
        let r = put_file("file:///etc/passwd", &dir.join("v.mp4"), 0, 1, 2);
        unsafe { std::env::remove_var("POS_CURL") };
        assert!(r.is_err());
        assert!(!dir.join("ran").exists(), "curl must not run for a refused URL");
        std::fs::remove_dir_all(&dir).ok();
    }

    use super::*;
    #[test]
    fn allowlist_enforced() {
        assert!(check("GMAIL_FETCH_EMAILS", READ).is_ok());
        assert!(read("TWITTER_CREATION_OF_A_POST", &json!({})).is_err(), "the read path can never post");
        assert!(read("GMAIL_SEND_EMAIL", &json!({})).is_err());
        assert!(matches!(post("GMAIL_SEND_EMAIL", &json!({})), Err(PostError::Failed(_))), "unlisted is restricted");
    }
    #[test]
    fn connections_both_shapes() {
        let keyed = parse_connections(&json!({"linkedin": [{"id": "a", "status": "ACTIVE"}], "gmail": [{"id": "b", "status": "EXPIRED"}]}));
        assert_eq!(keyed["linkedin"]["connected"], true);
        assert_eq!(keyed["gmail"]["connected"], false);
        let list = parse_connections(&json!([{"id": "a", "toolkit": {"slug": "twitter"}, "status": "ACTIVE"}]));
        assert_eq!(list["twitter"]["connected"], true);
        assert_eq!(parse_connections(&json!({}))["github"]["connected"], false);
        assert_eq!(parse_connections(&json!({"notion": [{"id": "n", "status": "ACTIVE"}]}))["notion"]["connected"], true, "any app is listed");
        assert!(!valid_toolkit("../x") && valid_toolkit("google_sheets"));
    }

    #[test]
    fn read_allowed_requires_permission_and_read_only_tag() {
        let c = crate::db::mem();
        let ins = |slug: &str, tags: &str, perm: &str| {
            c.execute("INSERT INTO tools(slug,toolkit,name,description,tags,perm,updated_at) VALUES(?1,'x','n','d',?2,?3,0)", rusqlite::params![slug, tags, perm]).unwrap();
        };
        ins("NOTION_SEARCH", r#"["readOnlyHint"]"#, "blocked");
        ins("NOTION_DELETE", r#"["destructiveHint"]"#, "allowed"); // cannot happen via API, but must still be refused
        assert!(read_permitted(&c, "NOTION_SEARCH").unwrap_err().contains("not allowed"));
        assert!(read_permitted(&c, "NOTION_DELETE").unwrap_err().contains("not allowed"));
        assert!(read_permitted(&c, "TWITTER_CREATION_OF_A_POST").is_err());
        c.execute("UPDATE tools SET perm='allowed' WHERE slug='NOTION_SEARCH'", []).unwrap();
        assert!(read_permitted(&c, "NOTION_SEARCH").is_ok());
        assert!(read_permitted(&c, "GMAIL_FETCH_EMAILS").is_ok(), "built-in reads stay allowed");
    }

    #[test]
    fn finds_nested_string() {
        let v = json!({"data": {"x": [{"redirect_url": "https://a"}]}});
        assert_eq!(find_str(&v, "redirect_url").as_deref(), Some("https://a"));
    }
}
