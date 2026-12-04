//! v5 phase 2: the `pos` CLI channel — a unix socket inside the run's workspace, one bearer token
//! per run, scoped to that run's issue. No TCP, so the sandbox still cannot reach the dashboard API.
use crate::{App, autopilots, db, issues, studio, uploads};
use serde_json::{Value, json};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{UnixListener, UnixStream};

/// The server and its socket, gone on every exit path (abort + unlink); tokens are revoked by the
/// worker's finish/cancel/recover paths.
pub struct PosServer {
    socket: PathBuf,
    task: tokio::task::JoinHandle<()>,
}

impl Drop for PosServer {
    fn drop(&mut self) {
        self.task.abort();
        let _ = std::fs::remove_file(&self.socket);
    }
}

/// Starts the per-run channel: token, run.json, socket and the small server. Fails closed.
pub async fn start(app: Arc<App>, job: &db::Job) -> Result<PosServer, String> {
    let issue = job.issue_id.ok_or("a pos channel needs an issue")?;
    let ws = studio::workspace(job.id);
    let dir = ws.join(".pos");
    std::fs::create_dir_all(&dir).map_err(|e| format!("cannot create .pos: {e}"))?;
    let _ = std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700));
    let token = {
        let c = app.db.lock().unwrap();
        autopilots::new_token(&c, job.id, issue)?
    };
    let socket = dir.join("pos.sock");
    if socket.to_string_lossy().len() >= 100 {
        return Err("the workspace path is too long for a unix socket; shorten POS_CACHE_DIR".into());
    }
    let _ = std::fs::remove_file(&socket);
    let listener = UnixListener::bind(&socket).map_err(|e| format!("cannot bind the pos socket: {e}"))?;
    let _ = std::fs::set_permissions(&socket, std::fs::Permissions::from_mode(0o600));
    let run = json!({"token": token, "job": job.id, "issue": issue, "socket": socket.to_string_lossy()});
    let file = dir.join("run.json");
    std::fs::write(&file, serde_json::to_string_pretty(&run).unwrap()).map_err(|e| e.to_string())?;
    let _ = std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o600));
    let app2 = app.clone();
    let task = tokio::spawn(async move {
        loop {
            let Ok((stream, _)) = listener.accept().await else { break };
            // Only the daemon's own uid may talk to the run's socket.
            let ok = stream.peer_cred().map(|u| u.uid() == uid()).unwrap_or(false);
            if !ok {
                drop(stream);
                continue;
            }
            let app3 = app2.clone();
            tokio::spawn(async move { serve(app3, stream, issue).await });
        }
    });
    Ok(PosServer { socket, task })
}

fn uid() -> u32 {
    std::fs::metadata("/proc/self").map(|m| std::os::unix::fs::MetadataExt::uid(&m)).unwrap_or(1000)
}

async fn serve(app: Arc<App>, mut stream: UnixStream, issue: i64) {
    let mut head = Vec::new();
    let mut buf = [0u8; 4096];
    while !head.windows(4).any(|w| w == b"\r\n\r\n") {
        let Ok(n) = stream.read(&mut buf).await else { return };
        if n == 0 {
            return;
        }
        head.extend_from_slice(&buf[..n]);
        if head.len() > 16_384 {
            return;
        }
    }
    let split = head.windows(4).position(|w| w == b"\r\n\r\n").unwrap_or(head.len()) + 4;
    let text = String::from_utf8_lossy(&head[..split.min(head.len())]).to_string();
    let mut lines = text.lines();
    let line = lines.next().unwrap_or_default();
    let mut parts = line.split_whitespace();
    let (Some(method), Some(path)) = (parts.next(), parts.next()) else { return };
    let mut auth = String::new();
    let mut len = 0usize;
    for h in lines {
        let h = h.to_ascii_lowercase();
        if let Some(v) = h.strip_prefix("authorization:") {
            auth = v.trim().strip_prefix("bearer ").unwrap_or("").to_string();
        }
        if let Some(v) = h.strip_prefix("content-length:") {
            len = v.trim().parse().unwrap_or(0);
        }
    }
    if method != "POST" {
        let _ = reply(&mut stream, 405, "only POST").await;
        return;
    }
    if len > 16 << 20 {
        let _ = reply(&mut stream, 413, "body too large").await;
        return;
    }
    // Bytes after the header terminator are the body's start; only read what is still missing.
    let mut body = head.get(split..).map(|b| b.to_vec()).unwrap_or_default();
    if body.len() > len {
        body.truncate(len);
    }
    while body.len() < len {
        let mut rest = vec![0u8; len - body.len()];
        match stream.read(&mut rest).await {
            Ok(0) | Err(_) => return,
            Ok(n) => body.extend_from_slice(&rest[..n]),
        }
    }
    // All database work happens in one synchronous scope; only the socket is touched across awaits.
    let v: Value = serde_json::from_slice(&body).unwrap_or(json!({}));
    let out = {
        let c = app.db.lock().unwrap();
        match autopilots::check_token(&c, &auth, issue) {
            Err(e) => (401, e),
            Ok((run, _)) => {
                let chars = v["body"].as_str().map(|s| s.chars().count() as i64).unwrap_or(0);
                match autopilots::spend(&c, &auth, body.len() as i64, chars) {
                    Err(e) => (429, e),
                    Ok(()) => match path {
                        "/comment" => {
                            let text = v["body"].as_str().unwrap_or("").trim().to_string();
                            if text.is_empty() || text.chars().count() > 10_000 {
                                (400, "a comment is 1..10000 characters".to_string())
                            } else {
                                match issues::add_run_comment(&c, issue, run, &text) {
                                    Ok(_) => (200, "comment added".to_string()),
                                    Err(e) => (400, e.to_string()),
                                }
                            }
                        }
                        "/status" => {
                            let s = v["status"].as_str().unwrap_or("").to_string();
                            if !["todo", "in_review", "blocked", "done"].contains(&s.as_str()) {
                                (400, "status must be todo, in_review, blocked or done".to_string())
                            } else if c.execute("UPDATE issues SET status=?1, updated_at=?2 WHERE id=?3 AND status NOT IN ('done','cancelled')", rusqlite::params![s, db::now(), issue]).unwrap_or(0) == 0 {
                                (400, "the issue is closed".to_string())
                            } else {
                                db::issue_event(&c, issue, Some(run), "status", &format!("→ {s} (by the agent run)"));
                                (200, "status set".to_string())
                            }
                        }
                        "/attach" => match uploads::decode(v["base64"].as_str().unwrap_or("")) {
                            Some(bytes) => match issues::add_run_attachment(&c, &app.data, issue, run, &bytes) {
                                Ok(_) => (200, "attached".to_string()),
                                Err(e) => (400, e),
                            },
                            None => (400, "the attachment is not valid base64".to_string()),
                        },
                        _ => (404, "unknown path".to_string()),
                    },
                }
            }
        }
    };
    let _ = reply(&mut stream, out.0, &out.1).await;
}

async fn reply(s: &mut UnixStream, code: u16, msg: &str) -> std::io::Result<()> {
    let body = json!({"ok": code == 200, "message": msg}).to_string();
    let head = format!("HTTP/1.1 {code} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
    s.write_all(head.as_bytes()).await?;
    s.write_all(body.as_bytes()).await
}

/// The client written into the workspace: reads .pos/run.json, sends one request over the socket.
pub const CLIENT: &str = r#"#!/usr/bin/env python3
import base64, json, os, socket, sys
here = os.path.dirname(os.path.abspath(__file__))
run = json.load(open(os.path.join(here, "run.json")))
def send(path, payload):
    body = json.dumps(payload).encode()
    head = ("POST " + path + " HTTP/1.1\r\nHost: pos\r\nAuthorization: Bearer " + run["token"] +
            "\r\nContent-Type: application/json\r\nContent-Length: " + str(len(body)) +
            "\r\nConnection: close\r\n\r\n").encode()
    s = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
    s.connect(os.path.join(here, "pos.sock"))
    s.sendall(head + body)
    out = b""
    while True:
        d = s.recv(65536)
        if not d: break
        out += d
    s.close()
    text = out.split(b"\r\n\r\n", 1)[1].decode(errors="replace")
    print(text)
    sys.exit(0 if b" 200 " in out.split(b"\r\n", 1)[0] else 1)
cmd = sys.argv[1] if len(sys.argv) > 1 else ""
if cmd == "comment" and len(sys.argv) > 2:
    send("/comment", {"body": " ".join(sys.argv[2:])})
elif cmd == "status" and len(sys.argv) > 2:
    send("/status", {"status": sys.argv[2]})
elif cmd == "attach" and len(sys.argv) > 2:
    p = sys.argv[2]
    data = open(p, "rb").read()
    if len(data) > 10 * 1024 * 1024:
        print("file too large (10 MB)"); sys.exit(2)
    send("/attach", {"base64": base64.b64encode(data).decode()})
else:
    print("usage: pos comment <text> | pos attach <file> | pos status <todo|in_review|blocked|done>")
    sys.exit(2)
"#;

/// Writes the CLI into `<ws>/.pos/` (0700 dir, 0755 script). Called from studio::prepare.
pub fn write_client(ws: &Path) -> std::io::Result<()> {
    let dir = ws.join(".pos");
    std::fs::create_dir_all(&dir)?;
    let _ = std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700));
    let f = dir.join("client.py");
    std::fs::write(&f, CLIENT)?;
    std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0o755))?;
    let pos = ws.join("pos");
    std::fs::write(&pos, "#!/bin/sh\nexec python3 \"$(dirname \"$0\")/.pos/client.py\" \"$@\"\n")?;
    std::fs::set_permissions(&pos, std::fs::Permissions::from_mode(0o755))?;
    Ok(())
}