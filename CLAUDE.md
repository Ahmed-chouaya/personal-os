# Personal OS

A local-first autonomous personal operating system ("Chief of Staff"): Rust daemon + SQLite job queue + React / TypeScript dashboard served by the daemon (wrapped in Tauri 2 later).

## How we work (always, for every task in this repo)

1. **EGM (Elephant-Goldfish Model) for design.** No code without an approved spec.
   - New idea or feature → `/egm:egm-brainstorm` → `concepts_brief.md`.
   - Brief → `/egm:egm-draft` → design doc → `/egm:egm-review` (fresh Goldfish subagents) → `/egm:egm-resolve`.
   - Small changes, bug fixes, spec revisions → `/egm:egm-lite`.
   - Approved specs live in `docs/designs/`. Check for drift with `/egm:egm-drift-report docs/designs/`.
   - Stress-test ideas; critique first; no flattery.
2. **Ponytail (`/ponytail:ponytail`, level full) for building and reviewing.** Smallest complete change, no speculative abstractions, reuse before writing, one test for each non-trivial piece of logic. Review with `/ponytail:ponytail-review`.
3. Do not start building until the user explicitly says so.

## Current stage

v2 built per `docs/designs/mvp.md` + `v1.md` + `v2-chat.md` (chat with approval cards, dynamic Composio apps with per-action read permissions, SVG creatives; user manual in `docs/manual.md`, compiled into the daemon — keep it current when pages or workflows change): Rust daemon in `daemon/`, React dashboard in `dashboard/` (UI is functional only; polish later), installed by `scripts/install.sh` as systemd user service `posd`. Accounts link through the author's logged-in Composio CLI (free tier); posting is approval-only via Composio, no Postiz. Constraint from the author: no paid services. v4 UI built per `docs/designs/v4-ui-kit.md` (shadcn/ui + AI Elements + AI SDK UI `useChat` over the daemon's streaming `/api/chat`, Geist, Overview canvas, assistant panel; keyboard rules from v3), plus v4.1 audit fixes per `docs/designs/v4.1-fixes.md` (audits in `docs/audits/`). v4.2 chat composer per `docs/designs/v4.2-composer.md` (attachments, model and effort per message). v4.3 model discovery and T3-style picker per `docs/designs/v4.3-model-picker.md` (Claude Code initialize + OpenCode `/api/model`; OpenCode chats run with a deny-all agent). v4.5 makes OpenCode a job engine per `docs/designs/v4.5-opencode-engine.md`: the `model` setting accepts a Claude name or an OpenCode `provider/model`, each job kind runs a fixed Rust-side OpenCode agent (`posd-none`, `posd-web`, `posd-repo`; chat stays `posd-chat`). Tests: `cargo test` and `npm run e2e` (TesterArmy e2e, deterministic; `npm run e2e:agent` uses the Claude Code login) — run both before calling work done. v4.4 studio job built (phase 0, `docs/designs/v4.4-studio.md`: sandboxed `studio` kind in `daemon/src/studio.rs`, skills from `<data>/skills`, motion kit at `~/.cache/personal-os/toolchain/motion-kit`, `kokoro_dir` setting). v4.6 studio on OpenCode built per `docs/designs/v4.6-studio-opencode.md`: any tool-capable OpenCode model runs studio inside a daemon-built bwrap sandbox (`daemon/src/ocsandbox.rs`, `--unshare-pid`, workspace-only writes) whose only network egress is a filtering CONNECT proxy (opencode hosts + models.dev + fonts + freesound, denials logged as job events); a filtered auth-only copy of opencode's login DB enters the sandbox (OAuth fails closed); studio jobs inherit the chat's model/effort pick; opencode providers only, others fail closed. v5 phase 1 built per `docs/designs/v5-agent-workspace.md` + `v5-phase1-kickoff.md`: issues, agents (`issues`/`agents`/`comments` tables, built-in Chief of staff and Studio), the `agent_run` kind with none/workspace profiles on both engines, the Work and Team pages, live run steps over the WebSocket, and the chat's `create_issue` card; the fold is on: the chat proposes issues for the Studio agent, old studio cards are dismissed at startup and queued studio jobs stopped, and `studio` is history only. v4.8 adds LinkedIn video posting (approval-only, local file straight to LinkedIn's pre-signed upload; see `v4.8-video-posting.md`). Tests: `cargo test` (70) and `npm run e2e` (22). Designed, not built: v5 phases 2–3. Next: the author uses Work/Team and posts a real studio video; then the v5 phase 2 spec (autopilots, the per-run `pos` CLI, the web profile, Projects).

## Fixed constraints (from the product vision)

- The Rust daemon is the core. It runs without the CLI or dashboard, survives their closure, and restarts after reboot.
- The job queue is durable and stored in SQLite (not in-memory timers only).
- The dashboard talks to the daemon over local HTTP + WebSocket. Closing the dashboard never stops the daemon.
- Permissions (autonomous / approval-required / restricted) are enforced in Rust code, never only in prompts.
- Every autonomous action, job, failure and artifact is recorded and visible.
- When there is no valuable work, the system stays idle.
