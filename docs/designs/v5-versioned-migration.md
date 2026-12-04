# v5 phase 2 follow-up: versioned migration (draft 3, review-resolved)

* **Status:** Draft 3: security and integration reviews resolved (§Resolutions). Needs the author's
  go. Scope cut to the small core: version + transactional steps + refusal; a backup is
  `VACUUM INTO` with prune-before-write, nothing more.
* **Why:** `db::open` replays unguarded `ALTER`s and three data mutations on **every** connection.
  Projects/labels/views will rewrite rows; a half-applied rewrite must be impossible.

## Today (accurate)

`open(path)`: WAL + busy timeout, `SCHEMA` (CREATE IF NOT EXISTS + indexes — the bodies already lag
the ALTERs), `migrate()` (ALTERs with `let _ =`, the `actions.kind` backfill, the autopilot seed from
`every.*`, two built-in agent inserts). Four connections at boot (serve, scheduler, worker, actions)
plus one per video task; every one performs the DDL/data writes. `mem()` rebuilds it by hand for
tests.

## Design

### Versions and steps

* `user_version` holds the version. `enum Step { Sql(&'static str), Fn(fn(&Connection) -> rusqlite::Result<()>) }`
  (step 1 is Rust: the guarded ALTERs + seeds are not pure SQL), and
  `MIGRATIONS: &[(i64, Step, bool /*data*/)]` strictly increasing from 1 (tested).
  `TARGET_VERSION = MIGRATIONS.last().0` (derived, never hand-written).
* **`SCHEMA` becomes the first statement inside v1**, after the refusal below. The CREATE bodies are
  **frozen at v1**; every later table/column is a new step. (Today `SCHEMA` runs before any check,
  so an older binary would write DDL into a newer DB.)
* **v1 (`data: true` when this is a legacy DB):** `SCHEMA` + guarded `ALTER`s (`PRAGMA table_info`
  before each) + the seeds (autopilot seed from `every.*`/`brief_hour`, the two agents, the
  `autopilots_seeded` marker), and a `seeded`/`migrated` event. **v2 (`data: true`):** the
  `actions.kind` backfill, moved out of v1 so a restore of pre-backfill data still runs it.
* **Fresh file** (no tables in `sqlite_master`): v1 runs, then `user_version = TARGET` — a new
  install never replays old data steps and never backs up an empty DB.
* **Legacy** = `user_version = 0` **and** `sqlite_master` has tables; v1 runs identically and
  takes the backup. The rule is written down so two builds cannot differ.
* A step is one **`BEGIN IMMEDIATE`** around the whole run (not per step), so the write lock is
  held from the first version read; `user_version` is re-read **inside** it and the run returns
  quietly when another process already did it. The owner connection uses a 30 s busy timeout.
  (A deferred transaction upgrading after the guard read hits `SQLITE_BUSY_SNAPSHOT`, which the busy
  handler does not retry.)

### Two entry points

* `open_owner(path)`: `flock` on `<data>/.migrate.lock` (30 s timeout), backup, `BEGIN IMMEDIATE`,
  re-read, apply, set the version **in the same transaction**. Used by `serve` and `posd add`.
* `open_checked(path)`: never migrates; refuses when `user_version != TARGET`. Every other call
  site (worker, scheduler, actions ×4, autopilots) and tests.
* **Call sites are listed and converted:** `main.rs:92,104,114,149,249`; `actions.rs:137,185,199`;
  `autopilots.rs:182,185`; plus the two file tests. `actions.rs:185`'s `if let Ok(c)` — which
  writes the terminal state of a possibly-published video post — must never swallow the error:
  it writes `<data>/last-error` and an `action_unknown` event when it can, and a loud stderr line
  when it cannot. A grep test bans plain `db::open(` outside `db.rs`.
* `mem()` calls the private `apply(&c, 0, no_backups)` so all 12 test modules run the real step
  list and end at `TARGET`.

### Backup (the small version)

* Before `BEGIN IMMEDIATE`, if `user_version < TARGET` and the DB is legacy, `VACUUM INTO
  '<data>/backups/posd-<unix>s-<millis>-v<from>-to-v<to>.db'` on a **separate connection** (never
  the migrating one). The destination is pre-created `create_new` mode `0600` in a `0700` folder
  (collision → retry with `-1`); failure to create means no migration (fail closed). No `backup`
  feature, no integrity scan — `VACUUM INTO` writes a consistent plain file and reports
  `SQLITE_FULL` before any migration write.
* **Prune before writing** (keep the newest 3); on a failed attempt the same backup is reused when
  one for the same `(from,to)` already verifies. **Three consecutive failures for the same pair
  refuse the daemon** (a counter file in the backup folder) instead of a copy every 10 s.
* A `quick_check(1)` on the source before the backup: a damaged DB is not migrated (refuse, name
  the folder, `last-error`).
* `POS_BACKUP_DIR` is dropped (the e2e data folder is already temporary); there is no way to
  disable the backup.

### Refusal and failure

* `user_version > TARGET`: no write at all (not even `SCHEMA`). One stderr line, `<data>/last-error`,
  exit `EX_CONFIG` (78); the unit gets `RestartPreventExitStatus=78` so systemd stops looping. The
  manual says to read `journalctl --user -u posd` and `<data>/last-error`.
* Any step or backup failure: the transaction rolls back, version unchanged, one stderr line +
  `last-error`, exit 78. The backup folder is named.
* **Permissions, in the same step:** `<data>` and subfolders `0700`, `posd.db`/`-wal`/`-shm`
  `0600` (today they are 0644), `UMask=0077` in `install.sh`, asserted by a test.

### Restore

`posd restore <backup>`: flock the data dir, refuse if a `posd` pid is alive or a `-wal`/`-shm`/
`-journal` exists, delete the sidecars **before** the copy, copy with fsync + rename, then
`integrity_check` and `user_version <= TARGET`, and a `restored` event or `last-error`. The manual
gains a short "Backups and restore" section with the literal commands (stop the service, run the
command, start it); hand-copying is not documented (a surviving newer WAL replays over the file).

## Tests

**`cargo test`**
* Versions strictly increasing, equal their index, `TARGET` derived.
* v1 on an empty file and on a hand-built legacy DB (old CREATE bodies, `user_version = 0`): 8
  autopilots, 2 agents, `user_version = TARGET`; a legacy `actions` row with `kind IS NULL` gets
  `kind='image'` from **v2** (the old `actions.rs` re-open test is rewritten this way).
* A synthetic failing step rolls back and keeps the version; the next open retries.
* `user_version = TARGET + 1` refuses with the message (cargo test on a temp file; no e2e).
* A second `open_owner` while one holds the lock returns after the first finished (flock + version
  re-read), and `open_checked` refuses a version it does not know.
* Backup: created 0600 inside a 0700 folder, contains the newest row of a DB with uncommitted-to-
  main WAL frames (VACUUM INTO reads through the pager), prunes to 3 before writing, reuses a
  matching pair, refuses after 3 failures, and a read-only backup folder blocks the migration.
* Permissions: dirs 0700, DB/WAL 0600.

**`npm run e2e`**
* `/api/status` reports `schema: {version, target}` on a fresh DB (the only e2e change; the
  process-level refusal stays in cargo/shell, because the harness has one app and a failing
  `daemon.sh` fails the run).

## Resolutions (both reviews)

* Integration: `Step` enum (v1 is Rust); one `BEGIN IMMEDIATE` with an inside re-read; backup from a
  separate connection before the lock; `SCHEMA` frozen inside v1 behind the gate; fresh DB jumps to
  `TARGET`; legacy rule written down; `mem()` runs `apply`; the newer-version test moves to cargo;
  the `actions` backfill test is rebuilt by hand; call sites listed; `VACUUM INTO` replaces the
  backup feature/retention/integrity/disk/env subsystem (prune-before-write, 3 kept); the failure
  story is truthful (exit 78 + `RestartPreventExitStatus`); the manual section is a command.
* Security: no write on a newer DB (not even DDL); no silent skips anywhere; data dirs 0700 and
  DB/WAL 0600 with `UMask=0077`; `posd restore` instead of a copy recipe; seeds are visible events;
  `quick_check` before a data step; the backup failure is fail-closed; a restore cannot re-enable
  autonomous work silently (seeds default `enabled = 0` when job history exists).

## Out of scope

The schema changes themselves (Projects, labels, views add steps later), a UI for backups,
automatic restore, downgrade, and the e2e harness rework.
