# v5 phase 2 close-out: wakeups (scheduled agent runs)

* **Status:** Built 2026-12-04. Both reviews resolved (the time gate is in the INSERT, the claim
  clears it, the cap uses `COALESCE(started_at, created_at)`, and a brief fingerprint fails a
  scheduled run closed after an edit). `cargo test` 98, `npm run e2e` 29.
* **Why:** the last phase-2 item. An issue can run now, but not at a chosen time (tonight, Monday
  morning, after a meeting). The durable queue and the worker already exist; this adds a time gate.

## Scope

* Schedule **one** run on an issue for a future local time, then cancel it. No recurrence.
* Migration **v5** (additive): `jobs.not_before INTEGER` (NULL = due now), also in v1's baseline,
  created with `add_column` (v5 `Step::Fn`, `data: false`) so a legacy v0 file cannot abort.

## Data and behaviour

* `not_before` is an epoch-second lower bound on the run. `NULL` means due now, so every existing
  path is unchanged.
* **All three worker pick strings go through one `due_sql(now)`**: the rate-limited
  `state='queued' AND model LIKE '%/%'` query, the usage-gated `source='user'` query and the
  ungated one. `pick_cond` takes `now` (String, `not_before IS NULL OR not_before <= ?`) and its
  existing test asserts the new condition. The worker polls every **3 s** (the scheduler is the
  60 s loop), so a due job starts on the next pass without a timer.
* **`wake_at` goes into the INSERT** in `enqueue_run_as` (`not_before` is a new argument), never a
  follow-up UPDATE: the worker holds its own connection, so an UPDATE after the INSERT could race
  and start the run immediately. The entry stays one function; `enqueue_run` passes `None`.
* **At most one queue entry per issue** stays: scheduling while a run is queued/running is refused
  (409). Closed issues are refused at enqueue and re-checked at pickup (the existing rule).
* **The edit gate:** `PUT /agents/{id}` currently refuses while a run is queued or running. A run
  scheduled 90 days out must not freeze the agent, so that refusal counts **due** jobs only
  (`running`, or queued with `not_before` null/past). A scheduled run uses the issue and agent
  **as they are when it starts** for instructions/skills/brief; the enqueue snapshot still fixes
  model, effort, profile, private flag and caps. Say this in the manual.
* **Cancel** (`POST /jobs/{id}/cancel`) leaves the issue untouched: the run never started, so
  `prev_status` is null and there is nothing to restore. The spec does **not** touch `cancel`.
* **Caps** are counted at scheduling in the enqueue's rolling 24 h window and are **not** re-checked
  when the run fires (it was already paid for at enqueue). State it; do not add a pickup check.

## Payload changes (exact)

* `db::Job`: `pub not_before: Option<i64>` appended to `JOB_COLS` **and `row_job` index 35**;
  `dashboard/src/api.ts` `Job` gains `not_before: number | null`.
* `ISSUE_SELECT` appends two subselects **after** the current 14 columns: index 14
  `scheduled_for` (the queued agent_run's `not_before`, only when `> now`) and index 15
  `scheduled_job_id`; `Issue` gains `scheduled_for: Option<i64>` and
  `scheduled_job_id: Option<i64>`; `row_issue` reads 14/15. (Do not insert columns mid-list:
  `run_state`/`last_run_id` are positional.)
* `POST /issues/{id}/run` keeps its `{job_id}` response and accepts an **optional** body (the
  endpoint reads `Bytes` like `update_issue`, so the existing no-body callers keep working):
  `{wake_at?: integer}`; absent/empty = now. `wake_at` must be an integer, `>= now + 60`,
  `<= now + 90 days`, else 400 naming the range.
* `GET /status` is unchanged (`queued` is not read by the dashboard; the scheduler's busy gate is
  `source='auto'` only and can never see a scheduled user job). No `scheduled` field.
* **Running is due-only:** `issue_counts`, `IssueFilter`'s `run` clause and the Work dot use
  `state='running' OR (state='queued' AND (not_before IS NULL OR not_before <= now))`. A scheduled
  run does not inflate the Running count or appear in the Running filter.
* Copy: `issues::enqueue_run_as`'s "A run is already queued" reads "A run is scheduled for this
  issue; cancel it first" when that queued job's `not_before` is in the future; Work's "run queued"
  badge reads "scheduled for <time>" from `scheduled_for`. `parts.rs` `JobTrace` says "Scheduled …
  it starts at <time>" instead of "Queued … after the current job."

## Work page and Jobs

* **Issue page:** next to Run, **Run later…** opens a `datetime-local` input (default tomorrow
  09:00 local, minute granularity). Saving posts `wake_at`; the page shows **Scheduled for <local
  time>** with **Cancel** (the `scheduled_job_id`) while `scheduled_for` is set; Run is disabled
  then. The Activity shows a "Scheduled for …" row.
* **Jobs page:** a **Scheduled** group above Queued. All four touch points change together: the
  `queue` array, `ordered` (keyboard navigation), `inTab`/`deptCount` (a scheduled job must not be
  counted in a tab where it is not shown) and the empty check ("Nothing running or waiting." must
  account for a scheduled-only queue). The row's Cancel calls `stopPropagation` so it does not
  select the job.
* **Counts:** the sidebar's Running and the Work dot are due-only (above); the total "queued" in the
  Jobs department counts a scheduled job in the Scheduled group.

## Failure modes

| Case | Behaviour |
| --- | --- |
| wake_at too soon/too far/non-integer | 400 naming the range; nothing queued |
| issue already has a run queued/running | 409, unchanged |
| closed issue | 409 (and pickup re-checks) |
| scheduled job survives a restart | still queued, still due at its time |
| cancel a scheduled run | the job is cancelled; the issue is untouched |
| clock/DST | absolute epoch; the UI formats local time |
| wanted a different time | cancel, then schedule again |
| agent edited before the run | instructions/skills apply as of the start; model/profile are the enqueue snapshot |

## Tests

**`cargo test`**
* v5 on a **v4 file and a legacy v0-with-tables file**: exactly one `not_before` column (add_column
  is idempotent), no abort; fresh file has it; `mem()` has it.
* Future vs due selection through `due_sql` for all three pick conditions; the existing
  `pick_cond` test is updated; a scheduled job is not picked early under a rate limit.
* `enqueue_run_as` with `not_before` writes it in the INSERT; caps count it at scheduling.
* Cancel of a queued scheduled job leaves the issue status unchanged; `recover` keeps it queued.
* Bounds helper: now+59 / +60 / +90d / +90d+1, and a non-integer.
* `update_agent` is allowed while the only queued run is in the future; refused while one is due.
* Running counts (issue_counts + the filter) ignore a future job.

**`npm run e2e`**
* Run later: fill **now + 5 minutes** (not one, to avoid the 60 s floor and a rollover during the
  test), save, assert the badge and `GET /issues/{id}.scheduled_for`/`scheduled_job_id`, see it in
  Jobs › Scheduled (not Queued/Running), cancel before it can fire, assert no run happened and the
  issue is back. No "it did not run" claim without cancelling first.
* A past time typed into the input is refused with the range message and nothing is queued.

## Manual

Update: the issue page controls (Run later/Scheduled/Cancel), the agent-edit note (a future run does
not block edits; the run reads the agent at start), the caps note (scheduled runs count when
scheduled), and the Jobs groups. `CLAUDE.md`'s stage line and counts at the end.

## Security notes

* Scheduling changes **when**, not the enqueue rules: the same entry, taint predicate, canary,
  profile/snapshot and caps decide whether the run may exist; the time gate only delays pickup.
* The bound is enforced in Rust on an integer epoch; the input control is not trusted.
* A scheduled run re-checks the issue at pickup (closed → cancelled; private taint → refused), as
  every queued run already does.
* Migration v5 is additive (`data: false`), so no backup; one nullable column.

## Out of scope

Recurring schedules, cron, per-issue queues, editor time zones other than the browser's, reminders,
and scheduling an autopilot.
