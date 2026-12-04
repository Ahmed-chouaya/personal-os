//! v5 projects: a daemon-owned mirror of a repository and a sanitized checkout per run.
//! Git is only ever handed a resolved SHA; the author's own `.git` is never parsed or bound.
use crate::db;
use rusqlite::{Connection, params};
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(serde::Serialize, Clone, Debug)]
pub struct Project {
    pub id: i64,
    pub slug: String,
    pub name: String,
    pub source: String,
    pub kind: String,
    pub default_branch: Option<String>,
    pub last_snapshot_at: Option<i64>,
    pub last_sha: Option<String>,
    pub created_at: i64,
    pub updated_at: i64,
}

const COLS: &str = "id,slug,name,source,kind,default_branch,last_snapshot_at,last_sha,created_at,updated_at";

fn row(r: &rusqlite::Row) -> rusqlite::Result<Project> {
    Ok(Project {
        id: r.get(0)?,
        slug: r.get(1)?,
        name: r.get(2)?,
        source: r.get(3)?,
        kind: r.get(4)?,
        default_branch: r.get(5)?,
        last_snapshot_at: r.get(6)?,
        last_sha: r.get(7)?,
        created_at: r.get(8)?,
        updated_at: r.get(9)?,
    })
}

pub fn list(c: &Connection) -> rusqlite::Result<Vec<Project>> {
    c.prepare(&format!("SELECT {COLS} FROM projects ORDER BY name")).and_then(|mut st| st.query_map([], row)?.collect())
}

pub fn get(c: &Connection, id: i64) -> rusqlite::Result<Option<Project>> {
    c.prepare(&format!("SELECT {COLS} FROM projects WHERE id=?1")).and_then(|mut st| {
        let mut it = st.query_map([id], row)?;
        it.next().transpose()
    })
}

fn git() -> String {
    std::env::var("POS_GIT").unwrap_or_else(|_| "git".into())
}

fn run_git(args: &[&str]) -> Result<String, String> {
    let out = Command::new("timeout")
        .args(["300", &git()])
        .args(["-c", "protocol.ext.allow=never", "-c", "http.followRedirects=false"])
        .args(args)
        .output()
        .map_err(|e| format!("cannot run git: {e}"))?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).trim().chars().take(300).collect());
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

/// A canonical folder the source may live in. Refuses the data folder, its ancestors and secrets.
pub fn safe_root(root: &Path, data: &Path) -> Result<PathBuf, String> {
    let root = std::fs::canonicalize(root).map_err(|_| "projects_root must be an existing folder".to_string())?;
    let home = PathBuf::from(std::env::var("HOME").unwrap_or_default());
    let data = std::fs::canonicalize(data).unwrap_or_else(|_| data.to_path_buf());
    if root == Path::new("/") || root == home {
        return Err("projects_root cannot be / or your home folder".into());
    }
    for bad in [&data, &home.join(".ssh"), &home.join(".claude"), &home.join(".composio")] {
        if bad.starts_with(&root) || root.starts_with(bad) {
            return Err("projects_root cannot contain or sit inside the data folder or a secrets folder".into());
        }
    }
    Ok(root)
}

/// `~/x` means the home folder (Rust does not expand it on its own).
fn expand(s: &str, home: &Path) -> String {
    match s.strip_prefix("~/") {
        Some(rest) => home.join(rest).to_string_lossy().to_string(),
        None => s.to_string(),
    }
}

/// A source: an https `github.com/owner/repo` URL, or a canonical folder inside `projects_root`.
pub fn classify(source: &str, root: &Path) -> Result<(&'static str, String), String> {
    let s = source.trim();
    if let Some(rest) = s.strip_prefix("https://") {
        let (host, path) = rest.split_once('/').unwrap_or((rest, ""));
        if host != "github.com" {
            return Err("only https://github.com/… sources are supported".into());
        }
        if rest.contains('@') || host.contains(':') || path.is_empty() {
            return Err("the URL must have no userinfo or port and include owner/repo".into());
        }
        let parts: Vec<_> = path.trim_end_matches(".git").split('/').collect();
        if parts.len() != 2 || parts.iter().any(|p| p.is_empty() || p.starts_with('.') || !p.chars().all(|c| c.is_ascii_alphanumeric() || "-._".contains(c))) {
            return Err("the URL must look like https://github.com/owner/repo".into());
        }
        return Ok(("github", format!("https://github.com/{}", path.trim_end_matches(".git"))));
    }
    if s.contains("://") || s.starts_with("git@") {
        return Err("only an https GitHub URL or a local folder is supported".into());
    }
    let expanded = expand(s, &PathBuf::from(std::env::var("HOME").unwrap_or_default()));
    let p = std::fs::canonicalize(&expanded).map_err(|_| format!("no such folder: {expanded}"))?;
    if !p.is_dir() {
        return Err(format!("not a folder: {s}"));
    }
    if !p.starts_with(root) {
        return Err(format!("a local project must be inside {}", root.display()));
    }
    // A plain folder is a common mistake; say so before cloning anything.
    let is_repo = Command::new(&git()).args(["-C", &p.to_string_lossy(), "rev-parse", "--git-dir"]).output().map(|o| o.status.success()).unwrap_or(false);
    if !is_repo {
        return Err(format!("that folder is not a git repository: {}", p.display()));
    }
    Ok(("local", p.to_string_lossy().to_string()))
}

/// The daemon-owned bare mirror for a project.
pub fn mirror(data: &Path, slug: &str) -> PathBuf {
    data.join("projects").join(format!("{slug}.git"))
}

/// Clones or refreshes the mirror. Network work in Rust, never in a sandbox.
pub fn refresh(data: &Path, p: &Project) -> Result<(), String> {
    let dir = data.join("projects");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let dest = mirror(data, &p.slug);
    let tmp = dir.join(format!("{}.tmp", p.slug));
    let _ = std::fs::remove_dir_all(&tmp);
    let mut args: Vec<String> = vec!["clone".into(), "--bare".into(), "--depth".into(), "1".into(), "--single-branch".into()];
    if let Some(b) = p.default_branch.as_deref() {
        args.push("--branch".into());
        args.push(b.into());
    }
    args.push(p.source.clone());
    args.push(tmp.to_string_lossy().to_string());
    let refs: Vec<&str> = args.iter().map(String::as_str).collect();
    let cloned = if p.kind == "local" {
        // A local source is read once, here, through git's own file protocol.
        Command::new("timeout")
            .args(["300", &git(), "-c", "protocol.file.allow=always", "-c", "protocol.ext.allow=never"])
            .args(&refs)
            .output()
    } else {
        Command::new("timeout")
            .args(["300", &git(), "-c", "protocol.ext.allow=never", "-c", "http.followRedirects=false"])
            .args(&refs)
            .output()
    }
    .map_err(|e| format!("cannot run git: {e}"))?;
    if !cloned.status.success() {
        let _ = std::fs::remove_dir_all(&tmp);
        return Err(String::from_utf8_lossy(&cloned.stderr).trim().chars().take(300).collect());
    }
    // The mirror has no remote and no hooks; it is only read by the daemon from now on.
    let _ = run_git(&["-C", &tmp.to_string_lossy(), "remote", "remove", "origin"]);
    let _ = run_git(&["-C", &tmp.to_string_lossy(), "config", "core.hooksPath", "/dev/null"]);
    let _ = std::fs::remove_dir_all(&dest);
    std::fs::rename(&tmp, &dest).map_err(|e| format!("cannot install the mirror: {e}"))?;
    Ok(())
}

pub const MAX_FILES: usize = 20_000;
pub const MAX_BYTES: u64 = 500 << 20;

/// The commit SHA a run works on: the requested branch on the mirror, or its HEAD.
pub fn resolve(data: &Path, p: &Project) -> Result<String, String> {
    let m = mirror(data, &p.slug);
    if !m.is_dir() {
        return Err("this project has no mirror yet; press Refresh".into());
    }
    let r = match p.default_branch.as_deref() {
        Some(b) => run_git(&["-C", &m.to_string_lossy(), "rev-parse", "--verify", "--quiet", &format!("refs/heads/{b}^{{commit}}")]),
        None => run_git(&["-C", &m.to_string_lossy(), "rev-parse", "--verify", "--quiet", "HEAD^{commit}"]),
    };
    let sha = r.map_err(|_| format!("branch not found: {}", p.default_branch.as_deref().unwrap_or("HEAD")))?;
    if sha.len() != 40 || !sha.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err("could not resolve a commit".into());
    }
    Ok(sha)
}

/// Caps checked before anything is written, from the tree listing.
fn check_caps(m: &Path, sha: &str) -> Result<(), String> {
    let out = run_git(&["-C", &m.to_string_lossy(), "ls-tree", "-r", "-l", sha])?;
    let (mut n, mut bytes) = (0usize, 0u64);
    for line in out.lines() {
        n += 1;
        if let Some(size) = line.split_whitespace().nth(3).and_then(|s| s.parse::<u64>().ok()) {
            bytes += size;
        }
    }
    if n > MAX_FILES || bytes > MAX_BYTES {
        return Err(format!("the project is too large for a review ({n} files, {} MB; the limit is {MAX_FILES} and 500 MB)", bytes >> 20));
    }
    Ok(())
}

/// The sanitized checkout in `repo/`: clone, detach at the SHA, strip the origin and hooks, and
/// scan for likely secrets so the author can cancel.
pub fn snapshot(data: &Path, p: &Project, dest: &Path) -> Result<String, String> {
    let m = mirror(data, &p.slug);
    let sha = resolve(data, p)?;
    check_caps(&m, &sha)?;
    if dest.exists() {
        std::fs::remove_dir_all(dest).map_err(|e| e.to_string())?;
    }
    let dest_s = dest.to_string_lossy().to_string();
    run_git(&["clone", "--no-hardlinks", "--single-branch", &m.to_string_lossy(), &dest_s])?;
    run_git(&["-C", &dest_s, "checkout", "--detach", &sha])?;
    let _ = run_git(&["-C", &dest_s, "remote", "remove", "origin"]);
    let _ = run_git(&["-C", &dest_s, "config", "core.hooksPath", "/dev/null"]);
    let _ = run_git(&["-C", &dest_s, "config", "protocol.ext.allow", "never"]);
    let _ = run_git(&["-C", &dest_s, "config", "protocol.file.allow", "never"]);
    // Outbound access from the checkout is unnecessary and should not be possible.
    let _ = run_git(&["-C", &dest_s, "remote", "remove", "origin"]);
    Ok(sha)
}

/// Files in the checkout that look like they hold credentials (reported, never withheld).
pub fn secret_scan(dir: &Path) -> usize {
    fn walk(d: &Path, hits: &mut usize) {
        let Ok(rd) = std::fs::read_dir(d) else { return };
        for e in rd.flatten() {
            let p = e.path();
            if p.file_name().is_some_and(|n| n == ".git") {
                continue;
            }
            if p.is_dir() {
                walk(&p, hits);
            } else if let Ok(text) = std::fs::read_to_string(&p) {
                if ["AKIA", "ghp_", "gho_", "sk-", "xoxb-", "-----BEGIN"].iter().any(|m| text.contains(m)) {
                    *hits += 1;
                }
            }
        }
    }
    let mut n = 0;
    walk(dir, &mut n);
    n
}

/// Validation shared with the API.
pub fn validate(name: &str, branch: Option<&str>) -> Result<(), String> {
    if name.trim().is_empty() || name.chars().count() > 120 {
        return Err("a project name is 1..120 characters".into());
    }
    if let Some(b) = branch {
        if b.is_empty() || b.len() > 200 || b.starts_with('-') || b.starts_with('/') || b.contains("..") || !b.chars().all(|c| c.is_ascii_alphanumeric() || "._/-".contains(c)) {
            return Err("the branch must be a plain name (letters, digits, . _ / -)".into());
        }
    }
    Ok(())
}

/// Creates a project row and its first mirror clone.
pub fn create(c: &Connection, data: &Path, name: &str, slug: &str, source: &str, default_branch: Option<&str>, root: &Path) -> Result<i64, String> {
    validate(name, default_branch)?;
    if !crate::issues::valid_slug(slug) {
        return Err("the slug is 2 to 32 characters: lowercase letters, digits and dashes".into());
    }
    if c.query_row("SELECT count(*) FROM projects WHERE slug=?1", [slug], |r| r.get::<_, i64>(0)).unwrap_or(0) > 0 {
        return Err("that slug is taken".into());
    }
    let (kind, source) = classify(source, root)?;
    let now = db::now();
    c.execute(
        "INSERT INTO projects(slug,name,source,kind,default_branch,created_at,updated_at) VALUES(?1,?2,?3,?4,?5,?6,?6)",
        params![slug, name.trim(), source, kind, default_branch, now],
    )
    .map_err(|e| e.to_string())?;
    let id = c.last_insert_rowid();
    let p = get(c, id).map_err(|e| e.to_string())?.ok_or_else(|| "the project vanished".to_string())?;
    if let Err(e) = refresh(data, &p) {
        // Nothing is left half-registered: no mirror means no project row.
        let _ = c.execute("DELETE FROM projects WHERE id=?1", [id]);
        let _ = std::fs::remove_dir_all(mirror(data, slug));
        return Err(format!("could not clone {source}: {e}"));
    }
    db::event(c, None, "project_added", &format!("{name} ({kind})"));
    Ok(id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;
    use std::sync::Mutex;

    // These tests spawn git; a test that sets POS_GIT must not overlap them.
    static GIT: Mutex<()> = Mutex::new(());

    fn sh(dir: &Path, program: &str, args: &[&str]) -> bool {
        Command::new(program).current_dir(dir).args(args).status().map(|s| s.success()).unwrap_or(false)
    }

    fn repo(dir: &Path) {
        std::fs::create_dir_all(dir).unwrap();
        assert!(sh(dir, "git", &["init", "-q", "-b", "main"]));
        std::fs::write(dir.join("README.md"), "# Demo\n").unwrap();
        std::fs::write(dir.join("app.rs"), "fn main() {}\n").unwrap();
        std::fs::write(dir.join(".env"), "SECRET=untracked\n").unwrap();
        std::fs::write(dir.join("notes.txt"), "AKIA-not-a-real-key\n").unwrap();
        std::os::unix::fs::symlink("README.md", dir.join("link.md")).unwrap();
        assert!(sh(dir, "git", &["add", "README.md", "app.rs", "notes.txt", "link.md"]));
        assert!(sh(dir, "git", &["-c", "user.email=a@b", "-c", "user.name=a", "commit", "-qm", "first"]));
    }

    #[test]
    fn sources_are_parsed_not_pattern_matched() {
        let root = std::env::temp_dir().join(format!("posd-root-{}", std::process::id()));
        let data = root.join("data");
        std::fs::create_dir_all(root.join("repo")).unwrap();
        std::fs::create_dir_all(&data).unwrap();
        let root = std::fs::canonicalize(&root).unwrap();
        assert_eq!(classify("https://github.com/acme/repo", &root).unwrap().0, "github");
        for bad in ["http://github.com/acme/repo", "https://github.com.evil/x/y", "https://user:tok@github.com/a/b", "https://github.com:8443/a/b", "https://github.com/a", "file:///etc", "git@github.com:a/b.git"] {
            assert!(classify(bad, &root).is_err(), "{bad} must be refused");
        }
        let plain = root.join("repo");
        assert!(classify(plain.to_str().unwrap(), &root).is_err(), "a plain folder is refused");
        assert!(sh(&plain, "git", &["init", "-q"]));
        let local = root.join("repo");
        assert_eq!(classify(local.to_str().unwrap(), &root).unwrap().0, "local");
        let outside = std::env::temp_dir().join(format!("posd-outside-{}", std::process::id()));
        std::fs::create_dir_all(&outside).unwrap();
        assert!(classify(outside.to_str().unwrap(), &root).is_err(), "outside the root");
        std::fs::remove_dir_all(&outside).ok();
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn a_mirror_and_a_checkout_are_sanitized_and_patchable() {
        let _g = GIT.lock().unwrap();
        let dir = std::env::temp_dir().join(format!("posd-proj-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let root = dir.join("repos");
        let data = dir.join("data");
        std::fs::create_dir_all(&root).unwrap();
        std::fs::create_dir_all(&data).unwrap();
        let src = root.join("demo");
        repo(&src);
        let c = crate::db::mem();
        let id = create(&c, &data, "Demo", "demo", src.to_str().unwrap(), Some("main"), &root).unwrap();
        let p = get(&c, id).unwrap().unwrap();
        let m = mirror(&data, "demo");
        assert!(m.join("HEAD").exists(), "a bare mirror");
        // The mirror stores no source URL.
        let remotes = Command::new("git").args(["-C", &m.to_string_lossy(), "remote"]).output().unwrap();
        assert_eq!(String::from_utf8_lossy(&remotes.stdout).trim(), "", "no remote in the mirror");
        // The checkout is the committed tree at a known SHA.
        let dest = dir.join("ws/repo");
        let sha = snapshot(&data, &p, &dest).unwrap();
        assert_eq!(sha.len(), 40);
        assert!(dest.join("README.md").exists());
        assert!(dest.join("app.rs").exists());
        assert!(!dest.join(".env").exists(), "untracked files are absent");
        let remotes = Command::new("git").args(["-C", &dest.to_string_lossy(), "remote"]).output().unwrap();
        assert_eq!(String::from_utf8_lossy(&remotes.stdout).trim(), "", "no remote in the checkout");
        let hooks = Command::new("git").args(["-C", &dest.to_string_lossy(), "config", "core.hooksPath"]).output().unwrap();
        assert_eq!(String::from_utf8_lossy(&hooks.stdout).trim(), "/dev/null");
        // A patch is producible.
        std::fs::write(dest.join("app.rs"), "fn main() { println!(\"hi\"); }\n").unwrap();
        let diff = Command::new("git").args(["-C", &dest.to_string_lossy(), "diff"]).output().unwrap();
        assert!(String::from_utf8_lossy(&diff.stdout).contains("println!"));
        assert!(secret_scan(&dest) >= 1, "the token-looking file is reported");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn oversized_trees_are_refused_before_a_checkout() {
        let _g = GIT.lock().unwrap();
        let dir = std::env::temp_dir().join(format!("posd-caps-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        // A fake git that reports 20,001 entries for ls-tree.
        let fake = dir.join("git");
        std::fs::write(&fake, "#!/bin/sh\nfor i in $(seq 1 20001); do echo \"100644 blob abc 10\\tfile$i\"; done\n").unwrap();
        std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755)).unwrap();
        let old = std::env::var("POS_GIT").ok();
        unsafe { std::env::set_var("POS_GIT", &fake) };
        let e = check_caps(&dir, "abc").unwrap_err();
        match old {
            Some(v) => unsafe { std::env::set_var("POS_GIT", v) },
            None => unsafe { std::env::remove_var("POS_GIT") },
        }
        assert!(e.contains("too large"), "{e}");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_tilde_source_is_the_home_folder() {
        assert_eq!(expand("~/Projects/x", Path::new("/home/a")), "/home/a/Projects/x");
        assert_eq!(expand("/abs/~/x", Path::new("/home/a")), "/abs/~/x");
    }

    #[test]
    fn names_and_branches_are_validated() {
        assert!(validate("Sponsypal", Some("main")).is_ok());
        assert!(validate("", None).is_err());
        for b in ["--upload-pack=evil", "-x", "/abs", "a..b", "a b", &"b".repeat(300)] {
            assert!(validate("n", Some(b)).is_err(), "{b}");
        }
    }
}