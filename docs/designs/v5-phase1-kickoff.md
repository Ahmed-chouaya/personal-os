# v5 phase 1 kickoff (EGM-lite) — issues and agents

* **Status:** Phase 1 approved in `v5-agent-workspace.md` rev 3.2. This note records the drift
  since that revision (v4.4–v4.7 landed after it) and the build order. Backend built 2026-12-04
  (slices A–D backend, 64 cargo tests + 20 e2e green); the dashboard (slice E) and the studio fold
  (D's UI half) are next.
* **Scope:** the spec's §1–§3, with the resolutions below. Phases 2–3 stay out.

## Drift resolutions (the spec predates v4.4–v4.7)

1. **Workspace runs on both engines.** The spec refuses tool profiles on OpenCode models (§1,
   §9), written before v4.6 built the daemon sandbox for OpenCode studio. Refusing now would
   regress studio-on-OpenCode the author just adopted. Resolution: the `workspace` profile runs
   on either engine — Claude Code's sandbox via the v4.4 settings file, or the v4.6
   `ocsandbox` (bwrap + filtering proxy + auth-only DB copy) for OpenCode ids. The save rules
   keep: private context with any tool profile is refused, on both engines (OpenCode providers
   may log prompts — the form says so).
2. **Canary per engine.** §6 stays for Claude workspace runs. OpenCode workspace runs use the
   v4.6 sandbox as-is (its own canary suite ran 2026-12-04); the in-memory state records which
   engine was checked for the current `claude --version` / opencode version.
3. **Studio folding keeps the OpenCode capability.** The studio card becomes a `create_issue`
   card for the built-in Studio agent (model `NULL` → the `model` setting; the chat's per-message
   pick no longer carries, which is acceptable: the chat is `none`-profile and the card names
   the agent). Queued studio jobs fail with "Replaced by issues; ask again", pending studio cards
   are dismissed, `studio` leaves `RETRYABLE`, the worker branch goes.
4. **Usage gate is engine-aware** (v4.6 §6): only Claude-model `agent_run`s wait on
   `usage_reason`; an OpenCode run is not blocked by a Claude limit. The pick gate already keys
   on the job's own model.
5. **`studio::prepare` becomes the workspace profile's prepare**, engine-aware (v4.6): skills
   plugin (Claude) or `.opencode/skills` + auth copy (OpenCode); `inputs/`, `BRIEF.md`,
   `voice.sh`, `outputs/` unchanged.
6. **Failure reasons** also cover the v4.6 sandbox: `sandbox_unavailable` for a missing
   bwrap/socat or a failed proxy start.
7. **Chat history** keeps the wrapped `agent_run` outputs arm (§2.5) — unchanged by v4.2–v4.6.
8. **`uploads::content`** (v4.2/v4.7) is the attachment channel for `none` runs; `--file` for
   OpenCode `none` runs stays as v4.5 has it; workspace runs use `inputs/` only.

## Build order (each slice compiles with `cargo test` green before the next)

* **A. Data.** `issues`, `agents`, `comments` tables; `jobs` columns (`issue_id`, `agent_id`,
  `profile`, `private_context`, `prev_status`, `failure_reason`); `events.issue_id`; built-in
  agents (`chief`, `studio`) via `INSERT OR IGNORE`; `db::issue_event`; `Job`/`JOB_COLS`/`row_job`.
* **B. API.** Issues (list/get/create/update/run/comments), agents (list/create/update/delete),
  `GET /skills`, `POST /sandbox/recheck`, one `enqueue_run` applying every 409; `create_issue`
  proposal kind + accept; tests for the refusals and 409s.
* **C. Worker.** `agent_run` branch: brief (§2.3), working folder, profiles (both engines),
  issue status transitions (§2.6), failure reasons, no requeue, retry via `enqueue_run`,
  recovery from the transcript, closed-at-pickup cancel, live step batching.
* **D. Chat.** `create_issue` prompt text listing agents, `history` arm, studio fold, copy.
* **E. Dashboard.** Rail + section sidebar (Work, Team, Chat, Help), issue list and detail
  (timeline, comments + attachments, properties, live steps over WS), agents table/detail,
  Inbox merge, Help › System, G-key remap; e2e.
* **F. Close-out.** Manual, `CLAUDE.md`, spec status, canary notes.

## Tests the spec already names

Every list in §10; each slice brings its own cargo tests, and E brings the e2e cases. The
profile argument table test is one function covering both profiles and every legacy kind.
