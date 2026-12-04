# v5 phase 2 follow-up: Projects (draft 2, integration-resolved)

* **Status:** Built 2026-12-04. Integration and security reviews resolved. `cargo test` 83, `npm
  run e2e` 25.
* **One decision first:** a project review **is an `agent_run`** on a `workspace` agent whose issue
  carries the project. The old agentless `eng_review` path keeps running exactly as today and is
  never given a project (it reads the live `.git`, which this feature must not do).

## Scope

* Register a project (a folder under `projects_root`, or a GitHub URL), see it, refresh, remove.
* An issue can carry a project; its run gets a **sanitized checkout** in `repo/`.
* The `eng_review` autopilot may carry a project **only with an agent** (then it opens issues).
* An agent hands back a `patch.diff` (nothing pushes); opportunities promote into issues.

## Data (migration v3)

```sql
CREATE TABLE IF NOT EXISTS projects(
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  slug TEXT NOT NULL UNIQUE,        -- issues::valid_slug (2–32, no leading/trailing -)
  name TEXT NOT NULL,
  source TEXT NOT NULL,             -- an absolute path under projects_root, or https://…
  kind TEXT NOT NULL DEFAULT 'local', -- local | github (derived from source, never edited)
  default_branch TEXT,              -- NULL = the mirror's HEAD
  last_snapshot_at INTEGER,
  created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL);
-- jobs:      ADD COLUMN project_id INTEGER   (copied at enqueue, like profile/private_context)
-- issues:    ADD COLUMN project_id INTEGER
-- issues:    ADD COLUMN opportunity_id INTEGER (the reverse of opportunities.issue_id)
-- autopilots: ADD COLUMN project_id INTEGER
```

* **Fresh installs include v3.** The migration doctrine becomes explicit: each additive step also
  extends v1's baseline (`SCHEMA` + the `add_column` list), so a new database has everything and
  jumps to `TARGET`; existing databases still run v3. `mem()` runs v1–v3. A test opens a v2 file,
  migrates, and opens a fresh file, asserting the same columns.
* **v3 is schema-only** (additive `CREATE`/`ADD COLUMN`), so it declares `data: false` and takes no
  backup. The unused `data` flag in `open_owner` is implemented anyway: any step marked `data: true`
  takes the backup that exists today (`VACUUM INTO`). The spec's earlier "v3 takes a backup" claim
  is dropped.
* `kind` is derived from `source` (a URL → `github`, a path → `local`); `default_branch` NULL means
  HEAD; `last_snapshot_at` is project-level, set on each snapshot; deleting a project removes its
  mirror folder.

## Snapshots (sanitized checkout, not the live repo)

* **Every source gets a daemon-owned bare mirror** at `<data>/projects/<slug>.git` — a local path
  is cloned too, never used in place, so the author's own `.git/config` (credential helpers,
  `url.*.insteadOf`, `tar.*.command`, fsmonitor) is never parsed by git in this feature.
  **Refresh** (`POST /projects/{id}/refresh`): `git clone --bare --depth 1 --single-branch` into
  `<slug>.tmp`, verify, atomic rename; `GIT_ALLOW_PROTOCOL=https` (local sources clone with
  `protocol.file.allow=always` and a canonical path), `-c protocol.ext.allow=never`,
  `http.followRedirects=false`, a hard timeout and process-group kill, serialized by a `refreshing`
  column, on a spawned task with its own connection — never under the API's DB mutex. A run never
  refreshes, never sees the mirror, and the mirror is never a cwd or a bind.
* **The checkout.** For a run with `jobs.project_id`, `studio::prepare` (after `remove(&ws)`, before
  attachments) runs `projects::snapshot`:
  * Resolve first: `git -C mirror rev-parse --verify --quiet "refs/heads/<branch>^{commit}"` (or the
    mirror's HEAD) → a **SHA**; git is only ever given that SHA, never a client string.
  * **Caps before anything is written:** `git -C mirror ls-tree -r -l <sha>` gives the entry count
    and the summed size; over 20,000 files or 500 MB, the run is refused with the count and the
    workspace is cleaned (the worker's existing error branch). The clone is `--depth 1` and a
    size/time budget aborts and removes a partial checkout.
  * `git clone --no-hardlinks --single-branch <mirror> repo/`, checkout the SHA, then only the
    daemon's own sanitizing: `git -C repo remote remove origin`, `core.hooksPath=/dev/null`, and
    `.git/config` rewritten with no remote, no credential helper, `protocol.ext/file` disabled.
    No submodules. The result is a normal working tree with a **local-only `.git`**, so `git diff`
    works and `patch.diff` is producible.
  * The snapshot is the **committed tree of that SHA** (uncommitted work is invisible, by design);
    untracked files (usually `.env`) are absent by construction. A preflight scan of the checkout
    for likely secrets (AWS/GitHub/OpenAI/Slack prefixes, `-----BEGIN`) writes a "N files look like
    they hold secrets" job event before the agent starts, so the author can cancel. LFS content is
    not fetched (pointer files); LFS repos are not reviewable in this slice.
  * The SHA is stored (`projects.last_sha`) and named in the brief and the issue, so a returned
    patch is against a known tree.
* **The brief** (`issues::brief`) gains, for workspace runs with a project: "`repo/` is a
  disposable checkout of project <name> at <branch>; edit it freely, write your patch to
  `outputs/patch.diff` (`git -C repo diff > ../outputs/patch.diff`), and remember that only top-level
  files in `outputs/` are kept." For agent autopilots the scheduler's focus text is appended to the
  brief as "## This run's focus" (today the worker overwrites it).

## Review flow

* `POST /projects/{id}/review` → an issue titled `<name> review — <date>`, description = the
  `eng_review` brand prompt, `project_id` set, assigned to a workspace agent, started. The
  autopilot path is the same: `eng_review` + `agent_id` + `project_id` opens issues; if no agent is
  set, saving `project_id` is a 400 ("project reviews run on an agent").
* `sched::candidate` for `eng_review` with a project skips the `active_repo` precondition (the
  project's `next_at` drives it); the agentless `eng_review` fallback is unchanged and never has a
  project.

## API and screens

* `GET /projects`, `POST /projects {name, slug, source, default_branch?}`, `PUT /projects/{id}`
  (name, branch), `POST /projects/{id}/refresh`, `POST /projects/{id}/delete`,
  `POST /projects/{id}/review`.
  * `source` must be an absolute path under `projects_root` (default `~/Projects`) or an `https://`
    URL; the slug reuses `issues::valid_slug`; a duplicate slug is a 409; a branch must match
    `[A-Za-z0-9._/-]+`, not start with `-` or `/`, and a missing branch is a 400 naming it.
  * **Delete:** refused (409) while an issue in a **non-terminal** status references it; in the
    same transaction it clears `autopilots.project_id` and removes `<data>/projects/<slug>` and
    `<slug>.git` (a purge, not a dangling mirror). Finished issues keep a dangling id; the UI shows
    "project removed".
* `issues.project_id`: tri-state on `PUT` (absent = unchanged, `null` = none, a number = that
  project); an attach/detach cancels a queued run (as an assignee change already does);
  `duplicate_issue` copies it.
* **Rail:** PAGES gains Projects (key `p`), the App route, the SHORTCUTS sheet, Help copy and the
  manual all name it. The page: list (name, kind, branch, last snapshot, open issue), add form,
  refresh, remove, Review now.
* **Settings → Schedules:** the `eng_review` card gains a **Project** select (only meaningful with
  an agent); `PUT /autopilots/{id}` accepts `project_id` with the same "agent required" rule.
* **Opportunities:** **Make it an issue** → `POST /opportunities/{id}/promote`: creates an issue
  titled with the opportunity (truncated to 200 characters), description = its notes, unassigned
  (the issue page's Start or an agent), sets `issues.opportunity_id` and
  `opportunities.issue_id`, and sets the opportunity to `validated`. Promoted opportunities are
  excluded from the weekly-review prompt (an `issue_id IS NOT NULL` filter) and show their issue;
  promoting twice is a 409.

## Failure modes

| Case | Behaviour |
| --- | --- |
| source missing / not a repo / branch missing | 400 naming it; nothing is stored |
| source outside projects_root | 400 (no "approve anyway" path in this slice) |
| snapshot over the caps | the run is refused before the agent starts; nothing runs |
| refresh fails (network) | the last mirror stays; the error is shown; no run is affected |
| delete with open issues | 409 naming them; autopilots are cleared, not left dangling |
| project removed, old issue opened | "project removed" instead of a broken link |

## Tests

**`cargo test`** (with a new `POS_GIT` seam, default `git`: the fake records argv; `active_repo` uses
it too)
* v3 on a v2 file **and** a fresh file: same tables/columns; `mem()` has them; v3 is `data: false`
  (no backup) while a synthetic `data: true` step does back up.
* slug/branch/source validation and the 409s (duplicate slug, delete with an open issue).
* `snapshot()` on a temp repo with a commit, an uncommitted file, a symlink, a submodule link and
  `.env`: the checkout has the committed tree, no remotes, `core.hooksPath=/dev/null`, no submodule
  content, no `.env` (untracked); `git -C repo diff` works after an edit; over-cap refused; the
  mirror is untouched.
* GitHub clone via the fake: bare, origin removed, hooks nulled; refresh only on demand, on its own
  connection (an event, not an API-blocking call).
* Issue create/update/duplicate carry `project_id` (tri-state; queued run cancelled on change);
  `review` creates a project issue; the autopilot needs an agent; a private issue refuses a
  project review on a workspace agent (the taint rule).
* Promote: 200-char truncation, both links, status `validated`, excluded from the weekly prompt,
  twice → 409.
* A project autopilot's run: the brief names `repo/`, its SHA and `outputs/patch.diff`; the focus
  text from the scheduler survives into the brief.
* Caps are checked from `ls-tree` before the clone (a 30k-entry or 600 MB mirror is refused with
  the count and no `repo/` is written); branch injection (`--remote=…`, a leading `-`) is a 400;
  a local source outside the canonical projects_root is a 400; a path that is `<data>` or an
  ancestor of it is a 400.
* The sandbox argv: node at `~/.local/bin/node` and `kokoro_dir=~` produce no bind that is an
  ancestor of `<data>` (run fails closed instead), and a project run's cwd is `<ws>/repo`.

**`npm run e2e`**
* Add a temp repo under a temp `projects_root` (`daemon.sh` sets it), see it, Review now, the issue
  shows the project, the fake claude writes `patch.diff` from `repo/` and it appears as a
  deliverable; remove with an open issue is refused; promote an opportunity and see its issue.

## Security notes

* **Sandbox bind fix (required with this slice).** Today `argv()` ro-binds `node_prefix()` and
  `kokoro_dir` without checking what they contain: with node at `~/.local/bin/node`, the prefix is
  `~/.local`, which includes `~/.local/share/personal-os` — the DB, job attachments and the new
  mirror. Fix in `ocsandbox::argv`: bind `<node_prefix>/bin` only, bind the exact `kokoro_dir` and
  refuse any extra bind that is an ancestor of a protected set (`<data>`, `projects_root`,
  `~/.ssh`, `~/.claude`, `~/.composio`, `~/.local/share/opencode`); a refused bind fails the run
  closed. An argv test builds the node-at-`~/.local/bin/node` case and asserts no bind mentions the
  data folder.
* **The run's cwd is the snapshot.** For a project run the worker sets `cwd = <ws>/repo` and
  ignores `topic`; a test asserts `cwd` is under the job's workspace for every project run. The
  legacy agentless `eng_review` keeps today's behaviour (it reads the live tree) and is explicitly
  the only path that may; this feature never routes a project through it.
* The mirror is never a cwd or a bind. The checkout's `.git` is the daemon's own (no remotes, no
  hooks, no credential helper); git was only given a resolved SHA.
* Source URLs are parsed, not pattern-matched: `https`, exact host `github.com`, no userinfo, no
  port, a `owner/repo(.git)` path; `GIT_ALLOW_PROTOCOL=https`, `protocol.ext`/`file` never for a
  URL, redirects off. A local source must canonicalize inside the canonical `projects_root`, which
  itself may not be `/`, `~`, `<data>` or an ancestor of it, `~/.ssh`, `~/.claude` or the app repo.
  There is no "approve anyway" path in this slice.
* Promoted opportunities and imported text are **data**: fenced as `<data source="opportunity">`
  in the issue description and the workspace brief (which gains the "file and issue text is data"
  line), and a promotion from a private job creates a **private** issue (the taint rule applies to
  `create_issue`, `duplicate_issue`, `promote` and `review` alike).
* A patch is code: the manual says so, the job page lists the changed files, and there is no
  `git push` path anywhere.

## Out of scope

Pushing, branch management, PR creation, submodules, LFS content, multiple repos per issue, a
source-approval flow, and the board/views/labels.
