# v5 desktop: the Tauri 2 shell

* **Status:** Draft; two fresh reviewers will critique it before build. The author's blanket go
  covers the build.
* **Why:** the concepts brief defers Tauri until the workflows exist: "the daemon serves the React
  app in v1a and Tauri wraps it later". Everything it needs is now in place. This is the packaging
  layer, not a rewrite.

## One decision first: a window over the service, not a second daemon

The desktop app is a **thin Tauri window pointed at the running `posd` service**. It never starts a
second daemon, never opens the database, and never bundles a copy of the dashboard as a second
source of truth. The fixed constraints already say the daemon runs without the dashboard, survives
its closure and starts after reboot; a sidecar daemon would die with the app and could run a second
migration on the same file.

* Port: `POS_PORT` (as the service reads it) or `7878`.
* At startup the app probes `GET /api/status` with `X-POS: 1` and the exact `Host`.
* **Reachable:** open `http://127.0.0.1:<port>/` in the window.
* **Not reachable:** show a local page: "Personal OS isn't running", the exact command
  `systemctl --user start posd`, the data-folder hint, and **Retry**. No auto-start, no privilege
  escalation, no systemctl call from the app.
* The service remains installed by `scripts/install.sh`; the desktop package only adds a window.

## The shell

* New `src-tauri/` crate: `tauri = "2"`, `tauri-build`, no plugins.
* `tauri.conf.json`: productName **Personal OS**, identifier `link.sponsrs.personal-os`, one
  1440×900 window (min 900×600), title "Personal OS", `resizable`.
* `frontendDist` is a tiny **local error page** (the only bundled web asset), shown while the
  daemon is unreachable; the real UI is the daemon's own page.
* `setup` creates the main window with `WebviewUrl::External(daemon URL)` when the probe passes, or
  with the bundled error page otherwise. The error page has a **Retry** that asks Rust to re-probe
  (one command) and navigates the window; if the probe fails again, it stays.
* No tray, no updater, no single-instance plugin in this slice (documented). Multiple windows are
  harmless; the daemon is the shared state.
* Dev: `npm run desktop:dev` (uses the installed service); build:
  `npm run desktop:build` → Linux packages (deb/rpm/AppImage; only Linux is verified here).
* Bundle icons generated once from a simple mark (`tauri icon`), committed under `src-tauri/icons`.
* The manual gains a **Desktop app** section: install the package, make sure `posd` is running,
  what the error screen means, and that closing the window never stops the daemon.

## Security boundaries

* **No Tauri IPC exposed to the daemon page.** The window loads a remote (localhost) origin; the
  app registers **no commands, no plugins and no capabilities for that origin**
  (`withGlobalTauri: false`). A compromised dashboard page cannot ask the shell to run anything.
* **Navigation allowlist:** the shell intercepts `on_navigation` and allows only the daemon origin
  (`http://127.0.0.1:<port>`) and the bundled error page; everything else is denied, including
  `tauri://` shortcuts and external links. Links in the dashboard that point elsewhere are left
  inert (the author copies them) rather than opened by a privileged shell.
* The daemon's existing `Host` + `X-POS` guard and CSP remain the API boundary; the shell adds no
  header, no proxy and no CORS change.
* No credentials, keys or env are read by the shell beyond `POS_PORT`/`POS_DATA_DIR` for the error
  hint. The window never evaluates remote JS with shell privileges.
* Release builds keep devtools off; debug builds may keep them.

## Failure modes

| Case | Behaviour |
| --- | --- |
| service down at launch | the error page + the exact start command + Retry |
| service stops while open | the dashboard's own offline banner (it already handles a lost WS) |
| the port changes while open | Retry re-probes |
| `POS_PORT` set for the app but not the service | probe fails, error page says which port was tried |
| a link to another origin | denied (no external window) |
| a second app launch | a second window, same service |
| the webview cannot start | the app exits with the WebKit error on stderr |

## Tests

**`cargo test` (src-tauri)**
* `daemon_url()`: default 7878, `POS_PORT=7999`, a non-numeric/negative/out-of-range port is the
  default; the URL is always `127.0.0.1`.
* `nav_allowed()`: the daemon origin ok; `http://127.0.0.1:7999`, `https://…`, `http://evil`,
  `file://`, `tauri://` and the error page are as specified.
* the probe against a local `TcpListener` that answers 200/403/timeouts (no daemon needed).

**Build/verification**
* `npm run desktop:build` produces a Linux package and the release binary starts under `xvfb-run`
  with the daemon up, loading the status URL (a log line from the probe); with the daemon down it
  shows the error page and Retry.
* The daemon suite (`cargo test`, `npm run e2e`) is unchanged and still green.

## Out of scope

A bundled sidecar daemon, auto-start from the app, tray/menu integration, notifications, deep
links, an auto-updater and code signing (they need keys the author has not set up), macOS/Windows
verification in this environment, and a mobile build.
