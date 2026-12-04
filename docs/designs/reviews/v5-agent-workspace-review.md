# Goldfish Review Report

**Target:** `docs/designs/v5-agent-workspace.md` (whole document), with `DESIGN.md` as its visual companion
**Date:** 2026-12-01
**Verdict:** Not ready to approve. 10 blockers, 19 major, 16 minor.

The 10 blockers are:

- **Security (6):** the sandbox network, `~/.claude`, git worktrees, the workspace `.claude` folder, private-data taint, and the bwrap argument table.
- **Serving files (1):** deliverables can carry XSS or leak host files.
- **Plan and code facts (3):** phase 1 depends on later phases, the migration has no safe mechanism, and the spec makes false claims about cancel and retry.

## Reviewer Status

| Reviewer | Status |
| --- | --- |
| `egm-design` | completed |
| `egm-codebase-details` | completed |
| `egm-implementation-readiness` | completed |
| `egm-zoom-out` | completed |
| `egm-comprehension` | completed |

Each finding below appeared in at least one report. Duplicates are merged, and the lens column lists every reviewer that raised the finding.

**Not verified by any reviewer (spikes needed):**

- Whether Claude Code's `--setting-sources project` loads `<cwd>/.claude/skills`.
- How the Claude CLI behaves when `CLAUDE_CONFIG_DIR` or `CLAUDE_CODE_OAUTH_TOKEN` is set.
- Whether a token refresh inside the sandbox rotates the author's real credentials.
- Where OpenCode keeps its login inside a sandbox.
- Whether headless Chromium, kokoro and ffmpeg run under bwrap.

---

## Blockers

### B1. Bash agents can reach the dashboard API and other loopback services
- **Lens:** design, codebase-details, implementation-readiness, comprehension
- **Section:** §2.4 ("Localhost and the dashboard API stay blocked, as today"), §2.5 (network stays on), §6
- **Problem:** Today's block stops only WebFetch:
  - `runner.rs:191` denies `WebFetch(domain:127.0.0.1)` and `WebFetch(domain:localhost)`.
  - The API's only other check is the exact Host header plus `X-POS: 1` (`api.rs:84`, `api.rs:93`). The comment at `api.rs:99-101` explains that this works because agents "cannot set headers".
  - v5 gives agents Bash, and bwrap without `--unshare-net` shares the host's loopback.

  So `curl -H 'X-POS: 1' http://127.0.0.1:7878/api/...` works from inside the sandbox. A prompt-injected agent could then:
  - accept proposals (`/api/proposals/{id}/accept`, `api.rs:769`);
  - create post actions, where "the author creating an action is the approval" (`actions.rs:1`);
  - switch Composio actions to allowed;
  - read goals and memory through `/api/files/{name}`;
  - reach OpenCode `serve` on 127.0.0.1 (`models.rs:169`).

  The WebFetch deny list also misses `[::1]`, `127.1`, `0.0.0.0` and DNS names that resolve to loopback. All of this breaks "permissions enforced in Rust" and "publishing stays approval-only".
- **Resolution:**
  - Run tool profiles with `--unshare-net`.
  - Provide egress through `pasta` or `slirp4netns` with host-loopback forwarding off, or through an allowlisting proxy reached over a bound unix socket. Block loopback, RFC1918 and link-local ranges.
  - Alternative: move the API to a unix socket that is never bound into the sandbox.
  - Add a startup self-test that runs `curl 127.0.0.1:<port>/api/status` inside the sandbox and turns off tool profiles if it succeeds.
  - Add a `cargo test` that asserts the network arguments.

### B2. Mounting `~/.claude` and `~/.claude.json` read-write exposes credentials, transcripts, and an escape that outlives the run
- **Lens:** all five
- **Section:** §2.5
- **Problem:** Bash inside the sandbox can do three things with these files.
  - **Steal credentials:** it can read `~/.claude/.credentials.json`, the OAuth token, which exists on this machine. With the network on, it can send the token out. `ANTHROPIC_API_KEY` is also passed into the environment (`runner.rs:201`).
  - **Leak private context:** it can read `~/.claude/projects/`, which holds transcripts of all the author's sessions. That defeats the private-context switch.
  - **Escape persistently:** it can write hooks or permission rules into `~/.claude/settings.json`, or edit `~/.claude/CLAUDE.md`, skills, plugins, or `mcpServers` in `~/.claude.json`. These then run unsandboxed in the author's next interactive Claude Code session.

  Today's runner denies `Read(~/.claude/**)` for exactly this reason (`runner.rs:192`), although that rule only binds Claude's Read tool, not Bash. v5 reverses it.
- **Resolution:**
  - Never bind the real `~/.claude`.
  - Use a daemon-owned `CLAUDE_CONFIG_DIR` (for example `data/agent-home/`) that is rebuilt before every run. Authenticate it with a dedicated, revocable token from `claude setup-token`, passed in as `CLAUDE_CODE_OAUTH_TOKEN`.
  - State plainly in the spec that any credential the CLI uses inside the sandbox can be read by the agent.
  - Alternative worth spiking: Claude Code's built-in Bash sandbox (bubblewrap on Linux), configured with `--settings`. The `claude` process stays outside with its login, and only tool subprocesses are confined.
  - Spike the chosen approach with a canary, as v4.3 did. Include whether a token refresh logs out the author's real session.

### B3. A read-write git worktree either breaks or opens an escape through the main repository
- **Lens:** design, codebase-details, implementation-readiness, comprehension, zoom-out
- **Section:** §2.2
- **Problem:** A worktree's `.git` file points to `<repo>/.git/worktrees/<name>`, and commits need the shared `<repo>/.git` object store.
  - If that directory is hidden, git fails inside the sandbox.
  - If it is bound read-write, the agent can write `.git/hooks/*`, or set `core.fsmonitor` or `core.hooksPath` in `.git/config`. These run as the author on their next git command.

  "Agents never push" has no enforcement; it is only true by accident, because `~/.ssh` and credential helpers are hidden. Commits also get no author identity, because `~/.gitconfig` is hidden. Projects are phase 2, so this is also a hidden dependency between phases.
- **Resolution:**
  - Remove repository resources from phase 1.
  - When they come back, use `git clone --local --no-hardlinks` into the workspace with no remote, `core.hooksPath=/dev/null`, and a fixed `user.name` and `user.email` passed through the environment.
  - The daemon or the author fetches the branch back after review. Never bind the original `.git`.

### B4. The agent can change its own permissions and plant symlinks through the persistent workspace
- **Lens:** design, codebase-details, zoom-out, implementation-readiness, comprehension
- **Section:** §2.2 (workspace persists), §2.6 (`--setting-sources project`, skills copied into `workspace/.claude/skills/`), §6 ("builds its command only from the fixed profile table")
- **Problem:**
  - **Self-modification:** `--setting-sources project` loads more than skills. It also loads `<workspace>/.claude/settings.json`, `settings.local.json` (permissions, hooks, env, apiKeyHelper) and `CLAUDE.md`. The workspace is writable and kept between runs, so run N can widen the allowlist for run N+1. Old skills from earlier runs also stick around. Today the runner passes `--setting-sources ""` (`runner.rs:174`).
  - **Symlink write:** if an earlier run replaced `.claude` or `.claude/skills` with a symlink, the daemon's copy step (which runs outside the sandbox) writes wherever the link points. That is an arbitrary file write as the author.
  - **Conflict:** §2.5 also binds skill folders read-only, which contradicts copying them into a writable folder.
- **Resolution:**
  - Before every run, remove `workspace/.claude` and `workspace/CLAUDE.md` without following symlinks.
  - Recreate `.claude/skills` from `data/skills`, and have the daemon write `.claude/settings.json` itself.
  - Bind `workspace/.claude` read-only inside bwrap.
  - Add a test for the symlink case.

### B5. Private data can leak to tool agents through issue comments
- **Lens:** design
- **Section:** §1 Agent, §2.3 Prompt, §6 ("save is refused when private context is combined with any tool profile")
- **Problem:** Exclusivity is checked only when an agent is saved. But a private-context agent (the Chief of staff) can be assigned to or @mentioned on an issue.
  - Its `run` comment (§2.7) can carry goals, memory, or Composio read data (`chat.rs:111`).
  - A tool agent that later runs on the same issue receives "the last 30 comments" (§2.3) and has open network access. Nothing approves that hand-off.
  - "Create issue for <agent>" descriptions are written by the private agent, and the approval card may not show the full text.
- **Resolution:** Taint data in Rust.
  - Mark comments and descriptions written by a private-context run as `private`.
  - Leave private comments out of tool-profile prompts.
  - Either refuse to put a private agent and a tool agent on the same issue, or have the card warn before the hand-off.
  - "Create issue" cards show the full description.

### B6. The bwrap argument table is missing, which leaves escapes open and hides the engine binaries
- **Lens:** design, implementation-readiness, codebase-details
- **Section:** §2.5 ("system directories read-only", "rest of `$HOME` not visible")
- **Problem:** The spec leaves out the namespaces and the exact paths.
  - **D-Bus:** if `/run` is bound, `/run/user/$UID/bus` lets an agent run `systemd-run --user` or `busctl` and execute code outside the sandbox, including against the `posd` unit. Wayland, X11 and PulseAudio sockets are open the same way.
  - **Host processes:** without `--unshare-pid`, `/proc` shows host processes, their environments and their command lines.
  - **Terminal injection:** without `--new-session`, TIOCSTI injection is possible.
  - **Leftover sandboxes:** without `--die-with-parent`, a cancel can leave a sandbox running. `kill_group` (`runner.rs:199`, `runner.rs:298-304`) misses children once `--new-session` is used.
  - **Hidden binaries:** hiding `$HOME` also hides the engines. `claude` lives under `~/.local/share/claude/versions/...`, and the systemd PATH starts with `%h/.local/bin` (`install.sh:19`). OpenCode is at `~/.opencode/bin/opencode` (`models.rs:154-163`). The e2e fake is under `$HOME` too (`dashboard/e2e/daemon.sh:9`). As written, every run fails.
- **Resolution:** Put a fixed argument table in the spec, owned by Rust:
  - `--unshare-all` (keeping only the network design from B1), `--new-session`, `--die-with-parent`, `--clearenv` plus an explicit environment;
  - `--ro-bind /usr` and the needed `/etc` files only;
  - `--tmpfs` over `/tmp`, `$HOME` and `/run`;
  - `--proc /proc`, `--dev /dev`, plus `/dev/shm` and fonts for Chromium;
  - read-only binds of the realpaths of `POS_CLAUDE` and `opencode` and their interpreters.

  Test it two ways:
  - a `cargo test` that asserts the argument list;
  - an e2e canary that tries the D-Bus socket, `~/.ssh` and the data folder and expects all three to fail.

### B7. Serving deliverables allows stored XSS and host file leaks
- **Lens:** design, codebase-details, implementation-readiness, comprehension
- **Section:** §1 Deliverable, §2.7, §2.8, §6 ("images inline")
- **Problem:**
  - **XSS:** an agent-written `.svg` or `.html` served inline from the dashboard origin can load `outputs/evil.js`. The CSP `default-src 'self'` (`api.rs:109`) allows same-origin scripts, and same-origin fetch can set `X-POS`, so the script can approve posts.
  - **Symlink leak:** a symlink such as `outputs/x.png -> ~/.ssh/id_ed25519` is followed by the daemon, outside the sandbox, when it serves the file or attaches it to a post.
  - **Route:** the route must sit outside `/api`, like `/creatives` (`api.rs:69`, `api.rs:952-960`), because `<img>` and `<video>` cannot send `X-POS`.
  - **Contradiction:** §1 and §6 disagree on whether videos play inline.
- **Resolution:**
  - Inline only an allowlist (png, jpeg, webp, gif, mp4, webm), with the MIME type taken from magic bytes.
  - Serve everything else as `Content-Disposition: attachment` with `X-Content-Type-Options: nosniff` and `Content-Security-Policy: sandbox`.
  - When recording deliverables, accept only regular files whose canonical path is under `outputs/` (check with `symlink_metadata`, open with `O_NOFOLLOW`), and copy them into a store the daemon owns.
  - Serve only those copies, from `GET /deliverables/{id}`.
  - Resolve the inline-video contradiction (video needs range requests).

### B8. Phase 1 cannot ship on its own, and the core capability waits behind a full UI rebuild
- **Lens:** zoom-out, implementation-readiness, comprehension, codebase-details
- **Section:** §4 Phases, §5 Migration, §2.2, §2.6
- **Problem:**
  - **Dependencies on later phases:** phase 1 includes things that only exist later.
    - The migration turns departments into autopilots (phase 2), opportunities into issues under Projects (phase 2), and goals and memory into Docs (phase 3).
    - The executor copies skills, but creating and importing skills is phase 2. `data/skills/` has no source in phase 1.
    - Worktrees need Projects (phase 2).
    - The "Subscribed" view needs subscriptions, which the model never defines, and Views are phase 2.

    As a result, the author's actual request (videos made with their chosen skills; audit finding 4) is not met by phase 1.
  - **Core capability blocked:** phase 1 bundles the capability with:
    - a new data model and migration;
    - a new shell and Inbox;
    - board, list and detail views;
    - agent CRUD, a chat rework, and publishing.

    Most of the plumbing already exists:
    - the creative proposal (`chat.rs:144`);
    - creative job execution (`main.rs:192`, `main.rs:337`);
    - attaching output to a post (`actions.rs:110`, `actions.rs:133`, `api.rs:588`);
    - a fixed tool table per kind (`runner.rs:14`);
    - step display (`runner::steps_from_transcript`).
  - **Double runs:** the spec doesn't say whether the old scheduler keeps running in phase 1. If it stops, briefs stop. If it keeps running alongside autopilots, every department runs twice.
- **Resolution:**
  - Add a phase 0: one sandboxed job kind (`studio`, or an upgraded `creative`) with the `workspace` profile, bwrap, skills imported from `~/.claude/skills` into `data/skills/<slug>`, and an `outputs/` folder. It is triggered by the existing creative proposal, shown on the existing Chat and Jobs pages, and attached through the existing post card.
  - Ship phase 0, let the author make real videos, then re-run the work review before committing to issues, agents and the new shell.
  - Split §5 so each phase migrates only the entities it introduces, and keep `sched::next_due` running until autopilots replace it.

### B9. The migration has no run-once mechanism and an unsafe backup
- **Lens:** codebase-details, implementation-readiness
- **Section:** §5 ("idempotent", backup to `posd.db.pre-v5`)
- **Problem:**
  - **No version marker:** `db::migrate` (`db.rs:86-97`) is "ALTER and ignore the error". There is no schema version.
  - **Runs on every connection:** `db::open` runs `migrate` everywhere: `serve` (`main.rs:97`), the scheduler (`main.rs:122`), the worker (`main.rs:164`), the post executor (`actions.rs:115`), and the `posd add` CLI while the daemon is running (`main.rs:87`). A data migration placed there runs several times and creates duplicate issues.
  - **Unsafe backup:** the database is in WAL mode (`db.rs:79`), so a plain file copy can miss committed data still in `-wal`.
  - **Gaps:** there is no rollback path and nothing for the case where `posd.db.pre-v5` already exists. The old binary would fail `agent_run` jobs as "unknown job kind" (`main.rs:195-198`).
- **Resolution:**
  - Store a `schema_version` setting.
  - Migrate only from `serve`, in one transaction, before any other connection opens.
  - Back up with `VACUUM INTO` or the rusqlite online backup API, and refuse to migrate if the backup fails.
  - Make `posd add` refuse to run until migration is done.
  - Document that rollback means restoring the backup.
  - Add a `cargo test` that runs the migration twice on a fixture database and asserts the second run changes nothing.

### B10. The spec says cancel and retry "work unchanged", but the code says otherwise, and the `agent_run` executor is unspecified
- **Lens:** codebase-details, implementation-readiness
- **Section:** §1 Run, §2.1, §2.4
- **Problem:**
  - **Retry can't handle `agent_run`:** retry refuses kinds outside `RETRYABLE` (`api.rs:164`, `api.rs:332`). When it does retry, it calls `db::add_job(source, kind, topic, title, prompt, priority)` (`api.rs:346`), which drops `issue_id`, `agent_id`, `model`, `effort` and `attachments`.
  - **Worker rejects new kinds:** the worker builds prompts only for chat, creative and `sched::build_prompt` kinds, and fails anything else (`main.rs:180-198`, `sched.rs:484`).
  - **OpenCode is chat-only:** non-chat OpenCode runs are refused in two places (`runner.rs:160`, `main.rs:229`).
  - **Deny list blocks the profile:** the runner always adds `--disallowedTools ... Bash Write Edit` (`runner.rs:191`). Deny wins over allow, so the `workspace` profile cannot work as is.
  - **Unspecified:** the spec gives no literal `--tools` or `--allowedTools` per profile, no turn limit (`runner.rs:19-21`), no timeout, no `source` (user or auto), and no behaviour for crash retry (`main.rs:302`) or rate-limit requeue (`main.rs:273`) on a half-written workspace.
- **Resolution:** List these as Modify items:
  - `tools_for` returns full arguments per profile, including the deny list;
  - add an `agent_run` branch in the worker;
  - retry copies every job column;
  - add `agent_run` to `RETRYABLE`;
  - define how the OpenCode chat-only check applies to profiles.

  Then add a profile table with literal argument lists, max turns, timeout and source, plus a failure-state table.

---

## Major

### M1. No data model DDL and no API contract
- **Lens:** implementation-readiness
- **Section:** §1, §3
- **Problem:**
  - **Tables:** none are defined for issues, agents, comments, deliverables, inbox items, labels, subscriptions, or the thread-to-agent link.
  - **Fields:** the spec doesn't say how the `POS-12` key is generated (global counter or per project, and whether numbers are reused), how the assignee "you" is stored, or the timestamp format.
  - **Endpoints:** there are none for issues, comments, assign or run, agents (including the 400 for private context plus tools), deliverables, inbox actions, or the new proposal kind.
  - **WebSocket:** no message types are given for live runs.
  - **Existing types:** `Job`, `JOB_COLS` and `row_job` (`db.rs:104-166`) need the new columns.
- **Resolution:** Add `CREATE TABLE` statements and the new `jobs` columns. Add an endpoint table (method, path, request, response, errors) in the existing `R` and `bad()` style.

### M2. Undefined issue state machine, concurrent runs, and failure representation
- **Lens:** implementation-readiness, comprehension
- **Section:** §1 Comment, §2, §2.7, §5
- **Problem:**
  - **Status transitions:** only "finished → `in_review`" is defined. Nothing covers start, fail, cancel or rate limit.
  - **Comment kinds:** §2.7 adds a `failed` comment kind that §1 does not list.
  - **Concurrency:** an assignment plus an @mention can queue two runs that share one workspace and one `outputs/`.
  - **Deliverables:** "new files in `outputs/`" has no baseline. New compared with what, and does a modified file count?
  - **Closed issues:** the spec doesn't say whether `done` or `cancelled` issues can be run.
- **Resolution:**
  - Use a `run` comment with an outcome field.
  - Define the transitions: queued → `in_progress`, success → `in_review`, failure → `blocked`, cancel → previous status.
  - Allow one active run per issue; later runs wait.
  - Snapshot `outputs/` (mtime and hash) before each run, and count only files created or changed.

### M3. Runaway loops from agent @mentions and wakeup chains
- **Lens:** design, implementation-readiness
- **Section:** §2.1, §1 Autopilot
- **Problem:** The spec doesn't say whether an @mention in an agent-written comment queues a run. Two agents could ping-pong forever, and issue-finish wakeups can chain the same way. The usage gate caps cost, not noise. This breaks "idle when nothing valuable".
- **Resolution:**
  - Enforce in Rust that only comments the author writes trigger @mention runs.
  - Cap wakeup chain depth (for example 3) and runs per issue per day.
  - Log each refusal as an event.

### M4. One worker plus a 20-minute timeout means video runs block chat and get cut off
- **Lens:** design, codebase-details, implementation-readiness, zoom-out
- **Section:** §2.1, §3 Chat
- **Problem:**
  - **Chat blocked:** one worker runs everything (`main.rs:162-163`, `main.rs:181`). Chat already shows "Waiting for job #r to finish first" (`api.rs:267`), and priority 0 (`api.rs:221`) doesn't preempt a running job.
  - **Timeout too short:** the 20-minute cap (`runner.rs:10`, `runner.rs:249`) is likely too short for Chromium capture, TTS and ffmpeg.
  - **Retry waste:** a crash auto-retries once (`main.rs:302`) in the changed workspace. That doubles quota use and duplicates outputs.
- **Resolution:**
  - Set a timeout per profile.
  - Don't auto-retry `agent_run`; mark it failed and let the author retry.
  - Either add a separate light lane for chat (keeping one heavy worker for usage limits), or document "chat waits for agent runs" with a visible indicator.

### M5. The audit's worst finding (the inbox-cap stall) and finding 7 are not addressed
- **Lens:** design, codebase-details, zoom-out, comprehension, implementation-readiness
- **Section:** §1 Inbox, §5
- **Problem:**
  - **The cap:** the gate counts unscored `source='auto'` successes toward `inbox_cap` (`sched.rs:51-55`, `sched.rs:62-69`). It also allows one auto job at a time (`main.rs:129-132`) and sets the daily budget by source (`sched.rs:43-50`).
  - **Scoring:** v5 turns scores into comments and has no scoring UI, so autopilot runs would never be scored and autonomy would stop at 5 results again. The spec says nothing about the cap or scoring.
  - **Finding 7:** a login error recorded as "success" (`main.rs:282-289`) is unaddressed, and a separate sandbox config directory makes login failures more likely.
  - **Not shipped yet:** audit fixes 1, 2, 3, 6 and 7 are small (`sched.rs`, `chat.rs:110`, `main.rs:289`) and haven't shipped.
- **Resolution:**
  - Ship audit fixes 1, 2, 3, 6 and 7 now via egm-lite.
  - In v5, define each trigger's `source`, and replace `inbox_count` with "unread, unarchived `review` inbox items", or drop the cap.
  - Phase 1: when `is_error` is true, record the `result` text instead of the subtype.
  - Add a login preflight for each runtime.

### M6. The department-to-autopilot mapping loses behaviour that lives in Rust and doesn't match the code
- **Lens:** codebase-details, implementation-readiness, comprehension, design
- **Section:** §5, §1 Autopilot, §2.4
- **Problem:**
  - **Count mismatch:** the code has 6 departments and 8 kinds (`sched.rs:166-176`). The spec names 3 agents with no mapping.
  - **Rust-built context:** department prompts are built at run time:
    - brief: commits, calendar and mail (`sched.rs:395-421`);
    - eng_review: repo selection (`sched.rs:199-203`, `sched.rs:234-254`);
    - drafts: gated on new commits (`sched.rs:205-209`);
    - research: goal topics with auto-pause (`sched.rs:106-122`, `sched.rs:220-230`);
    - score feedback (`sched.rs:324-349`).

    An "agent + prompt + trigger" autopilot loses all of that.
  - **No Composio:** §6 says agents get no Composio access, so the brief loses calendar and mail.
  - **Profiles don't fit:** research needs WebSearch and WebFetch only (`runner.rs:19`), but no profile offers just that; `workspace_web` adds Bash and Write. eng_review needs read-only repo access (`runner.rs:20`), which no profile gives.
  - **Private context unset:** migrated agents' private-context setting is undefined.
  - **Career and Ideas:** the audit (finding 6) asks to turn these off.
- **Resolution:**
  - Keep the existing kinds as built-in autopilot types that call `build_prompt`.
  - Add a `web` profile (WebSearch and WebFetch only).
  - Add a full table: kind → agent → profile → private flag → trigger.
  - Migrate Career and Ideas as disabled.
  - Turn off `next_due` for kinds that have moved.

### M7. The job-to-issue mapping is incomplete and duplicates data
- **Lens:** codebase-details, implementation-readiness, comprehension
- **Section:** §5
- **Problem:**
  - **Chat-owned jobs:** jobs with a `thread_id` (chat research, creatives, reads; `db.rs:187-192`) count as "non-chat".
  - **Unmapped states:** queued, running and cancelled jobs have no mapping. Retried failures would create duplicate `blocked` issues, and dismissed failures (`dismissed_at`) would come back.
  - **Duplicate data:** copying `output` into comments duplicates `jobs.output`.
  - **Silent feature loss:** turning scores into comments quietly turns off prompt feedback, the inbox, and topic auto-pause (`sched.rs:106`, `sched.rs:324`, `api.rs:457-466`).
  - **Several threads:** "the existing chat thread" is singular, but `threads` holds many (`db.rs:42`, `api.rs:56`).
  - **Opportunities:** their statuses (`db.rs:53`) have no mapping, yet `weekly_review` reads them (`sched.rs:379-384`).
  - **Other artifacts:** post cards, SVG creatives and pending approvals are not covered.
- **Resolution:** Add a mapping table with one rule per job state and artifact type.
  - Link migrated issues to the original job via `jobs.issue_id` instead of copying output.
  - Don't create inbox items for migrated history.
  - Say explicitly that scoring is retired, or keep it.

### M8. Publishing a deliverable can't go through the existing action as claimed
- **Lens:** codebase-details, implementation-readiness, zoom-out
- **Section:** §2.8
- **Problem:**
  - Actions only know `creative_job_id`, which resolves to `data/jobs/<id>/creative.png` (`actions.rs:110-112`, `actions.rs:133`).
  - Only LinkedIn attaches an image (`actions.rs:76-78`, `api.rs:589`), and no platform supports video.
  - LinkedIn and X aren't connected yet (audit finding 5).
- **Resolution:**
  - Add a `deliverable_id` column on `actions`, extend `post_call`, and keep the executor's validation.
  - Phase 1 offers "download, or attach a PNG to LinkedIn".
  - Video posting stays unsupported until one real Composio video post is confirmed, and the fake composio covers it in e2e.

### M9. The `workspace` and `workspace_web` profiles differ only in name, and the threat model is unstated
- **Lens:** design, comprehension
- **Section:** §2.4, §2.5
- **Problem:** `workspace` denies WebFetch but has Bash with full network, so `curl` and `pip` reach the internet anyway. Any injected content can leak the workspace, including private repository code. "Confined to the workspace" suggests Claude Code limits Bash to a folder; it doesn't. Only bwrap confines it.
- **Resolution:**
  - `workspace` gets egress only to the model API host, through the B1 proxy. `workspace_web` gets general egress minus local ranges.
  - Add a threat-model sentence: "assume every tool-profile run is hostile once it reads external text; everything in its reach may leak."

### M10. No disk, memory or CPU limits
- **Lens:** design
- **Section:** §2.5, §2.7
- **Problem:** An agent can fill the partition that holds `posd.db`, which causes SQLite write failures and breaks the queue. A render can also use up all the RAM.
- **Resolution:**
  - The daemon wraps bwrap in `systemd-run --user --scope -p MemoryMax=... -p CPUQuota=...`.
  - Check free space and a size limit per workspace before each run, and fail with a clear message when either is exceeded.

### M11. The riskiest assumptions haven't been spiked
- **Lens:** zoom-out, design, codebase-details
- **Section:** §2.5, §2.6, §4
- **Problem:** Several assumptions are unverified:
  - that `--setting-sources project` loads `<cwd>/.claude/skills` in the installed CLI (2.1.33x), and what else it loads;
  - that login works with a separate config directory or token;
  - that binding `~/.claude.json` as a single file survives Claude rewriting it by rename;
  - that headless Chromium (needs `/dev/shm`, fonts, GPU fallback), kokoro and ffmpeg run under bwrap.
- **Resolution:** Before any UI work, run one real skill end to end with `claude -p` inside the proposed bwrap command until it produces an MP4. Record what had to be bound. Make the spike's result a precondition for approving the spec.

### M12. OpenCode in "the same sandbox" can't authenticate and isn't specified enough to build
- **Lens:** design, codebase-details, comprehension, zoom-out
- **Section:** §2.9, §4
- **Problem:**
  - **Login hidden:** OpenCode's login and config live in `~/.local/share/opencode`, `~/.config/opencode` and probably `~/.cache/opencode`, all hidden by §2.5. `opencode.db` also holds every past OpenCode session.
  - **Permissions:** OpenCode's permission patterns can't scope edit and bash by path; only bwrap can.
  - **Tool list:** it comes from a config agent (`runner.rs:268-269`), not from Rust arguments.
  - **Steps and cost:** `steps_from_transcript` parses Claude events only (`runner.rs:67-87`), and `parse_opencode` never sets `cost_usd` (`runner.rs:272-296`).
  - **Phase 1 scope:** what OpenCode agents can do in phase 1 is undefined.
- **Resolution:** Defer OpenCode tool profiles until a need exists; nobody has asked for them. Until then, OpenCode agents get the `none` profile only. When the feature comes back:
  - a daemon-owned `XDG_DATA_HOME` and `XDG_CACHE_HOME` holding a copied, dedicated credential;
  - the three agent JSON configs written into the spec;
  - bwrap stated as the enforcement;
  - missing steps and cost accepted or scheduled;
  - a separate spike.

### M13. Chatting with an agent other than the Chief of staff is undefined
- **Lens:** codebase-details, implementation-readiness, comprehension, zoom-out
- **Section:** §3 Chat, §1 Agent
- **Problem:**
  - `chat::prompt` always injects goals, memory, the latest brief and allowed reads (`chat.rs:126-160`).
  - `chat` jobs never have tools (`runner.rs:21`).
  - Threads have no agent column (`db.rs:42`).
  - Workspaces are keyed by issue, but chat has no issue.
  - "N steps", "links to issues the agent created" and agent follow-up chips are undefined.
- **Resolution:** Keep chat with the Chief of staff only, with no tools, as today. Tool agents work only through issues that the Chief of staff proposes.
  - The new proposal variant `{title, description, agent_slug}` goes into the strict `Proposal` enum (`chat.rs:11-19`, `deny_unknown_fields`).
  - Accepting it reuses the claim-first `accept` (`api.rs:769-787`).

### M14. The local-tool bind list has three sources and no validation
- **Lens:** comprehension, implementation-readiness, codebase-details, design
- **Section:** §2.6
- **Problem:** The spec names three sources: "the path given in the agent's instructions", "per agent in its settings (phase 2)", and "a setting (phase 1)". It gives no key, format, or global-vs-per-agent scope. Most of these tools live under `$HOME` (venvs, `~/.local/bin`, nvm), which §2.5 hides. The setting is user input, so it is a trust boundary.
- **Resolution:**
  - Use one source of truth: an `agent_binds` JSON list of absolute paths, global in phase 1 and per agent later.
  - Validate in Rust: the path is absolute and exists, isn't `$HOME` itself, and isn't under `~/.ssh`, `~/.claude`, `~/.composio`, `~/.config` or the data dir.
  - Bind read-only only.

### M15. The spec copies a team issue tracker that a single-user tool doesn't need
- **Lens:** zoom-out
- **Section:** §1, §3, `DESIGN.md` principle 1
- **Problem:**
  - **Team features:** 7 statuses, 5 priorities, labels, parent issues and due dates; Squads, Members (listed twice, although §7 excludes multi-user), API tokens and Analytics; Workflows, Properties, Quick actions and Messaging; Inbox snooze; wakeup chains.
  - **Motivation:** the stated reason is matching the captured reference app, not the author's needs.
  - **Duplicate storage:** `run` comments duplicate `jobs.output`, and `status` comments duplicate `events` (`db.rs:33`). Deliverables could be read from `outputs/`, and inbox items could be a query, as `sched::inbox_count` is today.
- **Resolution:**
  - Issue fields: title, description, status (todo, running, review, done, failed) and assignee.
  - Cut Squads, Members, Analytics, API tokens, snooze, wakeups, and Settings pages that don't hold existing settings.
  - Add a table only for comment text. Build the timeline from `jobs`, `events` and the stored deliverables.

### M16. The acceptance gate isn't testable: the captures sit in a scratchpad, and no tests are listed
- **Lens:** implementation-readiness, zoom-out, comprehension
- **Section:** §4, `DESIGN.md:12`
- **Problem:**
  - **Captures:** each phase must pass "a screenshot comparison against the captures", but the captures live in a session scratchpad that cleanup can wipe. No tool or tolerance is given.
  - **No tests:** none are listed, and the e2e fake (`dashboard/e2e/fakes/claude`) doesn't cover `agent_run`.
  - **bwrap in tests:** whether test machines have bwrap is not addressed.
  - **Existing tests:** the spec doesn't say which of the existing tests in `tests/app.e2e.ts` (Jobs, G then J, scoring with U, departments) are rewritten or removed.
- **Resolution:**
  - Commit the captures (licence permitting) or drop the screenshot gate. Gate on `cargo test` and `npm run e2e`.
  - Extend the e2e fake with a deliverable marker (writes `outputs/test.png`), and a failure case that returns `is_error:true` with `subtype:success`.
  - Add a `POS_BWRAP` override.
  - List the acceptance cases:
    - private context plus a tool profile is refused;
    - a run creates a deliverable and a review item;
    - a failed run records its outcome;
    - symlinks in `outputs/` are ignored;
    - the profile argument table is fixed;
    - the bwrap arguments hide `$HOME` and the data dir;
    - the migration runs twice without changes.

### M17. The fate of existing pages in phase 1 is undefined
- **Lens:** implementation-readiness, comprehension
- **Section:** §3, §4
- **Problem:**
  - **Existing pages:** the spec doesn't say what happens to Jobs, Timeline, Opportunities, Inbox scoring, Overview and "Needs you".
  - **Settings:** the phase 1 rail shows Settings, but Settings pages are phase 3.
  - **Accounts:** Composio accounts move to Settings, so their home in phases 1 and 2 is unclear.
  - **Navigation:** Map is "reached from the rail", but the rail is Work, Team, Chat, Auto. Docs have no place in the navigation.
  - **Manual:** the `docs/manual.md` update that CLAUDE.md requires isn't named.
- **Resolution:** Add a table for phase 1 pages (keep, hide or redirect). Say where accounts live until phase 3, fix the rail list, and name the manual update.

### M18. "Run only" autopilots have no issue, so they have no workspace or results location
- **Lens:** comprehension
- **Section:** §1 Autopilot, §1 Run, §2.2, §6
- **Problem:** A run is defined as "an agent on an issue", and the workspace path comes from the issue id. A run-only autopilot has neither, so it has nowhere to put deliverables and no timeline.
- **Resolution:** Have every autopilot run create or reuse an issue (it can be hidden). Or define a workspace, results path and inbox behaviour for runs with no issue.

### M19. Tool agents get none of the author's positioning
- **Lens:** zoom-out
- **Section:** §2.3, §1 Agent
- **Problem:** Private context is off for every tool agent, so video and image agents never see the Sponsrs / The Influencers Lab / technical-founder positioning held in memory. That risks the same generic output the audit complains about in finding 6.
- **Resolution:** Give tool agents only the "Public profile" section of goals, the way research does today (`section(goals, "Public profile")`, `sched.rs:392`). Or have the Chief of staff write the needed positioning into the issue description. Keep this consistent with the B5 taint rules.

---

## Minor

1. **Reverse injection into the Chief of staff (§2.3; design).** Tool-agent `run` comments are written after reading web pages, and the private Chief of staff reads them. A `memory` proposal could plant injected text that persists. Wrap tool-agent output in the same "treat as data" marker `chat.rs:110` uses, and show the source on memory proposal cards.
2. **The startup bwrap check is too weak (§2.5; design, implementation-readiness).** Checking that the binary exists isn't enough, because user namespaces or SELinux can block it. Run a real sandboxed `true` plus the B1 and B6 canaries at startup, and again after a failure. Define what happens to saved agents whose profile becomes unavailable. (bwrap is at `/usr/bin/bwrap` on this host.)
3. **No workspace cleanup (§2.2, §7; design).** Workspaces and `pos/*` branches pile up, and videos will grow disk use without limit. Prune them N days after an issue becomes `done` or `cancelled`, keeping the deliverable copies.
4. **Not enough WebSocket and event data for live run nodes and pills (§3 Map, §6; codebase-details).** The WebSocket sends only `{"type":"changed"}` (`api.rs:1013-1027`), and live text goes out only for chat (`main.rs:249`). `events` has only `job_id` (`db.rs:33-34`). Add `events.issue_id`, and say whether the UI refetches `/api/events` or receives a richer payload.
5. **Bash and Skill steps show empty details (§3; codebase-details).** The step summary reads only `query`, `url`, `file_path`, `pattern` and `path` (`runner.rs:78`). Add `command` and `skill`.
6. **Finding 3 remains in Chief-of-staff chat (§2.3; codebase-details, zoom-out).** The 3,000-character cap at `chat.rs:110` is untouched. Raise it now. The 30 / 4,000 / 15,000 caps in §2.3 can shrink to one stated cap.
7. **"Plain-language error" needs a mapping (§2.7; implementation-readiness).** Specify it, starting with the M5 `is_error` rule at `main.rs:282-289`.
8. **Issue id vs key (§1, §2.2; comprehension, implementation-readiness).** The path uses `<id>` and the branch uses `<issue-key>`. State that the id is the internal integer, how the key prefix is set, and validate keys against `^POS-\d+$`.
9. **Agent identity (§1 Agent; implementation-readiness).** Define @mention slugs, name uniqueness, and whether the built-in Chief of staff can be edited or deleted.
10. **Inbox item lifecycle (§1 Inbox; implementation-readiness).** Define when `mention` and `done` items are created and how snooze wakes up, unless snooze is cut per M15.
11. **Undefined UI terms (§3; comprehension).** Define or drop each of these:
    - agent status, description and tasks;
    - the views My work, Working and Subscribed;
    - My agents and Members;
    - the Settings items Code, Messaging, Workflows, Properties and Quick actions;
    - the Map pills request, messaging and asking;
    - "Timeline" (§6): the issue timeline or a global log?
    - "research and deliverable summaries" (§2.3).
12. **Assignee type (§1; comprehension).** Issues can be "assigned to a squad", but the assignee is "an agent or you". Fix this, or drop squads per M15.
13. **Autopilot fields don't match the dialog (§1 vs §3 Auto; comprehension).** Use one set of field names, and define "finishes" for wakeups.
14. **Chief-of-staff reads (§6, §2.3; comprehension).** Add one sentence saying v2 reads are Composio actions run by the daemon, not agent tools, link the v2 spec, and say how "connected-account names" are computed (reuse `main.rs:186`).
15. **DESIGN.md colours (comprehension).** A violet selection outline reuses the review/waiting state colour, which breaks the doc's "colour means state" rule; use `ring`. Also say how the theme is chosen before Appearance settings arrive in phase 3.
16. **Reuse what already exists (codebase-details).**
    - Build Map on the existing canvas: `dashboard/src/pages/Overview.tsx` plus `components/ai-elements/{canvas,node,edge}.tsx` on `@xyflow`.
    - "Approval" inbox items should read the existing proposals and actions tables (`api.rs:457`, `api.rs:769`), not copy them.

---

## Severity breakdown

| Severity | Count |
| --- | --- |
| Blocker | 10 |
| Major | 19 |
| Minor | 16 |

**Suggested order of work:**

1. Ship audit fixes 1, 2, 3, 6 and 7 via egm-lite.
2. Run the bwrap and skill spike (M11).
3. Rewrite §2.5 as a fixed argument table with network isolation and a separate credential home (B1, B2, B6), and add workspace hygiene (B4, B7).
4. Re-scope phase 1 to a sandboxed studio job on the existing UI (B8).
5. Re-run this review on the revised spec.
