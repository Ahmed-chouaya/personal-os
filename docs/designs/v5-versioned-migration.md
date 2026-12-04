# v5 phase 2 follow-up: versioned migration (draft)

* **Status:** Draft; two fresh reviewers will critique it before build. Needs the author's go.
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
* The existing `SCHEMA`/`migrate()` become **step 1** (`v1`), rewritten as `CREATE … IF NOT
  EXISTS` + guarded `ALTER`s inside one transaction (the harmless-failure pattern becomes a table
  check: `PRAGMA table_info` before each `ALTER`). No data rewrite in v1.
* New steps are appended with their own version; `user_version` is set in the same transaction as
  the step. A startup with `user_version` equal to the binary's target does nothing.
* **One owner**: the daemon's first connection (`main`) runs migrations; the other connections
  and background tasks only check the version (a migration takes an exclusive lock, so a racing
  open waits on the busy timeout and then finds the version done).

### Backup before any step that changes data

* Before running steps whose version is **above the current** and that touch data (a `data: true`
  flag per step; v1 is false), `open` makes an **online backup** with SQLite's backup API
  (`Connection::backup`) to `<data>/backups/posd-<unix time>-v<from>.db`, mode **0600**, and
  checks it opens and passes `PRAGMA integrity_check`.
* If the backup fails, the migration does not run (fail closed) with a message naming the folder.
* Retention: keep the **5 newest** backups; older ones are deleted after a successful migration.
  `POS_BACKUP_DIR` overrides the folder for e2e; `POS_NO_BACKUP=1` is refused outside e2e.
* Disk: refuse when free space is under 2× the DB size (the `df` helper the studio already uses).

### Newer database than the binary

* If `user_version > TARGET`, the open **fails**: "This database was written by a newer Personal
  OS (vX); update the app or restore a backup from <folder>." No downgrade, no write. The
  dashboard shows the daemon error as it does today (the daemon exits, systemd restarts it and it
  keeps exiting with that line in the journal).

### Recovery

* A crash inside a step leaves the transaction rolled back (SQLite guarantees that); the next
  start re-runs the same step. A crash between SQLite commits and later files is not possible
  because the version commits with the step.
* Restoring is manual and documented: stop `posd`, copy a backup over `posd.db` (and delete its
  `-wal`/`-shm`), start `posd`. The manual gets this exact recipe.

## Code changes

* `db.rs`: `TARGET_VERSION`, `MIGRATIONS`, `apply(c, from) -> Result<i64, String>`,
  `backup(c, dir, from) -> Result<PathBuf, String>`, `check_version(c)`; `open` becomes
  `open(path) -> Result<Connection, String>` (call sites map the message) with the backup folder
  from `POS_BACKUP_DIR` or `<data>/backups`.
* `main.rs`/`api.rs`/`actions.rs`/worker: unwrap → a startup failure that prints the message and
  exits non-zero (systemd behaviour stays).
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
