//! Model discovery, the way T3 Code does it (spec v4.3): Claude Code's `initialize` response, and OpenCode's `/api/model`.
use serde::Serialize;
use serde_json::{Value, json};
use std::process::Stdio;
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::process::Command;

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Model {
    /// What `--model` takes: a Claude alias or id, or `provider/model` for OpenCode.
    pub id: String,
    pub name: String,
    pub description: String,
    /// "claude" or "opencode"
    pub engine: String,
    /// The group the picker shows it under ("Claude", "OpenCode Go", …).
    pub provider: String,
    /// Effort levels (Claude) or variants (OpenCode); empty when the model has none.
    pub efforts: Vec<String>,
    pub recommended: bool,
    /// Whether the model can call tools (OpenCode `capabilities.tools`); kinds that need tools refuse it otherwise.
    pub tools: bool,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct Catalog {
    pub models: Vec<Model>,
    /// Why a source is missing, keyed by engine; shown in the picker instead of failing silently.
    pub errors: serde_json::Map<String, Value>,
}

impl Catalog {
    pub fn find(&self, id: &str) -> Option<&Model> {
        self.models.iter().find(|m| m.id == id)
    }
}

/// Claude Code's `initialize` control response → models. `default` only marks which model is recommended.
pub fn parse_claude_init(resp: &Value) -> Vec<Model> {
    let list = resp["models"].as_array().cloned().unwrap_or_default();
    let rec = list.iter().find(|m| m["value"] == "default").and_then(|m| m["resolvedModel"].as_str()).unwrap_or("").to_string();
    list.iter()
        .filter(|m| m["value"] != "default")
        .filter_map(|m| {
            let id = m["value"].as_str()?.to_string();
            Some(Model {
                name: m["displayName"].as_str().unwrap_or(&id).to_string(),
                description: m["description"].as_str().unwrap_or("").to_string(),
                engine: "claude".into(),
                provider: "Claude".into(),
                efforts: m["supportedEffortLevels"].as_array().map(|a| a.iter().filter_map(|e| e.as_str().map(String::from)).collect()).unwrap_or_default(),
                recommended: m["resolvedModel"].as_str() == Some(rec.as_str()) && !rec.is_empty() && !id.starts_with("claude-"),
                tools: true,
                id,
            })
        })
        .collect()
}

/// OpenCode's `GET /api/model` body → models (chat models only).
pub fn parse_opencode_models(body: &Value, provider_names: &std::collections::HashMap<String, String>) -> Vec<Model> {
    body["data"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter(|m| m["type"].as_str().unwrap_or("chat") == "chat")
                .filter_map(|m| {
                    let (p, mid) = (m["providerID"].as_str()?, m["id"].as_str()?);
                    Some(Model {
                        id: format!("{p}/{mid}"),
                        name: m["name"].as_str().unwrap_or(mid).to_string(),
                        description: String::new(),
                        engine: "opencode".into(),
                        provider: provider_names.get(p).cloned().unwrap_or_else(|| p.to_string()),
                        efforts: m["variants"].as_array().map(|v| v.iter().filter_map(|x| x["id"].as_str().map(String::from)).collect()).unwrap_or_default(),
                        recommended: false,
                        tools: m["capabilities"]["tools"].as_bool().unwrap_or(true),
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

/// The body of a raw HTTP/1.x response, decoding chunked transfer if the server used it.
pub fn http_body(raw: &[u8]) -> Result<(u16, Vec<u8>), String> {
    let split = raw.windows(4).position(|w| w == b"\r\n\r\n").ok_or("bad HTTP response")?;
    let head = String::from_utf8_lossy(&raw[..split]).to_lowercase();
    let status = head.split_whitespace().nth(1).and_then(|s| s.parse().ok()).ok_or("bad HTTP status")?;
    let mut body = raw[split + 4..].to_vec();
    if head.contains("transfer-encoding: chunked") {
        let (mut out, mut rest) = (Vec::new(), &body[..]);
        while let Some(nl) = rest.windows(2).position(|w| w == b"\r\n") {
            let n = usize::from_str_radix(String::from_utf8_lossy(&rest[..nl]).trim(), 16).map_err(|_| "bad chunk")?;
            if n == 0 || rest.len() < nl + 2 + n {
                break;
            }
            out.extend_from_slice(&rest[nl + 2..nl + 2 + n]);
            rest = &rest[(nl + 4 + n).min(rest.len())..];
        }
        body = out;
    }
    Ok((status, body))
}

/// GET over loopback with Basic auth (a few lines instead of an HTTP client dependency).
async fn get(base: &str, path: &str, user: &str, pass: &str) -> Result<Value, String> {
    let host = base.trim_start_matches("http://").trim_end_matches('/');
    let mut s = tokio::time::timeout(Duration::from_secs(5), tokio::net::TcpStream::connect(host)).await.map_err(|_| "timeout")?.map_err(|e| e.to_string())?;
    let auth = crate::uploads::b64(format!("{user}:{pass}").as_bytes());
    s.write_all(format!("GET {path} HTTP/1.1\r\nHost: {host}\r\nAuthorization: Basic {auth}\r\nAccept: application/json\r\nConnection: close\r\n\r\n").as_bytes()).await.map_err(|e| e.to_string())?;
    let mut raw = Vec::new();
    tokio::time::timeout(Duration::from_secs(20), s.read_to_end(&mut raw)).await.map_err(|_| "timeout")?.map_err(|e| e.to_string())?;
    let (status, body) = http_body(&raw)?;
    if status != 200 {
        return Err(format!("OpenCode answered {status} for {path}"));
    }
    serde_json::from_slice(&body).map_err(|e| e.to_string())
}

fn env_cmd(bin: &str) -> Command {
    let mut c = Command::new(bin);
    c.env_clear().stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).kill_on_drop(true);
    for k in ["HOME", "USER", "PATH", "LANG", "ANTHROPIC_API_KEY"] {
        if let Ok(v) = std::env::var(k) {
            c.env(k, v);
        }
    }
    c
}

/// Asks Claude Code for its models: the `initialize` handshake only, no prompt, so no quota is used.
pub async fn claude(bin: &str) -> Result<Vec<Model>, String> {
    let mut c = env_cmd(bin);
    c.args(["-p", "--input-format", "stream-json", "--output-format", "stream-json", "--verbose", "--tools", "", "--setting-sources", "", "--strict-mcp-config", "--no-session-persistence"]);
    let mut child = c.spawn().map_err(|e| format!("cannot start {bin}: {e}"))?;
    let mut stdin = child.stdin.take().unwrap(); // kept open until the answer arrives
    stdin.write_all(b"{\"type\":\"control_request\",\"request_id\":\"posd-models\",\"request\":{\"subtype\":\"initialize\"}}\n").await.map_err(|e| e.to_string())?;
    let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
    let found = tokio::time::timeout(Duration::from_secs(30), async {
        while let Ok(Some(l)) = lines.next_line().await {
            if let Ok(v) = serde_json::from_str::<Value>(&l) {
                if v["type"] == "control_response" && v["response"]["request_id"] == "posd-models" {
                    return Some(v["response"]["response"].clone());
                }
            }
        }
        None
    })
    .await;
    drop(stdin);
    let _ = child.kill().await;
    let resp = found.map_err(|_| "Claude Code did not answer in 30 s".to_string())?.ok_or("Claude Code closed without listing models")?;
    Ok(parse_claude_init(&resp))
}

/// The OpenCode binary: POS_OPENCODE, ~/.opencode/bin/opencode, then `opencode` on PATH.
pub fn opencode_bin() -> Option<String> {
    if let Ok(p) = std::env::var("POS_OPENCODE") {
        return Some(p);
    }
    let home = std::path::PathBuf::from(std::env::var("HOME").unwrap_or_default()).join(".opencode/bin/opencode");
    if home.exists() {
        return Some(home.to_string_lossy().into());
    }
    std::env::var("PATH").ok()?.split(':').map(|d| std::path::Path::new(d).join("opencode")).find(|p| p.exists()).map(|p| p.to_string_lossy().into())
}

/// Starts a private `opencode serve`, reads its URL and password, lists models and providers, then stops it.
pub async fn opencode(bin: &str) -> Result<Vec<Model>, String> {
    let mut c = env_cmd(bin);
    c.args(["serve", "--port", "0", "--hostname", "127.0.0.1"]).process_group(0);
    let mut child = c.spawn().map_err(|e| format!("cannot start {bin}: {e}"))?;
    let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
    let result = tokio::time::timeout(Duration::from_secs(40), async {
        let (mut url, mut pass) = (None, None);
        while let Ok(Some(l)) = lines.next_line().await {
            if let Some(u) = l.split("listening on").nth(1) {
                url = Some(u.trim().to_string());
            }
            if let Some(p) = l.strip_prefix("server password") {
                pass = Some(p.trim().to_string());
            }
            if let (Some(u), Some(p)) = (&url, &pass) {
                // A fresh server answers with an empty list while it loads its providers; ask again for up to 15 s.
                let mut models = json!({});
                for _ in 0..30 {
                    models = get(u, "/api/model", "opencode", p).await?;
                    if models["data"].as_array().is_some_and(|a| !a.is_empty()) {
                        break;
                    }
                    tokio::time::sleep(Duration::from_millis(500)).await;
                }
                let providers = get(u, "/api/provider", "opencode", p).await.unwrap_or(json!({}));
                let names = providers["data"].as_array().map(|a| a.iter().filter_map(|p| Some((p["id"].as_str()?.to_string(), p["name"].as_str()?.to_string()))).collect()).unwrap_or_default();
                return Ok(parse_opencode_models(&models, &names));
            }
        }
        Err("OpenCode exited before it was ready".to_string())
    })
    .await
    .unwrap_or_else(|_| Err("OpenCode did not start in 40 s".into()));
    if let Some(pid) = child.id() {
        let _ = Command::new("kill").args(["-TERM", &format!("-{pid}")]).status().await;
    }
    let _ = child.kill().await;
    result
}

/// Both catalogs, probed in parallel; a failing source is reported, never fatal.
pub async fn discover(claude_bin: &str) -> Catalog {
    let oc = opencode_bin();
    let (c, o) = tokio::join!(claude(claude_bin), async {
        match &oc {
            Some(b) => Some(opencode(b).await),
            None => None,
        }
    });
    let mut cat = Catalog::default();
    match c {
        Ok(m) => cat.models.extend(m),
        Err(e) => {
            cat.errors.insert("claude".into(), e.into());
        }
    }
    match o {
        Some(Ok(m)) => cat.models.extend(m),
        Some(Err(e)) => {
            cat.errors.insert("opencode".into(), e.into());
        }
        None => {}
    }
    cat
}

/// Rust-side check for a chat's model and effort (spec v4.3). Without a catalog, only plain Claude names pass.
pub fn check(cat: Option<&Catalog>, model: &str, effort: Option<&str>) -> Result<(), String> {
    match cat.and_then(|c| c.find(model)) {
        Some(m) => match effort {
            Some(e) if !m.efforts.iter().any(|x| x == e) => Err(format!("{} has no \"{e}\" level", m.name)),
            _ => Ok(()),
        },
        None if !model.contains('/') && crate::valid_model(model) && effort.is_none_or(crate::valid_effort) => Ok(()),
        None => Err(format!("unknown model \"{model}\"; refresh the model list")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn claude_init_keeps_real_models_and_marks_the_default() {
        let r = json!({"models": [
            {"value": "default", "resolvedModel": "claude-opus-5-5", "displayName": "Default (recommended)"},
            {"value": "opus", "resolvedModel": "claude-opus-5-5", "displayName": "Opus 5.5", "description": "For complex work", "supportedEffortLevels": ["low", "max"]},
            {"value": "claude-haiku-4-5-20251001", "displayName": "Haiku 4.5"}
        ]});
        let m = parse_claude_init(&r);
        assert_eq!(m.len(), 2);
        assert_eq!((m[0].id.as_str(), m[0].name.as_str(), m[0].recommended), ("opus", "Opus 5.5", true));
        assert_eq!(m[0].efforts, vec!["low", "max"]);
        assert!(m[1].efforts.is_empty() && !m[1].recommended);
    }

    #[test]
    fn opencode_models_use_provider_names_and_variants() {
        let body = json!({"data": [
            {"id": "hy4-flash", "providerID": "opencode-go", "name": "Hy4 flash", "type": "chat", "variants": [{"id": "none"}, {"id": "high"}], "capabilities": {"tools": true}},
            {"id": "vision", "providerID": "opencode", "name": "Vision", "type": "chat", "capabilities": {"tools": false}},
            {"id": "tts", "providerID": "opencode", "name": "Voice", "type": "speech"}
        ]});
        let names = [("opencode-go".to_string(), "OpenCode Go".to_string())].into();
        let m = parse_opencode_models(&body, &names);
        assert_eq!(m.len(), 2);
        assert_eq!((m[0].id.as_str(), m[0].provider.as_str()), ("opencode-go/hy4-flash", "OpenCode Go"));
        assert_eq!(m[0].efforts, vec!["none", "high"]);
        assert!(m[0].tools && !m[1].tools);
    }

    #[test]
    fn http_body_handles_plain_and_chunked() {
        assert_eq!(http_body(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\n{}").unwrap(), (200, b"{}".to_vec()));
        let chunked = b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n4\r\n{\"a\"\r\n3\r\n:1}\r\n0\r\n\r\n";
        assert_eq!(http_body(chunked).unwrap().1, b"{\"a\":1}".to_vec());
        assert_eq!(http_body(b"HTTP/1.1 401 Unauthorized\r\n\r\n").unwrap().0, 401);
    }

    #[test]
    fn check_validates_against_the_catalog() {
        let cat = Catalog { models: vec![Model { id: "opencode/x".into(), name: "X".into(), description: String::new(), engine: "opencode".into(), provider: "OpenCode".into(), efforts: vec!["high".into()], recommended: false, tools: true }], errors: Default::default() };
        assert!(check(Some(&cat), "opencode/x", Some("high")).is_ok());
        assert!(check(Some(&cat), "opencode/x", Some("max")).is_err());
        assert!(check(Some(&cat), "other/y", None).is_err()); // OpenCode only from the catalog
        assert!(check(None, "sonnet", Some("high")).is_ok()); // Claude falls back to the name rules
        assert!(check(None, "--danger", None).is_err());
    }
}
