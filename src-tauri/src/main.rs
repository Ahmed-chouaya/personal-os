//! Personal OS desktop: a Tauri window over the running daemon (spec `v5-tauri.md`).
//! It never starts a second daemon, never opens the database, and exposes no command to the
//! daemon's origin: the only command is `retry`, reachable from the bundled error page.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tauri::webview::{DownloadEvent, NewWindowResponse, PageLoadEvent};
use tauri::{AppHandle, Manager, Url, WebviewUrl, WebviewWindowBuilder};

fn port() -> u16 {
    std::env::var("POS_PORT")
        .ok()
        .and_then(|p| p.trim().parse::<u16>().ok())
        .filter(|p| *p > 0)
        .unwrap_or(7878)
}

fn data_dir() -> PathBuf {
    if let Ok(d) = std::env::var("POS_DATA_DIR") {
        return d.into();
    }
    let base = std::env::var("XDG_DATA_HOME").map(PathBuf::from).unwrap_or_else(|_| {
        PathBuf::from(std::env::var("HOME").unwrap_or_else(|_| "/".into())).join(".local/share")
    });
    base.join("personal-os")
}

fn token() -> Option<String> {
    let t = std::fs::read_to_string(data_dir().join("api-token")).ok()?.trim().to_string();
    (t.len() >= 16 && t.chars().all(|c| c.is_ascii_hexdigit())).then_some(t)
}

fn daemon_url(port: u16) -> String {
    format!("http://127.0.0.1:{port}/")
}

fn last_error() -> Option<String> {
    let t = std::fs::read_to_string(data_dir().join("last-error")).ok()?;
    Some(t.chars().take(2000).collect())
}

/// A raw loopback GET, no new dependency: 1 s connect + 1 s read, exact Host, the API token, and
/// the daemon's own status marker so another service on the port is not mistaken for `posd`.
fn probe(port: u16, token: &str) -> bool {
    let Ok(addr) = format!("127.0.0.1:{port}").parse::<SocketAddr>() else { return false };
    let Ok(mut s) = TcpStream::connect_timeout(&addr, Duration::from_secs(1)) else { return false };
    let _ = s.set_read_timeout(Some(Duration::from_secs(1)));
    let _ = s.set_write_timeout(Some(Duration::from_secs(1)));
    let req = format!("GET /api/status HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nX-POS: {token}\r\nConnection: close\r\n\r\n");
    if s.write_all(req.as_bytes()).is_err() { return false }
    let mut buf = String::new();
    let _ = s.take(64 * 1024).read_to_string(&mut buf);
    buf.starts_with("HTTP/1.1 200") && buf.contains("\"schema\"")
}

fn is_daemon(u: &Url, port: u16) -> bool {
    u.scheme() == "http" && u.host_str() == Some("127.0.0.1") && u.port_or_known_default() == Some(port)
}

/// The bundled error page's own origins. Linux uses `tauri://localhost`; Windows `http://tauri.localhost`.
fn is_local_page(u: &Url) -> bool {
    (u.scheme() == "tauri" && u.host_str() == Some("localhost"))
        || (u.scheme() == "http" && u.host_str() == Some("tauri.localhost"))
}

#[tauri::command]
fn retry(app: AppHandle) -> bool {
    let p = port();
    let Some(t) = token() else { return false };
    if !probe(p, &t) {
        return false;
    }
    if let Some(w) = app.get_webview_window("main") {
        if let Ok(u) = daemon_url(p).parse::<Url>() {
            let _ = w.navigate(u);
        }
    }
    true
}

#[tauri::command]
fn diagnostics() -> serde_json::Value {
    serde_json::json!({"url": daemon_url(port()), "last_error": last_error()})
}

fn main() {
    // The webview cache holds private context too; the daemon's unit already runs with this umask.
    unsafe { libc::umask(0o077) };
    // Loopback only: a system proxy must never rewrite the dashboard connection.
    for k in ["http_proxy", "https_proxy", "all_proxy", "HTTP_PROXY", "HTTPS_PROXY", "ALL_PROXY"] {
        std::env::remove_var(k);
    }
    std::env::set_var("no_proxy", "127.0.0.1,localhost");

    let p = port();
    let up = token().is_some_and(|t| probe(p, &t));
    let url = daemon_url(p);

    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![retry, diagnostics])
        .setup(move |app| {
            // Stateful allowlist: the daemon origin is allowed from either page; the bundled page
            // is allowed only until the window has reached the daemon (a daemon page can never
            // navigate itself into the one local document).
            let on_daemon = Arc::new(Mutex::new(up));
            let state = on_daemon.clone();
            let target = if up {
                WebviewUrl::External(url.parse::<Url>().expect("daemon url"))
            } else {
                WebviewUrl::App("index.html".into())
            };
            WebviewWindowBuilder::new(app, "main", target)
                .title("Personal OS")
                .inner_size(1440.0, 900.0)
                .min_inner_size(900.0, 600.0)
                .devtools(false)
                .on_navigation(move |u| {
                    let daemon = is_daemon(u, p);
                    let local = is_local_page(u);
                    let mut seen = state.lock().unwrap();
                    if daemon {
                        *seen = true;
                        true
                    } else if local && !*seen {
                        true
                    } else {
                        false
                    }
                })
                .on_new_window(|_, _| NewWindowResponse::Deny)
                .on_download(|webview, event| {
                    if let DownloadEvent::Requested { destination, .. } = event {
                        let dir = webview.app_handle().path().download_dir().unwrap_or_else(|_| std::env::temp_dir());
                        let _ = std::fs::create_dir_all(&dir);
                        let name = destination.file_name().and_then(|s| s.to_str()).unwrap_or("personal-os-file");
                        let safe: String = name.chars().map(|c| if c.is_ascii_alphanumeric() || ".-_ ()[]".contains(c) { c } else { '_' }).collect();
                        *destination = dir.join(if safe.trim().is_empty() { "personal-os-file" } else { safe.trim() });
                    }
                    true
                })
                .on_page_load(|_w, payload| {
                    if matches!(payload.event(), PageLoadEvent::Finished) {
                        println!("[desktop] loaded {}", payload.url());
                    }
                })
                .build()?;
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("run the desktop shell");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ports_and_urls_are_loopback_and_validated() {
        assert_eq!(daemon_url(7878), "http://127.0.0.1:7878/");
        for (raw, want) in [("7999", 7999), ("0", 7878), ("abc", 7878), ("", 7878), ("70000", 7878)] {
            std::env::set_var("POS_PORT", raw);
            assert_eq!(port(), want, "{raw}");
        }
        std::env::remove_var("POS_PORT");
        assert_eq!(port(), 7878);
    }

    #[test]
    fn navigation_is_an_exact_origin_check() {
        let p = 7878;
        for ok in ["http://127.0.0.1:7878/", "http://127.0.0.1:7878/#/work/12", "http://127.0.0.1:7878/assets/x.js"] {
            assert!(is_daemon(&ok.parse().unwrap(), p), "{ok}");
        }
        for bad in ["http://127.0.0.1:7878@evil.com/", "http://127.0.0.1.evil:7878/", "http://evil.com/", "https://127.0.0.1:7878/", "http://127.0.0.1:7999/", "tauri://localhost/"] {
            assert!(!is_daemon(&bad.parse().unwrap(), p), "{bad}");
        }
        assert!(is_local_page(&"tauri://localhost/index.html".parse().unwrap()));
        assert!(is_local_page(&"http://tauri.localhost/index.html".parse().unwrap()));
        assert!(!is_local_page(&"tauri://evil/index.html".parse().unwrap()));
    }
}
