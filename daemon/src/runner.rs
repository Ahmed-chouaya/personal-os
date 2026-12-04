//! Runs one job through `claude -p` with a tool allowlist fixed in Rust.
use serde_json::Value;
use std::path::Path;
use std::process::Stdio;
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::Command;
use tokio::sync::Notify;

/// Permission enforcement: each kind gets a fixed profile. Only `studio` gets Bash, and only inside Claude Code's
/// sandbox with daemon-written settings (spec v4.4). Nothing gets Write, Edit or MCP. Unknown kinds are refused.
pub struct Profile {
    pub tools: &'static str,
    /// Auto-allowed rules passed as --allowedTools (studio's come from its settings file).
    pub allowed: &'static [&'static str],
    pub turns: u32,
    pub timeout: Duration,
}

pub fn tools_for(kind: &str) -> Option<Profile> {
    const WEB: &[&str] = &["WebSearch", "WebFetch"];
    // Repo-scoped reads only: tested 2026-11-30, reads outside cwd are denied in -p mode.
    const REPO: &[&str] = &["Read(./**)", "Grep(./**)", "Glob(./**)"];
    let min = |m: u64| Duration::from_secs(m * 60);
    Some(match kind {
        "research" | "task" | "ideas" => Profile { tools: "WebSearch,WebFetch", allowed: WEB, turns: 30, timeout: min(20) },
        "eng_review" => Profile { tools: "Read,Grep,Glob", allowed: REPO, turns: 25, timeout: min(20) },
        "brief" | "drafts" | "weekly_review" | "github_profile" | "career" | "chat" | "creative" => Profile { tools: "", allowed: &[], turns: 3, timeout: min(20) }, // no tools
        "studio" => Profile { tools: "Bash,Skill,Read", allowed: &[], turns: 200, timeout: min(45) },
        _ => return None,
    })
}

/// Where a studio run works, per engine (spec v4.6 §5): the workspace either way; Claude adds the
/// daemon-written settings and skills plugin, OpenCode adds the proxy socket path. `enabled` is
/// false only under the e2e gate, where the whole sandbox stack is skipped.
pub struct Sandbox {
    pub workspace: std::path::PathBuf,
    pub enabled: bool,
    pub settings: Option<std::path::PathBuf>,
    pub plugin_dir: Option<std::path::PathBuf>,
    pub socket: Option<std::path::PathBuf>,
    /// The `kokoro_dir` setting: the OpenCode sandbox binds it read-only (spec v4.6 §4.1).
    pub kokoro: Option<std::path::PathBuf>,
    /// The `studio_timeout` setting (v4.6): overrides the profile's default for studio runs.
    pub timeout: Option<Duration>,
    /// Paths a sandbox bind must never expose (the data folder and secrets); an extra bind that is
    /// an ancestor of one fails the run closed (v5 Projects security fix).
    pub protect: Vec<std::path::PathBuf>,
}

#[derive(Debug, Default, PartialEq)]
pub struct RunResult {
    pub output: Option<String>,
    pub is_error: bool,
    pub subtype: String,
    pub num_turns: Option<i64>,
    pub cost_usd: Option<f64>,
    pub session_id: Option<String>,
    /// Latest weekly reading: (utilization 0..1, resets_at epoch seconds).
    pub usage: Option<(f64, i64)>,
    /// Set when the stream reports a rate-limit rejection: epoch seconds when it lifts.
    pub rejected_until: Option<i64>,
    /// Sandbox proxy denials (spec v4.6 §4.3), capped; the worker logs them as job events.
    pub denials: Vec<String>,
    /// The run hit the wall-clock limit (the worker can salvage outputs/ and recommend a change).
    pub timed_out: bool,
}

/// Fold one stream-json line into the result.
pub fn parse_line(line: &str, r: &mut RunResult) {
    let Ok(v) = serde_json::from_str::<Value>(line) else { return };
    match v["type"].as_str() {
        Some("rate_limit_event") => {
            let info = &v["rate_limit_info"];
            let w = &info["unifiedWindows"]["seven_day"];
            if let (Some(u), Some(t)) = (w["utilization"].as_f64(), w["resetsAt"].as_i64()) {
                r.usage = Some((u, t));
            }
            if info["status"].as_str() == Some("rejected") {
                // shortcut: 15 min backoff when resetsAt is missing, revisit if rejections show other fields
                r.rejected_until = Some(info["resetsAt"].as_i64().unwrap_or_else(|| crate::db::now() + 900));
            }
        }
        Some("result") => {
            r.is_error = v["is_error"].as_bool().unwrap_or(true);
            r.subtype = v["subtype"].as_str().unwrap_or("").to_string();
            r.output = v["result"].as_str().map(String::from);
            r.num_turns = v["num_turns"].as_i64();
            r.cost_usd = v["total_cost_usd"].as_f64();
            r.session_id = v["session_id"].as_str().map(String::from);
        }
        _ => {}
    }
}

/// Tool steps from a transcript: tool name plus a short, plain-text summary of its input.
/// Handles both Claude's `assistant` blocks and OpenCode's `tool_use` parts.
pub fn steps_from_transcript(text: &str) -> Vec<serde_json::Value> {
    let mut out = vec![];
    for line in text.lines() {
        let Ok(v) = serde_json::from_str::<Value>(line) else { continue };
        if v["type"] == "tool_use" {
            let input = &v["part"]["state"]["input"];
            // `command` first so an OpenCode studio shell step shows what it ran (spec v4.6 §5).
            let detail = ["command", "path", "filePath", "url", "query", "pattern"].iter().find_map(|k| input[*k].as_str()).unwrap_or("");
            out.push(serde_json::json!({"tool": v["part"]["tool"], "detail": detail.chars().take(160).collect::<String>()}));
            if out.len() >= 200 {
                return out;
            }
            continue;
        }
        if v["type"] != "assistant" {
            continue;
        }
        for block in v["message"]["content"].as_array().into_iter().flatten() {
            if block["type"] == "tool_use" {
                let input = &block["input"];
                let detail = ["query", "url", "file_path", "pattern", "path"].iter().find_map(|k| input[*k].as_str()).unwrap_or("");
                out.push(serde_json::json!({"tool": block["name"], "detail": detail.chars().take(160).collect::<String>()}));
                if out.len() >= 200 {
                    return out;
                }
            }
        }
    }
    out
}

pub enum Outcome {
    Finished(RunResult),
    /// Process failed, crashed or timed out before a result arrived.
    Crashed(String, RunResult),
    Cancelled,
}

/// `cwd` is where the agent works (a repo for eng_review); `out` gets the transcript.
/// Text piece from a `--include-partial-messages` line, if it is one.
pub fn parse_delta(line: &str) -> Option<String> {
    if !line.contains("text_delta") {
        return None; // cheap pre-check: most lines are not deltas
    }
    let v: Value = serde_json::from_str(line).ok()?;
    (v["type"] == "stream_event" && v["event"]["delta"]["type"] == "text_delta").then(|| v["event"]["delta"]["text"].as_str().map(String::from)).flatten()
}

/// Streams a reply while withholding everything from the proposals fence on (it is parsed after the run).
#[derive(Default)]
pub struct ReplyFilter {
    buf: String,
    sent: usize,
    fenced: bool,
}

const FENCE: &str = "```proposals";

impl ReplyFilter {
    /// Returns the text that is safe to show now.
    pub fn feed(&mut self, delta: &str) -> String {
        if self.fenced {
            return String::new();
        }
        self.buf.push_str(delta);
        if let Some(i) = self.buf.find(FENCE) {
            self.fenced = true;
            let out = self.buf[self.sent..i].to_string();
            self.sent = i;
            return out;
        }
        // Hold back a tail that could be the start of the fence.
        let mut safe = self.buf.len().saturating_sub(FENCE.len() - 1);
        while !self.buf.is_char_boundary(safe) {
            safe -= 1;
        }
        if safe <= self.sent {
            return String::new();
        }
        let out = self.buf[self.sent..safe].to_string();
        self.sent = safe;
        out
    }

    /// The held-back tail once the reply is complete (nothing if the fence was seen).
    pub fn finish(&mut self) -> String {
        if self.fenced { String::new() } else { let out = self.buf[self.sent..].trim_end().to_string(); self.sent = self.buf.len(); out }
    }

    pub fn emitted_any(&self) -> bool {
        self.sent > 0
    }
}

/// Kinds or profiles that need tools: they refuse a model that cannot call them (v4.5, v4.6, v5).
pub fn needs_tools(kind: &str, profile: Option<&str>) -> bool {
    matches!(kind, "research" | "task" | "ideas" | "eng_review" | "studio")
        || (kind == "agent_run" && matches!(profile, Some("web") | Some("workspace")))
}

/// The OpenCode agent a kind runs as (spec v4.5): a fixed name, system prompt, step budget and permission set.
pub struct OpenCodeAgent {
    pub name: &'static str,
    pub config: String,
}

/// The `OPENCODE_CONFIG_CONTENT` for a kind, or `None` for kinds OpenCode cannot run.
/// Every agent starts from deny-all, so the daemon's fixed list is the whole surface.
/// `profile` matters only for `agent_run` (v5 §2.2): a workspace run gets the studio surface.
pub fn opencode_agent(kind: &str, profile: Option<&str>) -> Option<OpenCodeAgent> {
    let (name, system, allows, turns): (&'static str, &'static str, Vec<(&'static str, &'static str)>, u32) = match (kind, profile) {
        ("agent_run", Some("workspace")) => ("posd-studio", "You are the author's studio agent. Work only inside your working folder, follow BRIEF.md, and use your skills.", vec![("shell", "*"), ("skill", "*"), ("read", "*"), ("glob", "*"), ("grep", "*"), ("external_directory", "*")], 200),
        // The web profile searches only; no fetching, no files (v5 mentions/web).
        ("agent_run", Some("web")) => ("posd-search", "You are the author's research agent. You may search the web; use nothing else.", vec![("websearch", "*")], 30),
        ("agent_run", _) => ("posd-chat", "You are the author's chief of staff. You have no tools: answer from the information you are given.", vec![], 20),
        ("chat", _) => ("posd-chat", "You are the author's chief of staff. You have no tools: answer from the conversation only.", vec![], 3),
        ("brief" | "drafts" | "weekly_review" | "github_profile" | "career" | "creative", _) => ("posd-none", "You are the author's chief of staff. You have no tools: answer from the information you are given.", vec![], 3),
        ("research" | "task" | "ideas", _) => ("posd-web", "You are the author's chief of staff. You may search and fetch the web; use nothing else.", vec![("webfetch", "*"), ("websearch", "*")], 30),
        ("eng_review", _) => ("posd-repo", "You are the author's chief of staff reviewing an engineering repository. You may read, glob and grep inside it; use nothing else.", vec![("read", "*"), ("glob", "*"), ("grep", "*")], 25),
        // The studio agent (spec v4.6 §5): bwrap is the real boundary, so external reads are fine.
        ("studio", _) => ("posd-studio", "You are the author's studio agent. Work only inside your working folder, follow BRIEF.md, and use your skills.", vec![("shell", "*"), ("skill", "*"), ("read", "*"), ("glob", "*"), ("grep", "*"), ("external_directory", "*")], 200),
        _ => return None,
    };
    let mut permissions = vec![serde_json::json!({"action": "*", "resource": "*", "effect": "deny"})];
    permissions.extend(allows.into_iter().map(|(a, r)| serde_json::json!({"action": a, "resource": r, "effect": "allow"})));
    if kind == "eng_review" {
        // Reads outside the working directory are refused even though `read` is allowed.
        permissions.push(serde_json::json!({"action": "external_directory", "resource": "*", "effect": "deny"}));
    }
    if kind == "agent_run" && profile == Some("web") {
        // No subagent with inherited permissions, and no path outside the (unused) workspace.
        permissions.push(serde_json::json!({"action": "task", "resource": "*", "effect": "deny"}));
        permissions.push(serde_json::json!({"action": "external_directory", "resource": "*", "effect": "deny"}));
    }
    let mut agent = serde_json::Map::new();
    agent.insert("mode".into(), "primary".into());
    agent.insert("system".into(), system.into());
    agent.insert("steps".into(), turns.into());
    agent.insert("permissions".into(), permissions.into());
    let mut agents = serde_json::Map::new();
    agents.insert(name.into(), agent.into());
    Some(OpenCodeAgent { name, config: serde_json::json!({ "agents": agents }).to_string() })
}

/// One step from a stream line, for the live run list (v5 §3): `tool_use` starts a step,
/// `tool_result` finishes it. The client merges by id.
pub fn step_from_line(line: &str) -> Option<Value> {
    let v: Value = serde_json::from_str(line).ok()?;
    if v["type"] == "tool_use" {
        let input = &v["part"]["state"]["input"];
        let detail = ["command", "path", "filePath", "url", "query", "pattern"].iter().find_map(|k| input[*k].as_str()).unwrap_or("");
        return Some(serde_json::json!({"id": v["part"]["id"], "tool": v["part"]["tool"], "detail": detail.chars().take(160).collect::<String>(), "state": "running"}));
    }
    if v["type"] == "tool_result" {
        return Some(serde_json::json!({"id": v["part"]["id"], "state": "done"}));
    }
    // Claude's transcript shape: tool_use blocks inside an assistant message.
    if v["type"] == "assistant" {
        if let Some(block) = v["message"]["content"].as_array()?.iter().find(|b| b["type"] == "tool_use") {
            let input = &block["input"];
            let detail = ["command", "query", "url", "file_path", "pattern", "path"].iter().find_map(|k| input[*k].as_str()).unwrap_or("");
            return Some(serde_json::json!({"id": block["id"], "tool": block["name"], "detail": detail.chars().take(160).collect::<String>(), "state": "done"}));
        }
    }
    None
}

/// The failure reasons of v5 §2.6: a fixed list, so the UI can say one plain sentence per case.
pub fn failure_reason(e: &str) -> &'static str {
    let e = e.to_ascii_lowercase();
    if e.contains("timed out") {
        "timeout"
    } else if e.contains("disk almost full") {
        "disk_full"
    } else if e.contains("usage limit") || e.contains("rate limit") {
        "usage_limit"
    } else if e.contains("authenticate") || e.contains("signed out") || e.contains("auth login") {
        "signed_out"
    } else if e.contains("bwrap") || e.contains("bubblewrap") || e.contains("socat") || e.contains("sandbox") {
        "sandbox_unavailable"
    } else if e.contains("not installed") || e.contains("cannot start") {
        "agent_unavailable"
    } else if e.contains("context") && (e.contains("overflow") || e.contains("length")) {
        "context_overflow"
    } else if e.contains("max_turns") || e.contains("max turns") {
        "max_turns"
    } else if e.contains("interrupted") {
        "interrupted"
    } else if e.contains("cancelled") || e.contains("canceled") {
        "cancelled"
    } else {
        "agent_error"
    }
}

/// `bin` is `claude`, or `opencode` when `model` is an OpenCode `provider/model` id (`files` go as `--file`).
/// `sandbox` is required for `studio` and `agent_run`/`workspace` runs (either engine); an OpenCode
/// workspace run is wrapped in bubblewrap with the filtering proxy (spec v4.6 §4). `profile` is
/// `Some("workspace")` or `Some("none")` for `agent_run`, ignored for other kinds.
#[allow(clippy::too_many_arguments)]
/// The profile part of a Claude command line, pure so tests can assert it exactly (v5 mentions/web).
pub fn claude_args(tools: &str, allowed: &[&str], turns: u32, model: &str, effort: Option<&str>) -> Vec<String> {
    let mut a: Vec<String> = "-p --output-format stream-json --verbose --strict-mcp-config --setting-sources  --no-session-persistence"
        .split(' ')
        .map(String::from)
        .collect();
    a.push("--max-turns".into());
    a.push(turns.to_string());
    a.push("--tools".into());
    a.push(tools.into());
    a.push(format!("--model={model}"));
    if let Some(e) = effort {
        a.push(format!("--effort={e}"));
    }
    if !allowed.is_empty() {
        a.push("--allowedTools".into());
        a.extend(allowed.iter().map(|x| x.to_string()));
    }
    a
}

pub async fn run(bin: &str, model: &str, effort: Option<&str>, kind: &str, profile: Option<&str>, prompt: &str, content: Option<&[serde_json::Value]>, files: &[std::path::PathBuf], sandbox: Option<&Sandbox>, cwd: &Path, out: &Path, cancel: &Notify, on_delta: Option<&(dyn Fn(String) + Send + Sync)>, on_steps: Option<&(dyn Fn(Value) + Send + Sync)>) -> Outcome {
    // The profile table (v5 §2.2): an agent run's tools, turns and timeout depend on its profile.
    let (tools, allowed, turns, default_timeout): (&str, &[&str], u32, std::time::Duration) = match (kind, profile) {
        ("agent_run", Some("workspace")) => ("Bash,Skill,Read", &[], 200, std::time::Duration::from_secs(45 * 60)),
        ("agent_run", Some("web")) => ("WebSearch", &["WebSearch"], 30, std::time::Duration::from_secs(20 * 60)),
        ("agent_run", _) => ("", &[], 20, std::time::Duration::from_secs(20 * 60)),
        _ => match tools_for(kind) {
            Some(p) => (p.tools, p.allowed, p.turns, p.timeout),
            None => return Outcome::Crashed(format!("unknown job kind {kind}"), RunResult::default()),
        },
    };
    // Workspace runs use the `studio_timeout` setting when the worker passed one (v4.6).
    let timeout = sandbox.and_then(|s| s.timeout).unwrap_or(default_timeout);
    let oc = model.contains('/');
    let oc_agent = if oc { opencode_agent(kind, profile) } else { None };
    if oc && oc_agent.is_none() {
        return Outcome::Crashed(format!("OpenCode cannot run {kind} jobs"), RunResult::default());
    }
    // Which runs get the workspace sandbox: studio, and agent runs with the workspace profile.
    let workspace = kind == "studio" || (kind == "agent_run" && profile == Some("workspace"));
    let studio = if workspace {
        match sandbox {
            Some(s) => Some(s),
            None => return Outcome::Crashed("studio needs its sandbox".into(), RunResult::default()),
        }
    } else {
        None
    };
    // The sandbox proxy runs only for the duration of an OpenCode studio run (spec v4.6 §4.3).
    let proxy = match (studio, oc) {
        (Some(s), true) if s.enabled && s.socket.is_some() => Some(crate::ocsandbox::Proxy::start(s.socket.clone().unwrap()).await),
        _ => None,
    };
    if let Some(Err(e)) = &proxy {
        return Outcome::Crashed(e.clone(), RunResult::default());
    }
    let denials = || proxy.as_ref().and_then(|p| p.as_ref().ok()).map(|p| p.denials()).unwrap_or_default();
    let mut cmd = if oc && matches!(studio, Some(_) if proxy.is_some()) {
        // The daemon sandbox: bwrap + socat bridge + filtering proxy (spec v4.6 §4.1/§4.2).
        let s = studio.unwrap();
        let m = effort.map(|e| format!("{model}#{e}")).unwrap_or_else(|| model.to_string());
        let argv = match crate::ocsandbox::argv(&s.workspace, s.socket.as_ref().unwrap(), bin, s.kokoro.as_deref().unwrap_or(Path::new("")), &s.protect, &m, oc_agent.as_ref().unwrap().name, oc_agent.as_ref().unwrap().config.as_str()) {
            Ok(a) => a,
            Err(e) => return Outcome::Crashed(e, RunResult::default()),
        };
        let mut b = Command::new("/usr/bin/bwrap");
        b.args(argv);
        b
    } else {
        let mut cmd = Command::new(bin);
        if oc {
            // A private server per run, with the kind's fixed agent (spec v4.5; spiked with a canary file).
            let m = effort.map(|e| format!("{model}#{e}")).unwrap_or_else(|| model.to_string());
            cmd.args(["run", "--standalone", "--format", "json", "--agent", oc_agent.as_ref().unwrap().name, "--model", &m]);
            for f in files {
                cmd.arg("--file").arg(f);
            }
        }
        cmd
    };
    // Prompt goes on stdin: argv is capped at 128 KB per argument. The Claude branch only:
    // an OpenCode run (sandboxed or e2e-plain) is fully built above.
    if !oc {
        cmd.args(claude_args(tools, allowed, turns, model, effort));
        if content.is_some() {
            cmd.args(["--input-format", "stream-json"]);
        }
        if on_delta.is_some() {
            cmd.arg("--include-partial-messages"); // chat streams its reply word by word
        }
        if let Some(s) = studio {
            // Claude studio: the daemon-written settings and the skills plugin (spec v4.4).
            cmd.arg("--settings").arg(s.settings.as_ref().unwrap()).arg("--plugin-dir").arg(s.plugin_dir.as_ref().unwrap());
        }
        // Agents with web access must not read the local dashboard API. Only studio may run Bash (sandboxed).
        cmd.args(["--disallowedTools", "WebFetch(domain:127.0.0.1)", "WebFetch(domain:localhost)"]);
        if studio.is_none() {
            cmd.arg("Bash");
        }
        // The real data folder (honours POS_DATA_DIR), not a hardcoded default path.
        let data = out.parent().and_then(|p| p.parent()).unwrap_or(out);
        cmd.args(["Write", "Edit", "Read(~/.composio/**)", "Read(~/.ssh/**)", "Read(~/.claude/**)"]);
        cmd.arg(format!("Read({}/**)", data.display()));
    }
    cmd.current_dir(cwd)
        .env_clear()
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .process_group(0)
        .kill_on_drop(true);
    for k in ["HOME", "USER", "PATH", "LANG", "ANTHROPIC_API_KEY"] {
        // Studio runs on the author's login only: no API key ever reaches it.
        if let (Ok(v), false) = (std::env::var(k), studio.is_some() && k == "ANTHROPIC_API_KEY") {
            cmd.env(k, v);
        }
    }
    if let Some(s) = studio {
        // Claude's own scratch goes into the workspace, not /tmp/claude-<uid> (other sessions' files: v4.4 spike leak).
        cmd.env("TMPDIR", s.workspace.join(".tmp")).env("CLAUDE_CODE_SUBPROCESS_ENV_SCRUB", "1");
    }
    if oc {
        // With the sandbox enabled this never reaches the namespace (--clearenv); without it
        // (e2e) it is the only config the run sees.
        cmd.env("OPENCODE_CONFIG_CONTENT", oc_agent.as_ref().unwrap().config.as_str());
    }
    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => return Outcome::Crashed(format!("cannot start {bin}: {e}"), RunResult::default()),
    };
    let pgid = child.id();
    if let (Some(_), Some(pid)) = (studio, pgid) {
        // A runaway render is what the kernel kills first, not the daemon or the desktop.
        let _ = std::fs::write(format!("/proc/{pid}/oom_score_adj"), "1000");
    }
    let low_disk = async {
        let Some(s) = studio else { return std::future::pending::<()>().await };
        loop {
            tokio::time::sleep(Duration::from_secs(30)).await;
            if crate::studio::free_bytes(&s.workspace).is_some_and(|f| f < 2 << 30) {
                return;
            }
        }
    };
    if let Some(mut stdin) = child.stdin.take() {
        let input = match content.filter(|_| !oc) {
            Some(c) => format!("{}\n", serde_json::json!({"type": "user", "message": {"role": "user", "content": c}})),
            None => prompt.to_string(),
        };
        let _ = stdin.write_all(input.as_bytes()).await; // dropped right after, which closes stdin
    }
    let stdout = child.stdout.take().unwrap();
    let mut stderr = child.stderr.take().unwrap();
    let mut transcript = tokio::fs::File::create(out.join("transcript.jsonl")).await.ok();
    let mut res = RunResult::default();

    let work = async {
        let out = async {
            let mut lines = BufReader::new(stdout).lines();
            let mut pending: Vec<Value> = vec![];
            let mut last = std::time::Instant::now();
            while let Ok(Some(l)) = lines.next_line().await {
                if let Some(f) = transcript.as_mut() {
                    let _ = f.write_all(l.as_bytes()).await;
                    let _ = f.write_all(b"\n").await;
                }
                let delta = if oc { parse_opencode(&l, &mut res) } else { parse_line(&l, &mut res); parse_delta(&l) };
                if let (Some(f), Some(d)) = (on_delta, delta) {
                    f(d);
                }
                // Live run steps, batched at ~150 ms (v5 §3).
                if let (Some(f), Some(s)) = (on_steps, step_from_line(&l)) {
                    pending.push(s);
                    if pending.len() >= 8 || last.elapsed() >= Duration::from_millis(150) {
                        f(serde_json::Value::Array(std::mem::take(&mut pending)));
                        last = std::time::Instant::now();
                    }
                }
            }
            if let (Some(f), false) = (on_steps, pending.is_empty()) {
                f(serde_json::Value::Array(pending));
            }
        };
        // Read stderr at the same time, or a full stderr pipe would block the agent forever.
        let mut err = String::new();
        let errf = tokio::io::AsyncReadExt::read_to_string(&mut stderr, &mut err);
        let _ = tokio::join!(out, errf);
        (child.wait().await, err)
    };

    let outcome = tokio::select! {
        (status, err) = work => Some((status, err)),
        _ = tokio::time::sleep(timeout) => None,
        _ = low_disk => {
            kill_group(pgid).await;
            let mut r = RunResult::default();
            r.denials = denials();
            return Outcome::Crashed("Stopped: disk almost full".into(), r);
        }
        _ = cancel.notified() => { kill_group(pgid).await; return Outcome::Cancelled; }
    };
    res.denials = denials();
    match outcome {
        None => {
            kill_group(pgid).await;
            res.timed_out = true;
            Outcome::Crashed(format!("timed out after {} minutes", timeout.as_secs() / 60), res)
        }
        Some((status, err)) => {
            if studio.is_some() {
                kill_group(pgid).await; // anything the agent left running stops before its files are collected
            }
            if res.subtype.is_empty() {
                let code = status.map(|s| s.to_string()).unwrap_or_else(|e| e.to_string());
                Outcome::Crashed(format!("no result ({code}): {}", err.trim().chars().take(500).collect::<String>()), res)
            } else {
                Outcome::Finished(res)
            }
        }
    }
}

/// One line of `opencode run --format json`: text parts are the reply (returned as a delta), `error` fails the run.
/// Step costs and the session id are folded in for the job page; tool calls are handled by `steps_from_transcript`.
pub fn parse_opencode(line: &str, r: &mut RunResult) -> Option<String> {
    let v: Value = serde_json::from_str(line).ok()?;
    if r.session_id.is_none() {
        r.session_id = v["sessionID"].as_str().map(String::from);
    }
    match v["type"].as_str()? {
        "text" => {
            let t = v["part"]["text"].as_str()?.to_string();
            let out = r.output.get_or_insert_with(String::new);
            if !out.is_empty() {
                out.push_str("\n\n");
            }
            out.push_str(&t);
            Some(if out.len() > t.len() { format!("\n\n{t}") } else { t })
        }
        "step_finish" => {
            if let Some(c) = v["part"]["cost"].as_f64() {
                r.cost_usd = Some(r.cost_usd.unwrap_or(0.0) + c);
            }
            if !r.is_error {
                r.subtype = "success".into();
                r.num_turns = Some(r.num_turns.unwrap_or(0) + 1);
            }
            None
        }
        "error" => {
            r.is_error = true;
            let mut msg = v["error"]["message"].as_str().unwrap_or("unknown error").to_string();
            // A free-model quota tells us when it resets; say so, so Try again is not a guess.
            if let Some(ms) = v["error"]["retryAfterMs"].as_i64() {
                msg.push_str(&format!(" Try again after {}.", crate::sched::fmt_ts(crate::db::now() + ms / 1000)));
            }
            r.subtype = format!("opencode: {msg}");
            None
        }
        _ => None,
    }
}

/// SIGTERM the whole process group, then SIGKILL after 5 s, so no child keeps using quota.
pub async fn kill_group(pgid: Option<u32>) {
    let Some(p) = pgid else { return };
    let _ = Command::new("kill").args(["-TERM", &format!("-{p}")]).status().await;
    tokio::time::sleep(Duration::from_secs(5)).await;
    let _ = Command::new("kill").args(["-KILL", &format!("-{p}")]).status().await;
}

#[cfg(test)]
mod tests {
    use super::*;

    const STREAM: &str = r#"{"type":"system","subtype":"init"}
{"type":"rate_limit_event","rate_limit_info":{"status":"allowed_warning","resetsAt":1796115600,"unifiedWindows":{"five_hour":{"utilization":0.02,"resetsAt":1796046600},"seven_day":{"utilization":0.85,"resetsAt":1796115600}}}}
{"type":"result","subtype":"success","is_error":false,"result":"ok","num_turns":1,"total_cost_usd":0.03,"session_id":"s"}"#;

    #[test]
    fn parses_recorded_stream() {
        let mut r = RunResult::default();
        STREAM.lines().for_each(|l| parse_line(l, &mut r));
        assert_eq!(r.output.as_deref(), Some("ok"));
        assert!(!r.is_error);
        assert_eq!(r.usage, Some((0.85, 1796115600)));
        assert_eq!(r.rejected_until, None);
    }

    #[test]
    fn parses_opencode_stream() {
        let mut r = RunResult::default();
        let ok = [r#"{"type":"step_start","part":{"type":"step-start"}}"#, r#"{"type":"text","sessionID":"ses_1","part":{"type":"text","text":"Hello"}}"#, r#"{"type":"step_finish","part":{"reason":"stop","cost":0.02}}"#];
        let deltas: Vec<_> = ok.iter().filter_map(|l| parse_opencode(l, &mut r)).collect();
        assert_eq!((r.output.as_deref(), r.subtype.as_str(), r.is_error, deltas.len()), (Some("Hello"), "success", false, 1));
        assert_eq!((r.cost_usd, r.session_id.as_deref()), (Some(0.02), Some("ses_1")));
        let mut e = RunResult::default();
        parse_opencode(r#"{"type":"error","error":{"type":"provider.free-limit","message":"Free usage limit reached.","retryAfterMs":60000}}"#, &mut e);
        assert!(e.is_error && e.subtype.contains("Free usage limit"));
        assert!(e.subtype.contains("Try again after"), "a quota error says when it resets: {}", e.subtype);
    }

    #[test]
    fn opencode_agents_are_fixed_per_kind() {
        let cfg = |k: &str| serde_json::from_str::<Value>(&opencode_agent(k, None).unwrap().config).unwrap();
        let (chat, web, repo, studio) = (cfg("chat"), cfg("research"), cfg("eng_review"), cfg("studio"));
        // V2 shape: `agents`, `system`, ordered `permissions` (not the deprecated V1 `agent`/`permission`).
        for c in [&chat, &web, &repo, &studio] {
            assert!(c["agents"].is_object() && c["agent"].is_null() && c["permissions"].is_null());
        }
        let name = |c: &Value| c["agents"].as_object().unwrap().keys().next().unwrap().clone();
        let perms = |c: &Value| { let n = name(c); c["agents"][n.as_str()]["permissions"].as_array().unwrap().clone() };
        assert_eq!(name(&chat), "posd-chat");
        assert_eq!(perms(&chat).len(), 1, "chat denies everything");
        let web_allows: Vec<_> = perms(&web).iter().filter(|p| p["effect"] == "allow").map(|p| p["action"].as_str().unwrap().to_string()).collect();
        assert_eq!(web_allows, vec!["webfetch", "websearch"]);
        let repo_allows: Vec<_> = perms(&repo).iter().filter(|p| p["effect"] == "allow").map(|p| p["action"].as_str().unwrap().to_string()).collect();
        assert_eq!(repo_allows, vec!["read", "glob", "grep"]);
        assert!(perms(&repo).iter().any(|p| p["action"] == "external_directory" && p["effect"] == "deny"), "reads stay inside the repo");
        // The studio agent (spec v4.6 §5): shell/skill/reads allowed, no edit, no web, no subagents.
        assert_eq!(name(&studio), "posd-studio");
        let studio_allows: Vec<_> = perms(&studio).iter().filter(|p| p["effect"] == "allow").map(|p| p["action"].as_str().unwrap().to_string()).collect();
        assert_eq!(studio_allows, vec!["shell", "skill", "read", "glob", "grep", "external_directory"]);
        assert!(perms(&studio).iter().any(|p| p["action"] == "*" && p["effect"] == "deny"), "studio starts from deny-all");
        assert_eq!(studio["agents"]["posd-studio"]["steps"], 200);
        assert!(studio["agents"]["posd-studio"]["system"].as_str().unwrap().contains("studio agent"));
        assert_eq!(cfg("brief")["agents"]["posd-none"]["steps"], 3);
        assert_eq!(web["agents"]["posd-web"]["steps"], 30);
        assert_eq!(repo["agents"]["posd-repo"]["steps"], 25);
    }

    #[test]
    fn transcript_steps() {
        let t = r#"{"type":"assistant","message":{"content":[{"type":"text","text":"hi"},{"type":"tool_use","name":"WebSearch","input":{"query":"indie devs"}}]}}
not json
{"type":"tool_use","part":{"tool":"read","state":{"status":"done","input":{"path":"src/a.rs"}}}}
{"type":"assistant","message":{"content":[{"type":"tool_use","name":"Read","input":{"file_path":"src/a.rs"}}]}}"#;
        let s = steps_from_transcript(t);
        assert_eq!(s.len(), 3);
        assert_eq!(s[0]["tool"], "WebSearch");
        assert_eq!(s[1]["detail"], "src/a.rs");
        assert_eq!(s[2]["detail"], "src/a.rs");
        // An OpenCode shell step shows the command it ran (spec v4.6 §5).
        let shell = steps_from_transcript(r#"{"type":"tool_use","part":{"tool":"shell","state":{"status":"done","input":{"command":"node build.mjs --scene scene.tsx","workdir":"/w"}}}}"#);
        assert_eq!(shell[0]["detail"], "node build.mjs --scene scene.tsx");
        assert!(needs_tools("studio", None) && needs_tools("research", None), "studio needs a tool-capable model");
        assert!(needs_tools("agent_run", Some("web")) && needs_tools("agent_run", Some("workspace")));
        assert!(!needs_tools("agent_run", Some("none")) && !needs_tools("brief", None));
    }

    #[test]
    fn the_web_profile_is_search_only() {
        let a = claude_args("WebSearch", &["WebSearch"], 30, "sonnet", None);
        assert!(a.windows(2).any(|w| w[0] == "--tools" && w[1] == "WebSearch"), "{a:?}");
        assert!(a.windows(2).any(|w| w[0] == "--allowedTools" && w[1] == "WebSearch"), "{a:?}");
        assert!(!a.iter().any(|x| x.contains("Bash")), "no shell");
        assert!(!a.iter().any(|x| x == "--settings"), "no studio settings");
        assert_eq!(a.iter().filter(|x| *x == "--max-turns").count(), 1);
        assert!(a.contains(&"30".to_string()));
    }

    #[test]
    fn the_opencode_web_agent_can_only_search() {
        let a = opencode_agent("agent_run", Some("web")).unwrap();
        assert_eq!(a.name, "posd-search");
        let cfg: serde_json::Value = serde_json::from_str(&a.config).unwrap();
        let perms = cfg["agents"]["posd-search"]["permissions"].as_array().unwrap();
        assert!(perms.iter().any(|p| p["action"] == "websearch" && p["effect"] == "allow"));
        assert!(perms.iter().any(|p| p["action"] == "*" && p["effect"] == "deny"));
        assert!(perms.iter().any(|p| p["action"] == "task" && p["effect"] == "deny"));
        assert!(perms.iter().any(|p| p["action"] == "external_directory" && p["effect"] == "deny"));
    }

    #[test]
    fn reply_filter_withholds_proposals_block() {
        let mut f = ReplyFilter::default();
        let mut shown = String::new();
        for d in ["Focus on ", "Sponsrs today.", "\n``", "`propos", "als\n[{\"kind\":\"memory\"}]\n```"] {
            shown += &f.feed(d);
        }
        shown += &f.finish();
        assert_eq!(shown, "Focus on Sponsrs today.\n");
        let mut g = ReplyFilter::default();
        let all: String = ["a b ", "c `code`", " end"].iter().map(|d| g.feed(d)).collect::<String>() + &g.finish();
        assert_eq!(all, "a b c `code` end", "text without a fence passes through whole");
        assert_eq!(parse_delta(r#"{"type":"stream_event","event":{"type":"content_block_delta","delta":{"type":"text_delta","text":"one"}}}"#).as_deref(), Some("one"));
        assert_eq!(parse_delta(r#"{"type":"assistant"}"#), None);
    }

    #[test]
    fn parses_rejection() {
        let mut r = RunResult::default();
        parse_line(r#"{"type":"rate_limit_event","rate_limit_info":{"status":"rejected","resetsAt":42}}"#, &mut r);
        assert_eq!(r.rejected_until, Some(42));
    }

    #[test]
    fn tool_lists_are_fixed() {
        for k in ["brief", "drafts", "weekly_review", "github_profile", "career", "chat", "creative"] {
            let p = tools_for(k).unwrap();
            assert_eq!((p.tools, p.turns), ("", 3), "{k} holds private context, so no tools");
        }
        assert!(tools_for("eng_review").unwrap().allowed.iter().all(|r| r.ends_with("(./**)")), "repo-scoped reads only");
        assert!(!tools_for("research").unwrap().tools.contains("Bash"));
        let s = tools_for("studio").unwrap();
        assert_eq!((s.tools, s.turns, s.timeout.as_secs()), ("Bash,Skill,Read", 200, 45 * 60), "studio: sandboxed Bash, no Write or Edit");
        assert!(tools_for("nonsense").is_none());
    }

    #[tokio::test]
    async fn studio_never_runs_without_its_sandbox() {
        let dir = std::env::temp_dir().join(format!("posd-oc-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for bin in ["opencode", "claude"] {
            match run(bin, if bin == "opencode" { "testprov/free" } else { "sonnet" }, None, "studio", None, "hi", None, &[], None, &dir, &dir, &Notify::new(), None, None).await {
                Outcome::Crashed(e, _) => assert!(e.contains("studio needs its sandbox"), "{bin}: {e}"),
                _ => panic!("studio must be refused without a sandbox on {bin}"),
            }
        }
        std::fs::remove_dir_all(&dir).ok();
    }

    #[tokio::test]
    async fn opencode_studio_runs_without_the_sandbox_only_in_e2e() {
        let _g = crate::studio::tests::ENV_LOCK.lock().unwrap();
        let dir = std::env::temp_dir().join(format!("posd-ocstudio-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        // A fake opencode answering like `run --format json`, and the e2e gate that turns the
        // whole sandbox stack (bwrap, proxy, auth copy) off (sandbox_on requires both vars).
        let fake = dir.join("fake-opencode");
        std::fs::write(&fake, "#!/usr/bin/env python3\nimport json,sys\nprint(json.dumps({'type':'text','part':{'type':'text','text':'made it'}}))\nprint(json.dumps({'type':'step_finish','part':{'type':'step-finish','reason':'stop','cost':0}}))\n").unwrap();
        std::fs::set_permissions(&fake, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
        unsafe {
            std::env::set_var("POS_E2E", "1");
            std::env::set_var("POS_SANDBOX", "off");
            std::env::set_var("POS_CLAUDE", dir.join("fake-claude"));
        }
        let ws = dir.join("ws");
        std::fs::create_dir_all(&ws).unwrap();
        let sandbox = Sandbox { workspace: ws.clone(), enabled: crate::studio::sandbox_on(), settings: None, plugin_dir: None, socket: None, kokoro: None, timeout: None, protect: vec![] };
        assert!(!sandbox.enabled, "the e2e gate must be on for this test to be honest");
        let outcome = run(fake.to_str().unwrap(), "testprov/free", None, "studio", None, "hi", None, &[], Some(&sandbox), &ws, &dir, &Notify::new(), None, None).await;
        unsafe {
            std::env::remove_var("POS_E2E");
            std::env::remove_var("POS_SANDBOX");
            std::env::remove_var("POS_CLAUDE");
        }
        match outcome {
            Outcome::Finished(r) => {
                assert_eq!(r.output.as_deref(), Some("made it"));
                assert!(r.denials.is_empty(), "no proxy runs when the sandbox is off");
            }
            _ => panic!("studio on OpenCode must run through the sandbox-off e2e path"),
        }
        std::fs::remove_dir_all(&dir).ok();
    }

    #[tokio::test]
    async fn runs_fake_claude() {
        let dir = std::env::temp_dir().join(format!("posd-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let fake = dir.join("fake-claude");
        std::fs::write(&fake, format!("#!/bin/sh\ncat > /dev/null\ncat <<'EOF'\n{STREAM}\nEOF\n")).unwrap();
        std::fs::set_permissions(&fake, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
        match run(fake.to_str().unwrap(), "sonnet", None, "brief", None, "hi", None, &[], None, &dir, &dir, &Notify::new(), None, None).await {
            Outcome::Finished(r) => assert_eq!(r.output.as_deref(), Some("ok")),
            _ => panic!("expected finished"),
        }
        assert!(dir.join("transcript.jsonl").exists());
        assert!(matches!(run(fake.to_str().unwrap(), "sonnet", None, "studio", None, "hi", None, &[], None, &dir, &dir, &Notify::new(), None, None).await, Outcome::Crashed(..)), "studio never runs without its sandbox");
        std::fs::remove_dir_all(&dir).ok();
    }
}
