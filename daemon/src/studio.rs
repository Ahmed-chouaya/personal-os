//! Studio jobs (spec v4.4): one sandboxed creative run with the author's skills, the motion kit and kokoro.
//! The `claude` process runs outside Claude Code's sandbox with the author's login; every command it runs is confined.
use crate::{db, ocsandbox, uploads};
use rusqlite::{Connection, params};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

pub const MAX_FILES: usize = 50;
const MAX_FILE: u64 = 500 << 20;
const MAX_TOTAL: u64 = 2 << 30;
const FLOOR: u64 = 2 << 30;

fn home() -> PathBuf {
    PathBuf::from(std::env::var("HOME").unwrap_or_else(|_| "/".into()))
}

/// `POS_CACHE_DIR`, by default `~/.cache/personal-os` (e2e points it at a temp folder).
pub fn cache_dir() -> PathBuf {
    std::env::var("POS_CACHE_DIR").map(PathBuf::from).unwrap_or_else(|_| home().join(".cache/personal-os"))
}

pub fn workspace(job: i64) -> PathBuf {
    cache_dir().join("studio").join(job.to_string())
}

fn plugin_dir(job: i64) -> PathBuf {
    cache_dir().join("studio").join(format!("{job}.plugin"))
}

/// The sandbox is off only for e2e with the fake claude (`POS_E2E=1`, `POS_SANDBOX=off`, `POS_CLAUDE` set).
pub fn sandbox_on() -> bool {
    let off = std::env::var("POS_SANDBOX").as_deref() == Ok("off");
    let e2e = std::env::var("POS_E2E").as_deref() == Ok("1") && std::env::var("POS_CLAUDE").is_ok();
    if off && !e2e {
        eprintln!("posd: POS_SANDBOX=off ignored outside e2e");
    }
    !(off && e2e)
}

/// The enabled skills in the store (`<data>/skills/<slug>/` with `enabled: true`): (slug, path).
fn enabled_skills(skills: &Path) -> std::io::Result<Vec<(String, PathBuf)>> {
    let mut out = vec![];
    for e in std::fs::read_dir(skills).into_iter().flatten().flatten() {
        let dir = e.path();
        let on = std::fs::read_to_string(dir.join(".pos-skill.json")).ok().and_then(|s| serde_json::from_str::<Value>(&s).ok()).is_some_and(|v| v["enabled"] == true);
        if e.file_type().is_ok_and(|t| t.is_dir()) && on && dir.join("SKILL.md").is_file() {
            out.push((e.file_name().to_string_lossy().to_string(), dir));
        }
    }
    Ok(out)
}

/// Free bytes on the filesystem holding `p` (`df`, so no extra crate).
pub fn free_bytes(p: &Path) -> Option<u64> {
    let out = std::process::Command::new("df").args(["--output=avail", "-B1"]).arg(p).output().ok()?;
    String::from_utf8_lossy(&out.stdout).lines().nth(1)?.trim().parse().ok()
}

fn min_free() -> u64 {
    std::env::var("POS_MIN_FREE_GB").ok().and_then(|v| v.parse::<u64>().ok()).unwrap_or(5) << 30
}

/// The directory `node` runs from (`<prefix>/bin/node`), so a version-manager install stays readable.
pub fn node_prefix() -> Option<PathBuf> {
    let path = std::env::var("PATH").ok()?;
    let node = path.split(':').map(|d| Path::new(d).join("node")).find(|p| p.exists())?;
    Some(std::fs::canonicalize(node).ok()?.parent()?.parent()?.to_path_buf())
}

fn uid() -> u32 {
    std::fs::metadata("/proc/self").map(|m| std::os::unix::fs::MetadataExt::uid(&m)).unwrap_or(1000)
}

/// The daemon-written Claude Code settings (v4.4 §9 to §11): reads are an allowlist, writes go to the workspace only.
pub fn settings(ws: &Path, plugin: &Path, kokoro: &Path, node: Option<&Path>, data: &Path, uid: u32, sandbox: bool) -> Value {
    let h = home();
    let w = ws.to_string_lossy().to_string();
    let p = |x: PathBuf| x.to_string_lossy().to_string();
    let mut allow_read = vec![w.clone(), p(plugin.into()), p(kokoro.into()), p(h.join(".cache/personal-os/toolchain")), p(h.join(".cache/ms-playwright")), p(h.join(".local/bin")), p(h.join(".local/share/uv")), p(h.join(".cache/uv"))];
    if let Some(n) = node {
        // Never the whole prefix: node at ~/.local/bin/node would expose the data folder.
        for sub in ["bin", "lib/node_modules"] {
            let d = n.join(sub);
            if d.exists() {
                allow_read.push(p(d));
            }
        }
    }
    // Explicit denies win over an allow that slips inside one of them.
    let mut deny_read = vec!["~/".to_string(), "/tmp".to_string(), "/var/tmp".to_string(), "/dev/shm".to_string(), format!("/run/user/{uid}")];
    for secret in [data.to_path_buf(), home().join(".ssh"), home().join(".claude"), home().join(".composio"), home().join(".local/share/opencode")] {
        deny_read.push(p(secret));
    }
    let tool = |d: &str| p(h.join(".cache/personal-os/toolchain").join(d));
    json!({
        "env": {
            "npm_config_cache": format!("{w}/.npm"), "XDG_CACHE_HOME": format!("{w}/.cache"), "UV_CACHE_DIR": format!("{w}/.uv"),
            "HOME": format!("{w}/.home"), "XDG_CONFIG_HOME": format!("{w}/.home/.config"), "XDG_DATA_HOME": format!("{w}/.home/.local/share"),
            "TMPDIR": format!("{w}/.tmp"),
            "PLAYWRIGHT_BROWSERS_PATH": p(h.join(".cache/ms-playwright")), "REMOTION_TOOLCHAIN": tool("remotion"), "MOTION_KIT": tool("motion-kit"),
            "CLAUDE_CODE_SUBPROCESS_ENV_SCRUB": "1"
        },
        "disableAllHooks": true,
        "sandbox": {
            "enabled": sandbox, "failIfUnavailable": true, "allowUnsandboxedCommands": false, "autoAllowBashIfSandboxed": true, "excludedCommands": [],
            "filesystem": {
                "denyRead": deny_read,
                "allowRead": allow_read,
                "allowWrite": [w.clone()]
            },
            "network": {"allowedDomains": ["freesound.org", "cdn.freesound.org", "fonts.googleapis.com", "fonts.gstatic.com"], "allowLocalBinding": true}
        },
        "permissions": {"allow": ["Bash", "Skill", format!("Read(/{w}/**)")]}
    })
}

fn voice_sh(kokoro: &Path) -> String {
    if kokoro.as_os_str().is_empty() {
        return "#!/bin/sh\necho 'Narration is not set up: the author has not set kokoro_dir in Settings.' >&2\nexit 1\n".into();
    }
    format!(
        "#!/bin/sh\n# Narration with the author's local kokoro model: voice.sh \"text\" out.wav [voice]\n\
         set -e; T=$(mktemp -p \"$PWD\" -t vo.XXXX.txt); printf '%s\\n' \"$1\" > \"$T\"; OUT=$(realpath -m \"$2\")\n\
         cd '{}' && UV_CACHE_DIR=\"$OLDPWD/.uv\" uv run --offline --no-sync kokoro-tts \"$T\" \"$OUT\" --voice \"${{3:-am_michael}}\" --lang en-us; rm -f \"$T\"\n",
        kokoro.to_string_lossy().replace('\'', "")
    )
}

/// Copies a folder without ever following a symlink (skipped), and without a `publish/` step folder.
fn copy_tree(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for e in std::fs::read_dir(from)? {
        let e = e?;
        let t = e.file_type()?;
        let name = e.file_name();
        if t.is_symlink() || name == "publish" {
            continue;
        }
        if t.is_dir() {
            copy_tree(&e.path(), &to.join(&name))?;
        } else if t.is_file() {
            std::fs::copy(e.path(), to.join(&name))?;
        }
    }
    Ok(())
}

/// The same plugin folder, but only the given slugs (a v5 agent's skills).
fn build_plugin_by_slug(skills: &Path, slugs: &[String], out: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(out.join(".claude-plugin"))?;
    std::fs::write(out.join(".claude-plugin/plugin.json"), r#"{"name":"pos-studio","description":"Personal OS studio skills","version":"1.0.0"}"#)?;
    for name in slugs {
        let dir = skills.join(name);
        if dir.join("SKILL.md").is_file() {
            copy_tree(&dir, &out.join("skills").join(name))?;
        }
    }
    Ok(())
}

/// Every enabled skill slug (the studio's list; agent runs use their own).
pub fn enabled_skill_slugs(data: &Path) -> Vec<String> {
    enabled_skills(&data.join("skills")).map(|v| v.into_iter().map(|(n, _)| n).collect()).unwrap_or_default()
}

/// A safe file name for `inputs/`: the last path part, plain characters only.
fn input_name(name: &str, n: usize) -> String {
    let base: String = Path::new(name).file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default().chars().map(|c| if c.is_alphanumeric() || "._- ".contains(c) { c } else { '_' }).collect();
    let base = base.trim_start_matches('.').trim().to_string();
    if base.is_empty() { format!("file-{n}") } else { base }
}

/// Removes a folder without following symlinks (std's remove_dir_all doesn't follow them).
fn remove(p: &Path) {
    if std::fs::symlink_metadata(p).is_ok() {
        let r = if std::fs::symlink_metadata(p).is_ok_and(|m| m.is_dir()) { std::fs::remove_dir_all(p) } else { std::fs::remove_file(p) };
        let _ = r;
    }
}

/// Prepares a fresh workspace and returns the sandbox for the runner. Fails with a plain reason.
/// `brief` is the full BRIEF.md text; `skills` are the slugs to copy (v5: an agent's list, the
/// studio's every enabled skill). `oc` picks the engine: OpenCode gets skills in `.opencode/skills/`
/// and an auth-only login DB copy instead of a Claude plugin folder and settings file.
pub fn prepare(data: &Path, c: &Connection, job: &db::Job, brief: &str, skills: &[String], oc: bool) -> Result<crate::runner::Sandbox, String> {
    let ws = workspace(job.id);
    let plugin = plugin_dir(job.id);
    remove(&ws);
    remove(&plugin);
    std::fs::create_dir_all(cache_dir().join("studio")).map_err(|e| e.to_string())?;
    match free_bytes(&cache_dir()) {
        Some(f) if f < min_free() => return Err(format!("Not enough disk space: the studio needs {} GB free", min_free() >> 30)),
        _ => {}
    }
    for d in ["inputs", "outputs", ".tmp", ".home"] {
        std::fs::create_dir_all(ws.join(d)).map_err(|e| e.to_string())?;
    }
    // v5 phase 2: the agent's `pos` CLI lives in the workspace.
    crate::pos::write_client(&ws).map_err(|e| format!("could not write the pos CLI: {e}"))?;
    let kokoro = PathBuf::from(db::setting(c, "kokoro_dir").trim());
    std::fs::write(ws.join("BRIEF.md"), brief).map_err(|e| e.to_string())?;
    std::fs::write(ws.join("voice.sh"), voice_sh(&kokoro)).map_err(|e| e.to_string())?;
    std::fs::set_permissions(ws.join("voice.sh"), std::os::unix::fs::PermissionsExt::from_mode(0o755)).map_err(|e| e.to_string())?;
    // v5 projects: a disposable, sanitized checkout the run works in.
    if let Some(id) = job.project_id {
        if let Some(p) = db::project(c, id).map_err(|e| e.to_string())? {
            let sha = crate::projects::snapshot(data, &p, &ws.join("repo"))?;
            // The pos CLI follows the run into its checkout (the cwd is `repo/`).
            let _ = crate::pos::write_client(&ws.join("repo"));
            let _ = c.execute("UPDATE projects SET last_snapshot_at=?1, last_sha=?2 WHERE id=?3", rusqlite::params![db::now(), sha, p.id]);
        }
    }
    let jdir = data.join("jobs").join(job.id.to_string());
    let atts: Vec<uploads::Attachment> = job.attachments.as_deref().and_then(|a| serde_json::from_str(a).ok()).unwrap_or_default();
    for (n, a) in atts.iter().enumerate() {
        let _ = std::fs::copy(jdir.join("attachments").join(&a.file), ws.join("inputs").join(input_name(&a.name, n)));
    }
    let mut sandbox = crate::runner::Sandbox {
        workspace: ws.clone(),
        enabled: sandbox_on(),
        settings: None,
        plugin_dir: None,
        socket: None,
        kokoro: if kokoro.as_os_str().is_empty() { None } else { Some(kokoro.clone()) },
        timeout: Some(std::time::Duration::from_secs(db::setting_i64(c, "studio_timeout").clamp(15, 240) as u64 * 60)),
        // A sandbox bind must never expose these (v5 Projects security fix).
        protect: vec![data.to_path_buf(), home().join(".ssh"), home().join(".claude"), home().join(".composio"), home().join(".local/share/opencode")],
    };
    if oc {
        // Skills where OpenCode reads them (spec v4.6 §5); no Claude plugin on this path.
        for name in skills {
            let dir = data.join("skills").join(name);
            if dir.join("SKILL.md").is_file() {
                copy_tree(&dir, &ws.join(".opencode/skills").join(name)).map_err(|e| format!("could not prepare skills: {e}"))?;
            }
        }
        db::event(c, Some(job.id), "studio", &format!("skills: {}", if skills.is_empty() { "none".into() } else { skills.join(", ") }));
        if sandbox.enabled {
            // An auth-only copy of the OpenCode login (spec v4.6 §5), skipped under the e2e gate.
            let provider = job.model.as_deref().and_then(|m| m.split('/').next()).unwrap_or_default().to_string();
            let dest = ws.join(".home/.local/share/opencode/opencode.db");
            ocsandbox::auth_copy(&ocsandbox::live_db(), &dest, &provider)?;
            sandbox.socket = Some(jdir.join("studio-proxy.sock"));
        }
    } else {
        build_plugin_by_slug(&data.join("skills"), skills, &plugin).map_err(|e| format!("could not prepare skills: {e}"))?;
        db::event(c, Some(job.id), "studio", &format!("skills: {}", if skills.is_empty() { "none".into() } else { skills.join(", ") }));
        let settings_file = jdir.join("studio-settings.json");
        std::fs::create_dir_all(&jdir).map_err(|e| e.to_string())?;
        let s = settings(&ws, &plugin, &kokoro, node_prefix().as_deref(), data, uid(), sandbox.enabled);
        std::fs::write(&settings_file, serde_json::to_string_pretty(&s).unwrap()).map_err(|e| e.to_string())?;
        sandbox.settings = Some(settings_file);
        sandbox.plugin_dir = Some(plugin);
    }
    Ok(sandbox)
}

/// MIME type from the first bytes, and whether the dashboard may show it inline.
pub fn mime(b: &[u8]) -> (&'static str, &'static str, bool) {
    if b.starts_with(&[0x89, b'P', b'N', b'G']) {
        ("image/png", "png", true)
    } else if b.starts_with(&[0xFF, 0xD8, 0xFF]) {
        ("image/jpeg", "jpg", true)
    } else if b.starts_with(b"GIF8") {
        ("image/gif", "gif", true)
    } else if b.len() >= 12 && &b[..4] == b"RIFF" && &b[8..12] == b"WEBP" {
        ("image/webp", "webp", true)
    } else if b.len() >= 8 && &b[4..8] == b"ftyp" {
        ("video/mp4", "mp4", true)
    } else if b.starts_with(&[0x1A, 0x45, 0xDF, 0xA3]) {
        ("video/webm", "webm", true)
    } else {
        ("application/octet-stream", "bin", false)
    }
}

/// Copies regular files from the top of `outputs/` into the daemon-owned store; skipped files go to `rejected/`.
/// Returns the stored names.
pub fn collect(data: &Path, c: &Connection, job: i64, ws: &Path) -> Vec<String> {
    let jdir = data.join("jobs").join(job.to_string());
    let store = jdir.join("deliverables");
    let mut entries: Vec<_> = std::fs::read_dir(ws.join("outputs")).into_iter().flatten().flatten().collect();
    entries.sort_by_key(|e| e.file_name());
    let (mut names, mut total) = (vec![], 0u64);
    for e in entries {
        let path = e.path();
        let name = e.file_name().to_string_lossy().to_string();
        let Ok(meta) = std::fs::symlink_metadata(&path) else { continue };
        if meta.file_type().is_symlink() || meta.is_dir() {
            db::event(c, Some(job), "skipped", &format!("{name}: not a regular file"));
            continue;
        }
        let why = if names.len() >= MAX_FILES {
            Some("more than 50 files")
        } else if meta.len() > MAX_FILE {
            Some("larger than 500 MB")
        } else if total + meta.len() > MAX_TOTAL {
            Some("over the 2 GB total")
        } else if free_bytes(&jdir).is_some_and(|f| f < FLOOR + meta.len()) {
            Some("disk almost full")
        } else {
            None
        };
        if let Some(why) = why {
            let rej = jdir.join("rejected");
            let _ = std::fs::create_dir_all(&rej);
            let _ = std::fs::rename(&path, rej.join(&name)).or_else(|_| std::fs::copy(&path, rej.join(&name)).map(|_| ()));
            db::event(c, Some(job), "skipped", &format!("{name}: {why} (kept in rejected/)"));
            continue;
        }
        let mut head = [0u8; 16];
        let n = std::io::Read::read(&mut match std::fs::File::open(&path) { Ok(f) => f, Err(_) => continue }, &mut head).unwrap_or(0);
        let (mt, ext, _) = mime(&head[..n]);
        if c.execute("INSERT INTO deliverables(job_id,name,mime,size,created_at) VALUES(?1,?2,?3,?4,?5)", params![job, name, mt, meta.len() as i64, db::now()]).is_err() {
            continue;
        }
        let id = c.last_insert_rowid();
        let _ = std::fs::create_dir_all(&store);
        let dest = store.join(format!("{id}.{ext}"));
        let _ = c.execute("UPDATE deliverables SET file=?1 WHERE id=?2", params![dest.file_name().unwrap().to_string_lossy(), id]);
        if std::fs::rename(&path, &dest).or_else(|_| std::fs::copy(&path, &dest).map(|_| ())).is_err() {
            let _ = c.execute("DELETE FROM deliverables WHERE id=?1", [id]);
            continue;
        }
        total += meta.len();
        names.push(name);
    }
    names
}

/// Deletes a job's workspace and plugin folder (never following symlinks).
pub fn cleanup(job: i64) {
    remove(&workspace(job));
    remove(&plugin_dir(job));
}

/// On startup no job runs, so every leftover job folder (`<id>` or `<id>.plugin`) is an orphan. Other folders stay.
pub fn sweep() {
    for e in std::fs::read_dir(cache_dir().join("studio")).into_iter().flatten().flatten() {
        let name = e.file_name().to_string_lossy().to_string();
        let id = name.strip_suffix(".plugin").unwrap_or(&name);
        if !id.is_empty() && id.bytes().all(|b| b.is_ascii_digit()) {
            remove(&e.path());
        }
    }
}

/// A stored deliverable: (path, mime, name).
pub fn deliverable(c: &Connection, data: &Path, id: i64) -> Option<(PathBuf, String, String)> {
    let (job, file, mime, name): (i64, String, String, String) = c.query_row("SELECT job_id, file, mime, name FROM deliverables WHERE id=?1", [id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))).ok()?;
    // v4.8: the path must stay inside the store. A file name is a bare component; the canonical
    // path must keep the <data>/jobs/<job>/deliverables/ prefix.
    if file.is_empty() || file.contains('/') || file.contains('\\') || file.contains("..") {
        return None;
    }
    let dir = data.join("jobs").join(job.to_string()).join("deliverables");
    let base = std::fs::canonicalize(&dir).ok()?;
    let full = std::fs::canonicalize(dir.join(&file)).ok()?;
    if !full.starts_with(&base) {
        return None;
    }
    Some((full, mime, name))
}

pub fn list(c: &Connection, cond: &str, p: impl rusqlite::Params) -> Vec<Value> {
    c.prepare(&format!("SELECT id, job_id, name, mime, size FROM deliverables WHERE {cond} ORDER BY id"))
        .and_then(|mut st| st.query_map(p, |r| Ok(json!({"id": r.get::<_, i64>(0)?, "job_id": r.get::<_, i64>(1)?, "name": r.get::<_, String>(2)?, "mime": r.get::<_, String>(3)?, "size": r.get::<_, i64>(4)?})))?.collect())
        .unwrap_or_default()
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// Env-mutating tests (POS_CACHE_DIR, the e2e gate) share one lock: cargo tests run in
    /// parallel in one process, and these variables are process-global.
    pub(crate) static ENV_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

    #[test]
    fn settings_hide_home_and_write_only_the_workspace() {
        let s = settings(Path::new("/w/7"), Path::new("/w/7.plugin"), Path::new("/k"), Some(Path::new("/n")), Path::new("/data"), 1000, true);
        let fs = &s["sandbox"]["filesystem"];
        assert!(fs["denyRead"].as_array().unwrap().iter().any(|d| d == "/data"), "the data folder is denied");
        assert_eq!(fs["allowWrite"], json!(["/w/7"]));
        assert!(fs["allowRead"].as_array().unwrap().iter().all(|p| !p.as_str().unwrap().contains("personal-os/skills") && !p.as_str().unwrap().ends_with(".local/share/personal-os")));
        assert_eq!(s["sandbox"]["enabled"], true);
        assert_eq!(s["sandbox"]["allowUnsandboxedCommands"], false);
        assert_eq!(s["disableAllHooks"], true);
        assert_eq!(s["permissions"]["allow"], json!(["Bash", "Skill", "Read(//w/7/**)"]));
        assert_eq!(s["env"]["HOME"], "/w/7/.home");
        assert!(s["sandbox"]["network"]["allowedDomains"].as_array().unwrap().iter().all(|d| !d.as_str().unwrap().contains("localhost")));
    }

    #[test]
    fn collect_takes_regular_files_only() {
        let root = std::env::temp_dir().join(format!("posd-studio-{}", std::process::id()));
        let (data, ws) = (root.join("data"), root.join("ws"));
        std::fs::create_dir_all(ws.join("outputs/sub")).unwrap();
        std::fs::create_dir_all(&data).unwrap();
        std::fs::write(ws.join("outputs/a.png"), [0x89, b'P', b'N', b'G', 0, 0, 0, 0]).unwrap();
        std::fs::write(ws.join("outputs/b.mp4"), [0, 0, 0, 0x18, b'f', b't', b'y', b'p', b'i', b's', b'o', b'm']).unwrap();
        std::fs::write(root.join("secret"), "x").unwrap();
        std::os::unix::fs::symlink(root.join("secret"), ws.join("outputs/link.png")).unwrap();
        let c = db::mem();
        let names = collect(&data, &c, 3, &ws);
        assert_eq!(names, vec!["a.png", "b.mp4"]);
        let rows = list(&c, "job_id=?1", [3]);
        assert_eq!(rows[0]["mime"], "image/png");
        assert_eq!(rows[1]["mime"], "video/mp4");
        let (p, _, _) = deliverable(&c, &data, rows[0]["id"].as_i64().unwrap()).unwrap();
        assert!(p.starts_with(data.join("jobs/3/deliverables")) && p.exists());
        assert!(std::fs::read_to_string(root.join("secret")).is_ok(), "the symlink target is untouched");
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn prepare_is_engine_aware() {
        let _g = ENV_LOCK.lock().unwrap();
        // The e2e gate: sandbox off, so no auth copy and no proxy; only the file layout is tested.
        unsafe {
            std::env::set_var("POS_E2E", "1");
            std::env::set_var("POS_SANDBOX", "off");
            std::env::set_var("POS_CLAUDE", "/nonexistent-fake-claude");
            std::env::set_var("POS_CACHE_DIR", format!("{}/posd-prep-{}", std::env::temp_dir().display(), std::process::id()));
        }
        let root = std::env::temp_dir().join(format!("posd-prep-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let data = root.join("data");
        for (slug, on) in [("demo", true), ("off", false)] {
            let sk = data.join("skills").join(slug);
            std::fs::create_dir_all(&sk).unwrap();
            std::fs::write(sk.join("SKILL.md"), format!("# {slug}")).unwrap();
            std::fs::write(sk.join(".pos-skill.json"), format!("{{\"enabled\":{on}}}")).unwrap();
        }
        let c = db::mem();
        let id = db::add_job(&c, "user", "studio", None, "canary", "make a poster", 0).unwrap();
        let job = db::get_job(&c, id).unwrap().unwrap();
        let brief = "# Studio brief\n\nmake a poster\n\n- As soon as you have a working version, copy it into `outputs/`.";
        let skills = vec!["demo".to_string()];
        // OpenCode: skills land in .opencode/skills, no Claude plugin or settings, no proxy.
        let oc = prepare(&data, &c, &job, &brief, &skills, true).unwrap();
        assert!(oc.workspace.join(".opencode/skills/demo/SKILL.md").is_file(), "the enabled skill is where OpenCode reads it");
        assert!(!oc.workspace.join(".opencode/skills/off").exists(), "only the given slugs are copied");
        assert!(oc.settings.is_none() && oc.plugin_dir.is_none() && oc.socket.is_none(), "no Claude artifacts, no proxy under the e2e gate");
        assert!(!oc.enabled);
        assert_eq!(oc.timeout.map(|t| t.as_secs()), Some(90 * 60), "the studio_timeout default (v4.6)");
        assert!(oc.workspace.join("BRIEF.md").is_file() && oc.workspace.join("voice.sh").is_file(), "the brief and narration are engine-independent");
        let b = std::fs::read_to_string(oc.workspace.join("BRIEF.md")).unwrap();
        assert!(b.contains("copy it into `outputs/`"), "a timeout must still leave a partial cut: {b}");
        // Claude: the plugin folder and settings file, exactly as in v4.4.
        let cl = prepare(&data, &c, &job, &brief, &skills, false).unwrap();
        assert!(cl.plugin_dir.as_ref().unwrap().join("skills/demo/SKILL.md").is_file());
        assert!(cl.settings.is_some());
        assert!(!cl.workspace.join(".opencode/skills/demo").exists(), "no OpenCode layout on the Claude path");
        unsafe {
            std::env::remove_var("POS_CACHE_DIR");
            std::env::remove_var("POS_E2E");
            std::env::remove_var("POS_SANDBOX");
            std::env::remove_var("POS_CLAUDE");
        }
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn mime_and_input_names() {
        assert_eq!(mime(b"<svg></svg>").2, false, "svg is never inline");
        assert_eq!(mime(&[0x1A, 0x45, 0xDF, 0xA3]).0, "video/webm");
        assert_eq!(input_name("../../etc/passwd", 0), "passwd");
        assert_eq!(input_name(".hidden", 1), "hidden");
        assert_eq!(input_name("", 2), "file-2");
    }

    #[test]
    fn sweep_removes_only_job_folders() {
        let _g = ENV_LOCK.lock().unwrap();
        let root = std::env::temp_dir().join(format!("posd-sweep-{}", std::process::id()));
        for d in ["studio/12", "studio/12.plugin", "studio/spike-1", "studio/forge-v3"] {
            std::fs::create_dir_all(root.join(d)).unwrap();
        }
        std::fs::write(root.join("studio/settings-spike.json"), "{}").unwrap();
        unsafe { std::env::set_var("POS_CACHE_DIR", &root) };
        sweep();
        unsafe { std::env::remove_var("POS_CACHE_DIR") };
        assert!(!root.join("studio/12").exists() && !root.join("studio/12.plugin").exists());
        assert!(root.join("studio/spike-1").exists() && root.join("studio/forge-v3").exists() && root.join("studio/settings-spike.json").exists());
        std::fs::remove_dir_all(&root).ok();
    }
}
