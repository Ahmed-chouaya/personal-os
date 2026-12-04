# v5 phase 2 follow-up: labels, saved views, a paged board

* **Status:** Built 2026-12-04. Integration and security reviews resolved. `cargo test` 96, `npm
  run e2e` 27.
* **Why:** `GET /issues` returns every issue and the Work page renders them all. Labels do not
  exist, so the only filters are status and assignee, and nothing survives a reload. The roadmap
  puts the server-paged table and board here, before issues reach a few thousand.

## Scope

* **Server paging** for the issue list: a cursor, a page limit and a `next` marker, plus counts for
  the filters that need the whole set.
* **Labels:** named, coloured tags on issues, filterable, managed in Settings.
* **Saved views:** a name plus the **same parameter set the endpoint accepts** and a layout
  (list or board), in the Work sidebar.
* **Board:** columns by status, each page on its own cursor, with a status control per card.
* **Consumers updated:** `api.ts` gains `IssuePage {items, next}` and `Label`; Work, **Home's
  "Runs to review"** and the e2e array readers switch to `.items` / counts.
* **A transaction helper** for every multi-statement write (this connection has never had one).
* Migration **v4** (additive, no data step, no backup). `docs/manual.md` is updated (it is compiled
  into every chat prompt).
* Out of scope: drag-and-drop, per-column ordering, multi-label AND filters, nested views,
  Skills/Runtimes, label automation.

## Data (migration v4, `data: false`)

The DDL is its own `V4_SCHEMA` const, `concat!`-ed into `SCHEMA` (so v1's baseline includes it);
`v4(c)` executes `V4_SCHEMA`, exactly like v3 re-runs `SCHEMA`. The test builds a v3 fixture from
`SCHEMA` and **drops the three tables and the index**, so v4 has real work to do and can fail.

```sql
CREATE TABLE IF NOT EXISTS labels(
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  name TEXT NOT NULL,                 -- display form, 1..32 chars
  name_key TEXT NOT NULL UNIQUE,      -- lowercase, whitespace-collapsed, Cf stripped
  color TEXT NOT NULL DEFAULT 'gray'
    CHECK(color IN ('gray','red','orange','yellow','green','blue','purple','pink')),
  created_at INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS issue_labels(
  issue_id INTEGER NOT NULL REFERENCES issues(id) ON DELETE CASCADE,
  label_id INTEGER NOT NULL REFERENCES labels(id) ON DELETE CASCADE,
  PRIMARY KEY(issue_id, label_id));
CREATE INDEX IF NOT EXISTS issue_labels_label ON issue_labels(label_id);
CREATE TABLE IF NOT EXISTS views(
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  name TEXT NOT NULL,                  -- 1..40 chars
  query TEXT NOT NULL,                 -- JSON of the endpoint parameters (below)
  mode TEXT NOT NULL DEFAULT 'list' CHECK(mode IN ('list','board')),
  position INTEGER NOT NULL DEFAULT 0,
  created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL);
```

`PRAGMA foreign_keys=ON` joins `pragmas()` (and `mem()` calls `pragmas()`), so a future issue delete
cannot leave orphan links; the explicit detach stays as belt and braces. A `labels` field is **not**
added to the `Issue` struct: labels travel beside the row (`GET /issues` items are
`{...issue, labels}`, `GET /issues/{id}` gains a top-level `labels`), so no endpoint silently
returns an empty list.

**One transaction helper.** `db::tx(c, |c| …) -> Result<T, String>` wraps `SAVEPOINT pos_tx`,
`RELEASE` on success and `ROLLBACK TO`/`RELEASE` on every error, because `App.db` is a single
long-lived `Connection` and a naive `BEGIN` that returns early would leave the connection in a
transaction forever, silently losing later writes. Every multi-statement write in this slice —
label delete, issue update + label replace, issue insert + label links, label rename — goes through
it. (The existing `delete_project` comment that claims a transaction without one is corrected in
the same pass; it is two statements.)

## Paged list

`GET /issues` returns **`{items, next}`**. Parameters, and the **only** set a saved view may hold:

| param | meaning |
| --- | --- |
| `limit` | 1..200, default 50; out of range clamped, non-numeric 400 |
| `before` | cursor: `id < before`; non-numeric or `< 1` → 400 |
| `status` | one or a comma list of `issues::STATUSES` (at most 6) |
| `assignee` | `you` or an agent id |
| `label` | one label id |
| `run` | `1` = a run is queued or running |
| `q` | 1..80 chars; title and description, `%`/`_` literal |

**One filter type, two doors.** `IssueFilter` (in Rust) is parsed by `from_query` and `from_json`
(views), and both reject unknown keys, blank values, a non-numeric id and any element not in
`STATUSES`; statuses split on `,`, trimmed, at most 6, **one bound placeholder per value** — never
a formatted IN-list. A blank or malformed parameter is a **400**, never ignored. Both parsers cap
their input, so a view round-trips byte-identically (`serde_json::to_string` of the validated
filter is what is stored).

`GET /issues/counts` with the same parameters → `{all, open, inbox, running, you}` over the whole
table. `open` = not done/cancelled; `inbox` = in_review; `running` = a run queued/running; `you` =
assigned to you and open. The sidebar and Home use counts, never a page length.

Order is `id DESC`; the query fetches `limit + 1`; when the extra row exists, `next` is the id of
the last returned item, the extra row is dropped; otherwise `next = null` (exactly-`limit` rows
never yield an empty next page). Conditions are pushed in a fixed order — status, assignee, run,
label, q — with the bound `LIMIT` last. The label filter is
`EXISTS (SELECT 1 FROM issue_labels il WHERE il.issue_id=i.id AND il.label_id=?)`, so no row is
duplicated. An unknown **label id** yields an empty page (the UI clears the filter); only a
non-numeric id is a 400. `q` uses one `like_pattern()` helper: escape `\` first, then `%` and `_`,
with `LIKE ? ESCAPE '\'`.

`All` means every status, cancelled included (as today); counts exclude done and cancelled except
`all`. A newer issue cannot shift a loaded page (`id < before`); the UI dedupes appended pages by
id, and a status change may show a card once more after a reload.

## Labels

* `GET /labels` → `[{id,name,color,open_issues}]`, ordered by name, at most 500 (a create past the
  cap is a 400). `open_issues` comes from **one aggregate** (`LEFT JOIN … GROUP BY`), not a
  subquery per label. `open_issues` means issues not done/cancelled.
* `POST /labels {name, color?}` → `{id}`; `PUT /labels/{id} {name?, color?}`;
  `POST /labels/{id}/delete` (detach then delete, one `tx`).
* Name: trimmed, 1..32 characters, **no `Cc`/`Cf` characters** (control or bidi/zero-width), and
  `name_key` = lowercase + whitespace-collapsed + a fixed `Cf` block removed; unique (409 when
  taken). Homoglyph folding beyond that is out of scope and said so. Colour must be in
  `LABEL_COLORS` (the `CHECK` is a second fence).
* `POST /issues` and `PUT /issues/{id}` gain `labels`: **tri-state** (absent = unchanged, `[]` =
  clear, `[ids]` = that set) as `Option<Vec<i64>>` only — deduped, non-negative, at most 20, no
  strings/floats/nulls. Every id is validated **before the first write**, then the row update/insert
  and the label replace run in **one `tx`**, so a bad id cannot leave the status or priority
  changed. `duplicate_issue` copies the label ids that still exist.
* After the commit, the run is enqueued: if the enqueue is refused (a cap), the response is
  **200 with `{id, job_id: null, warning}`** — the issue is not silently half-created behind a 409.
  The same rule for `PUT /issues/{id}`: `{ok, job_id?, warning?}`.

## Saved views

* `GET /views` ordered by `position, id`, at most 100 (create past it is a 400); `POST /views
  {name, query, mode, position?}` → `{id}`; `PUT /views/{id} {name?, query?, mode?, position?}`;
  `POST /views/{id}/delete`.
* `query` is exactly `IssueFilter` as JSON: `{status?, assignee?, label?, run?, q?}` (single
  values; `status` the same comma string). On **write**, unknown keys, a bad mode and unresolvable
  ids are a 400. On **read**, `GET /views` returns the **sanitized** query — a label or agent that
  no longer exists is dropped and the row rewritten — so deleting a label never bricks the sidebar
  and no stale id can be re-pointed by a reused row id.
* A view is data: every use rebuilds bound parameters; nothing from it is concatenated into SQL.
* The four built-ins (All, Inbox, Running, My issues) stay computed from `/issues/counts`; saved
  views appear below them with edit and delete.

## Work page

* **Layout toggle:** List / Board, remembered with the selected view. Keyboard **B**: a Work-scoped
  keydown listener gated by `shortcutAllowed` (never while typing), added to the shortcut sheet and
  the manual.
* **List:** page one (50), then **Load more** while `next` is not null. On a daemon tick, page one
  is refetched and the already-loaded extra pages are **kept**, deduped by id; changing the view or
  filter resets to page one.
* **Board:** columns **To do, In progress, In review, Blocked, Done** (Cancelled stays in List
  only). Each column asks `status=<s>&limit=20` (an index range on `issues(status, id)`) and has
  its own **Load more**. The board's refetch is **debounced** (2 s) so a streaming run does not
  issue five queries per tick. A card shows title, assignee, priority and label chips; it opens the
  issue, and a status control moves it (a `PUT`, no drag). Moving a card to **Done/Cancelled while a
  run is active is refused** with the same 409 as the issue page, so a board click cannot silently
  stop an agent.
* **Labels:** chips on rows, cards and the issue page; a label filter; the issue page has a picker
  and an inline "New label". Settings gains a fifth section **Labels** (after Goals): rename,
  recolour, delete.
* **Save view:** from the current filters (name + layout); edit renames or changes the layout.
* Opening `#/work/<id>` for an issue outside the loaded pages still works (the detail is fetched by
  id); the header takes its key from the detail, not the list.

## Failure modes

| Case | Behaviour |
| --- | --- |
| label key taken (case/whitespace/Cf-folded) | 409 |
| label id missing on an issue write | 400 naming it; the `tx` rolls back; nothing changed |
| enqueue refused after a write | 200 with the id and a warning, not a 409 |
| view with an unknown key, bad mode or status | 400; nothing stored |
| view referencing a deleted label/agent on read | that filter is dropped, the view is rewritten |
| deleting a label | detaches it; issues stay |
| `limit=0` / `limit=9999` | clamped to 1 / 200 |
| `limit=abc`, `before=0`, `before=-1` | 400 |
| unknown label filter | empty page; the UI clears it |
| Done/Cancelled on a card with a live run | 409, run untouched |
| 500 labels or 100 views | further creates are 400 |

## Tests

**`cargo test`**
* v4 on a v3 file (**tables dropped from the fixture**) and a fresh file: the tables, the FK
  cascade and the index exist; `mem()` has them; v4 is `data: false` (no backup); deleting a label
  detaches, and deleting an issue cascades its links (`foreign_keys` on).
* `tx`: a bad label id in an update rolls back the status change too; a nested savepoint keeps the
  outer one; an error never leaves the connection in a transaction (a later write commits).
* Paging: 120 issues → 50/next, the second page strictly below, the third `next=null`;
  exactly-`limit` → `next=null`; `limit` clamps; `limit=abc`/`before=0` refuse; `before=0` never
  loops.
* Filters: each alone and **status+label+q together**; `run=1`; `%`/`_`/`\` literal via
  `like_pattern`; a SQL-looking `q` (`todo'); DROP TABLE`) is **accepted and matches nothing**, not
  refused; `status=todo'--` is 400 and one placeholder per status; a deleted label id is an empty
  page; counts match a full scan with and without filters.
* Labels: Unicode/whitespace/Cf folding, Cc/Cf rejected, colour validation, replace a set, unknown
  id rolls back, `duplicate_issue` copies labels, 20-per-issue and 500 caps.
* Views: both `from_query` and `from_json` reject unknown keys and bad statuses; a deleted label is
  dropped (and rewritten) on read; ordering; PUT merges; 100 cap.

**`npm run e2e`**
* Create two labels, apply them on the issue page, filter by one, see chips; rename/recolour and
  delete one, and the issue survives without it.
* Save a view with a status filter, reload, select it; the board toggle shows columns and a card
  moves column; a Done move on a running issue is refused.
* Paging: walk `next` with `limit=1` over an unchanged list until null, assert no duplicate ids and
  that **Load more** shows only while `next` is not null.
* Home's "Runs to review" and the sidebar counts still show the right numbers past page one.

## Security notes

* **No SQL from user data:** one `IssueFilter` parses query and view JSON, validates every value,
  and emits only bound parameters (one placeholder per status); `%`/`_`/`\` are escaped in one
  helper. A SQL-looking search is data that matches nothing, and the test says so.
* **One transaction helper:** `SAVEPOINT`-based, rollback on every error path, used by every
  multi-statement write; a validation error cannot wedge the shared connection or leak dirty rows.
* **Visibility is the author's dashboard:** these routes are for the local UI behind the existing
  Host + `X-POS` guard; no agent-facing path uses them. A private issue is still private through
  the taint rule and is never reachable by an agent run. `q` searches titles and descriptions
  because the author is the reader.
* Labels are local text (Cc/Cf rejected, folded key, colour `CHECK` + whitelist, rendered as text);
  FKs cascade so labels cannot dangle.
* Paging is bounded by `limit + 1` and validated cursors; board columns are index ranges. A
  title/description `q` is a scan bounded by the page and debounced — the spec does not claim it is
  free.
* The migration is additive, so no backup; label delete/replace and issue writes are single `tx`s.

## Out of scope

Drag-and-drop, manual ordering within a column, multi-label AND filters, nested/shared views, a
saved-view URL, label automation, Skills create/import, Runtimes, and a server-side search index.
