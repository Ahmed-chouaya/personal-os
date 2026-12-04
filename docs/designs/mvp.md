# Personal OS MVP (v1a)

* **Author:** Ahmed Chouaya
* **Date:** 2026-11-30
* **Status:** Approved for build by the author on 2026-11-30 ("build an MVP without stopping"). Decisions marked *(builder)* were made while the author was away; they are listed in "Decisions to confirm".
* **Source:** `concepts_brief.md` (brainstorm, review and spikes)

## Goal

A program runs all the time on the author's Fedora PC and does useful background work toward the goals written in `goals.md`. It shows every job and result in a local dashboard and costs nothing beyond the existing Claude subscription. The author can add tasks at any time. After days away, the author finds a few results to score, not a pile.

## Non-goals (MVP)

* Any outside write: posting, sending, editing outside files. Social posts are drafts the author copies and posts by hand.
* Paid services: Postiz, the X API, Composio. Reddit is closed to new API apps.
* Gmail and Calendar signals in the brief (they need Composio).
* Tauri. The dashboard is a web page served by the daemon.
* An open-ended planner or idea generator.
* An operating-system sandbox (bubblewrap). Replaced by a tool allowlist for now (see Security).

## Architecture

One Rust binary, `posd`:

* **`posd serve`:** runs the daemon. A systemd user service runs it with linger on, so it starts at boot and survives logout.
* **`posd add "<task>"`:** adds a user task from the terminal.

**Data folder:** `$XDG_DATA_HOME/personal-os` (default `~/.local/share/personal-os`) holds:
* `posd.db` (SQLite, WAL mode)
* `goals.md`, created from a template on first run
* `jobs/<id>/`, each job's working folder and transcript

**Dashboard:** React + TypeScript (Vite), built to `dashboard/dist`. The daemon serves it at `http://127.0.0.1:7878`. The dashboard gets updates through a WebSocket (`/api/ws`) that sends `{"type":"changed"}` after every state change; the page then refetches.

### Job queue (SQLite table `jobs`)

**Columns:**

| Group | Columns |
|---|---|
| Identity | `id`, `source` (`user` or `auto`), `kind` (`task`, `brief`, `research`, `drafts`), `topic` (research only), `title` |
| Work | `prompt`, `priority` (0 urgent, 1 user normal, 5 auto) |
| State and timing | `state`, `created_at`, `started_at`, `finished_at`, `attempts`, `error` |
| Output | `output` (the markdown result) |
| Run metrics | `session_id`, `num_turns`, `cost_usd` (API-equivalent, for information) |
| Scoring | `score` (1 useful, -1 not useful, NULL unscored), `score_reason`, `score_note`, `scored_at` |

**States:**
* `queued` → `running` → `succeeded` | `failed`
* `queued` | `running` → `cancelled`
* `running` → `interrupted` (daemon stopped mid-run) → `queued` again if `attempts < 2`, else `failed`

**Rules:**
* **One worker:** the subscription is one rate-limited resource. The next job is the queued job with the lowest `(priority, id)`.
* **No pre-emption:** a running job is never killed to make room. User jobs simply go first.
* **Retries:** only for infrastructure failures (process crash, timeout, rate-limit rejection), at most 2 attempts. Content is never judged for a retry.
* **Cancel:** a queued job becomes `cancelled`. A running job's process is killed and the job becomes `cancelled`.
* **Timeout:** 20 minutes per run.

A second table, `events`, keeps a readable log: job state changes, gate pauses, scheduler decisions, failures. Settings live in a `settings` key/value table. Topic pause state lives in a `topics` table (`name`, `paused`, `since`).

### Agent runner and permissions (enforced in Rust)

Each job runs `claude -p` with `cwd = jobs/<id>/`, a cleared environment (only `HOME`, `USER`, `PATH`, `LANG`) and these flags:

```
--output-format stream-json --verbose --strict-mcp-config --setting-sources ""
--no-session-persistence --max-turns N --tools <list> --allowedTools <list>
```

The spike on 2026-11-30 confirmed that these flags load none of the author's plugins, hooks or MCP servers, and expose only the listed tools. The `claude` path comes from the setting `claude_path`, defaulting to `claude` on `PATH`; the systemd unit sets `PATH` to include `~/.local/bin`.

The tool list is fixed in Rust for each job kind, so no job holds private data, untrusted web content and network access together:

| Kind | Private context in prompt | Tools | Max turns |
|---|---|---|---|
| `brief` | goals.md, git log, inbox summary | none | 3 |
| `drafts` | goals.md, git log | none | 3 |
| `research` | topic text only | WebSearch, WebFetch | 30 |
| `task` (user) | task text only | WebSearch, WebFetch | 30 |

No job gets Bash, Write, Edit or MCP. Agents return markdown as their final answer, and the daemon saves it. Agents cannot change `goals.md`; only the author can, through the dashboard.

**Permission levels:**
* **Autonomous:** everything above. It's all reading and drafting.
* **Approval required:** nothing yet; there are no outside writes.
* **Restricted:** everything else, including all outside writes. The code has no path to perform them.

### Usage gate

Every run's stream contains a `rate_limit_event` with `unifiedWindows.seven_day.utilization` and `resetsAt`. The daemon stores the latest reading.

**When auto jobs may start (all must hold):**
1. **Usage:** the latest reading does not show weekly remaining (`1 - utilization`) below `weekly_threshold` (default 30%) while `now < resetsAt`. Usage only grows inside a window, so a low reading stays valid until its reset. Once the window resets, the old reading no longer blocks. With no reading, auto work is allowed, capped by the daily budget.
2. **Rate limits:** no rate-limit rejection is in effect. A rejection pauses everything until its `resetsAt`, or for 15 minutes if `resetsAt` is missing.
3. **Daily budget:** fewer than `daily_auto_budget` auto jobs (default 6) started since local midnight.
4. **Inbox cap:** fewer than `inbox_cap` unscored auto results (default 5) are waiting. The brief doesn't count.

User jobs ignore conditions 1, 3 and 4. The scheduler checks all four before queuing; the worker rechecks 1 and 2 before starting a queued auto job.

The dashboard shows the reading, its age, and why auto work is paused.

### Scheduler (every 60 seconds; idle unless something is due)

Due-ness is computed from the database, so after sleep or downtime each missed schedule produces **one** job, not several.

* **Brief:** due when no brief has succeeded or been queued since today's `brief_hour` (default 08:00 local) and that hour has passed. The prompt covers everything since the last successful brief: goals, commits in the git repos under `projects_root` (default `~/Projects`, searched to depth 2), and the unscored inbox items. The newest brief appears on the Overview page.
* **Research:** one job per topic listed under `## Research topics` in `goals.md`. A topic is due when it is not paused and has no job in the last `research_every_days` days (default 7).
* **Drafts:** due every `drafts_every_days` days (default 3), if there were commits since the last drafts job. The job writes 3 LinkedIn/X post drafts from recent work and goals.
* **Order:** at most one auto job is queued at a time.

### Feedback

Each result gets one-tap scoring: useful / not useful, an optional reason (`too shallow`, `already knew`, `wrong topic`, `wrong tone`), and an optional note. A rule in Rust pauses a research topic after 3 "not useful" scores in a row since it was last unpaused. Paused topics appear in Settings with an Unpause button.

Prompts include the last 10 scored items for that kind: title, score, reason and note. This is how the system adjusts; there is no hidden learning.

Unscored results older than 7 days drop out of the inbox and stop counting toward the cap. They are not counted as negatives.

### Local API

* **Binding:** the daemon binds to `127.0.0.1:7878` only.
* **Host check:** every request must have a `Host` of `127.0.0.1:7878` or `localhost:7878`, which blocks DNS rebinding.
* **Header check:** every `/api` request, reads included, must carry the header `X-POS: 1`. Browsers can't send a custom header cross-origin without a CORS preflight, and the daemon answers no preflight, so other web pages can't call it.
* **WebSocket:** the WebSocket checks `Origin` the same way.
* **No token** *(builder)*: any local process of the same user can already read the database, so a token adds nothing against that. `WebFetch` from agents can only send GET requests without custom headers, so it can't change anything.

**Endpoints:**

| Method | Path | Purpose |
|---|---|---|
| GET | `/api/status` | Gate state, idle reason, latest usage reading, running job, counts |
| GET | `/api/jobs` | List jobs |
| GET | `/api/jobs/:id` | One job |
| POST | `/api/jobs` | Create a task: `{title, prompt, urgent}` |
| POST | `/api/jobs/:id/cancel` | Cancel |
| POST | `/api/jobs/:id/score` | Score: `{score, reason, note}` |
| GET | `/api/inbox` | Unscored results |
| GET | `/api/events` | Event log |
| GET, PUT | `/api/goals` | Read or save goals.md |
| GET, PUT | `/api/settings` | Read or save settings |
| POST | `/api/topics/:name/unpause` | Unpause a topic |
| GET (WebSocket) | `/api/ws` | Live updates |

### Dashboard pages

* **Overview:** daemon status, usage gate, running job, the latest brief, recent events.
* **Inbox:** unscored results rendered as markdown (raw HTML off, via `react-markdown`), with score buttons. Drafts get a Copy button for each draft.
* **Jobs:** list, new-task form (with an urgent checkbox), cancel, and a detail view showing output, metrics and errors.
* **Goals:** a text editor for `goals.md`.
* **Settings:** threshold, daily budget, inbox cap, brief hour, projects root, cadences, paused topics.

## Security notes

* **Shortcut:** the tool allowlist with no Bash or Write stands in for an OS sandbox. Add bubblewrap when any job gets file or shell tools.
* **Remaining risk:** research and task jobs can be fed hostile web content. They hold no private data and can't act, so the worst case is a misleading report the author reads.
* **What leaves the PC:** the brief and drafts send goals and commit messages to Anthropic. That is the same data path as the author's normal Claude Code use.

## Testing

Rust unit tests cover:
* parsing the stream (result plus `rate_limit_event`);
* the gate decision;
* reading topics from `goals.md`;
* the auto-pause rule;
* brief due-ness across a missed day;
* queue order (urgent user job first).

One integration test runs the runner against a fake `claude` script that replays a recorded stream. The dashboard is checked by building it and loading it against the running daemon.

## Decisions to confirm (made by the builder while the author was away)

1. No paid services. Posts are copy-and-post-yourself drafts. Reddit and X automatic posting are out.
2. Daily auto budget defaults to 6 runs. The inbox cap defaults to 5.
3. No API token; Host and custom-header checks only.
4. Brief at 08:00. Drafts every 3 days. Research weekly per topic.
5. The brief has no email or calendar signals until a free connector path exists.

## Review resolution (2026-11-30)

Three fresh reviewers (design, implementation readiness, zoom-out) reviewed this document before the build. The builder resolved their findings while the author was away.

**Accepted and built:**
1. **Image leaks:** private data could leak through images in rendered markdown. Fixed with a CSP header on every response (`img-src 'self' data:`, `connect-src 'self'`), and `img` elements removed from rendered markdown.
2. **Agents reading the local API:** `X-POS` is now required on every API call, reads included, which `WebFetch` cannot send. `WebFetch(domain:127.0.0.1|localhost)` is also on the deny list.
3. **Job state races:** every transition is `UPDATE … WHERE state=<expected>`. A cancel and a finish cannot both win.
4. **Retries:** `attempts` goes up when a run starts. At startup, `running` rows are requeued, or failed after 2 attempts; there is no separate `interrupted` state. A rate-limit rejection requeues without using an attempt.
5. **Leftover processes:** each run gets its own process group, killed with SIGTERM and then SIGKILL on cancel or timeout. The systemd unit uses `KillMode=control-group`.
6. **Due-ness:** based on any job created in the window, in any state except `cancelled`, so a failed job waits for its next period instead of looping. The fixed queuing order is brief, then drafts, then the research topic waiting longest.
7. **Usage gate:** the "stale reading" rule is replaced by the rule above (reading valid until reset). Default model is `sonnet` (env `POS_MODEL`), to spend less quota.
8. **Settings:** `claude_path` is env-only (`POS_CLAUDE`), never writable through the API. The WebSocket requires an exact `Origin`.
9. **API-key fallback:** `ANTHROPIC_API_KEY` is passed to agents when the daemon has it.
10. **Brief inputs:** the brief prompt includes inbox titles only, never result bodies, which may carry hostile web text.
11. **Prompts and output formats:** prompt templates live in `daemon/src/sched.rs::build_prompt`. Drafts are separated by a line containing only `---`. Topic syntax is `- ` or `* ` lines under `## Research topics`, up to the next heading.

**Declined:**
* **Removing `posd add`:** declined. It is about 10 lines and writes directly to SQLite; the worker polls every 3 seconds.
* **Removing the settings page:** declined. The vision asks for usage budgets and schedules in the dashboard.

**Open:**
* **Usage reading below 75%:** not yet verified that `rate_limit_event` appears when less than 75% of the weekly quota is used. If it doesn't, the gate falls back to the daily budget.
* **OS sandbox:** not built (bubblewrap). The tool allowlist stands in for it.
