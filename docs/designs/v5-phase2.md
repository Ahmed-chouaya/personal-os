# v5 phase 2: automation (draft 2, review-resolved)

* **Status:** Draft 2 after an integration review. A security review is still folding in (its
  findings will be marked as they land). Not approved for build.
* **First build:** **2.1 autopilots** and **2.2 the `pos` agent CLI**. The rest is §8, each its own
  spec.
* **Precondition:** phase 1 + v4.8 built; 70 cargo + 22 e2e green.

## 1. Autopilots

```sql
CREATE TABLE IF NOT EXISTS autopilots(
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  kind TEXT NOT NULL UNIQUE,       -- one row per department
  agent_id INTEGER,                -- NULL = the legacy Rust-built job
  every_days INTEGER NOT NULL DEFAULT 7,
  hour INTEGER NOT NULL DEFAULT 8,
  enabled INTEGER NOT NULL DEFAULT 1,
  next_at INTEGER NOT NULL,
  fail_streak INTEGER NOT NULL DEFAULT 0,
  last_run_id INTEGER,
  paused_reason TEXT,
  created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL);
-- jobs: ADD COLUMN autopilot_id INTEGER   (attribution; ALTER in migrate)
```

* **Seeded once.** `migrate()` inserts the 8 rows only when the `settings` marker
  `autopilots_seeded` is absent, then copies `every.<kind>` → `every_days`, `brief_hour` → the
  brief row's `hour`, and writes the marker in the same batch. `db::open` runs ~3 times per boot;
  the marker makes that harmless. A unit test opens the same DB three times and asserts 8 rows.
* **Seeding `next_at`** never fires a pile at upgrade: the brief row gets the next local occurrence
  of its hour; every other row gets `now + every_days * 86400` (its next slot), staggered by one
  day per index so two rows never share a first run. A test seeds a DB with non-default values and
  asserts exactly one row is due.
* **Who writes what.** The **Schedules card writes the autopilot row**; the settings handler
  mirrors `autopilot → every.<kind>` (and `hour` → `brief_hour`) for the legacy readers
  (`sched::build_prompt` still reads `every.drafts`), never the reverse. `brief_hour` in General
  becomes a mirror of the brief row's hour.
* **Due selection keeps today's preconditions.** `sched::next_due` is split into
  `sched::candidate(kind)` (the per-kind eligibility that exists today: research's longest-waiting
  unpaused topic and its cadence, drafts' commits since the last run, eng_review's active repo,
  github_profile's connection, the brief slot) and a cadence input. The scheduler asks
  `autopilots::due()` (enabled rows with `next_at <= now`, one per pass), and for a legacy row
  runs the same candidate check with the row's `every_days`; if the candidate is not eligible the
  row's `next_at` still advances by one cadence step (no 60 s retry loop). Legacy runs stay
  `source='auto'` jobs exactly as today, plus `autopilot_id`.
* **Agent rows** (`agent_id` set): one **rolling issue per autopilot** — reuse its issue while it
  is open (`status NOT IN ('done','cancelled')`), otherwise open a new one titled
  `<Kind>: ongoing` with a short human description. The department's Rust-built prompt goes on the
  **job** (`jobs.prompt`), never in the issue description, so the 20,000-character issue cap and
  the edit path are untouched; the worker appends it to the agent's brief as "## This run's focus".
  Enqueue is `issues::enqueue_run` (so every 409 applies) with `source='auto'`, `autopilot_id`,
  and the budget/cap gates unchanged.
* **Pause on a streak.** A success clears `fail_streak`; a failure increments it; at **5**:
  `enabled=0, paused_reason="5 failed runs in a row"`, an event, and a Needs-you item. The
  accounting runs from **one helper** called on every terminal path: `finish` (success, failure,
  usage-limit early return), cancel (queued and active), closed-at-pickup, and
  `db::recover`. A manual **Retry of an auto job becomes `source='user'`** and never touches the
  autopilot.
* **Resume:** `enabled=1, fail_streak=0, next_at=now` (runs soon); the button says "Turn it back
  on and run it soon".
* **API:** `GET /autopilots`, `PUT /autopilots/{id}` (every_days 0..365 with **0 meaning
  `enabled=0`**, hour 0..23, enabled, agent), `POST /autopilots/{id}/resume`. An agent must exist;
  a workspace agent still needs the sandbox canary OK. Deleting an agent **clears
  `autopilot.agent_id` and pauses the row** ("its agent was deleted") instead of leaving it to fail
  every pass.
* **Gates:** `budget_reason` and `inbox_count` gain `kind!='agent_run'` — agent runs are reviewed on
  Work, not scored; today they would wedge the background gate forever.

## 2. The `pos` agent CLI

* **Channel:** a unix socket **inside the run's workspace** (`<ws>/.pos/pos.sock`, 0660), served by
  a small router of its own (not the TCP `guard`: no Host/X-POS there, bearer token only). The
  server task and socket live under a **Drop guard** (abort + unlink), created after
  `studio::prepare` recreates the workspace and stopped on every terminal path.
  `sun_path` is 108 bytes: `prepare` refuses with a clear message when the workspace path is too
  long (`POS_CACHE_DIR` is short in practice).
* **Token:** 32 bytes from `/dev/urandom`, hex; stored as `sha256(token)` in
  `run_tokens(id, job_id, issue_id, token_sha256, calls, created_at)` (`calls` for the cap). **New
  dependency: `sha2`** (pure Rust, no TLS) — decided here. Comparison is constant-time over the
  digest.
* **Rules:** the router checks the bearer token, that the job is running, that the token's issue is
  the target, and that the run was not cancelled. Revoked in `finish`, on cancel and in
  `db::recover` (before classifying). **60 calls per run** (`calls` increments atomically; a 429
  after).
* **The CLI** is a shell script `./pos` written by `studio::prepare` after `remove(&ws)`, chmod
  0755, using `curl --unix-socket` (present in both sandboxes). Commands:
  `pos comment "<text>"`, `pos attach <path>`, `pos status <todo|in_review|blocked|done>`.
  `in_progress` and `cancelled` are refused (the agent cannot cancel the author's work). It reads
  `.pos/run.json`; there is no flag to point it elsewhere (the token is already scoped to one issue,
  so a nested agent gains nothing).
* **Endpoints (socket only):** `POST /comment {body}` (1..10,000), `POST /attach {name, mime,
  base64}` (≤ 20 MB, one file per call; stored as a comment attachment), `POST /status {status}`.
  Every call writes an `issue_event` naming the run. The router has its own `DefaultBodyLimit`
  (~28 MB for the base64 envelope).
* **Brief:** for `profile == 'workspace'` runs, `issues::brief` adds one line: "`./pos comment`,
  `./pos attach`, `./pos status` exist for progress and files (also put final files in `outputs/`)."
* **No TCP**, so the v4.6 rule "the dashboard API is unreachable from the sandbox" stands.

## 3. Data and migration

`autopilots` and `run_tokens` in `SCHEMA`; `jobs.autopilot_id` via `ALTER`; the seed guarded by
`autopilots_seeded`. No other table changes. The versioned migration mechanism is §8.1 (first
follow-up spec) — this slice uses only the additive pattern that exists today.

## 4. Worker and scheduler

* The scheduler's one-job-per-pass, gates and budget stay; only the source of "what is due" changes.
* Agent autopilot runs are ordinary `agent_run` jobs; the worker needs one addition: append
  `jobs.prompt` to the brief when `autopilot_id` is set.
* `autopilots::finished(c, job, ok)` is the single accounting helper (§1), called from every
  terminal path.

## 5. Screens

* **Settings → Schedules**: cards backed by autopilot rows (every N days, on/off, Run now), an
  optional **Agent** select, and the paused state with **Turn it back on**.
* **Needs you**: a paused autopilot is a `Need` of kind `autopilot` (group "problems"): the list
  item, the detail pane and the resume action are explicit branches; `rankNeeds` gains the
  autopilots array (App fetches `/autopilots?paused=1`).
* Manual: the Schedules and `every.*` sections are rewritten; the Studio/agent sections gain `pos`.

## 6. Tests

* `cargo test`: seeding idempotent across three opens; `next_at` seeding (one due row); due
  selection keeps research/drafts/eng_review/github preconditions; `every_days=0` disables; the
  5-failure pause/resume with every terminal path; retry-of-auto becomes user; delete-agent pauses
  its autopilots; the gates exclude agent_run; token hash/scope/revocation/cap/status rules;
  prepare writes `./pos` 0755 and refuses an over-long workspace path; socket server drops and
  unlinks; the existing `sched` tests that assume `next_due` are rewritten (named in the diff).
* `npm run e2e`: a paused autopilot (seeded through a `POS_E2E`-only fixture or the API) shows in
  Needs you and resumes; an agent run calls `./pos comment` (fake claude) and the comment appears
  on its issue; after the run a second `pos` call fails; the Schedules card edits an autopilot row.
  `e2e/daemon.sh` seeds autopilots instead of PUTting `every.*` (scheduler stays off in e2e).
* Build-time canary: one real workspace run comments through the socket inside bwrap and inside the
  Claude sandbox (the socket is the one new boundary).

## 7. Out of scope here

§8, parallel workers, autopilot webhooks, any change to approvals or posts.

## 8. Follow-up specs (in order)

1. Versioned migration (`schema_version`, online backup, check before `migrate()`).
2. Projects (local clones, no remote, hooks off); opportunities become issues.
3. The `web` profile, @mentions, run caps and wakeups.
4. The paged issue board, Views, labels, Skills create/import, Runtimes.
5. Rebindable shortcuts (Settings › Shortcuts).
