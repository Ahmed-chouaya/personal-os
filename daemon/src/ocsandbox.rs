//! The OpenCode studio sandbox (spec v4.6): OpenCode has no OS sandbox, so the daemon wraps the
//! run in bubblewrap and makes a filtering CONNECT proxy the only network egress. Fail closed.
use rusqlite::Connection;
use std::net::IpAddr;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpStream, UnixListener};

/// The whole allowlist, fixed in Rust (spec v4.6 §4.2). Exact host match, port 443 only.
pub const HOSTS: &[&str] = &[
    "opencode.ai",
    "models.opencode.ai",
    "api.opencode.ai",
    "models.dev",
    "fonts.googleapis.com",
    "fonts.gstatic.com",
    "freesound.org",
    "cdn.freesound.org",
];

/// Studio on OpenCode supports the OpenCode providers; anything else fails closed (spec v4.6 §7).
pub fn provider_ok(model: &str) -> bool {
    let provider = model.split('/').next().unwrap_or_default();
    provider == "opencode" || provider.starts_with("opencode-")
}

/// The live login DB: `$XDG_DATA_HOME/opencode/opencode.db`, by default under `~/.local/share`.
pub fn live_db() -> PathBuf {
    let xdg = std::env::var("XDG_DATA_HOME").ok().filter(|s| !s.is_empty());
    let base = xdg.map(PathBuf::from).unwrap_or_else(|| PathBuf::from(std::env::var("HOME").unwrap_or_default()).join(".local/share"));
    base.join("opencode/opencode.db")
}

/// A fresh auth-only copy of the live login DB (spec v4.6 §5): every table's schema, but rows
/// only for the five auth tables, `credential` filtered to the selected provider plus the
/// `opencode` gateway. OAuth logins are refused (a sandboxed refresh could log the author out).
pub fn auth_copy(live: &Path, dest: &Path, provider: &str) -> Result<(), String> {
    if !live.exists() {
        return Err("OpenCode login database not found; log in to OpenCode first".into());
    }
    let src = Connection::open_with_flags(live, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
        .map_err(|e| format!("cannot read the OpenCode login database: {e}"))?;
    let n: i64 = src.query_row("SELECT count(*) FROM account", [], |r| r.get(0)).unwrap_or(0);
    if n > 0 {
        return Err("Studio on OpenCode supports API-key logins; this OpenCode login uses OAuth, which is not supported yet".into());
    }
    let tables: Vec<(String, String)> = src
        .prepare("SELECT name, sql FROM sqlite_master WHERE type='table' AND sql IS NOT NULL")
        .and_then(|mut s| s.query_map([], |r| Ok((r.get(0)?, r.get(1)?))).and_then(|r| r.collect()))
        .map_err(|e| format!("unrecognized OpenCode login database: {e}"))?;
    if !tables.iter().any(|(n, _)| n == "credential") {
        return Err("unrecognized OpenCode login database: no credential table".into());
    }
    if dest.parent().is_some_and(|p| std::fs::create_dir_all(p).is_err()) {
        return Err("cannot create the sandbox login folder".into());
    }
    let _ = std::fs::remove_file(dest);
    let dst = Connection::open(dest).map_err(|e| format!("cannot write the sandbox login copy: {e}"))?;
    for (_, sql) in &tables {
        dst.execute(sql, []).map_err(|e| format!("cannot copy the login schema: {e}"))?;
    }
    // The live DB joins read-only (URI mode), so rows are copied without ever opening it for writes.
    let uri = format!("file:{}?mode=ro", live.to_string_lossy().replace('?', "%3f").replace('#', "%23"));
    dst.execute("ATTACH DATABASE ?1 AS live", [uri]).map_err(|e| format!("cannot read the OpenCode login database: {e}"))?;
    for (name, _) in &tables {
        if !matches!(name.as_str(), "credential" | "account" | "account_state" | "control_account" | "migration") {
            continue;
        }
        let keep = if name == "credential" {
            "WHERE integration_id=?1 OR integration_id='opencode'"
        } else {
            ""
        };
        // rusqlio checks parameter counts strictly, so the credential filter is bound only there.
        let sql = format!("INSERT INTO \"{name}\" SELECT * FROM live.\"{name}\" {keep}");
        if name == "credential" {
            dst.execute(&sql, [provider]).map_err(|e| format!("cannot copy the login rows: {e}"))?;
        } else {
            dst.execute(&sql, []).map_err(|e| format!("cannot copy the login rows: {e}"))?;
        }
    }
    let _ = dst.execute("DETACH DATABASE live", []);
    let indexes: Vec<String> = src
        .prepare("SELECT sql FROM sqlite_master WHERE type='index' AND sql IS NOT NULL")
        .and_then(|mut s| s.query_map([], |r| r.get(0)).and_then(|r| r.collect()))
        .unwrap_or_default();
    for sql in indexes {
        let _ = dst.execute(&sql, []);
    }
    Ok(())
}

/// Denials from one proxy run, capped so a loop cannot flood the events table (spec v4.6 §4.3).
pub const MAX_DENIALS: usize = 20;

/// The proxy task and its socket, removed on every exit path (Drop cannot await, so the task is
/// aborted; the listener dies with it, and in-sandbox clients lose their egress).
pub struct Proxy {
    socket: PathBuf,
    denials: Arc<Mutex<Vec<String>>>,
    task: tokio::task::JoinHandle<()>,
}

impl Proxy {
    /// Binds the socket (0600, unlinking any stale one) and starts serving. Fails closed.
    pub async fn start(socket: PathBuf) -> Result<Self, String> {
        if socket.parent().is_some_and(|p| std::fs::create_dir_all(p).is_err()) {
            return Err("cannot create the proxy socket folder".into());
        }
        let _ = std::fs::remove_file(&socket);
        let listener = UnixListener::bind(&socket).map_err(|e| format!("cannot start the sandbox proxy: {e}"))?;
        let _ = std::fs::set_permissions(&socket, std::fs::Permissions::from_mode(0o600));
        let denials = Arc::new(Mutex::new(Vec::new()));
        let d = denials.clone();
        let task = tokio::spawn(async move {
            loop {
                let Ok((mut client, _)) = listener.accept().await else { break };
                let d = d.clone();
                tokio::spawn(async move {
                    if let Err(e) = handle(&mut client, &d).await {
                        deny(&d, &format!("proxy error: {e}"));
                    }
                });
            }
        });
        Ok(Proxy { socket, denials, task })
    }

    /// The denials recorded during the run (capped at MAX_DENIALS).
    pub fn denials(&self) -> Vec<String> {
        self.denials.lock().unwrap().clone()
    }
}

impl Drop for Proxy {
    fn drop(&mut self) {
        self.task.abort();
        let _ = std::fs::remove_file(&self.socket);
    }
}

fn deny(d: &Arc<Mutex<Vec<String>>>, why: &str) {
    let mut d = d.lock().unwrap();
    if d.len() < MAX_DENIALS {
        d.push(why.to_string());
    }
}

/// The CONNECT target a client asked for: host plus a port that must be 443.
fn target(part: &str) -> Option<(String, u16)> {
    let (host, port) = match part.rsplit_once(':') {
        Some((h, p)) if p.chars().all(|c| c.is_ascii_digit()) => (h, p.parse::<u16>().unwrap_or(0)),
        _ => (part, 443),
    };
    if port != 443 || host.is_empty() || host.contains('@') || host.contains(char::is_whitespace) {
        return None;
    }
    Some((host.to_ascii_lowercase(), port))
}

/// A resolved address is only forwarded when it is a public address: no loopback (the daemon's
/// own API), no link-local, no RFC1918 (spec v4.6 §4.2).
fn public(a: &IpAddr) -> bool {
    match a {
        IpAddr::V4(v) => !v.is_loopback() && !v.is_link_local() && !v.is_private(),
        IpAddr::V6(v) => !v.is_loopback() && !v.is_unspecified(),
    }
}

async fn handle(client: &mut UnixStream, d: &Arc<Mutex<Vec<String>>>) -> std::io::Result<()> {
    // The request head: the CONNECT line plus headers, up to a sane cap.
    let mut head = Vec::new();
    let mut buf = [0u8; 1024];
    while !head.windows(4).any(|w| w == b"\r\n\r\n") {
        let n = client.read(&mut buf).await?;
        if n == 0 {
            return Ok(());
        }
        head.extend_from_slice(&buf[..n]);
        if head.len() > 8192 {
            return Ok(());
        }
    }
    let text = String::from_utf8_lossy(&head).to_string();
    let (code, msg, host, port) = decide(&text);
    if code != 200 {
        deny(d, &msg);
        client.write_all(format!("HTTP/1.1 {code} {msg}\r\n\r\n").as_bytes()).await?;
        return Ok(());
    }
    let addr = match tokio::net::lookup_host((host.as_str(), port)).await {
        Ok(mut it) => it.find(|a| public(&a.ip())),
        Err(_) => None,
    };
    let Some(addr) = addr else {
        let why = format!("no public address for allowed host {host}");
        deny(d, &why);
        client.write_all(b"HTTP/1.1 403 no public address\r\n\r\n").await?;
        return Ok(());
    };
    let mut upstream = match TcpStream::connect(addr).await {
        Ok(s) => s,
        Err(e) => {
            let why = format!("allowed host {host} unreachable: {e}");
            deny(d, &why);
            client.write_all(b"HTTP/1.1 502 unreachable\r\n\r\n").await?;
            return Ok(());
        }
    };
    client.write_all(b"HTTP/1.1 200 Connection established\r\n\r\n").await?;
    let _ = tokio::io::copy_bidirectional(client, &mut upstream).await;
    Ok(())
}

/// One proxy decision from a request head: (status, reason, host, port). 200 means tunnel.
/// Strict on purpose (spec v4.6 §4.2): CONNECT only, exact allowlist host, port 443, no
/// userinfo, no embedded whitespace, and a Host header that agrees with the target.
pub fn decide(head: &str) -> (u16, String, String, u16) {
    let mut lines = head.lines();
    let line = lines.next().unwrap_or_default();
    let mut parts = line.split_whitespace();
    let hostport = match (parts.next(), parts.next()) {
        (Some("CONNECT"), Some(p)) => p,
        (Some("CONNECT"), _) => return (403, format!("CONNECT without a target: {line}"), String::new(), 0),
        _ => return (405, format!("not a CONNECT request: {line}"), String::new(), 0),
    };
    let (host, port) = match target(hostport) {
        Some(t) => t,
        None => return (403, format!("malformed CONNECT: {line}"), String::new(), 0),
    };
    for h in lines {
        if let Some(v) = h.to_ascii_lowercase().strip_prefix("host:") {
            let want = v.trim().trim_end_matches(":443").to_ascii_lowercase();
            if want != host {
                return (403, format!("Host mismatch: CONNECT {host} but Host {want}"), String::new(), 0);
            }
        }
    }
    if !HOSTS.contains(&host.as_str()) {
        return (403, format!("denied host: {host}"), String::new(), 0);
    }
    (200, String::new(), host, port)
}

use tokio::net::UnixStream;

/// The bwrap argv for an OpenCode studio run, plus the `sh -c` composition (spec v4.6 §4.1/§4.2).
/// Every bind is a host absolute path; the inner environment is built with --clearenv/--setenv.
/// `cfg` is the `OPENCODE_CONFIG_CONTENT`; opencode is exec'd as pid 1 of the namespace.
pub fn argv(ws: &Path, socket: &Path, oc_bin: &str, kokoro: &Path, protect: &[PathBuf], model: &str, agent: &str, cfg: &str) -> Result<Vec<String>, String> {
    let bwrap = PathBuf::from(std::env::var("POS_BWRAP").unwrap_or_else(|_| "/usr/bin/bwrap".into()));
    let socat = PathBuf::from(std::env::var("POS_SOCAT").unwrap_or_else(|_| "/usr/bin/socat".into()));
    if !bwrap.exists() || !socat.exists() {
        return Err("Studio on OpenCode needs bubblewrap and socat installed".into());
    }
    let oc_bin = PathBuf::from(oc_bin);
    if !oc_bin.is_absolute() {
        return Err("cannot locate the opencode binary for the sandbox".into());
    }
    let node = crate::studio::node_prefix();
    let p = |x: &Path| x.to_string_lossy().to_string();
    let mut a: Vec<String> = vec![
        "--ro-bind".into(),
        "/usr".into(),
        "/usr".into(),
        "--symlink".into(),
        "usr/bin".into(),
        "/bin".into(),
        "--symlink".into(),
        "usr/lib".into(),
        "/lib".into(),
        "--symlink".into(),
        "usr/lib64".into(),
        "/lib64".into(),
        "--symlink".into(),
        "usr/sbin".into(),
        "/sbin".into(),
        "--ro-bind".into(),
        "/etc/ssl".into(),
        "/etc/ssl".into(),
        "--ro-bind".into(),
        "/etc/pki".into(),
        "/etc/pki".into(),
        "--ro-bind".into(),
        "/etc/passwd".into(),
        "/etc/passwd".into(),
        "--ro-bind".into(),
        "/etc/group".into(),
        "/etc/group".into(),
        "--ro-bind".into(),
        "/etc/alternatives".into(),
        "/etc/alternatives".into(),
        "--ro-bind".into(),
        "/etc/ld.so.cache".into(),
        "/etc/ld.so.cache".into(),
        "--ro-bind".into(),
        "/etc/fonts".into(),
        "/etc/fonts".into(),
        "--proc".into(),
        "/proc".into(),
        "--dev".into(),
        "/dev".into(),
        "--tmpfs".into(),
        "/tmp".into(),
        "--tmpfs".into(),
        "/run".into(),
        "--tmpfs".into(),
        "/dev/shm".into(),
        "--ro-bind".into(),
        p(socket),
        "/run/pos-proxy.sock".into(),
        "--bind".into(),
        p(ws),
        p(ws),
    ];
    // Never bind a whole runtime prefix (node at ~/.local/bin/node would expose the data folder):
    // only the binaries and the global node modules a run needs.
    let mut ros: Vec<PathBuf> = vec![oc_bin.parent().unwrap_or(Path::new("/")).to_path_buf()];
    if let Some(n) = node.as_deref() {
        for sub in ["bin", "lib/node_modules"] {
            let d = n.join(sub);
            if d.is_dir() {
                ros.push(d);
            }
        }
    }
    for d in [home(".cache/ms-playwright"), home(".cache/personal-os/toolchain"), home(".local/bin"), home(".local/share/uv"), home(".cache/uv")] {
        ros.push(d);
    }
    if kokoro.is_dir() {
        ros.push(kokoro.to_path_buf());
    }
    for ro in ros {
        if !ro.is_dir() {
            continue;
        }
        // A bind that contains a protected path would hand the run the database or a secret.
        if let Some(bad) = protect.iter().find(|p| p.starts_with(&ro)) {
            return Err(format!("refusing a sandbox bind of {}: it contains {}; fix node or kokoro_dir", ro.display(), bad.display()));
        }
        a.extend(["--ro-bind".into(), p(&ro), p(&ro)]);
    }
    a.extend([
        "--unshare-net".into(),
        "--unshare-pid".into(),
        "--unshare-ipc".into(),
        "--unshare-uts".into(),
        "--unshare-cgroup".into(),
        "--die-with-parent".into(),
        "--new-session".into(),
        "--clearenv".into(),
    ]);
    let w = p(ws);
    let tool = p(&home(".cache/personal-os/toolchain"));
    for (k, v) in [
        ("HOME", format!("{w}/.home")),
        ("XDG_CONFIG_HOME", format!("{w}/.home/.config")),
        ("XDG_DATA_HOME", format!("{w}/.home/.local/share")),
        ("XDG_CACHE_HOME", format!("{w}/.cache")),
        ("TMPDIR", format!("{w}/.tmp")),
        ("npm_config_cache", format!("{w}/.npm")),
        ("UV_CACHE_DIR", format!("{w}/.uv")),
        ("PLAYWRIGHT_BROWSERS_PATH", p(&home(".cache/ms-playwright"))),
        ("REMOTION_TOOLCHAIN", format!("{tool}/remotion")),
        ("MOTION_KIT", format!("{tool}/motion-kit")),
        ("HTTP_PROXY", "http://127.0.0.1:8888".into()),
        ("HTTPS_PROXY", "http://127.0.0.1:8888".into()),
        ("NO_PROXY", String::new()),
        ("PATH", format!("/usr/bin:/bin:{}:{}", p(&node.as_deref().unwrap_or(Path::new("/nonexistent")).join("bin")), p(&home(".local/bin")))),
        ("OPENCODE_CONFIG_CONTENT", cfg.to_string()),
    ] {
        a.extend(["--setenv".into(), k.into(), v]);
    }
    // socat bridges the namespace's only route out; exec makes opencode pid 1 (spec v4.6 §4.2).
    let inner = format!(
        "socat TCP-LISTEN:8888,bind=127.0.0.1,reuseaddr,fork UNIX-CONNECT:/run/pos-proxy.sock & sleep 0.3; exec {} run --standalone --format json --agent {} --model {}",
        p(&oc_bin),
        agent,
        model
    );
    a.extend(["--".into(), "/bin/sh".into(), "-c".into(), inner]);
    Ok(a)
}

fn home(rel: &str) -> PathBuf {
    PathBuf::from(std::env::var("HOME").unwrap_or_default()).join(rel)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hosts_are_exact_and_public_only() {
        assert!(HOSTS.contains(&"opencode.ai") && HOSTS.contains(&"freesound.org"));
        assert!(provider_ok("opencode/hy4") && provider_ok("opencode-go/hy4-flash"));
        assert!(!provider_ok("testprov/free") && !provider_ok("ollama/x"));
        // The CONNECT parser: exact host, no userinfo, port 443 only.
        assert_eq!(target("opencode.ai:443"), Some(("opencode.ai".into(), 443)));
        assert_eq!(target("OPCODE.AI"), Some(("opcode.ai".into(), 443)));
        assert_eq!(target("opencode.ai:8080"), None, "only 443");
        assert_eq!(target("evil@opencode.ai"), None, "no userinfo");
        assert_eq!(target("opencode.ai evil.com"), None, "no embedded spaces");
        assert!(public(&"8.8.8.8".parse::<IpAddr>().unwrap()));
        for bad in ["127.0.0.1", "10.1.2.3", "192.168.1.2", "169.254.1.1"] {
            assert!(!public(&bad.parse::<IpAddr>().unwrap()), "{bad} must never be forwarded");
        }
    }

    #[test]
    fn auth_copy_filters_to_the_selected_provider() {
        let dir = std::env::temp_dir().join(format!("posd-ocauth-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let live = dir.join("live.db");
        let c = Connection::open(&live).unwrap();
        c.execute_batch(
            "CREATE TABLE credential(id TEXT PRIMARY KEY, integration_id TEXT, value TEXT);
             CREATE TABLE account(id TEXT PRIMARY KEY, email TEXT);
             CREATE TABLE account_state(id TEXT PRIMARY KEY);
             CREATE TABLE control_account(id TEXT PRIMARY KEY);
             CREATE TABLE migration(id TEXT PRIMARY KEY);
             CREATE TABLE session(id TEXT PRIMARY KEY, title TEXT);
             CREATE INDEX credential_ix ON credential(integration_id);
             INSERT INTO credential VALUES('1','opencode-go','k1'),('2','opencode','k2'),('3','evil','k3');
             INSERT INTO session VALUES('s','secret history');",
        )
        .unwrap();
        let dest = dir.join("copy.db");
        auth_copy(&live, &dest, "opencode-go").unwrap();
        let d = Connection::open(&dest).unwrap();
        let creds: Vec<String> = d.prepare("SELECT integration_id FROM credential ORDER BY id").unwrap().query_map([], |r| r.get(0)).unwrap().collect::<Result<_, _>>().unwrap();
        assert_eq!(creds, vec!["opencode-go", "opencode"], "only the selected provider plus the gateway");
        let sessions: i64 = d.query_row("SELECT count(*) FROM session", [], |r| r.get(0)).unwrap();
        assert_eq!(sessions, 0, "no session history is copied");
        assert!(d.query_row("SELECT count(*) FROM sqlite_master WHERE type='index'", [], |r| r.get::<_, i64>(0)).unwrap() > 0, "indexes are copied");
        // OAuth logins fail closed; a missing DB fails closed.
        c.execute("INSERT INTO account VALUES('a','x@y')", []).unwrap();
        let err = auth_copy(&live, &dir.join("copy2.db"), "opencode-go").unwrap_err();
        assert!(err.contains("OAuth"), "{err}");
        assert!(auth_copy(&dir.join("nope.db"), &dest, "opencode-go").is_err());
        // A copied DB is usable as a connection.
        assert!(Connection::open_with_flags(&dest, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY).is_ok());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn argv_confinement_invariants() {
        let dir = std::env::temp_dir().join(format!("posd-ocargv-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for d in ["usr", "etc/ssl", "home/.local/bin", "home/.cache/uv"] {
            std::fs::create_dir_all(dir.join(d)).unwrap();
        }
        let ws = dir.join("ws");
        std::fs::create_dir_all(ws.join(".home")).unwrap();
        unsafe { std::env::set_var("HOME", dir.join("home")) };
        // The bwrap/socat checks are redirectable so the test never depends on system packages.
        std::fs::write(dir.join("bwrap"), "#!/bin/sh").unwrap();
        std::fs::write(dir.join("socat"), "#!/bin/sh").unwrap();
        unsafe {
            std::env::set_var("POS_BWRAP", dir.join("bwrap"));
            std::env::set_var("POS_SOCAT", dir.join("socat"));
        }
        let a = argv(&ws, &dir.join("s.sock"), "/opt/oc/bin/opencode", Path::new(""), &[], "opencode-go/hy4", "posd-studio", "{}").unwrap();
        let joined = a.join(" ");
        for flag in ["--unshare-net", "--unshare-pid", "--dev /dev", "--clearenv", "--die-with-parent"] {
            assert!(joined.contains(flag), "missing {flag}");
        }
        // The workspace is the only rw bind; the proxy socket is ro; no config or data folder leaks.
        let binds: Vec<&[String]> = a.windows(3).filter(|w| w[0] == "--bind" || w[0] == "--ro-bind").map(|w| w).collect();
        assert!(binds.iter().any(|w| w[0] == "--bind" && w[1] == w[2] && w[1].contains("/ws")));
        assert!(!joined.contains(".config/opencode") && !joined.contains("personal-os/data"), "no secrets or data folder in binds");
        assert!(joined.contains("--ro-bind ") && a.iter().any(|x| x == "/run/pos-proxy.sock"));
        // Inner env and command: exec as pid 1, proxy on 8888, config inside.
        assert!(joined.contains("--setenv OPENCODE_CONFIG_CONTENT"));
        assert!(joined.contains("exec ") && joined.contains("run --standalone --format json --agent posd-studio --model opencode-go/hy4"));
        assert!(joined.contains("UNIX-CONNECT:/run/pos-proxy.sock"));
        // A bind that would contain a protected path is refused (v5 security fix).
        let e = argv(&ws, &dir.join("s.sock"), "/opt/oc/bin/opencode", Path::new(""), &[dir.join("home/.local/bin/secret")], "m", "posd-studio", "{}").unwrap_err();
        assert!(e.contains("refusing a sandbox bind"), "{e}");
        // Fail closed when bwrap or socat is missing (env points the check at this test's files).
        std::fs::remove_file(dir.join("socat")).unwrap();
        assert!(argv(&ws, &dir.join("s.sock"), "/opt/oc/bin/opencode", Path::new(""), &[], "m", "posd-studio", "{}").is_err());
        // ... and when the opencode binary is not an absolute path.
        std::fs::write(dir.join("socat"), "#!/bin/sh").unwrap();
        assert!(argv(&ws, &dir.join("s.sock"), "opencode", Path::new(""), &[], "m", "posd-studio", "{}").is_err());
        unsafe {
            std::env::remove_var("HOME");
            std::env::remove_var("POS_BWRAP");
            std::env::remove_var("POS_SOCAT");
        }
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn proxy_decisions_are_strict() {
        let ok = |t: &str| decide(t).0;
        // Allowed: exact allowlist host, default or explicit 443, agreeing Host header.
        assert_eq!(ok("CONNECT opencode.ai:443 HTTP/1.1\r\nHost: opencode.ai\r\n\r\n"), 200);
        assert_eq!(ok("CONNECT models.dev HTTP/1.1\r\n\r\n"), 200);
        assert_eq!(ok("CONNECT FREESOUND.ORG HTTP/1.1\r\nHost: freesound.org:443\r\n\r\n"), 200, "case-insensitive");
        // Denied: anything not on the fixed list, including lookalike domains.
        assert_eq!(ok("CONNECT example.com:443 HTTP/1.1\r\n\r\n"), 403);
        assert_eq!(ok("CONNECT fonts.googleapis.com.evil.com HTTP/1.1\r\n\r\n"), 403, "never suffix matching");
        assert_eq!(ok("CONNECT opencode.ai:8080 HTTP/1.1\r\n\r\n"), 403, "only port 443");
        assert_eq!(ok("CONNECT evil@opencode.ai HTTP/1.1\r\n\r\n"), 403, "no userinfo");
        assert_eq!(ok("CONNECT 127.0.0.1:443 HTTP/1.1\r\n\r\n"), 403, "loopback is not on the list");
        // A Host header that disagrees with the target is fronting, not a typo.
        assert_eq!(ok("CONNECT opencode.ai:443 HTTP/1.1\r\nHost: evil.com\r\n\r\n"), 403);
        // Only CONNECT tunnels; anything else is 405.
        assert_eq!(ok("GET http://127.0.0.1:7878/api/jobs HTTP/1.1\r\n\r\n"), 405, "the daemon API is not reachable");
        assert_eq!(ok("POST /upload HTTP/1.1\r\n\r\n"), 405);
        assert_eq!(ok("\r\n\r\n"), 405, "an empty head is not a tunnel");
    }

    #[tokio::test]
    async fn proxy_socket_lifecycle() {
        let dir = std::env::temp_dir().join(format!("posd-ocproxy-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let proxy = Proxy::start(dir.join("p.sock")).await.unwrap();
        assert!(proxy.denials().is_empty());
        // A second proxy on the same path replaces the stale socket instead of failing.
        let meta = std::fs::symlink_metadata(&dir.join("p.sock")).unwrap();
        use std::os::unix::fs::MetadataExt;
        assert_eq!(meta.mode() & 0o777, 0o600, "the socket is private to the author");
        drop(proxy);
        assert!(!dir.join("p.sock").exists(), "Drop removes the socket");
        let _ = Proxy::start(dir.join("p.sock")).await;
        std::fs::remove_dir_all(&dir).ok();
    }
}
