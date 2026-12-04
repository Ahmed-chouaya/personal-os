# v5 phase 2: automation (draft 2, review-resolved)

* **Status:** Draft 3: integration and security reviews resolved (§9). Not approved for build yet.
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
  (`sched::build_prompt` still reads `every.drafts`), never the reverse. The mirror updates
  **`every_days` only**: `enabled`, `fail_streak` and `paused_reason` change only by a pause, the
  card, or an explicit resume, so saving Settings cannot silently re-enable a paused autopilot.
  `brief_hour` in General becomes a mirror of the brief row's hour.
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
  `<Kind>: ongoing` with a short human description. **Agent autopilots use a public-only prompt**
  (`goals` "Public profile" plus the department's task; never memory, email, calendar or the
  private goals sections — the same rule research and ideas follow). The prompt goes on the
  **job** (`jobs.prompt`), never in the issue description, so the issue cap and edit path are
  untouched; the worker appends it to the brief as "## This run's focus". A run's private context
  comes only from `issues::brief` when the agent's own `private_context` is on, which the save
  rules already limit to `none` agents. Enqueue is `issues::enqueue_run` (so every 409 applies)
  with `source='auto'`, `autopilot_id`; the **gate is checked before the issue is created** and the
  job counts toward the budget at creation, so an issue loop cannot bypass it.
* **Pause on a streak.** A success clears `fail_streak`; a failure increments it; at **5**:
  `enabled=0, paused_reason="5 failed runs in a row"`, an event, and a Needs-you item. The
  accounting runs from **one helper** called on every terminal path: `finish` (success, failure,
  usage-limit early return), cancel (queued and active), closed-at-pickup, and
  `db::recover`. A manual **Retry of an auto job becomes `source='user'`** and never touches the
  autopilot.
* **Resume:** `enabled=1, fail_streak=0, next_at=now` (runs soon); the button says "Turn it back
  on and run it soon". `every_days = 0` means disabled and is refused with `enabled = 1`; the due
  query also treats 0 as never due.
* **API:** `GET /autopilots`, `PUT /autopilots/{id}` (every_days 0..365 with **0 meaning
  `enabled=0`**, hour 0..23, enabled, agent), `POST /autopilots/{id}/resume`. An agent must exist;
  a workspace agent still needs the sandbox canary OK. Deleting an agent **clears
  `autopilot.agent_id` and pauses the row** ("its agent was deleted") instead of leaving it to fail
  every pass.
* **Gates:** `budget_reason` and `inbox_count` gain `kind!='agent_run'` — agent runs are reviewed on
  Work, not scored; today they would wedge the background gate forever.

## 2. The `pos` agent CLI

* **Channel:** a unix socket **inside the run's workspace** (`<ws>/.pos/pos.sock`), served by a
  small router of its own (not the TCP `guard`: no Host/X-POS there, bearer token only).
  `.pos` is **0700**, the socket and `.pos/run.json` **0600**; the accept loop checks
  `SO_PEERCRED` and refuses any uid but the daemon's. The server task and socket live under a
  **Drop guard** (revoke tokens, abort, unlink) on every terminal path; a bind error fails the run
  closed with a clear message. `sun_path` is 108 bytes: `prepare` refuses when the workspace path
  is too long (`POS_CACHE_DIR` is short in practice).
* **Token:** 32 bytes from `/dev/urandom` (OsRng semantics), hex; stored as `sha256(token)` in
  `run_tokens(id, job_id, issue_id, token_sha256, calls, bytes, created_at)`. **New dependency:
  `sha2`** (pure Rust, no TLS) — decided here. Comparison is constant-time over the digest. Five
  failed auths on a connection close it.
* **Rules:** the router checks the bearer token, that the job is running, that the token's issue is
  the target, and that the run was not cancelled (an explicit cancel flag, not only `state`).
  **Revocation is total:** `revoke_tokens(job)` runs first thing in `finish` (before the
  usage-limit/early returns), from `cancel` (queued and connected), and in `db::recover`; it deletes
  the rows. **60 calls / 40 MB / 20k comment characters per run.**
* **The CLI** is a shell script `./pos` written by `studio::prepare` after `remove(&ws)`, chmod
  0755, using `curl --unix-socket` (present in both sandboxes). Commands:
  `pos comment "<text>"`, `pos attach <path>`, `pos status <todo|in_review|blocked|done>`.
  **Shell rules:** no `eval` or `sh -c` with user text; the token goes through
  `curl --config -` on stdin (never argv, which `/proc/*/cmdline` exposes); JSON bodies are built
  with python3 `json.dumps` into a temp file and sent with `--data-binary @file`; paths come after
  `--`; the token and `run.json` are never echoed. `in_progress` and `cancelled` are refused (the
  agent cannot cancel the author's work). It reads `.pos/run.json`; there is no flag to point it
  elsewhere.
  **Scope of authority, stated plainly:** everything inside the sandbox shares the run's token
  (a nested agent can read `run.json`); the token's boundary is the issue and the run, not the
  process tree. No marker file pretends otherwise — the enforcement is in Rust.
* **Endpoints (socket only):** `POST /comment {body}` (1..10,000), `POST /attach {base64}`,
  `POST /status {status}`. Every call writes an `issue_event` naming the run.
  * **Agent writes are labelled.** `comments` gains `source` ('author' | 'agent') and
    `author_run_id`; socket writes go through a new `issues::add_run_comment`, never the author's
    path. The Work timeline renders an agent comment as the run's (agent name, model, time), and
    status changes made by a run say so. "Agents never act as the author" stays true in the data
    and on screen.
  * **Attach never trusts the client.** The daemon takes only the base64, sniffs it with
    `uploads::detect` (image ≤ 5 MB, PDF ≤ 10 MB, text ≤ 200 KB; video is refused here — final
    files go to `outputs/`), ignores any supplied name/mime, and serves every comment attachment
    with `nosniff` plus the deliverable disposition rules.
  * **Caps:** 60 calls **and 40 MB of attachment bytes and 20,000 comment characters per run**,
    counted on entry (a failed request still counts), 429/413 above; `run_tokens` gains
    `bytes` and stays pruned. The router has its own `DefaultBodyLimit` (12 MB) and a one-body
    semaphore.
  * The router is a dedicated `socket_router()`: exactly the three POST routes, an auth extractor
    on each, no fallback, no `ServeDir`; unknown paths 404, GET 405, no token 401.
* **Brief:** for `profile == 'workspace'` runs, `issues::brief` adds one line: "`./pos comment`,
  `./pos attach`, `./pos status` exist for progress and files (also put final files in `outputs/`)."
  Comments in earlier runs are wrapped in `<data author="you|agent">` so a hostile comment is data,
  and a run's own replies are marked too.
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

## 9. Review resolutions

* **Integration:** `kind UNIQUE` + an `autopilots_seeded` marker (3 opens test); staggered
  `next_at` so an upgrade does not fire everything; `jobs.autopilot_id` for attribution; the
  budget/inbox gates exclude `agent_run`; legacy preconditions (topic/commits/repo/github/brief
  slot) survive via a split `sched::candidate`; one rolling issue per agent autopilot; a single
  accounting helper on every terminal path; `sha2` + urandom; `./pos` written by `prepare`; a
  socket router separate from `guard`; e2e seeds autopilots instead of `every.*`.
* **Security:** public-only prompts for agent autopilots (no memory/email/calendar in an issue or
  job prompt); comments gain `source`/`author_run_id` and are rendered as the run's; attach
  sniffs bytes and uses `uploads::detect` caps (video refused); `.pos` 0700, socket and
  `run.json` 0600, `SO_PEERCRED` uid check; token via `curl --config -`, never argv; the nested
  marker is dropped and the shared authority stated; per-run byte and comment caps; mirror cannot
  re-enable; `every_days=0` means disabled; the cancel flag and total revocation; auth-failure
  rate limit; socket bind failure fails the run closed; comments wrapped as `<data>`.

## 8. Follow-up specs (in order)

1. Versioned migration (`schema_version`, online backup, check before `migrate()`).
2. Projects (local clones, no remote, hooks off); opportunities become issues.
3. The `web` profile, @mentions, run caps and wakeups.
4. The paged issue board, Views, labels, Skills create/import, Runtimes.
5. Rebindable shortcuts (Settings › Shortcuts).
