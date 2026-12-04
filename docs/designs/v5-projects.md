# v5 phase 2 follow-up: Projects (draft)

* **Status:** Draft; two fresh reviewers will critique it before build. Needs the author's go.
* **Why:** agents and reviews need a repository to read, and the author's real `.git` must never be
  touched. The roadmap (`v5-agent-workspace.md` §4) puts Projects here: local clones with no
  remote, hooks off, never the original `.git`; opportunities become issues in the same slice.

## Scope

* Register a project (a local folder or a GitHub URL), see its state, and remove it.
* An issue can name a project; a `workspace` run then gets a **snapshot** of it in `repo/`.
* The `eng_review` autopilot can be pointed at a project.
* Deliverable: a patch (`.patch`/`.diff`) an agent writes to `outputs/`; nothing is pushed.
* Opportunities become issues (a button on the Opportunities page and one API call), so the
  opps inbox stops being a second, parallel kind of work.

## Design

### Data

```sql
CREATE TABLE IF NOT EXISTS projects(
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  slug TEXT NOT NULL UNIQUE,        -- ^[a-z0-9-]{2,40}$
  name TEXT NOT NULL,
  source TEXT NOT NULL,             -- an absolute local path, or https://…
  kind TEXT NOT NULL DEFAULT 'local', -- local | github
  default_branch TEXT,
  last_snapshot_at INTEGER,
  created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL);
-- issues: ADD COLUMN project_id INTEGER
```

New migration step **v3 (`data: true`)** (the versioned migration is built; this is its first
user).

### Snapshots, never the live repo

* `projects::snapshot(project, job)` copies the project into `<workspace>/repo/` **read-only in
  intent**: `git archive` of `default_branch` (or `--format=tar HEAD`) extracted, so no `.git`,
  no hooks, no remotes, no submodules, no LFS pointers resolved; file count ≤ 20k, total ≤ 500 MB,
  and **excluded by default**: `.git/`, `node_modules/`, `.env*`, `*.pem`, `*.key`, `id_*`,
  `secrets*` (the exclusion list is shown on the project page; the author can opt a file in).
* The snapshot is a copy: edits are discarded, so a run that changes code must emit a patch in
  `outputs/` (the brief says so). Nothing under `<data>/projects/` is writable by a run.
* A local source must be inside the author's `projects_root` or explicitly approved; a GitHub
  source is cloned once into `<data>/projects/<slug>.git` (`--bare`, then
  `git remote remove origin`, `core.hooksPath=/dev/null`), refreshed only by an explicit
  **Refresh** button (network, never in a run). A run only ever reads the extracted snapshot.
* Symlinks in the archive are skipped; names are sanitized as the studio inputs already are.

### API and screens

* `GET /projects`, `POST /projects {name, slug, source, default_branch?}`, `PUT /projects/{id}`
  (name, branch), `POST /projects/{id}/refresh`, `POST /projects/{id}/delete` (refuses while an
  issue references it), `POST /projects/{id}/review` (creates an issue assigned to a `workspace`
  agent with the project attached).
* `issues.project_id`: set on create and in `PUT /issues/{id}`; the issue page shows the project
  and the snapshot date.
* New page **Projects** (rail: Work, Team, Projects, Chat): list (name, kind, branch, last
  snapshot, open issues), add form, refresh/remove, and **Review now**.
* Opportunities: a **Make it an issue** action calls `POST /opportunities/{id}/promote`, which
  creates an issue (title = the opportunity, description = its notes) linked back via `thread_id`?
  No: a new `opportunities.issue_id` column (v3), and the opp shows its issue.

### Autopilot

* The `eng_review` autopilot gains an optional `project_id` (a column on `autopilots`, v3); when
  set, its issue carries that project and its prompt names the snapshot. Without one, today's
  `active_repo` choice stays.

## Failure modes

| Case | Behaviour |
| --- | --- |
| source missing / not a repo | 400 with the path |
| archive over the file/size cap | the review is refused with the count; nothing runs |
| refresh fails (network) | the last mirror stays; the error is shown, no run is affected |
| project deleted with open issues | 409 naming the issues |
| snapshot fails mid-run | the run fails before the agent starts (no partial `repo/`) |

## Tests

**`cargo test`**
* v3 migration: the projects table + `issues.project_id` + `autopilots.project_id` +
  `opportunities.issue_id`, on a v2 database (backup taken).
* slug/name/source validation (local must be under projects_root or explicitly approved; a URL
  must be https and a known host); delete refused with open issues.
* `snapshot()`: a temp repo with a commit, a `.env`, a symlink and a submodule produces exactly
  the tracked files minus the exclusions; size/count caps refused; no `.git` in the result.
* GitHub clone: `POS_GIT` faked (a script) — bare, origin removed, hooks nulled; refresh only on
  demand.
* `POST /projects/{id}/review` creates an issue with `project_id`; the worker puts `repo/` in the
  workspace (fake claude asserts it exists and is a copy).
* Promote an opportunity: one issue, linked both ways, promoted twice is refused.
* Autopilot project: the issue carries it; the prompt names the snapshot.

**`npm run e2e`**
* Projects page: add a temp repo, see it, Review now, the issue shows the project and a `repo/`
  snapshot run succeeds; removing a project with an open issue is refused; promoting an
  opportunity shows its issue.

## Security notes

* The author's `.git`, hooks and credentials never enter a run: `git archive` only; no remote in
  any material a run sees; refresh is an explicit author action (network in Rust, never in the
  sandbox).
* The exclusions are a data-minimisation default; the page lists them, and an opt-in is visible.
* A patch is a file; publishing one still needs the author (no `git push` path exists).

## Out of scope

Pushing, branch management, PR creation, submodules, LFS content, multi-repo issues, and the
board/views/labels (their own spec).
