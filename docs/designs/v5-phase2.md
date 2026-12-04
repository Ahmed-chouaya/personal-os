# v5 phase 2: automation (draft)

* **Status:** Draft after `v5-phase2-brief.md`; two fresh reviewers will critique it before build.
* **Scope of this spec's first build:** **2.1 autopilots** and **2.2 the `pos` agent CLI**.
  Projects, the web profile, @mentions/caps, the paged board, Views/labels/Skills/Runtimes and the
  versioned migration get their own small specs (§8), each reviewed when it starts.
* **Precondition:** phase 1 built (`v5-agent-workspace.md`), v4.8 built; 70 cargo + 22 e2e green.

## 1. Autopilots

The scheduler stops reading `every.<kind>` and reads a table of author-owned autopilots.

```sql
CREATE TABLE IF NOT EXISTS autopilots(
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  kind TEXT NOT NULL,              -- a department kind: brief, research, drafts, eng_review, …
  agent_id INTEGER,                -- NULL = the legacy Rust-built job; set = an agent run
  every_days INTEGER NOT NULL DEFAULT 7,
  hour INTEGER NOT NULL DEFAULT 8,
  enabled INTEGER NOT NULL DEFAULT 1,
  next_at INTEGER NOT NULL,
  fail_streak INTEGER NOT NULL DEFAULT 0,
  last_run_id INTEGER,
  paused_reason TEXT,
  created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL);
```

* **Seeded once** from the existing settings (one row per department, `enabled = every > 0`,
  `next_at = now`); afterwards the table is the truth. The Settings → Schedules page keeps writing
  `every.<kind>`, and the settings handler mirrors that into the row (compatibility adapter), so
  there is still one screen and one behaviour.
* **Due:** the scheduler runs at most one auto job per pass, as today, from the earliest enabled
  autopilot with `next_at <= now`, under the existing gates (`usage_reason`, budget, inbox cap).
  After a run it sets `next_at = now + every_days * 86400` (brief: next day at `hour`).
* **Legacy kind (agent_id NULL):** exactly today's job (`source='auto'`, `sched::build_prompt`),
  so briefs, research, drafts and reviews do not move.
* **Agent autopilot (agent_id set):** creates an issue titled `"<Kind>: <date>"` with the
  department's Rust-built prompt as the description, assigned to the agent, and queues the run
  through `issues::enqueue_run` (`source='auto'`). Work is where the output lives; Jobs/Timeline
  keep the run.
* **Pause on a streak:** a failed auto run increments the autopilot's `fail_streak`; a success
  clears it; at **5** the autopilot sets `enabled = 0`, `paused_reason = "5 failed runs in a row"`,
  writes an event, and it appears in **Needs you** with a "Turn it back on" action
  (`POST /autopilots/{id}/resume` clears the streak).
* **API:** `GET /autopilots`, `PUT /autopilots/{id}` (every_days 0..365, hour 0..23, enabled,
  agent), `POST /autopilots/{id}/resume`. Saving an `agent_id` requires an existing agent; a
  `workspace` agent requires the sandbox canary OK (as assignment already does).
* **Author visibility:** the autopilot's last run is linked; the paused state is a Needs-you item.

## 2. The `pos` agent CLI

Agents get a small tool to act on their own issue, and nothing else.

* **Channel: a unix socket in the run's workspace.** At run start the daemon creates
  `<workspace>/.pos/pos.sock` (0660) and serves a tiny axum router on it (axum's `serve` accepts a
  `UnixListener`), plus `.pos/run.json` = `{token, job, issue, socket}`. The workspace is rw inside
  both sandboxes (Claude settings, v4.6 bwrap), so the agent can connect; **no TCP port is
  opened**, and the v4.6 rule "the dashboard API is unreachable from the sandbox" still holds.
* **Token:** 32 random bytes, hex; only `sha256(token)` is stored (`run_tokens` table, or columns on
  the job). Bound to (job, issue, agent); the socket router checks `Authorization: Bearer …`, that
  the job is running, that the token's issue matches the target, and that the run is not cancelled.
  The token is revoked in `finish`, on cancel, and in `db::recover`; a restart kills it.
* **The CLI itself is a shell script** written into the workspace (`./pos`), using curl
  (`--unix-socket`) so nothing new ships in the sandbox:
  `pos comment "<text>"`, `pos status <todo|in_review|blocked|done>`, `pos attach <path>`.
  It reads `.pos/run.json` by default; `--token`/`--socket` are refused when `.pos/nested` exists
  (a nested agent cannot escalate to its parent's token).
* **Endpoints (on the socket only):** `POST /comment {body}` → an issue comment (≤ 10,000 chars,
  attachments later), `POST /status {status}` (only the six issue statuses; cannot reopen what the
  author closed), `POST /attach {name, mime, base64}` (≤ 20 MB, stored as a comment attachment).
  Every call writes an `issue_event` naming the run.
* **Limits:** 60 calls per run (an event at the cap and 429 after), so a loop cannot flood.
* **The brief** gains one line for workspace runs: `./pos comment|status|attach` exists; use it to
  report progress and attach the files you made (in addition to `outputs/`).
* **Who may act:** only the run's own token; the CLI never reads the author's session, the daemon
  API token, or another run's socket.

## 3. Data and migration

* `autopilots` and `run_tokens` (id, job_id, issue_id, token_sha256, created_at) go in `SCHEMA`.
* Seeding autopilots is an `INSERT OR IGNORE` per department in `migrate()`, then the existing
  `every.*` values copied once.
* No other table changes; the versioned migration mechanism is §8 (its own spec, first of the
  follow-ups).

## 4. Worker and scheduler

* `sched::next_due` returns an autopilot instead of a kind (or keep the function and add
  `autopilots::due`), so the worker's pick is unchanged.
* Agent autopilot runs are ordinary `agent_run` jobs (source auto); the worker needs no new branch.
* `finish` updates the autopilot's `fail_streak`/`next_at`/`last_run_id` for source auto jobs.
* `db::recover` revokes run tokens before it classifies interrupted runs.

## 5. Screens

* **Settings → Schedules** keeps its cards, backed by autopilots (every N days, on/off, Run now),
  gains an optional **Agent** select per card, and shows a paused autopilot with **Turn it back on**.
* **Needs you** gains the paused-autopilot item (kind `autopilot`, group "problems").
* No other screen changes in this slice.

## 6. Tests

* `cargo test`: autopilot due/next_at maths (brief hour, N days), the 5-failure pause and resume,
  the settings mirror, an agent autopilot creating and running an issue, the budget still capping
  auto runs; token hash/scope/revocation, the 60-call cap, status restrictions, nested refusal.
* `npm run e2e`: a paused autopilot appears in Needs you and resumes; an agent run uses
  `./pos comment` (fake claude) and the comment shows on its issue; the run ends and a second
  `pos` call fails.
* The real run in a sandbox: one workspace run that comments through the socket (build-time canary),
  proving the socket is reachable inside bwrap and the Claude sandbox.

## 7. Out of scope here

Everything in §8, plus parallel workers, autopilot webhooks, and any change to how approvals or
posts work.

## 8. Follow-up specs (in order)

1. Versioned migration (`schema_version`, online backup, check before `migrate()`).
2. Projects (local clones, no remote, hooks off) and opportunities become issues.
3. The `web` profile, @mentions, run caps and wakeups.
4. The paged issue board, Views, labels, Skills create/import, Runtimes.
5. Rebindable shortcuts (Settings › Shortcuts).
