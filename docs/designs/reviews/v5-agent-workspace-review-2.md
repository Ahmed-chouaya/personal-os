# Goldfish Review Report, round 2

**Target:** `docs/designs/v5-agent-workspace.md`, revision 2
**Date:** 2026-12-01
**Reviewers:** `egm-design`, `egm-codebase-details`, `egm-implementation-readiness`, `egm-zoom-out`, `egm-comprehension` (all completed)
**Verdict on revision 2:** not ready, with 10 blockers between them, most of them duplicates across lenses. Revision 3 addresses every finding. Each finding below gives its resolution and the section in revision 3.

## Evidence gathered during resolution

* **Canary, 2026-12-01 (Haiku, phase 0 settings with `Read(//<workspace>/**)`):** symlinks planted inside the workspace pointed to a file in `$HOME`, to a file in the data folder, and to `~/.ssh/known_hosts`. Read refused all three, because it resolves the link and the target falls outside the allowed folder. This resolves design B1.

## Blockers

| # | Lens | Finding | Resolution (rev 3) |
|---|---|---|---|
| 1 | design | The Read tool may follow workspace symlinks to credentials | Canary above: refused. The symlink case joins the standing canary (§0, §6). |
| 2 | codebase | Unbuilt phase 0 code is treated as existing; "reused as they are" contradicts v4.4 | Phase 0 is a hard gate, and §8 lists every change to phase 0 code (§0, §8). |
| 3 | codebase | The API error style (`bad(404)`, 409, PATCH, DELETE) doesn't exist | Uses the existing style: `bad()` for 400, inline tuples, `PUT`, `{id}` and `{ok}` (§7). |
| 4 | codebase, readiness | `GET /api/inbox` already exists and would collide | No new inbox endpoint. The Inbox extends `rankNeeds`, and the research query excludes `agent_run` (§1, §3). |
| 5 | codebase, design | Workspaces keyed by id collide in e2e and after a restore | `POS_CACHE_DIR`; a fresh folder per run keyed by job id; leftovers removed without following symlinks; `AUTOINCREMENT` (§1, §2.4). |
| 6 | codebase, readiness, comprehension | `none` and `web` runs can't read `BRIEF.md` | Every run gets its brief on stdin, and `none` runs have no workspace (§2.2, §2.3). |
| 7 | codebase | §8 misses requeue, status, cwd, timeout and test code paths | All are listed in §8. |
| 8 | readiness, comprehension, design | `private_context` has no defined effect | Defined as the same context `chat::prompt` builds, sent on stdin to `none` runs only (§2.3). |
| 9 | readiness, comprehension, zoom-out, design | Run output is undefined, and the comment/taint rules contradict each other | Run output is `jobs.output`; comments are yours only; taint is per issue (§1, §2.5). |
| 10 | zoom-out | Two runners (`studio` and `agent_run`) | `studio` folds into `agent_run` through a built-in Studio agent (§1, §8). |

## Major

| Lens | Finding | Resolution (rev 3) |
|---|---|---|
| design | The canary runs only at startup; `claude` self-updates | Re-run when `claude --version` changes; more probes; a positive control (§6). |
| design | Persistent workspaces revive planted `.claude` files | Fresh workspace per run, plus `disableAllHooks` (§2.4). |
| design | Private context could land in a shared workspace | `none` runs have no workspace (§2.2, §9). |
| design | The private flag can change mid-run | The profile and private flag are copied at queue time; agent edits get 409 while a run is queued or active (§1, §7). |
| design | Free space is checked only before a run | Checked every 30 s, with a kill below 2 GB (§2.4). |
| design, readiness | The migration can wedge the daemon (relative path, retries, ordering) | Phase 1 is additive with `INSERT OR IGNORE`. The versioned mechanism, fixed, moves to phase 2 (§5, §4). |
| design, comprehension | Labels used in phase 2 arrive in phase 3 | Labels move to phase 2 (§4). |
| design | eng_review loses repo access | Phase 2 keeps each department's Rust-built prompt and access (§4), and it gets re-specced then. |
| codebase | An OpenCode agent silently runs on Claude | The worker check accepts `agent_run` on `none`, and the save validates the model (§1, §8). |
| codebase | `create_issue` touches more places; the serde rename | Every touch point and the explicit rename are listed (§7, §8). |
| codebase, readiness | Retry breaks attachment files; comments have no attachments | A `comments.attachments` column; `data/issues/<id>/attachments/`; retry copies the files (§1, §7, §2.6). |
| codebase | The DDL isn't in the `IF NOT EXISTS`/`migrate()` style; `VACUUM INTO` can't run in a transaction | The DDL follows `SCHEMA` and `migrate()`. The backup is phase 2 (§1, §5). |
| codebase, readiness | `issue_id` on every event and on the WebSocket | A new `db::issue_event`; the WebSocket is unchanged until the Map (§8). |
| codebase | Agent comments are undefined | Agents don't write comments (§1). |
| codebase | The Chief of staff can't see tool output | A `chat::history` arm for runs from its cards (§2.5). |
| codebase | The `systemd-run` scope would always fall back | Dropped from phase 1 because it wasn't spiked; memory limits are deferred (§13 M10). |
| codebase | The gate function is misnamed | `budget_reason` (§12), changed in phase 2. |
| readiness | Status machine holes | A full §2.6 table, with `prev_status`. |
| readiness | Inbox contract missing | The Inbox is `rankNeeds` plus run items (§1). |
| readiness | Taint contradiction and usability trap | Issue-level taint; a 409 instead of a redaction card; card-created issues are not private (§2.5). |
| readiness | The canary can't tell "blocked" from "never ran" | A positive control; file checks by the daemon; how queued runs fail (§6). |
| readiness, zoom-out, comprehension | `studio` and `agent_run` rules conflict | One runner; a zero-file rule per kind (§2.4, §8). |
| readiness | The test list misses many rules | Expanded, with a fake marker line (§10). |
| zoom-out | The persistent workspace adds machinery | Fresh per run; earlier deliverables go into `inputs/` (§2.4). |
| zoom-out | Phase 1 migration machinery is overkill | Additive only (§5). |
| zoom-out | Phase 1 ships `web`, @mentions and caps with no users | Moved to phase 2 (§2.1, §4). |
| zoom-out | Phase 2 and 3 are over-specified before phase 0 is used | This revision approves phase 1 only; the later phases get their own specs (status, §4). |
| comprehension | Phase 0 status is inconsistent | "Designed and spiked, not built", plus a gate (§0). |
| comprehension | `web` counts as a tool profile but isn't covered by the canary | `web` isn't in phase 1. The canary covers `workspace` (§6). |
| comprehension | No engine column | Derived from the model id (§1). |
| comprehension | Can the Chief of staff be assigned? | Yes; the issue becomes private (§2.5). |
| comprehension | Researcher and Brand writer are undefined | Phase 2 spec. |
| comprehension | Built-in autopilots have two prompt sources | Phase 2 spec. |
| comprehension | Does creating with an assignee queue a run? | Yes (§2.1, §7). |
| comprehension | Inherited terms are undefined | Glossary (§12). |

## Minor

All minors are resolved in revision 3:

* **Data model:** `AUTOINCREMENT`; `deliverables.issue_id` and `threads.agent_id` dropped; indexes on `jobs(issue_id)` and `comments(issue_id)`.
* **Profiles:** Write and Edit stay denied; the e2e environment variables are defined; `denyRead` is built from the uid (v4.4 change); existing kinds keep 3 turns.
* **API and screens:** the waiting text names the agent; the model, effort and skill errors are listed; "Attach to post" on issue deliverables; the shortcut remap; Help › System defined; cost is the issue total.
* **Wording:** the "web" network cell and §12 references are fixed.
* **Deferred to phase 2:** snooze, the board view if time runs short, and the Skill step key, which gets checked against a real transcript.

## Round 3 (on revision 3): `egm-design` and `egm-implementation-readiness`

* **`egm-design`:** no blockers, 3 major, 8 minor. It confirmed that the round 2 resolutions hold, except four that held only partly; those are fixed below.
* **`egm-implementation-readiness`:** 1 blocker (the same canary problem), 8 major, 9 minor.

All of them are fixed in revision 3.1:

| Finding | Fix (rev 3.1) |
|---|---|
| **Blocker:** the canary was queued as `source='auto'`, so it could run after the run it guards, or never. It also used up budget and the Inbox. | The canary runs inline at pickup. Its state is in memory per `claude --version`, there's a re-check endpoint, and a daemon-written `canary.sh` produces result files (§6). |
| Reach outside `~` was untested: `/tmp`, `/var/tmp`, `/dev/shm`, `/run/user`, `/proc`, parent `CLAUDE.md` files | `denyRead` adds them; canary probes for each, and a parent `CLAUDE.md` marker (§2.4, §6). |
| Disk and memory: collection copies with no check, crash leftovers, the in-RAM home | A 2 GB collection cap with a floor recheck; `rename`; a startup sweep; `HOME` in the workspace; `oom_score_adj`; `MemoryMax` on the unit (§2.4). |
| Comment attachments collide and aren't served | Stored per comment, copied into the job at pickup, a serving route, a cap of 20 (§1). |
| `db::recover` left issues `in_progress` | `recover` applies the failure row (§2.6). |
| The Chief of staff's history had no thread-to-issue link | `issues.thread_id`; runs never get a `thread_id` (§1, §2.5). |
| Try again mixed two agents' settings | One enqueue function copies everything from the current agent (§2.6). |
| Folding studio broke old data | Copy entries kept; pending cards dismissed; queued jobs failed; removed from `RETRYABLE` (§8). |
| Skills had no source | `GET /api/skills`, `"*"` for Studio, run-time skip, no skills on `none` (§1). |
| The Chief of staff's identity was unclear | The agent row affects issue runs only; the chat is unchanged (§2.5). |
| Test gaps | Expanded (§10). |
| **Minors:** user runs ignored the usage threshold; skipped files were silent; closing didn't cancel the active run; agent id reuse; OpenCode config injection and provider logging; the weak e2e guard; card and field caps; `agent_run` priority; the `retry_rules` name; the `runner::args` builder; failure-text precedence; cleanup paths; the `POS-RUN` marker line; the brief's waiting-list filter; JSON shapes; assignment edge cases; chat attachments reaching the card's issue | All fixed in §1, §2.3 to §2.6, §7, §8 and §10. |
