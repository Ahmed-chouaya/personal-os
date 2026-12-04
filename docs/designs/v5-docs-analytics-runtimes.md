# v5 phase 3: Docs, Analytics and Runtimes

* **Status:** Built 2026-12-04. Both reviews resolved. `cargo test` 99, `npm run e2e` 30.
* **Why:** the roadmap's remaining read-mostly surfaces. Docs makes the manual, goals and memory
  reachable without Settings; Analytics answers "what did the system do and cost"; Runtimes shows
  which engines and sandbox the daemon can actually use before a run fails.

## 1. Docs

* `GET /docs` → `[{name, title, editable, updated_at, size}]` for **goals**, **memory** and
  **manual** only (an allowlist, never a directory scan).
* The name maps to an enum (`Goals|Memory|Manual`); the path is built from the enum, never from the
  segment, so `..%2F` cannot escape. `GET /docs/{name}` → `{name,title,editable,text}`; goals and
  memory are edited through the existing `PUT /files/{name}` (200 KB), **manual has no edit path**
  (the page hides Edit; `/files` is untouched).
* Reads use `symlink_metadata` and refuse a symlink; a missing or zero-byte goals/memory is empty.
* New page `#/docs` (added to Help › System and the palette): a list, a Markdown reading view, and
  for goals/memory an **Edit** toggle (textarea + Save, unsaved-changes warning on navigation).
  The manual is the compiled `include_str!` text (no mtime; `updated_at: null`), so it always
  matches the build.
* Rendered with the existing **`SafeResponse`** (`Streamdown` with `skipHtml`, no images) — not
  plain ReactMarkdown. The manual is the default selection.
* The body is fetched with `api()` once per selected name (never on the live tick, which would
  clobber the textarea); only the list is tick-driven. Switching with unsaved edits asks
  `confirm('Discard your unsaved changes?')`, the same pattern Settings already uses.
* Both page lists change together: `SYSTEM` (palette/Help) **and** Help's items, plus the manual.

## 2. Analytics

`GET /analytics?days=7|30|90` (default 30, clamped):

* `days`: zero-filled local-day buckets `{date, runs, succeeded, failed, cost}` from jobs whose
  `finished_at` (else `started_at`, else `created_at`) falls in the range; `runs` counts terminal
  jobs, `succeeded`/`failed` count states, `cost` sums `cost_usd`.
* `kinds`: `{kind, runs, cost}` for the range; `agents`: `{agent_id, name, runs, succeeded, failed,
  cost}` joined from `agents` (deleted agents appear as "removed agent").
* `totals`: `{runs, succeeded, failed, cost, issues_opened, issues_done}` (`issues_done` by
  `updated_at` and labelled "by last update" in the UI because there is no status history).
* **No migration.** A plain `jobs(finished_at)` index cannot serve a `COALESCE` range, so it is not
  added; the window is bounded to 90 local days and the scan is over that window only. (A later
  `(state, finished_at)` index can be its own step if it is ever needed.)
* Exact definitions: `days ∈ {7,30,90}`, anything else 30; the window is **today and the previous
  `days−1` local days**, starting at `sched::local_midnight` (never `now − n×86400`, which breaks on
  DST); bounds are epoch integers computed in Rust and bound to one SQL scan; the day buckets are
  zero-filled in Rust with `chrono::Local`.
* `runs = succeeded + failed + cancelled`; each bucket and the totals carry all four. `cost` is
  `COALESCE(sum(cost_usd),0)`.
* `agents` covers only `kind='agent_run' AND agent_id IS NOT NULL`, `LEFT JOIN agents`,
  `COALESCE(name,'removed agent')`; chat/task/studio jobs have no agent and are not fake entries.
* `issues_opened` = created in the window; `issues_done` = **now** `done` and `updated_at` in the
  window, labelled "Issues now done, last updated in range". Totals cover the same window.
* The page fetches with the selector (not the live tick), so a streaming run does not re-run the
  aggregates.
* New page `#/analytics` (Help › System and palette): 7/30/90 selector, four totals, a CSS bar chart
  of runs per day (success and failure stacked, no chart dependency), a per-kind table and a
  per-agent table; a note when there is nothing yet.
* Costs are shown as "API price if billed; your subscription covers it" like the job page.

## 3. Runtimes

* `GET /api/runtimes` is **cached and free**: it reads the in-memory catalog `Option` without
  probing (the first probe can take 40-70 s) and reports "never probed" when it is None.
  * `claude`/`opencode`: the configured binary (`None` → "not configured"), `--version` cached from
    the last recheck, `ok`/`error`;
  * `models`: engine counts and the last probe time, no raw stderr (whitelisted reasons only);
  * `sandbox`: `enabled` (`POS_SANDBOX`), `probe` (`not run`|`ok`|reason) from a **real smoke test**,
    the exact `POS_BWRAP`/`POS_SOCAT` paths the runner resolves, and whether they exist;
  * `data`: folder and free bytes (`None` → "unknown").
* `POST /api/runtimes/recheck` does the real work: the sandbox smoke test (a minimal bwrap run with
  namespaces, through `/usr/bin/timeout 5`, `env_clear`, stdin null) and `catalog(true)`. The page
  shows a busy state. The existing in-app canary is **not** claimed as tested: the snapshot says
  "not checked by a run yet" until a run sets it.
* Version probing: `spawn_blocking`, `/usr/bin/timeout 5 <bin> --version`, `stdin(null)`,
  `env_clear` + `PATH`, stdout read through `take(200)` characters; exit 0 with non-empty output is
  ok, anything else is `ok:false` with "timed out" or "could not run" (never raw stderr).
* Settings gains **Runtimes** (after General): six totals (runs, succeeded, failed, cancelled, cost,
  and the sandbox probe) and **Check again**; failures say what to install.

## Data and migration

* **No migration and no setting change.** The theme/skill files are the only writes in the other
  batch.

## Failure modes

| Case | Behaviour |
| --- | --- |
| docs name not in the allowlist | 404 |
| manual `PUT` | 400 "the manual is read-only" |
| goals/memory over 200 KB | 400 (existing cap) |
| no jobs in range | empty chart with "Nothing finished in this range." |
| claude/opencode missing | `ok: false` with the binary name and error, the page still loads |
| `--version` hangs | the 3 s timeout kills it; `ok: false` |
| recheck fails | the snapshot shows the reason; nothing crashes |
| days outside 7/30/90 | clamped |

## Tests

**`cargo test`**
* docs allowlist: goals/memory/manual only; a traversal name is refused; manual is not writable.
* analytics: zero-filled days, terminal-only runs, cost sum, kinds, agents (including a deleted
  agent), the 90-day clamp, issues_done by updated_at; empty range returns zeros.
* runtimes: version parsing and the timeout path (fake binary script), missing binary, sandbox
  snapshot shape.
* The analytics aggregate matches a hand-computed fixture across a DST-free window; 8 days → 30.
* Runtimes: version parsing (fake `--version` script that prints a version, hangs, exits 1, prints
  10 MB) never blocks or OOMs; the sandbox probe reports the bwrap exit; a missing binary is a row,
  not an error.

**`npm run e2e`**
* Docs: open Docs, the manual renders, edit goals, save, reload and see it; the manual has no Edit.
* Analytics: after the suite's runs, open Analytics and see totals and at least one bar/kind row;
  switch 7/30/90.
* Runtimes: open Settings › Runtimes, see Claude and OpenCode rows (the fakes gain `--version`),
  and Check again leaves the page working.

## Security notes

* Docs reads only three fixed names; the existing file writer is reused and the manual is refused.
  Markdown is rendered without raw HTML.
* Analytics is read-only SQL with bound bounds; no user string is concatenated.
* Runtimes executes only the configured binaries with the fixed `--version` argument, through
  `/usr/bin/timeout`, `env_clear`, never a shell, reads at most 200 characters, and shows no
  environment or token (only a version-shaped line). The sandbox probe is a real bwrap run; the
  page never claims a canary it did not run.
* Migration v6 is one index, additive, no backup.

## Out of scope

A docs editor beyond goals/memory, charts from a library, historical issue-status analytics,
per-model token analytics, remote runtime health checks, and scheduling from the Runtimes page.
