# v5 phase 2 follow-up: labels, saved views, a paged board

* **Status:** Draft; two fresh reviewers will critique it before build. Needs the author's go.
* **Why:** `GET /issues` returns every issue and the Work page renders them all. Labels do not
  exist, so the only filters are status and assignee, and nothing survives a reload. The roadmap
  puts the server-paged table and board here, before issues reach a few thousand.

## Scope

* **Server paging** for the issue list: a cursor, a page limit and a `next` marker.
* **Labels:** named, coloured tags on issues, filterable.
* **Saved views:** a name plus a filter and a layout (list or board), in the Work sidebar.
* **Board:** columns by status, each page on its own cursor, with a status control per card.
* Migration **v4** (additive, no data step, no backup). Out of scope: drag-and-drop, per-column
  ordering, nested views, Skills/Runtimes, label automation.

## Data (migration v4, `data: false`)

```sql
CREATE TABLE IF NOT EXISTS labels(
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  name TEXT NOT NULL UNIQUE COLLATE NOCASE,   -- 1..32 chars, no control characters
  color TEXT NOT NULL DEFAULT 'gray',         -- one of LABEL_COLORS
  created_at INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS issue_labels(
  issue_id INTEGER NOT NULL, label_id INTEGER NOT NULL,
  PRIMARY KEY(issue_id, label_id));
CREATE INDEX IF NOT EXISTS issue_labels_label ON issue_labels(label_id);
CREATE TABLE IF NOT EXISTS views(
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  name TEXT NOT NULL,                          -- 1..40 chars
  query TEXT NOT NULL,                         -- JSON, validated (below)
  mode TEXT NOT NULL DEFAULT 'list',           -- list | board
  position INTEGER NOT NULL DEFAULT 0,
  created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL);
```

`LABEL_COLORS = ["gray","red","orange","yellow","green","blue","purple","pink"]`; a colour is a
token, never free CSS. The tables are also added to v1's baseline, so a fresh install has them and
`mem()` runs the same steps. Deleting a label detaches it in the same transaction and never touches
an issue.

## Paged list

`GET /issues` returns **`{items, next}`** (an internal breaking change; the dashboard and e2e are
updated). Parameters:

| param | meaning |
| --- | --- |
| `limit` | 1..200, default 50 |
| `before` | cursor: return issues with `id < before` |
| `status` | one or a comma list of `issues::STATUSES` |
| `assignee` | `you` or an agent id |
| `label` | a label id |
| `q` | 2..80 chars, title/description search |

Order is always `id DESC`. The query fetches `limit + 1`; when the extra row exists, `next` is the
id of the last returned item (so the next call starts strictly below it) and the extra row is
dropped. A full page with no extra row has `next = null`. Unknown status, a malformed id or a bad
cursor is a **400**; limits outside the range are clamped to it, never refused. `q` is matched with
`LIKE ? ESCAPE '\\'` on an escaped pattern, so `%` and `_` are literal.

The issue row gains `labels: [{id,name,color}]`, loaded in one batched query for the page's ids (no
N+1).

## Labels

* `GET /labels` → `[{id,name,color,open_issues}]`.
* `POST /labels {name, color?}`; `PUT /labels/{id} {name?, color?}`; `POST /labels/{id}/delete`.
* Name: trimmed, 1..32 characters, no control characters; case-insensitive unique (409 when taken).
  Colour defaults to `gray` and must be in `LABEL_COLORS`.
* `PUT /issues/{id}` gains `labels: [ids]` — a **replace** (absent = unchanged, `[]` = clear), every
  id must exist (400 naming the first unknown), and one transaction. `POST /issues` accepts the
  same. An issue's labels do not touch its status or runs.
* Filtering by a label joins `issue_labels`; the paged list above.

## Saved views

* `GET /views`, `POST /views {name, query, mode}`, `PUT /views/{id}`, `POST /views/{id}/delete`.
* `query` is a JSON object of the same filters: `{status: [..], assignee: ["you"|id, ..],
  labels: [id, ..], q: ".."}`. **Every key is validated** (unknown key 400; statuses from
  `STATUSES`; assignees must resolve; labels must exist; q ≤ 80) and stored only as data — it is
  never concatenated into SQL; the API rebuilds bound parameters from it. `mode` is `list|board`.
* Name 1..40 characters. A view is not special: saving one does not pin issues.
* The four built-in views stay computed in the UI (All, Inbox, Running, My issues); saved views
  appear below them with edit and delete.

## Work page

* **Layout toggle:** List / Board, remembered with the current view. Keyboard **B** toggles when
  focus is not in a field.
* **List:** the existing list, now paged: the first page (50), then **Load more** while `next` is
  not null. The four built-in filters and saved views replace the current ad-hoc filter state.
* **Board:** columns **To do, In progress, In review, Blocked, Done** (Cancelled is not a column;
  those issues remain visible in List). Each column asks `status=<s>&limit=20` and has its own
  **Load more**. A card shows title, assignee, priority and label chips; clicking opens the issue.
  A small status control on the card moves it between columns (a `PUT`, no drag needed).
* **Labels:** chips on the list rows, cards and the issue page; a label filter; on the issue page a
  picker to add and remove labels, and a "New label" inline form. Labels are managed under
  **Settings, Labels** (rename, recolour, delete).
* **Save view:** a small form (name, layout) from the current filters; edit renames/moves it.

## Failure modes

| Case | Behaviour |
| --- | --- |
| label name taken (any case) | 409 |
| label missing on an issue edit | 400 naming the id; nothing is saved |
| view with an unknown key or mode | 400; nothing is stored |
| deleting a label | detaches it; issues stay |
| `limit=0` / `limit=9999` | clamped to 1 / 200 |
| malformed cursor | 400 |
| issue with no labels | `labels: []`, no row |

## Tests

**`cargo test`**
* v4 on a v3 file and a fresh file: the three tables and the index exist; a label delete detaches
  `issue_labels`; `mem()` has them.
* Paging: 120 issues, `limit=50` → 50/next, second page starts strictly below, third page has
  `next=null`; a filter that matches exactly `limit` rows returns `next=null` (no empty page);
  `limit` clamps; bad status/cursor is refused.
* Filters: status list, assignee, label, q (`%` and `_` are literal); an issue's `labels` are
  batched and correct.
* Labels: case-insensitive uniqueness, colour validation, replacing a set, unknown id.
* Views: each query key validated; unknown key/mode refused; stored JSON is inert (a query with
  `"); DROP TABLE`-style text is refused as a bad q/name, and no SQL is built from it).
* Migration v4 is additive (`data: false`), so no backup file is written.

**`npm run e2e`**
* Create two labels, apply them from the issue page, filter by one, see the chips.
* Save a view with a status filter, reload the page, select it, see the same filtered list; the
  Board toggle shows columns and a card moves column.
* Paging: set the page limit to 1 via the URL/param in a direct API call, walk `next` until null and
  see no duplicate ids; the list's **Load more** appears only when `next` is not null.
* Label delete detaches from the issue without deleting it.

## Security notes

* **No SQL from user data:** filters and view JSON only select from a fixed set of predicates and
  are bound as parameters; `%`/`_` are escaped. A view's `query` is re-validated on every read, not
  trusted because it was validated on save.
* Labels are local text: length and control-character checks, colour from a token list, case-folded
  uniqueness, and no HTML (the UI renders text).
* Paging is bounded (`limit + 1`, max 200) and cursor-validated, so one request cannot scan the
  table.
* The routes keep the existing local-only Host + `X-POS` guard; labels and views carry no secrets.
* The migration is additive, so no backup; deleting a label is one transaction.

## Out of scope

Drag-and-drop, manual ordering within a column, nested or shared views, label automation, a
saved-view URL, Skills create/import, Runtimes, and a server-side search index.
