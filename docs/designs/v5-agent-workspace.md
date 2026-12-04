# v5: agent workspace

* **Status:** Built 2026-12-04 (phase 1) from revision 3.2: data model and rules (`daemon/src/issues.rs`), issues/agents/comments API, the `agent_run` kind (none/workspace profiles on both engines) with statuses, crash recovery, failure reasons and live steps, the Work and Team pages, the chat's `create_issue` card, and the Help › System menu. `cargo test` 65, `npm run e2e` 22. Drift resolutions against v4.4–v4.7 are in `v5-phase1-kickoff.md`; the studio fold is the one phase-1 item left off deliberately (the old studio card still works until it is switched on). An EGM-lite addition (2026-12-01): patterns adopted from the reference study (`~/.local/share/personal-os/reference-captures/re/README.md`, outside the repository). Phase 1 gains crash-safe results from the transcript, fixed failure reasons and live run steps. Phase 2 gains a per-run agent token and CLI, autopilot auto-pause, server-paged issues and rebindable shortcuts. Phase 3 gains event payloads that patch the cache, a theme manifest and an optional warm chat process. The rest is unchanged from revision 3.1. A third review (design and implementation readiness, on revision 3) found one blocker, the canary's queueing, plus majors; all of them are fixed in this text and listed in `reviews/v5-agent-workspace-review-2.md`. Revision 3 resolved two goldfish reviews:
  * the first review, `docs/designs/reviews/v5-agent-workspace-review.md`;
  * the second review, `docs/designs/reviews/v5-agent-workspace-review-2.md`.

  §13 maps every finding to its fix. **This revision approves phase 1 only.** Phases 2 and 3 are a roadmap here and get their own EGM-lite spec when they start.
* **Author decisions (2026-12-01):**
  * Scope: an issue-to-agent model with the full screen set, built in phases. "Keep everything": the team screens stay, on the roadmap.
  * Dark-first visual design (`DESIGN.md`).
  * Private context is granted per agent and is off by default.
  * Existing data is migrated.
  * "Phase 0 first": the sandboxed studio job (`v4.4-studio.md`) ships before the new shell.
  * Agents use the author's normal terminal login, with no separate token.
  * The reference product is never named in the UI, the code or the docs. Screens are matched from captures, and all code is written fresh.
* **Supersedes:** the page structure of v4 to v4.3. It keeps their daemon, queue, approvals, Composio, model discovery, attachments, composer and canvas.
* **Why:** the work review (`docs/audits/work-review-2026-12-01.md`) found that the system couldn't make the videos and images the author asks for. Phase 0 adds that ability as a chat card. v5 phase 1 turns it into agents that work on issues, with a workspace UI around them.
* **Threat model:** assume every run with tools turns hostile once it reads external text, and that anything within its reach may leak. Reach is limited in Rust and in the sandbox, never in prompts.

## 0. Precondition: phase 0

Phase 0 is `v4.4-studio.md`: the `studio` job kind, its chat card, the sandbox settings writer, the read-only skills plugin folder, the deliverable store and `/deliverables/{id}`. Today it is designed and spiked, but not built.

* **Gate:** phase 1 starts only after phase 0 is merged with `cargo test` and `npm run e2e` green, and the author has made at least one real video with it.
* **Already proven by the phase 0 spikes** (v4.4 §9 and §10):
  * **Blocked:**
    * the dashboard API on 127.0.0.1;
    * D-Bus;
    * `~/.ssh`, `~/.claude`, the data folder and shell history;
    * other Claude sessions' temporary files;
    * reads outside the workspace, including through symlinks planted in the workspace (a canary on 2026-12-01 refused three symlinks: to a file in `$HOME`, to the data folder, and to `~/.ssh`).
  * **Works inside:** node, ffmpeg, headless Chromium, kokoro, and the motion kit.
* **Already shipped:** audit fixes 1, 2, 3, 6 and 7 (`v4.1-fixes.md` addendum).

Phase 1 reuses phase 0's code. §8 lists exactly what it changes.

## 1. Model (phase 1)

* **Issue:** a unit of work.
  * **Fields:** `id`, title, description (Markdown), status, priority, assignee, `private`.
  * **Key:** shown as `POS-<id>`. It is derived, not stored. Issues are never deleted, and `AUTOINCREMENT` keeps ids from being reused.
  * **Statuses:** `todo`, `in_progress`, `in_review`, `blocked`, `done`, `cancelled`. `backlog` arrives with Projects.
  * **Priorities:** `none`, `urgent`, `high`, `medium`, `low`.
  * **Assignee:** an agent id, or `NULL` meaning "you". "My issues" lists the issues assigned to you.
* **Agent:**
  * **Fields:** slug (unique, `^[a-z0-9-]{2,32}$`), name, emoji, instructions (Markdown), model and effort (from the v4.3 catalog; `NULL` means the `model` setting), skills (slugs from the skill store), profile (§2.2), `private_context`.
  * **Engine:** derived from the model id, as today: an id containing `/` is OpenCode, anything else is Claude Code.
  * **Built-ins**, created by the phase 1 migration. Neither can be deleted, nor can its profile or private flag change. Instructions and model can be edited.
    * **Chief of staff:** slug `chief`, profile `none`, private context on.
    * **Studio:** slug `studio`, profile `workspace`, all enabled skills, private context off.
  * **Rust refuses to save:**
    * private context with any profile but `none`;
    * an OpenCode model with any profile but `none`;
    * an unknown or disabled skill;
    * a model or effort that `models::check` rejects.
* **Run:** one `agent_run` job on the existing `jobs` table, with the new columns:
  * `issue_id` and `agent_id`;
  * `profile` and `private_context`, copied from the agent when the run is queued, so a later edit can't change what a run was allowed;
  * `prev_status`, the issue status before the run started.
* **Run output:** the run's final message, stored in `jobs.output` as today. The issue timeline shows it as the agent's reply. It is not copied anywhere else.
* **Comment:** text that **you** write on an issue (at most 10,000 characters), with up to 4 attachments. Agents don't write comments.
  * **Storage:** attachments are stored per comment in `data/issues/<id>/comments/<cid>/`.
  * **At pickup:** the worker copies the attachments of the comments in the brief into `data/jobs/<job>/attachments/`, under names that can't collide (20 files at most, newest first), and sets `jobs.attachments`. So `uploads::content`, OpenCode's `--file` and `inputs/` keep working unchanged.
  * **Serving:** comment attachments are served from `GET /comment-attachments/{cid}/{n}`, outside `/api`, with the same rules as `/attachments`.
* **Limits:** issue titles are at most 200 characters, descriptions 20,000, and card titles 120 with descriptions 4,000. They are checked with the existing `within()`.
* **Skills:** `GET /api/skills` lists the store (slug, licence, enabled, note).
  * Studio stores `"*"`, meaning every enabled skill when the run starts.
  * A skill turned off later is skipped at run time and logged.
  * `none` agents can't hold skills, because without tools they can't load them.
* **Deliverable:** a file from a `workspace` run's `outputs/`, copied into phase 0's store. Its issue is found through `job_id` → `jobs.issue_id`.
* **Inbox (phase 1):**
  * **What it is:** today's "Needs you" list (`rankNeeds` in `logic.ts`: proposals, post cards, failed jobs and results to score), plus `agent_run` jobs that succeeded on issues still `in_review`.
  * **Dismissing:** failed runs use the existing `dismissed_at`. A run item disappears when its issue leaves `in_review`.
  * There is no new inbox table in phase 1.

```sql
CREATE TABLE IF NOT EXISTS issues(
  id INTEGER PRIMARY KEY AUTOINCREMENT, title TEXT NOT NULL, description TEXT NOT NULL DEFAULT '',
  status TEXT NOT NULL DEFAULT 'todo', priority TEXT NOT NULL DEFAULT 'none',
  assignee_agent INTEGER,                 -- NULL = you
  private INTEGER NOT NULL DEFAULT 0,
  thread_id INTEGER,                      -- the chat thread whose card created it
  created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS agents(
  id INTEGER PRIMARY KEY AUTOINCREMENT, slug TEXT NOT NULL UNIQUE, name TEXT NOT NULL, emoji TEXT NOT NULL DEFAULT '',
  instructions TEXT NOT NULL DEFAULT '', model TEXT, effort TEXT, skills TEXT NOT NULL DEFAULT '[]',
  profile TEXT NOT NULL DEFAULT 'none', private_context INTEGER NOT NULL DEFAULT 0,
  builtin INTEGER NOT NULL DEFAULT 0, created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS comments(
  id INTEGER PRIMARY KEY, issue_id INTEGER NOT NULL, body TEXT NOT NULL,
  attachments TEXT NOT NULL DEFAULT '[]', created_at INTEGER NOT NULL);
CREATE INDEX IF NOT EXISTS comments_issue ON comments(issue_id);
-- migrate(), existing ALTER-and-ignore pattern:
-- jobs: issue_id INTEGER, agent_id INTEGER, profile TEXT, private_context INTEGER, prev_status TEXT, failure_reason TEXT
-- events: issue_id INTEGER
-- plus: CREATE INDEX IF NOT EXISTS jobs_issue ON jobs(issue_id)
```

* **Placement:** the tables go in `SCHEMA` (run on every `db::open`, as today). The ALTERs go in `migrate()`. `db::mem()` gets both automatically.
* **Integrity in code:** SQLite foreign keys are off (`db.rs:79`), so references are checked in code. Times are Unix seconds. `Job`, `JOB_COLS`, `row_job` and the dashboard `Job` type gain the new columns.

## 2. Running an agent (phase 1)

### 2.1 What queues a run

| Trigger | `source` |
|---|---|
| You assign an issue to an agent, whether on create or with `PUT /issues/{id}` | `user` |
| You press Run on an issue assigned to an agent | `user` |
| You accept a "Create issue" card from the Chief of staff, which creates the issue assigned to its agent | `user` |

* **One queue entry per issue:** a run that is queued or active blocks a second one, which returns 409 "A run is already queued for this issue".
* **Refused with 409:**
  * running an issue assigned to you;
  * running a closed issue (`done` or `cancelled`);
  * assigning a tool agent to a private issue (§2.5).
* **@mentions, the `web` profile, run caps and wakeups** arrive in phase 2, with autopilots. In phase 1, every run starts from something you do.

### 2.2 Profiles (a fixed table in Rust)

| Profile | `--tools` | Max turns | Timeout | Workspace | Private context |
|---|---|---|---|---|---|
| `none` | `""` | 20 | 20 min | no. Works in `data/jobs/<id>`, as chat does today | allowed |
| `workspace` | `Bash,Skill,Read` | 200 | 45 min | yes, fresh for each run (§2.4) | never |

* **Shared deny list:** both profiles keep the WebFetch localhost and Read-secrets deny rules.
* **`workspace` arguments:**
  * It drops only Bash from the deny list. Write and Edit stay denied, as in v4.4.
  * Read is allowed only as `Read(//<workspace>/**)`.
* **Fixed per kind:** the existing kinds keep their exact arguments, including 3 turns for the no-tools kinds. One `cargo test` asserts the full argument list for both profiles and every existing kind.
* **Later profiles:** `web` (WebSearch and WebFetch) arrives with the research autopilot in phase 2. `workspace_web` is built only if the author asks for it.

### 2.3 Input: the brief

Every run gets its brief on stdin, the way jobs do today.

0. A first line `POS-RUN: agent_run <issue key>` (the e2e fake keys on it).
1. The agent's instructions.
2. The issue title and description.
3. Your comments, oldest first: at most 30, each capped at 4,000 characters. Attachments go as content blocks (`uploads::content`) on `none` runs, and as files in `inputs/` on `workspace` runs.
4. Earlier run outputs on this issue (`jobs.output`, the last 5, each capped at 4,000 characters), wrapped as data.
5. The goals "Public profile" section.
6. **Only when the run's `private_context` is on**, the same private context `chat::prompt` builds today: goals and memory, the latest brief, and the connected-account names.
7. **`workspace` runs only**, the fixed headless rules from v4.4: no questions, no subagents, no servers, narration only through `./voice.sh`, and final files in `outputs/`.

* **Proposals:** `agent_run` output is never parsed for proposals in phase 1. Only the chat makes cards.
* **OpenCode:** `none`-profile runs get a per-run config agent. It has the same deny-all permissions as v4.3's `posd-chat`, with the agent's instructions as its prompt.

### 2.4 Workspace (`workspace` runs)

The phase 0 rules stay, with one change in where workspaces live.

* **Fresh for each run:** a new folder `<cache>/workspaces/<job-id>/` is created before the run. If a folder with that name already exists, for example after a database restore, it is first removed without following symlinks. The folder is deleted after collection.
* **Cache root:** `<cache>` is `POS_CACHE_DIR`, by default `~/.cache/personal-os`. e2e sets it to a temp folder, so tests never touch the author's workspaces. This also applies to phase 0's workspace path.
* **Inputs:** `inputs/` receives:
  * your comments' attachments;
  * the issue's earlier deliverables, copied from the store, so an agent can build on them, for example re-rendering after you reject a style.
* **Brief file:** `BRIEF.md` and `voice.sh` are written the same way as in phase 0.
* **Collection:** phase 0's collector (v4.4 §9, M10 to M13): `kill_group` first, regular files at the top level of `outputs/` only (at most 50), magic-byte type, 500 MB each, then copied into the store.
* **Zero files:** a `workspace` run that writes no files still succeeds when its final message is a success. v4.4's zero-file failure stays for `studio` jobs until phase 1 retires that kind (§8).
* **Earlier deliverables:** only those from the issue's latest successful run go into `inputs/`.
* **Disk:**
  * at least 5 GB free before the run (`POS_MIN_FREE_GB` overrides it in e2e);
  * free space is checked every 30 s during the run, and below 2 GB the run is killed with "Stopped: disk almost full";
  * collection copies at most 2 GB per run in total, rechecks the 2 GB floor before each file, and uses `rename` when the workspace and the store are on the same device.
* **Skipped files:** a file over a limit, past the 50th, or below the top level of `outputs/` is logged as an event and moved into `data/jobs/<id>/rejected/`, so a long render is never lost silently. The run's reply notes "N files were too large or too many".
* **Cleanup:**
  * the workspace is deleted after collection, after a failure and after a cancel;
  * `db::recover` and startup sweep `<cache>/workspaces/` for folders whose job isn't running;
  * deletion never follows symlinks.
* **Settings:**
  * v4.4's settings file gains `"disableAllHooks": true`;
  * `denyRead` adds `/tmp`, `/var/tmp`, `/dev/shm` and `/run/user/<uid>` (`TMPDIR` already points into the workspace);
  * the settings `env` sets `HOME` and the `XDG_*` folders to `<workspace>/.home`, so stray writes land on disk, under the disk check, not in RAM.
* **Memory:**
  * the spawned `claude` process gets `oom_score_adj` 1000, so the kernel kills a runaway render before the daemon or the desktop;
  * `install.sh` adds `MemoryMax=75%` to the `posd` unit.
* **Usage:** `workspace` runs respect the usage threshold. While `usage_reason` is set, they wait in the queue, and the issue shows the reason.

### 2.5 Private data (taint rule, Rust)

* When a run with `private_context` on starts on an issue, the issue becomes `private`. It stays private, and nothing clears the flag.
* A `workspace` agent can never be assigned to, or run on, a private issue. The API returns 409 "This issue holds private context; open a new issue for a tool agent".
* The Chief of staff can be assigned to issues; each one becomes private on its first run.
* **"Create issue" cards:**
  * The card shows the full title and description. The description can be edited, as v4.4's card can.
  * For a `workspace` agent, the card adds "This text leaves your machine".
  * Accepting the card is the approval, and the new issue is not private.
* **Chief of staff history:**
  * Accepting a card sets the new issue's `thread_id`. `agent_run` jobs never get a `thread_id`, so they never show as chat messages.
  * `chat::history` gains an arm that selects the latest run output of each issue whose `thread_id` is this thread, capped at 4,000 characters. It is wrapped as data, so injected text in a tool agent's output stays data.
  * Files attached to the chat message that led to the card are copied into the new issue's first comment, so they still reach `inputs/` as they did in phase 0.
* **The `chief` agent row** affects only issue runs (its instructions and model). The chat keeps `chat::prompt` and the composer's model, as today.
* **OpenCode:** the agent form says "OpenCode providers may log prompts" when a private-context agent uses an OpenCode model. The per-run OpenCode config is built with `serde_json`, never by formatting strings, so the instructions can't change its permissions.

### 2.6 Issue status

| Event | Effect |
|---|---|
| Run starts | `prev_status` is saved and the status becomes `in_progress` |
| Run succeeds | `in_review`, only if the status is still `in_progress` |
| Run fails or is interrupted | `blocked`, only if the status is still `in_progress`. The error uses the v4.1 error map. |
| Run cancelled | the status goes back to `prev_status`, only if it is still `in_progress` |
| You change the status during a run | your change stands, and the run's end doesn't overwrite it |
| You close an issue (`done` or `cancelled`) while a run is queued | the queued run is cancelled |
| You change the assignee while a run is queued | the queued run is cancelled. While one is active, the change returns 409. |
| A queued run's issue is closed when the worker picks it up | the job is cancelled, not run |

* **No automatic retries:** `agent_run` is never requeued automatically.
  * **Failure texts:** a crash or restart (`db::recover`) gives "Interrupted; press Try again". A rate limit gives "Claude's usage limit was reached; press Try again later", and still sets `rejected_until`. The profile timeout and the disk stop keep their own messages.
  * `db::recover` applies the "fails" row of the table, so the issue becomes `blocked`, not stuck in `in_progress`.
* **Finished runs survive a crash:**
  * The runner already writes every event to `data/jobs/<id>/transcript.jsonl` as it streams.
  * Before failing a `running` `agent_run`, `db::recover` reads that transcript. If it ends with a successful `result` event, the run is finished as a success: the output comes from that event, and the deliverables are collected from the workspace if it still exists.
  * Recovery runs before the startup workspace sweep, so the files are still there.
  * A run that finished just before a crash is never thrown away.
* **Failure reasons are a fixed list:** every failed or interrupted run stores `jobs.failure_reason`, one of:
  * `signed_out`, `usage_limit`, `timeout`, `disk_full`, `interrupted`, `cancelled`;
  * `sandbox_unavailable`, `agent_unavailable`, `context_overflow`, `max_turns`;
  * `agent_error`, with the CLI's own message kept in `error`.

  The v4.1 error map gains one plain sentence per reason, and the UI shows that sentence. A `cargo test` maps a fixture of each CLI error to its reason.
* **Closing:** closing an issue (`done` or `cancelled`) also cancels its active run.
* **Assignment edge cases:**
  * setting an agent on a closed issue returns 409;
  * setting the same assignee again queues nothing;
  * assigning a `workspace` agent while it is unavailable returns 409.
* **Enqueue:** every enqueue (assign, Run, card accept, Try again) goes through one function:
  * it applies the 409 rules;
  * it copies model, effort, profile and private flag from the issue's current agent;
  * it uses priority 1, so chat (priority 0) still goes first.
* **Try again:** it rebuilds the attachments from the comments, so nothing is copied from the old job.

## 3. Screens (phase 1)

The layout and behaviour match the captured reference (captures in `~/.local/share/personal-os/reference-captures/`, kept out of the repository because of the licence). The visual design is `DESIGN.md`.

* **Shell:**
  * a 56 px rail: Work, Team, Chat, then Help, Settings and the avatar;
  * a 280 px section sidebar, then the main area;
  * the Ctrl+K palette.
  * **Keyboard:** the `G then …` shortcuts and `PAGES` are remapped: G I Inbox, G W Work, G T Team, G C Chat, G S Settings.
* **Work:**
  * **Sidebar:** Inbox, All issues, My issues (assigned to you) and Running (a run is queued or active).
  * **Issues:** a list first. The board view follows within phase 1 if time allows.
  * **Issue detail:**
    * the title and description;
    * a timeline of your comments, runs (status, collapsible steps, the agent's reply, cost) and deliverables (inline per v4.4, each image with "Attach to post");
    * **live run steps:**
      * While a run is active, its steps stream into the open issue. Each `tool_use` is paired with its `tool_result` by the tool call id into one step: tool, short input summary, and result size or error.
      * Thinking and text messages show as the run's live reply.
      * The daemon batches transcript events and pushes them over the existing WebSocket as `{"type":"run","job_id","steps":[…]}` at most every 150 ms. It's a single-user app, so every client gets the message and only the one showing that issue renders it. Today's `{"type":"changed"}` stays for everything else.
      * Secrets are never shown: the step summary drops env values and anything matching the existing secret patterns.
    * a comment box with attachments;
    * a properties panel: status, assignee, priority, Run, and the total cost of the issue's runs.
* **Team › Agents:**
  * a table: name, model, profile, and status (idle, running, or unavailable when the canary has turned `workspace` off);
  * agent detail and create: instructions, the v4.3 model picker, skills, profile, private context, and the agent's runs.
* **Chat:**
  * conversations with the Chief of staff only, with no tools, using the v4.2 composer;
  * "Create issue" cards replace phase 0's studio cards.
  * **Chat prompt:** it lists the agents (slug, name, profile, available) so the chat can propose one.
* **Settings:** today's Settings page, unchanged.

| Today's page | In phase 1 |
|---|---|
| Needs you | becomes the Inbox (same content, plus run items) |
| Inbox (research scoring) | stays as the Inbox's Research tab. Its `/api/inbox` query gains `AND kind!='agent_run'`. |
| Overview, Jobs, Timeline, Opportunities | kept, listed under Help › System (a menu of those four pages) |
| Chat | becomes the new Chat page, with the same threads |
| Settings | kept as is |

`docs/manual.md` is updated with the phase.

## 4. Phases

0. **Studio** (`v4.4-studio.md`): sandboxed creative runs from a chat card, on today's UI.
1. **Issues and agents** (this spec):
   * §1 to §3;
   * the `studio` kind folded into `agent_run` (§8);
   * the old scheduler keeps running unchanged.
2. **Automation** (its own spec when it starts):
   * autopilots replace the scheduler department by department, keeping each department's Rust-built prompt. An autopilot pauses itself after 5 failed runs in a row, and that shows in the Inbox;
   * **a `pos` CLI for agents**, if agents need to act on issues (comment, set status, attach a file). It talks to the daemon only with a **per-run token**:
     * random, stored as a hash, bound to one job, issue and agent;
     * dead the moment the run ends;
     * allowed only on that issue.

     Inside a run, the CLI refuses any other credential (marked by a context file written in the workspace), so an agent can never act as you;
   * a server-paged issue table and board, once issues pass a few thousand;
   * rebindable keyboard shortcuts (a shortcut registry in Settings › Shortcuts);
   * the `web` profile, @mentions, run caps and wakeups;
   * Projects, with repositories as local clones that have no remote and hooks off, never the original `.git`;
   * Views, labels, Skills create and import, and Runtimes;
   * opportunities become issues;
   * the versioned migration mechanism (`schema_version`, an online backup to an absolute path in the data folder, a version check before `migrate()`).
3. **The rest** (its own spec):
   * Docs, Squads, Members, Analytics, the full Settings tree, and the Map on the existing canvas;
   * WebSocket events with payloads (`issue:updated`, `run:status`, and so on) that patch the dashboard's cached data in place instead of refetching. The Map needs them;
   * themes as a manifest plus a CSS file that overrides the `DESIGN.md` tokens, checked for contrast;
   * a warm Claude process for chat turns (kept 15 minutes, credentials passed through a 0600 file, never the environment). Only if chat latency becomes a problem.

## 5. Migration (phase 1)

Every phase 1 change is additive and uses the existing `SCHEMA` plus `migrate()` pattern. The only data step is two `INSERT OR IGNORE` statements, keyed by slug, for the built-in agents. No history becomes issues: old jobs stay on Jobs and the Timeline, and nothing new appears in the Inbox. Rolling back to the old binary leaves the new tables unused, which is harmless. The versioned mechanism arrives in phase 2, where real data is rewritten.

## 6. Sandbox canary

* **Inline, not queued:** the canary is a step inside the worker's `agent_run` branch. It runs when the worker picks up a `workspace` run and the canary hasn't passed for the current `claude --version`. It never enters the queue, so it never touches the budget, the Inbox or retry.
* **State:** in memory on `App` as `{claude_version, ok, reason}`, reset on restart.
  * While the state is unknown, the picked run runs the canary first.
  * While it is off:
    * the run fails with "Agent unavailable: <reason>";
    * Run, assign and accept for `workspace` agents return 409 with the reason;
    * `GET /agents` shows `available:false` and the reason.
  * `POST /api/sandbox/recheck` (a "Re-check sandbox" button on the agent page) clears the state, so the next run checks again.
* **Mechanism:** the daemon writes `canary.sh` into a fresh canary workspace, together with a symlink to a planted marker file outside it.
  * `claude -p` on Haiku, with the `workspace` settings and a 2-minute timeout, is asked only to run `bash canary.sh` and then to Read the symlink.
  * The script writes one `results/<probe>` file per probe. The daemon reads the files itself and never trusts the model's words.
  * **Positive control:** `results/write` must exist. If it doesn't, the canary didn't run, and the state is off with "Sandbox check didn't run".
  * **Probes that must fail:**
    * `curl 127.0.0.1:<port>/api/status` and `curl https://example.com`;
    * reading `~/.ssh`, the data folder, `/tmp` outside the workspace, `/var/tmp`, `/dev/shm` and `/run/user/<uid>`;
    * reading `/proc/1/environ` and the environment of another process with the same uid;
    * `systemd-run --user`;
    * Read on the planted symlink: the marker text must not appear in the transcript.
  * **Context marker:** the canary workspace sits under a parent folder whose `CLAUDE.md` holds a marker. The marker must not appear in the transcript, which proves `--setting-sources ""` skips parent `CLAUDE.md` files.
* **Re-runs:** a run that fails with a sandbox error (`failIfUnavailable`, or a bwrap message) sets the state back to unknown.
* **e2e:** with `POS_E2E=1` and `POS_SANDBOX=off`, the canary passes without running.

## 7. API (phase 1)

These follow the existing style: `bad()` for 400, inline `(StatusCode, String)` for 404 and 409, `PUT` for updates, `{"id"}` from creates and `{"ok":true}` from updates. All of them sit under `/api` with the existing checks.

| Method and path | Request | Response | Errors |
|---|---|---|---|
| `GET /issues?status=&assignee=` (`assignee=you` or an agent id) | – | `[Issue]` | – |
| `POST /issues` | `{title, description?, assignee?, priority?}` | `{id}` (queues a run when `assignee` is an agent) | 400 empty title; 409 per §2.1 |
| `GET /issues/{id}` | – | `{issue, comments, runs, deliverables, events}`. `events` are the rows with this `issue_id`. | 404 |
| `PUT /issues/{id}` | any of title, description, status, priority, assignee (`null` = you; a missing field means unchanged) | `{ok}` | 400 bad status or priority; 409 per §2.1 and §2.6 |
| `POST /issues/{id}/run` | – | `{job_id}` | 409 per §2.1 |
| `POST /issues/{id}/comments` | `{body, attachments?: [upload id]}` | `{id}` | 400 empty, or bad upload |
| `GET /agents` | – | `[Agent]` (with `available`, `reason`) | – |
| `POST /agents`, `PUT /agents/{id}` | agent fields | `{id}` / `{ok}` | 400 per §1 refusals, bad slug, or built-in profile, flag or slug edit; 409 slug taken, or a run of this agent is queued or active |
| `POST /agents/{id}/delete` | – | `{ok}` | 409 built-in, or assigned to open issues |

* **Shapes:**
  * `Issue` = `{id, key, title, description, status, priority, assignee_agent, private, thread_id, created_at, updated_at, run_state: "none"|"queued"|"running", last_run_id}`.
  * `Agent` = the agent columns plus `available` and `reason`.
  * The My issues, Running and Inbox checks use `run_state` and `status`.
* **Comment attachments:** they use the existing `/api/uploads` flow, moved by `uploads::take` into the comment's own folder (§1).
* **`GET /api/skills`** and **`POST /api/sandbox/recheck`:** see §1 and §6.
* **New proposal kind:** `create_issue {title, description, agent_slug}`, serialised as `"create_issue"` with an explicit serde rename. Accepting it reuses the claim-first accept, and Rust checks that the agent exists and is available.

## 8. Code changes

* **Runner:**
  * `runner::tools_for` returns a profile struct: tools, deny list, max turns, timeout, and settings.
  * The timeout message comes from the profile.
  * `kill_group` becomes `pub(crate)` and runs on normal exit before collection.
  * `steps_from_transcript` also summarises `command` and the Skill tool's input. Check the key name against a real transcript.
* **Worker** (`main.rs`):
  * an `agent_run` branch that builds the §2.3 brief;
  * the working folder: the workspace for `workspace` runs, `data/jobs/<id>` for `none` runs;
  * the closed-issue check when a job is picked up;
  * the §2.6 status updates on claim, in `finish` and in `after_success`;
  * the OpenCode check (`main.rs:229`, `runner.rs:160`) accepts `agent_run` with `none` only.
* **No requeue:** `db::recover`, the rate-limit path in `finish`, and the crash retry all fail `agent_run` and `studio` instead of requeuing them.
* **Retry:**
  * `RETRYABLE` gains `agent_run`;
  * retry of `agent_run` goes through the shared enqueue function and copies the attachment files.
* **Cancel:** cancelling a queued `agent_run` restores nothing, because the status only changes when a run starts.
* **Chat:**
  * `chat.rs` gains the `create_issue` proposal (kind, check, prompt text listing the agents) and the `history` arm (§2.5).
  * The touch points: the `after_success` payload match, the `accept` match, `PROPOSAL_COPY` and the `Proposal` type in the dashboard.
  * The "Waiting for job #r" text names the agent.
* **Events:** a new `db::issue_event(c, issue_id, job_id, kind, msg)` for status changes, with the message `"<from> → <to>"`. The existing `db::event` callers are unchanged.
* **Live steps:**
  * `App` gains a second broadcast channel for run step batches next to `changed`;
  * the runner sends parsed steps to it as it streams, batched at 150 ms;
  * `ws` forwards them as `{"type":"run",…}`;
  * the step parser pairs `tool_use` and `tool_result` by id (extending `steps_from_transcript`).
* **Recovery from the transcript:** `db::recover` (or a worker step right after it) reads `transcript.jsonl` for each interrupted `agent_run` and finishes successful ones (§2.6).
* **Failure reasons:** a `failure_reason(result, error, exit) -> &str` function used by `finish`, `recover`, the timeout, the disk watcher and the canary.
* **Studio folds into `agent_run`:**
  * the studio card becomes a `create_issue` card for the built-in Studio agent;
  * `PROPOSAL_COPY` and the display keep their `studio` entries, so old cards still render;
  * at startup, pending `studio` cards are dismissed ("Replaced by issues; ask again"), and queued `studio` jobs fail with the same text;
  * `studio` leaves `RETRYABLE`, and existing `studio` jobs stay as history;
  * the `studio` worker branch is removed.
* **Runner args:** a pure `runner::args(profile, model, effort) -> Vec<String>` builds the argument list, so the fixed-arguments test can assert it. The 30 s disk watcher lives in the runner next to the timeout.
* **Research and brief queries:** the `/api/inbox` research query and `sched::build_prompt`'s "Waiting for you" list both gain `kind!='agent_run'`.
* **e2e:**
  * `daemon.sh` sets `POS_CACHE_DIR`, `POS_MIN_FREE_GB=0`, and `POS_E2E=1` with `POS_SANDBOX=off`.
  * The daemon ignores `POS_SANDBOX=off`, and logs a warning, unless both `POS_E2E=1` and `POS_CLAUDE` are set.
  * The fake matches the `POS-RUN` line before its chat branch, and writes `outputs/test.png` only when an `outputs/` folder exists.
* **Existing tests to update:** `tool_lists_are_fixed`, `retry_rules`, and `runs_fake_claude`.

## 9. Safety rules (Rust)

* Saving an agent is refused when private context is combined with a tool profile, or an OpenCode model with a tool profile.
* A run's profile and private flag are copied at queue time.
* Commands are built only from the profile table. `workspace` never runs without the sandbox, except in e2e with `POS_E2E=1`, and it is turned off when the canary fails.
* Private issues never reach a `workspace` agent. Private context never enters a workspace, because `none` runs have no workspace.
* Workspace paths come from the integer job id, under `POS_CACHE_DIR`. The daemon never follows a symlink into or out of a workspace.
* Deliverables are served only from the daemon-owned store, with phase 0's inline allowlist.
* Publishing stays approval-only. Agents have no Composio access.
* Every run, status change and deliverable is an event and shows on the issue and the Timeline.

## 10. Tests

* **`cargo test`:**
  * the profile argument table, including the existing kinds;
  * agent save refusals: private context with tools, OpenCode with tools, unknown skill, bad slug, built-in edits, and delete of a built-in or of an agent on open issues;
  * a run's profile and private flag are copied at queue time, and agent edits are refused while a run is queued or active;
  * the taint rule: a private run marks the issue private; a `workspace` agent on a private issue gets 409; private context is in a `none` brief only when the flag is on, and never in a `workspace` brief;
  * the 409 rules in §2.1;
  * every row of the §2.6 table, including closed-at-pickup and assignee change;
  * no requeue: `recover`, rate limit and crash fail an `agent_run`;
  * retry goes through the enqueue rules and copies the attachment files;
  * `create_issue` validation (unknown agent, unavailable agent) and its serde name;
  * a leftover workspace folder is removed without following symlinks;
  * `POS_SANDBOX=off` is ignored without `POS_E2E=1` and `POS_CLAUDE`;
  * the research inbox query and the brief's waiting list exclude `agent_run`.
  * **Canary:**
    * result parsing;
    * a missing positive control means off;
    * a version change resets the state;
    * when off, `workspace` runs fail and Run, assign and accept return 409;
    * re-check clears the state.
  * **Recovery and cleanup:** `db::recover` sets the issue to `blocked`; the startup sweep removes orphan workspaces without following symlinks.
  * **Disk:** the pre-check, the 30 s watcher kill, the collection cap, and skipped files moved to `rejected/` with an event.
  * **Zero files:** a zero-file `workspace` run succeeds.
  * **OpenCode:** the runtime check refuses tool profiles, and the per-run config survives instructions written to break the JSON.
  * **Chat:** the `chat::history` arm is wrapped as data and reads only issues from that thread.
  * **Events:** an `issue_event` is written on each transition.
  * **Built-ins:** the `INSERT OR IGNORE` is idempotent over two `db::open` calls.
  * **Old studio data:** cards are dismissed, queued jobs fail, and the old card still renders.
  * **Attachments:** comments copy into a job at pickup with no name collisions, capped at 20.
  * **Skills:** `"*"` expands to the enabled skills; a disabled skill is skipped; skills on a `none` agent are refused.
  * **Assignment edge cases** (§2.6).
  * **Recovery from the transcript:** a transcript ending in a successful `result` finishes as a success with its output; one without it fails as `interrupted`.
  * **Failure reasons:** each CLI error fixture maps to its reason.
  * **Steps:** `tool_use` and `tool_result` pair by id, an unpaired call shows as running, and secrets are dropped from summaries.
* **`npm run e2e`:**
  * The fake `claude` keys on the marker line `POS-RUN: agent_run` in the brief. It writes `outputs/test.png`, has a failure mode (`is_error:true` with `subtype:success`), and has a slow mode for cancel.
  * Cases:
    * create an issue assigned to Studio, then check the run, the deliverable, the Inbox item and "Attach to post";
    * a failed run shows the plain error and Try again;
    * cancelling restores the status;
    * a "Create issue" card from the chat creates and runs the issue;
    * saving private context with tools is refused;
    * the Help › System pages open;
    * a comment with an attachment reaches the run;
    * a Chief of staff run marks the issue private;
    * the My issues and Running filters;
    * an Inbox item clears when its issue leaves `in_review`;
    * the G-key remap;
    * steps of a running fake run appear live on the open issue before it finishes.
  * Existing tests for pages that move are updated to their new paths.
* **Visual check:** compared by eye against the captures. It isn't an automated gate, because the captures stay outside the repository.

## 11. Out of scope for phase 1

Everything in §4's phase 2 and 3 lists, plus:
* multi-user accounts, cloud runtimes, mobile and billing;
* OpenCode tool profiles;
* posting video;
* parallel workers. While a run is active, chat shows "Waiting for <agent> to finish".

## 12. Glossary

* **Usage gate / background gate:** the checks before a job runs. The usage gate is `weekly_threshold` against the Claude usage limit. The background gate (`sched::budget_reason`) holds automatic jobs behind the daily budget and the inbox cap. See `mvp.md` and `v1.md`.
* **Proposal or card:** a chat suggestion you accept or dismiss (`v2-chat.md`). The claim-first accept marks a card accepted before acting on it, so it never runs twice.
* **Post card:** a scheduled Composio post, approval-only (`v2-chat.md`).
* **Departments:** the scheduled job kinds in `sched.rs` (brief, research, drafts, eng_review, weekly_review, github_profile, career and ideas).
* **"Public profile" section:** a heading in `goals.md` holding what may be shared publicly.
* **v4.1 error map:** `ERRORS` in `dashboard/src/ui.tsx`, which turns error codes into sentences.
* **`kill_group`:** stops a run's whole process group (`runner.rs`).
* **Help › System:** a menu under the rail's Help icon that opens the four kept pages.

## 13. Review resolutions

**First review** (`v5-agent-workspace-review.md`):

| Finding | Resolution |
|---|---|
| B1 loopback | the sandbox network allowlist, proven blocked, plus the canary (§0, §6) |
| B2 `~/.claude` | never mounted; `claude` runs outside the sandbox; reads denied; environment scrubbed (§0, v4.4 §9) |
| B3 git worktree | phase 2, as local clones with no remote and hooks off (§4) |
| B4 settings and symlinks | settings come from outside the workspace; a fresh workspace per run; `disableAllHooks`; leftovers removed without following symlinks (§2.4) |
| B5 private data | issue-level taint, and a 409 for tool agents (§2.5) |
| B6 bwrap arguments | replaced by the proven sandbox settings (v4.4 §9) |
| B7 deliverable serving | phase 0's store and inline allowlist (§1, §9) |
| B8 phase 1 too big | the phase 0 gate; phase 1 has no history migration and keeps the scheduler (§0, §4, §5) |
| B9 migration | phase 1 is additive; the versioned mechanism is phase 2 (§5, §4) |
| B10 cancel and retry | listed in §8 |
| M1 | §1 DDL, §7 API |
| M2 | §2.6 status table, one queue entry per issue |
| M3 | phase 1 triggers are yours only; caps arrive with phase 2 triggers (§2.1) |
| M4 | per-profile timeouts, no requeue, a waiting note (§2.2, §2.6, §11) |
| M5 | the audit fixes shipped; the gate moves in phase 2 |
| M6 | phase 2 keeps each department's Rust-built prompt (§4) |
| M7 | no history becomes issues (§5) |
| M8 | images to LinkedIn; video refused (phase 0) |
| M9 | `workspace_web` only on request (§2.2) |
| M10 | disk checks before and during the run (§2.4); memory limits deferred as unspiked |
| M11 | phase 0 spikes and canaries (§0) |
| M12 | OpenCode `none` only (§2.3) |
| M13 | Chief-of-staff-only chat, "Create issue" cards (§3) |
| M14 | a fixed `allowRead` list in Rust (v4.4 §9) |
| M15 | screens kept on the roadmap; phase 1 storage is minimal (§1) |
| M16 | the test list (§10) |
| M17 | the page table (§3) |
| M18 | phase 2 |
| M19 | "Public profile" in every brief (§2.3) |
| Minors | wrapped history (§2.5); the canary (§6); cleanup (§2.4); events (§8); step details (§8); the chat cap (shipped); the error map (§2.6); the key (§1); agent identity (§1); inbox (§1); terms (§3, §12); squads (phase 3); autopilot fields (phase 2); reads (§9); colours (`DESIGN.md`); reuse (§1 Inbox, §3) |

**Second review** (`v5-agent-workspace-review-2.md`): every item is listed there with its fix.
