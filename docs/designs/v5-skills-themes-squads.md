# v5 phase 3: Skills, Themes, Squads and Members

* **Status:** Built 2026-12-05. Both reviews resolved; the migration is **v6** (the draft's v7 was
  wrong), the schema is one `V6_SCHEMA` const executed by v1 and v6, and the reviewed fixes are in
  (validated slugs, bounded/symlink-safe imports that land disabled, strict CSS allowlist, no
  `href` email). `cargo test` 108, `npm run e2e` 33.
* **Why:** the remaining roadmap surfaces. Skills are readable today but cannot be created,
  imported or switched from the UI. Themes stop at the system media query. Team has agents but no
  groups and no people roster.

## 1. Skills (Settings › Skills)

* The existing `GET /skills` grows `title` (the first `# ` line of `SKILL.md`), `description`
  (`.pos-skill.json` note), `files` and `size` (bytes). It stays a directory scan of
  `<data>/skills`, skipping anything without a `.pos-skill.json`.
* `PUT /skills/{slug}` `{enabled}` rewrites `.pos-skill.json` preserving `licence` and `note`.
  Disabling keeps agent references; an agent that lists it explicitly refuses to save until the
  skill is enabled again (today's rule).
* `POST /skills` `{slug, name, description, instructions}` creates
  `<data>/skills/<slug>/SKILL.md` (`# name`, description, instructions) and
  `.pos-skill.json {enabled:true, licence:"", note:description}`. Slug: `issues::valid_slug`,
  not taken; instructions ≤ 20,000 chars; at most **200** skills; the data folder is 0700.
* `POST /skills/import` `{path, slug?}` imports a **folder** that already contains `SKILL.md`
  (no zips, no network): absolute canonical path, exists, `SKILL.md` present, at most **100 files
  / 2 MB** total, **symlinks skipped**, `.git`/`node_modules` skipped, slug from `slug` or the
  folder name (validated, not taken). Files are created with the same 0700/0600 rules, never
  executed.
* `POST /skills/{slug}/delete` removes the folder; refused with 409 when any agent's `skills` array
  names it explicitly, allowed when only `"*"` covers it (the agent then simply loses it).
* Settings › Skills: a row per skill (title, note, size, enabled switch, Delete), a **New skill**
  form, and **Import from folder** (path). Empty state explains what a skill is in one line.

## 2. Themes (Settings › Appearance)

* A local preference `pos.theme`: `system` (default), `light`, `dark`, or an imported slug.
  `main.tsx`'s media listener becomes a small theme store (`system` follows `prefers-color-scheme`,
  live), and every page already reading `dark` sees the same class.
* `GET /themes` → shipped `[{slug:'system'|'light'|'dark', name, shipped:true}]` plus imported
  `[{slug, name, contrast, shipped:false}]`.
* `POST /themes {name, css}` — CSS is **text**, max **100 KB**, must define `--background` and
  `--foreground` as `#rgb`/`#rrggbb`; the relative-luminance contrast between them must be **≥ 4.5**
  (computed in Rust). Refused: `@import`, any `url(` that is not `data:` or a root-relative `/`,
  `<` (no HTML), and a taken name. Stored as `<data>/themes/<slug>.css` (0600 in 0700); the slug
  comes from the name via `valid_slug` logic.
* `GET /themes/{slug}.css` serves the raw file as `text/css; charset=utf-8` with `no-cache`,
  from `<data>/themes` only (no traversal), **outside** the `X-POS` guard because a `<link>` cannot
  send it; it is the author's own file on the same origin, and CSP `script-src 'self'` means CSS
  cannot run code.
* `POST /themes/{slug}/delete`; if it is selected the UI falls back to `system`.
* Settings › Appearance: System / Light / Dark + imported themes (with their contrast ratio),
  **Import theme** (name, CSS textarea or a `.css` file picker), Delete, and a note that a theme
  only restyles.
* The base dark class: `light`/`system-light` remove `dark`; `dark`/`system-dark` add it; an imported
  theme is applied light by default (its tokens paint the page) with its CSS linked; the store
  removes the link when switching away.

## 3. Squads (Team)

* Migration **v7** (additive): `squads(id, name TEXT NOT NULL UNIQUE COLLATE NOCASE, description
  TEXT NOT NULL DEFAULT '', created_at, updated_at)` and
  `agents.squad_id INTEGER REFERENCES squads(id) ON DELETE SET NULL`; FKs are already on.
* `GET /squads`, `POST /squads {name, description?}`, `PUT /squads/{id}`, `POST /squads/{id}/delete`.
  Deleting a squad keeps its agents (squad null), one transaction.
* Agent create/update accepts `squad_id` (absent = unchanged, null = none, a number must exist).
* Team sidebar groups agents under their squad (Ungrouped last), with a Squads section to add,
  rename and delete. The agent form gains a Squad select. No issue-assignment change.

## 4. Members (Team)

* Migration v7 also adds `members(id, name TEXT NOT NULL, role TEXT NOT NULL DEFAULT '', email TEXT
  NOT NULL DEFAULT '', notes TEXT NOT NULL DEFAULT '', created_at, updated_at)`.
* `GET /members`, `POST /members`, `PUT /members/{id}`, `POST /members/{id}/delete`; name 1..80,
  role/email/notes text with length caps, email only shape-checked (no verification).
* Team gets a **Members** toggle (Agents | Members): a local roster with name, role, email, notes,
  add/edit/delete. The page says plainly that Personal OS has no accounts: this is a list of people
  for the author's reference, not a permission system.

## Data and migration

* **v7** (additive, `data: false`): the two tables and the `agents.squad_id` column, also in v1's
  baseline. No backup. No settings change (themes and the skill toggle are files).

## Failure modes

| Case | Behaviour |
| --- | --- |
| bad/duplicate skill slug | 400/409; nothing written |
| import path missing / no `SKILL.md` | 400 naming it |
| import over the file/size cap | 400 with the count; nothing copied |
| delete a skill an agent names | 409 naming the agent |
| theme over 100 KB, low contrast, `@import`, remote `url(` | 400 with the reason |
| theme name taken | 409 |
| deleting a squad | agents keep existing, squad cleared |
| deleting a member | the roster row goes; nothing else references it |

## Tests

**`cargo test`**
* Skills: create/import/delete/toggle; slug validation; symlink skipped; caps (files, size, 200
  skills); delete refused while an agent names it and allowed for `*`; import path traversal refused.
* Themes: contrast helper (black/white 21, equal 1, #abc), hex parsing; `@import`, remote `url(`,
  `<` refused; 100 KB cap; slug/taken; serving only from the themes folder (a traversal name 404s).
* Squads/members: CRUD, unique name, delete clears `agents.squad_id` in one tx, v7 on a v6 file and
  a fresh file (`mem()` has both tables and the column).
* Member caps and email shape.

**`npm run e2e`**
* Settings › Skills: create a skill, see it, disable it, delete it; import a temp folder with a
  `SKILL.md` (daemon.sh creates it) and see the title.
* Settings › Appearance: switch Light/Dark (the class changes), import a valid theme and see it
  selected, a low-contrast theme is refused with the reason.
* Team: create a squad, assign an agent, see the group; create a member, edit and delete.

## Security notes

* Skills import reads a path the author typed, never a network source; symlinks are skipped, caps
  bound the copy, and imported files are never executed (the agent reads them).
* Theme CSS is validated text, stored under the data folder, served only from there, and cannot run
  script under the CSP; `@import`/remote `url(` are refused so it cannot phone home.
* Squads and members are local data with no auth semantics; the members page says so.
* Migration v7 is additive, no backup.

## Out of scope

Zip import, a skills marketplace, per-skill permissions, theme sharing/export, member avatars or
roles that grant anything, and assigning issues to a squad.
