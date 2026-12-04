# v5 desktop: the Tauri 2 shell

* **Status:** Built and verified 2026-12-05 (both reviews resolved below). `cargo test` 109 in
  `daemon/`, 2 in `src-tauri/`, `npm run e2e` 34. The window loads the live dashboard and the
  daemon-down error page + Retry under Xvfb (page-load log + screenshots).
* **Why:** the concepts brief defers Tauri until the workflows exist: "the daemon serves the React
  app in v1a and Tauri wraps it later". Everything it needs is now in place. This is the packaging
  layer, not a rewrite.

## One decision first: a window over the service, not a second daemon

The desktop app is a **thin Tauri window pointed at the running `posd` service**. It never starts a
second daemon, never opens the database, and never bundles a copy of the dashboard as a second
source of truth. The fixed constraints already say the daemon runs without the dashboard, survives
its closure and starts after reboot; a sidecar daemon would die with the app and could run a second
migration on the same file.

* Port: the app's own `POS_PORT` (trimmed, 1..=65535) else **7878**, the installed service's
  default. The error page names the URL tried; a changed unit port is documented as a manual edit.
* At startup the app probes `GET /api/status` with the token from `<data>/api-token` and the exact `Host`.
* **Reachable:** open `http://127.0.0.1:<port>/` in the window.
* **Not reachable:** show a local page: "Personal OS isn't running", the exact command
  `systemctl --user start posd`, the URL tried, `<data>/last-error` when present, and **Retry**
  (an argument-free command that re-probes and navigates). No auto-start, no privilege escalation.No
  systemctl call from the app.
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
* `src-tauri` is a **standalone crate** (no root Cargo workspace): `scripts/install.sh` keeps using
  `daemon/target/release/posd`. Root `package.json` scripts use `cargo` directly (no CLI needed):
  `npm run desktop:dev` and `desktop:build`.
* Window policy: `windows: []` plus exactly one `main` built in `setup`; `devtools: false`;
  `assetProtocol.enable: false`; `on_new_window` **denies** (Connect shows its link as text);
  downloads are redirected to the XDG Downloads directory. `frontendDist` is the local `shell/`
  directory — **never a URL** (a URL there would make the daemon page a local origin).
* Dev: `npm run desktop:dev` (uses the installed service); build:
  `npm run desktop:build` → Linux packages (deb/rpm/AppImage; only Linux is verified here).
* Bundle icons generated once from a simple mark (`tauri icon`), committed under `src-tauri/icons`.
* The manual gains a **Desktop app** section: install the package, make sure `posd` is running,
  what the error screen means, and that closing the window never stops the daemon.

## Security boundaries

* **No Tauri IPC exposed to the daemon page.** The window loads a remote (localhost) origin, and
  **no capability may contain `remote`** (one local-only capability for `main`); with Tauri
  **>= 2.11.1** remote origins are ACL-checked, so every command — including `retry` — rejects
  there. `withGlobalTauri: true` is only for the bundled error page's Retry; the boundary is the
  ACL, not the missing global.
* **Navigation allowlist:** the shell intercepts `on_navigation` and allows only the daemon origin
  (`http://127.0.0.1:<port>`) and the bundled error page; everything else is denied, including
  `tauri://` shortcuts and external links. Links in the dashboard that point elsewhere are left
  inert (the author copies them) rather than opened by a privileged shell.
* The daemon's `Host` guard stays, and the API now requires a **per-install token** in
  `<data>/api-token` (0600) sent as `X-POS`; the dashboard learns it from a meta tag injected into
  the served index and the shell reads the file. The old constant `X-POS: 1` is dead, so another
  local process cannot impersonate the dashboard. The shell adds no proxy and no CORS change.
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

## Resolved review findings

* Start-up authenticity: the per-install token above; the probe also requires the daemon's own
  `"schema"` marker, so another service on the port is not accepted.
* Navigation is an **exact parsed origin** (`http` + `127.0.0.1` + the port), stateful (the daemon
  page may not navigate to the local error page); hostile userinfo/scheme/host cases are tested.
* `umask(0o077)` before Tauri (the webview cache holds private context), proxy env cleared,
  `tauri >= 2.11.1`, no capabilities with `remote`, no `on_new_window` allowance, no asset
  protocol, devtools off.
* The error page is static; diagnostics (`url`, `last_error`) are read via one local-only command,
  and Retry takes no arguments.
* Verification is honest: package/binary build, page-load URL under Xvfb against a real daemon,
  and the error page + a Retry click that loads the daemon (both shown by the log/screenshots).
  Pixels are checked with one screenshot, not asserted in the daemon suite.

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
