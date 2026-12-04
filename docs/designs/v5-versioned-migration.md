# v5 phase 2 follow-up: versioned migration (draft)

* **Status:** Draft 2 after a security review (§Resolutions); an integration review is still folding
  in. Needs the author's go.
* **Why now:** `db::open` runs `SCHEMA` + an unversioned `migrate()` on **every** open, with
  `ALTER`s that fail harmlessly and a settings-marker seed. That carried phase 1; the next specs
  (Projects, labels, views) rewrite rows and add indexed queries, and a half-applied rewrite on a
  crash would be data loss. This spec makes upgrades explicit and reversible before that work.
* **Precondition:** phase 2 slice 1 built; 73 cargo + 24 e2e green.

## Today's contract (what changes)

* `open(path)`: WAL + busy timeout, `SCHEMA` (CREATE IF NOT EXISTS), `migrate()` (a list of
  `ALTER`s + seeds), all on every connection open (~3 per boot and one per background task).
* Nothing records a version; nothing refuses a database written by a **newer** binary; nothing
  backs up before changing data; a failed step is skipped silently (`let _ =`).
* The author's data is one file, `posd.db`, plus its WAL.

## Design

### Version and steps

* The database version lives in **`PRAGMA user_version`** (an integer in the SQLite header, no
  table to migrate first). `MIGRATIONS: &[(i64, &str)]` in `db.rs` is the ordered list; each step
  carries a version. A step is a **single transaction**; on error the transaction rolls back and
  the open **fails with a plain message** (never a silent skip).
* **v1 is structure only** (`data: false`): `CREATE … IF NOT EXISTS` + guarded `ALTER`s (a
  `PRAGMA table_info` check before each). Every seed and backfill that `migrate()` does today
  (`actions.kind`, the autopilot seed, the built-in agents) moves to **v2 (`data: true`)**, which
  therefore takes a backup first. A test opens a pre-backfill DB and proves v1 leaves
  `actions.kind IS NULL` untouched.
* New steps are appended with their own version; `user_version` is set in the same transaction as
  the step. A startup with `user_version` equal to the binary's target does nothing.
* **Two entry points.** `open_owner(path)` takes `<data>/.migrate.lock` with `flock`, backs up and
  applies; `serve` and `posd add` call it. `open_checked(path)` never migrates: it refuses when
  `user_version != TARGET` and is what every other call site uses (worker, scheduler, actions,
  autopilots, tests). `apply` re-reads `user_version` **inside** the `BEGIN IMMEDIATE`, not before
  it. A newer binary run as `posd add` while an older `serve` is up therefore refuses instead of
  migrating a live file under old code.

### Backup before any step that changes data

* `rusqlite` gains the **`backup` feature**; `open_owner` makes an **online backup** with
  `Connection::backup` to `<data>/backups/posd-<unix time>-v<from>.db` before any `data: true`
  step. The DB is first checked with `PRAGMA quick_check`: a damaged file is not migrated at all
  (refuse, name the folder, write the error).
* **Backup files are written safely:** the folder is created then `chmod 0700`; the file is
  `File::create_new` with mode `0600` (a same-second collision is an error, never an overwrite),
  written to `<name>.tmp`, verified (opens, `integrity_check`, contains the newest row from a DB
  with uncheckpointed WAL), then renamed; a failed write is deleted.
* **Retention runs before every attempt and after every outcome**, success or failure: the 5
  newest, and a backup for the same `(from, to)` is reused when it verifies. **Three consecutive
  failed attempts for the same pair refuse the daemon** instead of a full copy every 10 s (the
  service restarts on failure); the counter is a file in the backup folder, so it survives an
  unopenable DB.
* If the backup fails, the migration does not run (fail closed), and the message names the folder.
* **Disk:** `df` is checked on **both** the DB folder and the backup folder (they may differ),
  each needing **3×** the DB size; `df` unavailable means fail closed.
* **Permissions are part of this step:** the data dir and subfolders `0700`, `posd.db`, `-wal`
  and `-shm` `0600`, asserted by a test; `install.sh` sets `UMask=0077` in the unit. (Today's
  `0644` DB and WAL are the real leak; a 0600 backup in a 0755 folder is cosmetic.)
* `POS_BACKUP_DIR` and `POS_NO_BACKUP` are honored only under the existing e2e predicate
  (`POS_E2E=1` **and** `POS_CLAUDE` set, `sandbox_on()`); outside it they are ignored with a
  warning, and a backup dir outside `<data>` is refused. The resolved folder is logged on open.

### Newer database than the binary

* If `user_version > TARGET`, the open **fails**: "This database was written by a newer Personal
  OS (vX); update the app or run `posd restore <backup>`." No downgrade, no write. The message goes
  to stderr **and** `<data>/last-error`, and the process exits `EX_CONFIG` (78); the install unit
  gets `RestartPreventExitStatus=78`, so systemd stops looping and the journal keeps one readable
  line. The manual says where to look (`journalctl --user -u posd`, `<data>/last-error`).

### Recovery

* A crash inside a step leaves the transaction rolled back (SQLite guarantees that); the next
  start re-runs the same step. A crash between SQLite commits and later files is not possible
  because the version commits with the step.
* **Restore is a command, not a recipe:** `posd restore <backup>` takes the data lock, refuses if
  any `-wal`/`-shm` sidecar exists or a `posd` pid is alive, deletes the sidecars **before** the
  copy, copies with fsync + rename, then verifies `integrity_check` and `user_version <= TARGET`
  and writes an event/`last-error` line. The manual calls the command; hand-copying is not
  documented anywhere (a surviving newer WAL replays over the restored file and defeats the
  version gate).

## Code changes

* `db.rs`: `MIGRATIONS`, `TARGET_VERSION = MIGRATIONS.last().0` (derived, never hand-maintained; a
  test asserts versions are strictly increasing and equal their index), `apply(c, from)`,
  `backup(c, dir, from) -> Result<PathBuf, String>`, `check_version(c)`; `open` becomes
  `open(path) -> Result<Connection, String>` (call sites map the message) with the backup folder
  from `POS_BACKUP_DIR` or `<data>/backups`.
* **Every `db::open` call site** (main, worker, scheduler, actions ×4, autopilots, tests) moves to
  `open_owner`/`open_checked` and handles the error. `actions.rs:185`'s `if let Ok(c)` block — which
  writes the terminal state of a possibly-published video post — must never swallow the error:
  it writes `<data>/last-error` and an `action_unknown`-style event where the DB is readable, or a
  loud stderr line plus `last-error` when it is not. A grep test bans plain `db::open(` outside
  `db.rs`.
* `install.sh`: unchanged (no data steps).
* `GET /status` gains `schema: {version, target}` for visibility.

## Tests

**`cargo test`**
* v1 on an empty file and on a phase-2 database: no data change, `user_version = 1`.
* A synthetic step 2 that adds a table: applied once, version set, idempotent on reopen.
* A failing step (bad SQL) rolls back and leaves the version unchanged; the next open retries.
* A newer `user_version` is refused with the plain message.
* The backup: created 0600, opens, integrity_ok, retained to 5, skipped for a non-data step,
  and a migration does not run when the backup fails (read-only folder in a temp dir).
* Free-space refusal with `POS_MIN_FREE_GB`-style override.

**`npm run e2e`**
* The e2e daemon starts on a fresh DB and `/api/status` reports the version.
* A second e2e case opens the daemon on a copy with `user_version = target + 1` and expects the
  daemon to exit with the message on stderr.

## Resolutions (security review, draft 2)

Retention before/after every attempt with a reuse check and a 3-attempt fuse; every open call site
handles a typed error (no silent skips, especially the video-post terminal write); data dirs 0700
and DB/WAL 0600 plus `UMask=0077`; `open_owner` (flock) vs `open_checked`; v1 structure-only with
the seeds/backfill in a `data: true` v2; seeds write an event and default to disabled when job
history exists (a restore does not silently re-enable autonomous work); `posd restore` instead of
a copy recipe; `EX_CONFIG` + `RestartPreventExitStatus` for a newer DB; a derived `TARGET_VERSION`;
`quick_check` on the source; disk checked on both folders at 3×; safe backup files (0700 dir,
0600 `create_new`, tmp+verify+rename); env overrides only under the e2e predicate; migration
events plus `last-error` when the DB cannot be written.

## Out of scope

Schema changes themselves (Projects, labels, views come later and will add steps), a UI for
backups, automatic restore, and downgrade support.

## Review questions for the reviewers

1. Is `user_version` the right place, given a legacy DB has 0 and the phase‑1 schema is unversioned
   — how do we tell "v0 from before this feature" from "an empty file"?
2. One owner vs every connection checking: what breaks with WAL and multiple processes?
3. Does the online backup via rusqlite's `backup` cover WAL content, and what does `integrity_check`
   cost on a 100 MB DB?
4. Is failing the daemon the right downgrade answer, or should it start read-only?
