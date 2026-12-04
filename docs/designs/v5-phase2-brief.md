# v5 phase 2 brainstorm brief — automation

* **Status:** Brainstorm. Draft spec next (`v5-phase2.md`), then review.
* **Author's ask:** from the roadmap in `v5-agent-workspace.md` §4: autopilots, the per-run `pos`
  CLI, Projects, the web profile, @mentions, run caps, and the supporting screens.
* **Success test (unchanged from v1):** after several days away the author comes back to a short
  summary and a few items worth approving, not a pile of output.

## What exists (phase 1, built)

Issues, agents (none/workspace profiles on both engines), `agent_run`, the Work/Team pages, live
steps, the chat's `create_issue` card, the old scheduler (`every.<kind>` in days + a Rust-built
prompt per kind), approvals for posts, and the studio's sandbox (Claude settings or bwrap+proxy).

## What phase 2 must add, in the roadmap's order

1. **Autopilots** replace the scheduler department by department. An autopilot is a saved,
   author-editable schedule that runs one agent on one recurring brief. It pauses itself after 5
   failed runs in a row, and that pause is visible in the Inbox.
2. **A `pos` CLI for agents**, so an agent can act on its own issue: comment, set status, attach a
   file. It authenticates with a **per-run token**: random, stored hashed, bound to one job, issue
   and agent, dead when the run ends, allowed only on that issue. Agents never act as the author.
3. **Projects**: repositories as local clones that have no remote, with hooks off.
4. **The `web` profile**: an agent that may search and fetch, never combined with private context.
5. **@mentions, run caps and wakeups** on top of autopilots.
6. **Supporting screens**: a server-paged issue table and board, rebindable shortcuts, Views,
   labels, Skills create/import, Runtimes; opportunities become issues.
7. **The versioned migration mechanism**, before anything rewrites data (schema_version, an online
   backup to an absolute path, a version check before `migrate()`).

## Decisions to settle in the draft

* **Autopilot shape.** Reuse the existing job kinds (brief, research, drafts, eng_review, …) and
  their Rust-built prompts, or route autopilots through agents? Recommendation: a new
  `autopilots` table holds {kind, agent_id (nullable), cadence, enabled, next_at, fail_streak};
  the scheduler keeps building the prompt in Rust and enqueues `source='auto'` as today, so phase 1
  behaviour and budgets carry over. An autopilot with an agent runs `agent_run` instead and opens
  an issue; one without keeps the legacy kind. The fail streak pauses at 5.
* **Where autopilot runs land.** Legacy kinds stay in Jobs/Timeline (not Work). Agent autopilots
  open issues. This avoids flooding Work with briefs.
* **The CLI's channel.** The workspace sandbox deliberately cannot reach the daemon API (v4.6).
  Recommendation: the daemon listens on a unix socket inside the run's folder
  (`<cache>/studio/<job>/pos.sock`, 0660), the CLI (`pos issue comment|status|attach`) connects to
  it, and the token file in the workspace authenticates. Claude sandbox and bwrap both allow unix
  sockets within the workspace (proven in v4.6); no HTTP port is opened.
* **Token rules.** 32 random bytes, sha256 stored, scoped to (job, issue, agent), checked against
  the live run, revoked at finish/cancel/crash; every call writes an issue event. The CLI refuses
  a token when a marker file says it is a nested session (no escalation).
* **Migration first.** Phase 2 begins with `schema_version` + a backup, so later slices can rewrite
  rows safely (labels, views, autopilot renames).
* **Scope cut.** Build 2.1 (autopilots) and 2.2 (CLI) first; Projects, web, mentions, caps, and
  the screens follow in their own small specs, each with its own review.

## Open questions for the author

* Autopilot cadence UI: keep "every N days" or allow cron-like times? Recommendation: keep days +
  an hour, same as today.
* Should an agent autopilot open an issue every run (noisy) or only when its reply is non-empty?
  Recommendation: a new issue per run, capped by `daily_auto_budget`, and the run may close it.
* Token lifetime on crash: fail closed (revoke) rather than resume.
