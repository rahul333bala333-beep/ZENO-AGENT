//! SQLite store with reversible migrations, foreign keys and transactional
//! state transitions. Retention: redacted task summaries for 7 days.

use crate::ids;
use crate::policy::Grant;
use crate::task::TaskState;
use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;
use std::path::Path;

pub const RETENTION_DAYS: i64 = 7;

struct Migration {
    version: i64,
    up: &'static str,
    down: &'static str,
}

const MIGRATIONS: &[Migration] = &[
    Migration {
        version: 1,
        up: include_str!("../migrations/0001_init.up.sql"),
        down: include_str!("../migrations/0001_init.down.sql"),
    },
    Migration {
        version: 2,
        up: include_str!("../migrations/0002_routines_jobs.up.sql"),
        down: include_str!("../migrations/0002_routines_jobs.down.sql"),
    },
    Migration {
        version: 3,
        up: include_str!("../migrations/0003_notifications_reminders.up.sql"),
        down: include_str!("../migrations/0003_notifications_reminders.down.sql"),
    },
    Migration {
        version: 4,
        up: include_str!("../migrations/0004_routine_versions.up.sql"),
        down: include_str!("../migrations/0004_routine_versions.down.sql"),
    },
    Migration {
        version: 5,
        up: include_str!("../migrations/0005_schedules.up.sql"),
        down: include_str!("../migrations/0005_schedules.down.sql"),
    },
];

pub const LATEST_SCHEMA: i64 = 5;

#[derive(Debug, Clone, Serialize)]
pub struct ScheduleRow {
    pub id: String,
    pub routine: String,
    pub rule_json: String,
    pub next_run: Option<String>,
    pub last_run: Option<String>,
    pub last_result: Option<String>,
    pub active: bool,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct RoutineVersionRow {
    pub name: String,
    pub version: i64,
    pub steps_json: String,
    pub saved_at: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct NotificationRow {
    pub id: String,
    pub rule: String,
    pub title: String,
    pub body: String,
    pub source: String,
    pub measured_at: String,
    pub queued: bool,
    pub read: bool,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct ReminderRow {
    pub id: String,
    pub text: String,
    pub due_at: String,
    pub created_at: String,
    pub state: String,
    pub fired_at: Option<String>,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct RoutineRow {
    pub name: String,
    pub version: i64,
    pub steps_json: String,
    pub active: bool,
    pub updated_at: String,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct JobRow {
    pub id: String,
    pub kind: String,
    pub title: String,
    pub state: String,
    pub last_signal: Option<String>,
    pub started_at: String,
    pub ended_at: Option<String>,
}

#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error("sqlite: {0}")]
    Sqlite(#[from] rusqlite::Error),
    #[error("invalid state transition {0} -> {1}")]
    BadTransition(String, String),
    #[error("not found")]
    NotFound,
    #[error("database backup failed: {0}")]
    Backup(String),
    #[error("the database file is damaged ({0}); it was left untouched")]
    Corrupt(String),
    #[error("database files are inconsistent: {0}")]
    Inconsistent(String),
}

fn table_count(c: &Connection) -> i64 {
    c.query_row("SELECT COUNT(*) FROM sqlite_master WHERE type='table'", [], |r| r.get(0)).unwrap_or(0)
}

fn schema_of(c: &Connection) -> i64 {
    c.query_row("SELECT COALESCE(MAX(version),0) FROM schema_migrations", [], |r| r.get(0)).unwrap_or(0)
}

/// Disposable upgrade check: copy `src` (and its -wal/-shm) into a new
/// temporary folder, upgrade the copy, and report what was kept. The source
/// files are only read (copied), never opened for writing.
pub fn upgrade_copy_report(src: &Path) -> Result<serde_json::Value, String> {
    let name = src.file_name().ok_or("no file name")?.to_string_lossy().to_string();
    let dir = std::env::temp_dir().join(format!("zeno-upgrade-test-{}", ids::new_id("t")));
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let mut copied = Vec::new();
    for sfx in ["", "-wal", "-shm"] {
        let from = src.with_file_name(format!("{name}{sfx}"));
        if from.exists() {
            std::fs::copy(&from, dir.join(format!("zeno.db{sfx}"))).map_err(|e| e.to_string())?;
            copied.push(format!("{name}{sfx}"));
        }
    }
    // Backups next to it too: opening may need them (lost WAL, empty file).
    for b in list_backups(src) {
        let bp = Path::new(&b.path);
        if let Some(f) = bp.file_name().map(|n| n.to_string_lossy().to_string()) {
            let to = dir.join(f.replacen(&name, "zeno.db", 1));
            std::fs::copy(bp, &to).map_err(|e| e.to_string())?;
            copied.push(f);
        }
    }
    let copy = dir.join("zeno.db");
    let (v0, r0) = {
        let c = Connection::open(&copy).map_err(|e| e.to_string())?;
        (schema_of(&c), user_rows(&c))
    };
    let result = Store::open(&copy);
    let report = match &result {
        Ok(s) => serde_json::json!({
            "ok": true, "copied": copied, "folder": dir,
            "before": {"schema": v0, "user_rows": r0},
            "after": {"schema": s.schema_version().unwrap_or(-1), "user_rows": user_rows(&s.conn),
                      "integrity": s.conn.query_row("PRAGMA integrity_check", [], |r| r.get::<_, String>(0)).unwrap_or_default()},
            "backup": backup_path(&copy, v0).exists(),
            "open_report": s.open_report(),
        }),
        Err(e) => serde_json::json!({"ok": false, "copied": copied, "folder": dir, "before": {"schema": v0, "user_rows": r0}, "error": e.to_string()}),
    };
    Ok(report)
}

/// Rows the user would miss (grants, preferences, tasks); 0 if unreadable.
fn user_rows(c: &Connection) -> i64 {
    ["grants", "preferences", "tasks"]
        .iter()
        .map(|t| c.query_row(&format!("SELECT COUNT(*) FROM {t}"), [], |r| r.get::<_, i64>(0)).unwrap_or(0))
        .sum()
}

/// `zeno.db` -> `zeno.db.v2.bak`.
pub fn backup_path(path: &Path, version: i64) -> std::path::PathBuf {
    let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| "zeno.db".into());
    path.with_file_name(format!("{name}.v{version}.bak"))
}

pub struct Store {
    conn: Connection,
    report: OpenReport,
}

/// What `Store::open` had to do, for the UI and the log.
#[derive(Debug, Clone, Default, Serialize)]
pub struct OpenReport {
    /// A backup that was put in place because the database was missing or empty.
    pub restored_from: Option<String>,
    /// The database file was damaged (what the check said); it was kept aside.
    pub damaged: Option<String>,
    /// Files moved aside (never deleted): empty databases, WALs without a database.
    pub moved_aside: Vec<String>,
    /// Schema upgrade (from, to), if one ran.
    pub migrated: Option<(i64, i64)>,
    /// The WAL was folded into the main file after opening.
    pub checkpointed: bool,
}

/// A backup file found next to the database.
#[derive(Debug, Clone, Serialize)]
pub struct BackupInfo {
    pub path: String,
    pub schema: i64,
    pub user_rows: i64,
    pub ok: bool,
    pub modified_unix: i64,
}

const AUTO_BACKUP_KEEP: usize = 3;

fn mtime(p: &Path) -> i64 {
    std::fs::metadata(p)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// Inspect one backup read-only.
pub fn inspect_backup(p: &Path) -> BackupInfo {
    let flags = rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX;
    let (ok, schema, rows) = match Connection::open_with_flags(p, flags) {
        Ok(c) => {
            let q: String = c.query_row("PRAGMA quick_check", [], |r| r.get(0)).unwrap_or_default();
            let ok = q == "ok" && table_count(&c) > 0;
            (ok, schema_of(&c), user_rows(&c))
        }
        Err(_) => (false, 0, 0),
    };
    BackupInfo { path: p.to_string_lossy().to_string(), schema, user_rows: rows, ok, modified_unix: mtime(p) }
}

/// Every `<name>.v<N>.bak` / `<name>.auto-<time>.bak` / `<name>.manual-<time>.bak`
/// next to `db`, newest first.
pub fn list_backups(db: &Path) -> Vec<BackupInfo> {
    let name = db.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| "zeno.db".into());
    let dir = db.parent().map(Path::to_path_buf).unwrap_or_default();
    let mut out: Vec<BackupInfo> = std::fs::read_dir(&dir)
        .map(|rd| {
            rd.flatten()
                .map(|e| e.path())
                .filter(|p| {
                    let f = p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                    f.starts_with(&format!("{name}.")) && f.ends_with(".bak")
                })
                .map(|p| inspect_backup(&p))
                .collect()
        })
        .unwrap_or_default();
    out.sort_by(|a, b| b.modified_unix.cmp(&a.modified_unix).then(b.path.cmp(&a.path)));
    out
}

/// Newest backup that passes its check and is not from a newer schema.
fn best_backup(db: &Path) -> Option<BackupInfo> {
    list_backups(db).into_iter().find(|b| b.ok && b.schema <= LATEST_SCHEMA && b.schema > 0)
}

/// Put `backup` in place of `db` (the store must not be open). The current
/// files are moved aside to `<name>.before-restore-<time>`, never deleted.
pub fn restore_backup(db: &Path, backup: &Path) -> Result<Vec<String>, StoreError> {
    let info = inspect_backup(backup);
    if !info.ok {
        return Err(StoreError::Backup(format!("{} failed its check; nothing was changed", backup.display())));
    }
    if info.schema > LATEST_SCHEMA {
        return Err(StoreError::Backup(format!("{} is from a newer ZENO (schema {}); nothing was changed", backup.display(), info.schema)));
    }
    let name = db.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| "zeno.db".into());
    let stamp = ids::now().unix_timestamp();
    let mut moved = Vec::new();
    for sfx in ["", "-wal", "-shm"] {
        let from = db.with_file_name(format!("{name}{sfx}"));
        if from.exists() {
            let to = db.with_file_name(format!("{name}.before-restore-{stamp}{sfx}"));
            std::fs::rename(&from, &to).map_err(|e| StoreError::Backup(e.to_string()))?;
            moved.push(to.to_string_lossy().to_string());
        }
    }
    let tmp = db.with_file_name(format!("{name}.restoring"));
    std::fs::copy(backup, &tmp).map_err(|e| StoreError::Backup(e.to_string()))?;
    std::fs::rename(&tmp, db).map_err(|e| StoreError::Backup(e.to_string()))?;
    let after = inspect_backup(db);
    if !after.ok || after.user_rows != info.user_rows {
        return Err(StoreError::Backup("the restored copy did not match the backup".into()));
    }
    Ok(moved)
}

#[derive(Debug, Clone, Serialize)]
pub struct TaskRow {
    pub id: String,
    pub state: String,
    pub revision: i64,
    pub summary: String,
    pub source: String,
    pub started_at: String,
    pub ended_at: Option<String>,
    pub result_text: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct StepRow {
    pub id: String,
    pub ordinal: i64,
    pub revision: i64,
    pub tool: String,
    pub status: String,
    pub error_code: Option<String>,
    pub evidence: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct RecoveryReport {
    pub interrupted_tasks: usize,
    pub unknown_intents: usize,
    pub expired_grants: usize,
    pub purged_tasks: usize,
}

/// What is wrong with the file, or None when it is sound. Errors that say
/// nothing about the file itself (locked, no access) are passed on.
fn damage(conn: &Connection) -> Result<Option<String>, StoreError> {
    match conn.query_row("PRAGMA quick_check", [], |r| r.get::<_, String>(0)) {
        Ok(ok) if ok == "ok" => Ok(None),
        Ok(problem) => Ok(Some(problem)),
        Err(rusqlite::Error::SqliteFailure(e, m)) if matches!(e.code, rusqlite::ErrorCode::DatabaseCorrupt | rusqlite::ErrorCode::NotADatabase) => Ok(Some(m.unwrap_or_else(|| e.to_string()))),
        Err(e) => Err(e.into()),
    }
}

impl Store {
    /// Open the database file safely.
    ///
    /// * An existing file is checked first (`quick_check`). A damaged file is
    ///   moved aside to `<name>.damaged-<time>` (never deleted or changed),
    ///   the newest verified backup takes its place, and the report says so.
    ///   A file that can't be read for another reason (in use, no access) is
    ///   an error: nothing is moved.
    /// * A file that exists but has no tables (for example its WAL was lost)
    ///   is moved aside to `<name>.orphan-<time>` before a new database is
    ///   created, so nothing is silently overwritten.
    /// * Before migrating, a consistent copy is written with `VACUUM INTO`
    ///   (it includes pages still in the WAL) to `<name>.v<old>.bak` and
    ///   checked: it must pass `quick_check` and hold the same rows.
    /// * The connection that migrates must see the same schema version and
    ///   rows as the one that made the backup; otherwise nothing is written.
    /// * All pending migrations run in one transaction. Afterwards the rows
    ///   the user would miss (grants, preferences, tasks) must all still be
    ///   there; otherwise the backup is restored and the error returned.
    pub fn open(path: &Path) -> Result<Self, StoreError> {
        let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| "zeno.db".into());
        let side = |suffix: &str| path.with_file_name(format!("{name}{suffix}"));
        let mut report = OpenReport::default();
        let stamp = ids::now().unix_timestamp();
        let move_aside = |report: &mut OpenReport, tag: &str| {
            for sfx in ["", "-wal", "-shm"] {
                let from = side(sfx);
                if from.exists() {
                    let to = side(&format!(".{tag}-{stamp}{sfx}"));
                    if std::fs::rename(&from, &to).is_ok() {
                        report.moved_aside.push(to.to_string_lossy().to_string());
                    }
                }
            }
        };
        let main_len = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
        let wal_len = std::fs::metadata(side("-wal")).map(|m| m.len()).unwrap_or(0);
        if main_len == 0 && wal_len > 0 {
            // A WAL without its database can't be replayed safely: keep it aside.
            move_aside(&mut report, "orphan");
        }
        let mut existed = main_len > 0;
        if existed {
            let conn = Connection::open(path)?;
            if let Some(why) = damage(&conn)? {
                drop(conn);
                move_aside(&mut report, "damaged");
                if path.exists() {
                    return Err(StoreError::Corrupt(why));
                }
                report.damaged = Some(why);
                existed = false;
            } else if table_count(&conn) == 0 {
                // Existing file without a schema (for example its WAL was
                // lost): keep it aside, never reuse it in place.
                drop(conn);
                move_aside(&mut report, "orphan");
                existed = false;
            }
        }
        if !existed {
            // Never start empty when a verified backup is there.
            if let Some(b) = best_backup(path) {
                std::fs::copy(&b.path, path).map_err(|e| StoreError::Backup(e.to_string()))?;
                let _ = std::fs::remove_file(side("-wal"));
                let _ = std::fs::remove_file(side("-shm"));
                report.restored_from = Some(b.path.clone());
                existed = true;
            }
        }
        let mut backup: Option<std::path::PathBuf> = None;
        let mut before: Option<(i64, i64)> = None; // (schema version, user rows)
        if existed {
            let conn = Connection::open(path)?;
            let ok: String = conn.query_row("PRAGMA quick_check", [], |r| r.get(0)).unwrap_or_else(|e| e.to_string());
            if ok != "ok" {
                return Err(StoreError::Corrupt(ok));
            }
            {
                let v = schema_of(&conn);
                let rows = user_rows(&conn);
                before = Some((v, rows));
                if v < LATEST_SCHEMA {
                    let b = backup_path(path, v);
                    let _ = std::fs::remove_file(&b);
                    conn.execute("VACUUM INTO ?1", params![b.to_string_lossy()]).map_err(|e| StoreError::Backup(e.to_string()))?;
                    let bc = Connection::open(&b).map_err(|e| StoreError::Backup(e.to_string()))?;
                    let bok: String = bc.query_row("PRAGMA quick_check", [], |r| r.get(0)).unwrap_or_default();
                    if bok != "ok" || user_rows(&bc) != rows || schema_of(&bc) != v {
                        return Err(StoreError::Backup("the backup copy did not match the database; nothing was changed".into()));
                    }
                    backup = Some(b);
                }
            }
        }
        let conn = Connection::open(path)?;
        if let Some((v, rows)) = before {
            // Same files, second connection: it must see exactly what the first saw.
            if schema_of(&conn) != v || user_rows(&conn) != rows {
                return Err(StoreError::Inconsistent(format!(
                    "the database files changed between checks (schema {v} -> {}, rows {rows} -> {}); nothing was changed",
                    schema_of(&conn),
                    user_rows(&conn)
                )));
            }
        }
        let opened = Self::init(conn).and_then(|s| match before {
            Some((_, rows)) if user_rows(&s.conn) != rows => Err(StoreError::Backup(format!(
                "the upgrade changed the number of saved records ({rows} -> {}); the previous copy was restored",
                user_rows(&s.conn)
            ))),
            _ => Ok(s),
        });
        match opened {
            Ok(mut s) => {
                if let Some((v, _)) = before {
                    if v < LATEST_SCHEMA {
                        report.migrated = Some((v, LATEST_SCHEMA));
                    }
                }
                // Fold the WAL into the main file now, so the database never
                // depends on a WAL that could be lost or separated from it.
                report.checkpointed = s.checkpoint();
                s.report = report;
                Ok(s)
            }
            Err(e) => {
                if let Some(b) = &backup {
                    // Drop the half-migrated WAL so it can't be replayed onto the restored copy.
                    let _ = std::fs::remove_file(side("-wal"));
                    let _ = std::fs::remove_file(side("-shm"));
                    let _ = std::fs::copy(b, path);
                }
                Err(e)
            }
        }
    }

    pub fn open_in_memory() -> Result<Self, StoreError> {
        Self::init(Connection::open_in_memory()?)
    }

    fn init(conn: Connection) -> Result<Self, StoreError> {
        conn.pragma_update(None, "foreign_keys", "ON")?;
        conn.pragma_update(None, "journal_mode", "WAL").ok();
        // FULL: a committed task or grant survives a power loss.
        conn.pragma_update(None, "synchronous", "FULL").ok();
        // Checkpoint often (pages): the main file stays close to current.
        conn.pragma_update(None, "wal_autocheckpoint", 200).ok();
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS schema_migrations (version INTEGER PRIMARY KEY, applied_at TEXT NOT NULL);",
        )?;
        let mut s = Store { conn, report: OpenReport::default() };
        s.migrate_up()?;
        Ok(s)
    }

    /// What opening the database involved (restore, files moved aside, upgrade).
    pub fn open_report(&self) -> &OpenReport {
        &self.report
    }

    /// Copy every WAL page into the main file and truncate the WAL.
    /// Returns whether the checkpoint completed (not busy).
    pub fn checkpoint(&self) -> bool {
        self.conn
            .query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |r| r.get::<_, i64>(0))
            .map(|busy| busy == 0)
            .unwrap_or(false)
    }

    /// Integrity and size facts for diagnostics (read-only).
    pub fn health(&self) -> serde_json::Value {
        let integrity: String = self.conn.query_row("PRAGMA quick_check", [], |r| r.get(0)).unwrap_or_else(|e| e.to_string());
        let path = self.conn.path().map(|p| p.to_string()).unwrap_or_default();
        let wal = if path.is_empty() { 0 } else { std::fs::metadata(format!("{path}-wal")).map(|m| m.len()).unwrap_or(0) };
        let main = if path.is_empty() { 0 } else { std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0) };
        serde_json::json!({
            "path": path, "integrity": integrity, "schema": self.schema_version().unwrap_or(-1),
            "user_rows": user_rows(&self.conn), "main_bytes": main, "wal_bytes": wal,
            "backups": if path.is_empty() { vec![] } else { list_backups(Path::new(&path)) },
            "open_report": self.report,
        })
    }

    /// Write a verified copy next to the database: `<name>.<kind>-<time>.bak`
    /// (`kind` = auto or manual). Auto copies beyond the newest 3 are removed.
    pub fn backup_now(&self, kind: &str) -> Result<BackupInfo, StoreError> {
        let path = self.conn.path().map(|p| p.to_string()).filter(|p| !p.is_empty()).ok_or_else(|| StoreError::Backup("in-memory database".into()))?;
        let db = Path::new(&path);
        let name = db.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| "zeno.db".into());
        let stamp = ids::now().unix_timestamp();
        let b = db.with_file_name(format!("{name}.{kind}-{stamp}.bak"));
        let _ = std::fs::remove_file(&b);
        self.conn.execute("VACUUM INTO ?1", params![b.to_string_lossy()]).map_err(|e| StoreError::Backup(e.to_string()))?;
        let info = inspect_backup(&b);
        if !info.ok || info.user_rows != user_rows(&self.conn) {
            let _ = std::fs::remove_file(&b);
            return Err(StoreError::Backup("the backup copy did not match the database".into()));
        }
        if kind == "auto" {
            // Keep the copy just made plus the newest others, up to 3 in all.
            let autos: Vec<BackupInfo> = list_backups(db).into_iter().filter(|x| x.path.contains(&format!("{name}.auto-")) && x.path != info.path).collect();
            for old in autos.iter().skip(AUTO_BACKUP_KEEP - 1) {
                let _ = std::fs::remove_file(&old.path);
            }
        }
        Ok(info)
    }

    /// Auto backup when the newest auto copy is older than `max_age_s`.
    pub fn auto_backup_if_due(&self, max_age_s: i64) -> Option<BackupInfo> {
        let path = self.conn.path().map(|p| p.to_string()).filter(|p| !p.is_empty())?;
        let name = Path::new(&path).file_name()?.to_string_lossy().to_string();
        let newest = list_backups(Path::new(&path)).into_iter().find(|b| b.path.contains(&format!("{name}.auto-")) && b.ok);
        let due = newest.map(|b| ids::now().unix_timestamp() - b.modified_unix >= max_age_s).unwrap_or(true);
        if due && user_rows(&self.conn) > 0 {
            self.backup_now("auto").ok()
        } else {
            None
        }
    }

    pub fn schema_version(&self) -> Result<i64, StoreError> {
        Ok(self
            .conn
            .query_row("SELECT COALESCE(MAX(version),0) FROM schema_migrations", [], |r| r.get(0))?)
    }

    /// Apply every pending migration in ONE transaction: an upgrade either
    /// completes or leaves the database exactly as it was.
    pub fn migrate_up(&mut self) -> Result<(), StoreError> {
        let current = self.schema_version()?;
        let pending: Vec<&Migration> = MIGRATIONS.iter().filter(|m| m.version > current).collect();
        if pending.is_empty() {
            return Ok(());
        }
        let tx = self.conn.transaction()?;
        for m in pending {
            tx.execute_batch(m.up)?;
            tx.execute("INSERT INTO schema_migrations(version, applied_at) VALUES (?1, ?2)", params![m.version, ids::now_rfc3339()])?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Reverse migrations down to `target` (exclusive of target's own up).
    pub fn migrate_down(&mut self, target: i64) -> Result<(), StoreError> {
        let current = self.schema_version()?;
        for m in MIGRATIONS.iter().rev().filter(|m| m.version > target && m.version <= current) {
            let tx = self.conn.transaction()?;
            tx.execute_batch(m.down)?;
            tx.execute("DELETE FROM schema_migrations WHERE version = ?1", params![m.version])?;
            tx.commit()?;
        }
        Ok(())
    }

    // ---------- routines ----------

    /// Save a routine; a changed routine gets a new version.
    pub fn save_routine(&self, name: &str, steps_json: &str) -> Result<i64, StoreError> {
        let now = ids::now_rfc3339();
        let current: Option<(i64, String)> = self
            .conn
            .query_row("SELECT version, steps_json FROM routines WHERE name = ?1", params![name], |r| Ok((r.get(0)?, r.get(1)?)))
            .optional()?;
        let version = match current {
            Some((v, s)) if s == steps_json => return Ok(v),
            Some((v, _)) => v + 1,
            None => 1,
        };
        // Continue numbering past any earlier (deleted) versions.
        let max_hist: i64 = self.conn.query_row("SELECT COALESCE(MAX(version),0) FROM routine_versions WHERE name=?1", params![name], |r| r.get(0))?;
        let version = version.max(max_hist + 1);
        let tx = self.conn.unchecked_transaction()?;
        tx.execute(
            "INSERT INTO routines(name, version, steps_json, active, created_at, updated_at) VALUES (?1, ?2, ?3, 1, ?4, ?4)
             ON CONFLICT(name) DO UPDATE SET version = excluded.version, steps_json = excluded.steps_json, updated_at = excluded.updated_at",
            params![name, version, steps_json, now],
        )?;
        tx.execute("INSERT OR REPLACE INTO routine_versions(name, version, steps_json, saved_at) VALUES (?1,?2,?3,?4)", params![name, version, steps_json, now])?;
        tx.commit()?;
        Ok(version)
    }

    pub fn routine_versions(&self, name: &str) -> Result<Vec<RoutineVersionRow>, StoreError> {
        let mut st = self.conn.prepare("SELECT name, version, steps_json, saved_at FROM routine_versions WHERE name=?1 ORDER BY version DESC")?;
        let rows = st
            .query_map(params![name], |r| Ok(RoutineVersionRow { name: r.get(0)?, version: r.get(1)?, steps_json: r.get(2)?, saved_at: r.get(3)? }))?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    pub fn list_routines(&self) -> Result<Vec<RoutineRow>, StoreError> {
        let mut st = self.conn.prepare("SELECT name, version, steps_json, active, updated_at FROM routines ORDER BY name")?;
        let rows = st
            .query_map([], |r| Ok(RoutineRow { name: r.get(0)?, version: r.get(1)?, steps_json: r.get(2)?, active: r.get::<_, i64>(3)? != 0, updated_at: r.get(4)? }))?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    pub fn set_routine_active(&self, name: &str, active: bool) -> Result<bool, StoreError> {
        Ok(self.conn.execute("UPDATE routines SET active = ?2 WHERE name = ?1", params![name, active as i64])? > 0)
    }

    pub fn delete_routine(&self, name: &str) -> Result<bool, StoreError> {
        Ok(self.conn.execute("DELETE FROM routines WHERE name = ?1", params![name])? > 0)
    }

    // ---------- jobs ----------

    pub fn insert_job(&self, id: &str, task_id: Option<&str>, kind: &str, title: &str, deadline: Option<&str>) -> Result<(), StoreError> {
        self.conn.execute(
            "INSERT INTO jobs(id, task_id, kind, title, deadline, state, started_at) VALUES (?1, ?2, ?3, ?4, ?5, 'running', ?6)",
            params![id, task_id, kind, title, deadline, ids::now_rfc3339()],
        )?;
        Ok(())
    }

    pub fn update_job(&self, id: &str, state: &str, last_signal: Option<&str>) -> Result<(), StoreError> {
        let ended = if state == "running" { None } else { Some(ids::now_rfc3339()) };
        self.conn.execute(
            "UPDATE jobs SET state = ?2, last_signal = COALESCE(?3, last_signal), ended_at = COALESCE(?4, ended_at) WHERE id = ?1",
            params![id, state, last_signal, ended],
        )?;
        Ok(())
    }

    pub fn list_jobs(&self, limit: usize) -> Result<Vec<JobRow>, StoreError> {
        let mut st = self.conn.prepare("SELECT id, kind, title, state, last_signal, started_at, ended_at FROM jobs ORDER BY started_at DESC LIMIT ?1")?;
        let rows = st
            .query_map(params![limit as i64], |r| {
                Ok(JobRow { id: r.get(0)?, kind: r.get(1)?, title: r.get(2)?, state: r.get(3)?, last_signal: r.get(4)?, started_at: r.get(5)?, ended_at: r.get(6)? })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    // ---------- tasks ----------

    pub fn insert_task(&self, id: &str, summary: &str, source: &str) -> Result<(), StoreError> {
        self.conn.execute(
            "INSERT INTO tasks(id, state, revision, summary, source, started_at) VALUES (?1,'queued',1,?2,?3,?4)",
            params![id, summary, source, ids::now_rfc3339()],
        )?;
        Ok(())
    }

    /// Transactional, validated state transition.
    pub fn transition(&mut self, id: &str, next: TaskState) -> Result<TaskState, StoreError> {
        let tx = self.conn.transaction()?;
        let cur: Option<String> = tx
            .query_row("SELECT state FROM tasks WHERE id = ?1", params![id], |r| r.get(0))
            .optional()?;
        let cur = cur.ok_or(StoreError::NotFound)?;
        let cur_state = TaskState::parse(&cur).ok_or(StoreError::NotFound)?;
        if cur_state == next {
            tx.commit()?;
            return Ok(next);
        }
        if !cur_state.can_transition_to(next) {
            return Err(StoreError::BadTransition(cur, next.as_str().into()));
        }
        let ended = if next.is_terminal() { Some(ids::now_rfc3339()) } else { None };
        tx.execute(
            "UPDATE tasks SET state = ?2, ended_at = COALESCE(?3, ended_at) WHERE id = ?1",
            params![id, next.as_str(), ended],
        )?;
        tx.commit()?;
        Ok(next)
    }

    pub fn set_revision(&self, id: &str, revision: u32) -> Result<(), StoreError> {
        self.conn.execute("UPDATE tasks SET revision = ?2 WHERE id = ?1", params![id, revision])?;
        Ok(())
    }

    pub fn set_result_text(&self, id: &str, text: &str) -> Result<(), StoreError> {
        self.conn.execute("UPDATE tasks SET result_text = ?2 WHERE id = ?1", params![id, text])?;
        Ok(())
    }

    pub fn task_state(&self, id: &str) -> Result<Option<String>, StoreError> {
        Ok(self
            .conn
            .query_row("SELECT state FROM tasks WHERE id = ?1", params![id], |r| r.get(0))
            .optional()?)
    }

    pub fn list_tasks(&self, limit: usize) -> Result<Vec<TaskRow>, StoreError> {
        let mut st = self.conn.prepare(
            "SELECT id,state,revision,summary,source,started_at,ended_at,result_text FROM tasks ORDER BY started_at DESC LIMIT ?1",
        )?;
        let rows = st
            .query_map(params![limit as i64], |r| {
                Ok(TaskRow {
                    id: r.get(0)?,
                    state: r.get(1)?,
                    revision: r.get(2)?,
                    summary: r.get(3)?,
                    source: r.get(4)?,
                    started_at: r.get(5)?,
                    ended_at: r.get(6)?,
                    result_text: r.get(7)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    // ---------- steps ----------

    pub fn insert_step(&self, id: &str, task_id: &str, revision: u32, ordinal: u32, tool: &str) -> Result<(), StoreError> {
        self.conn.execute(
            "INSERT INTO steps(id, task_id, revision, ordinal, tool, status, updated_at) VALUES (?1,?2,?3,?4,?5,'planned',?6)",
            params![id, task_id, revision, ordinal, tool, ids::now_rfc3339()],
        )?;
        Ok(())
    }

    pub fn update_step(
        &self,
        id: &str,
        status: &str,
        error_code: Option<&str>,
        evidence: &str,
        operation_id: Option<&str>,
    ) -> Result<(), StoreError> {
        self.conn.execute(
            "UPDATE steps SET status=?2, error_code=?3, evidence=?4, operation_id=COALESCE(?5,operation_id), updated_at=?6 WHERE id=?1",
            params![id, status, error_code, evidence, operation_id, ids::now_rfc3339()],
        )?;
        Ok(())
    }

    pub fn list_steps(&self, task_id: &str) -> Result<Vec<StepRow>, StoreError> {
        let mut st = self.conn.prepare(
            "SELECT id,ordinal,revision,tool,status,error_code,evidence FROM steps WHERE task_id=?1 ORDER BY revision, ordinal",
        )?;
        let rows = st
            .query_map(params![task_id], |r| {
                Ok(StepRow {
                    id: r.get(0)?,
                    ordinal: r.get(1)?,
                    revision: r.get(2)?,
                    tool: r.get(3)?,
                    status: r.get(4)?,
                    error_code: r.get(5)?,
                    evidence: r.get(6)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    // ---------- operation intents ----------

    pub fn record_intent(&self, operation_id: &str, step_id: &str, tool: &str, args_digest: &str) -> Result<(), StoreError> {
        self.conn.execute(
            "INSERT INTO intents(operation_id, step_id, tool, args_digest, state, created_at) VALUES (?1,?2,?3,?4,'pending',?5)",
            params![operation_id, step_id, tool, args_digest, ids::now_rfc3339()],
        )?;
        Ok(())
    }

    pub fn resolve_intent(&self, operation_id: &str, state: &str) -> Result<(), StoreError> {
        self.conn.execute(
            "UPDATE intents SET state=?2, resolved_at=?3 WHERE operation_id=?1 AND state='pending'",
            params![operation_id, state, ids::now_rfc3339()],
        )?;
        Ok(())
    }

    pub fn intent_state(&self, operation_id: &str) -> Result<Option<String>, StoreError> {
        Ok(self
            .conn
            .query_row("SELECT state FROM intents WHERE operation_id=?1", params![operation_id], |r| r.get(0))
            .optional()?)
    }

    // ---------- grants ----------

    pub fn upsert_grant(&self, g: &Grant) -> Result<(), StoreError> {
        self.conn.execute(
            "INSERT INTO grants(id, scope_kind, scope_value, expires_at, created_at) VALUES (?1,?2,?3,?4,?5)
             ON CONFLICT(scope_kind, scope_value) DO UPDATE SET expires_at=excluded.expires_at",
            params![g.id, g.scope_kind, g.scope_value, g.expires_at, ids::now_rfc3339()],
        )?;
        Ok(())
    }

    pub fn delete_grant(&self, scope_kind: &str, scope_value: &str) -> Result<bool, StoreError> {
        Ok(self.conn.execute(
            "DELETE FROM grants WHERE scope_kind=?1 AND scope_value=?2",
            params![scope_kind, scope_value],
        )? > 0)
    }

    pub fn load_grants(&self) -> Result<Vec<Grant>, StoreError> {
        let mut st = self.conn.prepare("SELECT id,scope_kind,scope_value,expires_at FROM grants ORDER BY created_at")?;
        let rows = st
            .query_map([], |r| {
                Ok(Grant { id: r.get(0)?, scope_kind: r.get(1)?, scope_value: r.get(2)?, expires_at: r.get(3)? })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    // ---------- preferences ----------

    pub fn set_pref(&self, key: &str, value: &str) -> Result<(), StoreError> {
        self.conn.execute(
            "INSERT INTO preferences(key,value) VALUES (?1,?2) ON CONFLICT(key) DO UPDATE SET value=excluded.value",
            params![key, value],
        )?;
        Ok(())
    }

    pub fn get_pref(&self, key: &str) -> Result<Option<String>, StoreError> {
        Ok(self
            .conn
            .query_row("SELECT value FROM preferences WHERE key=?1", params![key], |r| r.get(0))
            .optional()?)
    }

    pub fn delete_pref(&self, key: &str) -> Result<bool, StoreError> {
        Ok(self.conn.execute("DELETE FROM preferences WHERE key=?1", params![key])? > 0)
    }

    pub fn list_prefs(&self) -> Result<Vec<(String, String)>, StoreError> {
        let mut st = self.conn.prepare("SELECT key,value FROM preferences ORDER BY key")?;
        let rows = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    // ---------- notifications ----------

    #[allow(clippy::too_many_arguments)]
    pub fn insert_notification(&self, id: &str, rule: &str, dedupe_key: Option<&str>, title: &str, body: &str, source: &str, measured_at: &str, queued: bool) -> Result<(), StoreError> {
        self.conn.execute(
            "INSERT INTO notifications(id,rule,dedupe_key,title,body,source,measured_at,queued,read,created_at) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,0,?9)",
            params![id, rule, dedupe_key, title, body, source, measured_at, queued as i64, ids::now_rfc3339()],
        )?;
        Ok(())
    }

    pub fn list_notifications(&self, limit: usize) -> Result<Vec<NotificationRow>, StoreError> {
        let mut st = self.conn.prepare(
            "SELECT id,rule,title,body,source,measured_at,queued,read,created_at FROM notifications ORDER BY created_at DESC, rowid DESC LIMIT ?1",
        )?;
        let rows = st
            .query_map(params![limit as i64], |r| {
                Ok(NotificationRow {
                    id: r.get(0)?,
                    rule: r.get(1)?,
                    title: r.get(2)?,
                    body: r.get(3)?,
                    source: r.get(4)?,
                    measured_at: r.get(5)?,
                    queued: r.get::<_, i64>(6)? != 0,
                    read: r.get::<_, i64>(7)? != 0,
                    created_at: r.get(8)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    pub fn mark_notifications_read(&self) -> Result<usize, StoreError> {
        Ok(self.conn.execute("UPDATE notifications SET read=1 WHERE read=0", [])?)
    }

    pub fn clear_notifications(&self) -> Result<usize, StoreError> {
        Ok(self.conn.execute("DELETE FROM notifications", [])?)
    }

    // ---------- reminders ----------

    pub fn insert_reminder(&self, id: &str, text: &str, due_at: &str) -> Result<(), StoreError> {
        self.conn.execute(
            "INSERT INTO reminders(id,text,due_at,created_at,state) VALUES (?1,?2,?3,?4,'pending')",
            params![id, text, due_at, ids::now_rfc3339()],
        )?;
        Ok(())
    }

    pub fn list_reminders(&self, pending_only: bool, limit: usize) -> Result<Vec<ReminderRow>, StoreError> {
        let sql = if pending_only {
            "SELECT id,text,due_at,created_at,state,fired_at FROM reminders WHERE state='pending' ORDER BY due_at LIMIT ?1"
        } else {
            "SELECT id,text,due_at,created_at,state,fired_at FROM reminders ORDER BY due_at DESC LIMIT ?1"
        };
        let mut st = self.conn.prepare(sql)?;
        let rows = st
            .query_map(params![limit as i64], |r| {
                Ok(ReminderRow { id: r.get(0)?, text: r.get(1)?, due_at: r.get(2)?, created_at: r.get(3)?, state: r.get(4)?, fired_at: r.get(5)? })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    /// Move a pending reminder to `state` (fired / cancelled / missed).
    /// Returns false if it was not pending (already handled: no double fire).
    pub fn settle_reminder(&self, id: &str, state: &str) -> Result<bool, StoreError> {
        let n = self.conn.execute(
            "UPDATE reminders SET state=?2, fired_at=?3 WHERE id=?1 AND state='pending'",
            params![id, state, ids::now_rfc3339()],
        )?;
        Ok(n == 1)
    }

    /// Pending reminders more than `grace_s` overdue become "missed".
    pub fn miss_overdue_reminders(&self, grace_s: i64) -> Result<Vec<ReminderRow>, StoreError> {
        let cutoff = ids::rfc3339(ids::now() - time::Duration::seconds(grace_s));
        let mut st = self.conn.prepare("SELECT id,text,due_at,created_at,state,fired_at FROM reminders WHERE state='pending' AND due_at < ?1")?;
        let rows = st
            .query_map(params![cutoff], |r| {
                Ok(ReminderRow { id: r.get(0)?, text: r.get(1)?, due_at: r.get(2)?, created_at: r.get(3)?, state: r.get(4)?, fired_at: r.get(5)? })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        for r in &rows {
            self.settle_reminder(&r.id, "missed")?;
        }
        Ok(rows)
    }

    // ---------- schedules ----------

    pub fn insert_schedule(&self, id: &str, routine: &str, rule_json: &str, next_run: Option<&str>) -> Result<(), StoreError> {
        self.conn.execute(
            "INSERT INTO schedules(id, routine, rule_json, next_run, active, created_at) VALUES (?1, ?2, ?3, ?4, 1, ?5)",
            params![id, routine, rule_json, next_run, ids::now_rfc3339()],
        )?;
        Ok(())
    }

    pub fn list_schedules(&self) -> Result<Vec<ScheduleRow>, StoreError> {
        let mut st = self.conn.prepare("SELECT id, routine, rule_json, next_run, last_run, last_result, active, created_at FROM schedules ORDER BY created_at")?;
        let rows = st
            .query_map([], |r| {
                Ok(ScheduleRow { id: r.get(0)?, routine: r.get(1)?, rule_json: r.get(2)?, next_run: r.get(3)?, last_run: r.get(4)?, last_result: r.get(5)?, active: r.get::<_, i64>(6)? == 1, created_at: r.get(7)? })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    /// Record a run (or a miss) and the next time, atomically; returns false
    /// if another tick already moved this schedule on (no double runs).
    pub fn advance_schedule(&self, id: &str, expected_next: &str, ran_at: &str, result: &str, next: Option<&str>) -> Result<bool, StoreError> {
        let n = self.conn.execute(
            "UPDATE schedules SET last_run=?1, last_result=?2, next_run=?3, active=CASE WHEN ?3 IS NULL THEN 0 ELSE active END WHERE id=?4 AND next_run=?5 AND active=1",
            params![ran_at, result, next, id, expected_next],
        )?;
        Ok(n == 1)
    }

    pub fn set_schedule_next(&self, id: &str, next: Option<&str>) -> Result<(), StoreError> {
        self.conn.execute("UPDATE schedules SET next_run=?1 WHERE id=?2", params![next, id])?;
        Ok(())
    }

    pub fn set_schedule_active(&self, id: &str, active: bool) -> Result<bool, StoreError> {
        Ok(self.conn.execute("UPDATE schedules SET active=?1 WHERE id=?2", params![active as i64, id])? == 1)
    }

    pub fn delete_schedule(&self, id: &str) -> Result<bool, StoreError> {
        Ok(self.conn.execute("DELETE FROM schedules WHERE id=?1", params![id])? == 1)
    }

    // ---------- restart policy / retention ----------

    /// Run at startup: close expired grants, mark in-flight tasks interrupted
    /// and unresolved write intents unknown (never replayed), purge old rows.
    pub fn recover_on_start(&mut self) -> Result<RecoveryReport, StoreError> {
        let now = ids::now();
        let now_s = ids::rfc3339(now);
        let tx = self.conn.transaction()?;
        let expired_grants = tx.execute(
            "DELETE FROM grants WHERE expires_at IS NOT NULL AND expires_at <= ?1",
            params![now_s],
        )?;
        let interrupted_tasks = tx.execute(
            "UPDATE tasks SET state='interrupted', ended_at=?1,
               result_text=COALESCE(result_text,'Interrupted by a restart. Actual state must be checked before resuming.')
             WHERE state NOT IN ('succeeded','partial','unverified','failed','interrupted','cancelled')",
            params![now_s],
        )?;
        let unknown_intents = tx.execute(
            "UPDATE intents SET state='unknown', resolved_at=?1 WHERE state='pending'",
            params![now_s],
        )?;
        // Background jobs never resume on their own after a restart.
        let _ = tx.execute(
            "UPDATE jobs SET state='interrupted', ended_at=?1 WHERE state='running'",
            params![now_s],
        )?;
        let cutoff = ids::rfc3339(now - time::Duration::days(RETENTION_DAYS));
        let purged_tasks = tx.execute("DELETE FROM tasks WHERE started_at < ?1", params![cutoff])?;
        let _ = tx.execute("DELETE FROM jobs WHERE started_at < ?1", params![cutoff])?;
        let _ = tx.execute("DELETE FROM notifications WHERE created_at < ?1", params![cutoff])?;
        let _ = tx.execute("DELETE FROM reminders WHERE state <> 'pending' AND due_at < ?1", params![cutoff])?;
        tx.commit()?;
        Ok(RecoveryReport { interrupted_tasks, unknown_intents, expired_grants, purged_tasks })
    }

    /// Local "clear history": removes task/step/intent/change history.
    /// Undo data stored in `changes` is lost with it.
    pub fn clear_history(&self) -> Result<usize, StoreError> {
        Ok(self.conn.execute("DELETE FROM tasks", [])?)
    }
}

impl Drop for Store {
    fn drop(&mut self) {
        let _ = self.checkpoint();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmpdir(tag: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("zeno-{tag}-{}", ids::new_id("t")));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn rows_of(db: &Path) -> (i64, Option<String>) {
        let c = Connection::open(db).unwrap();
        let n: i64 = c.query_row("SELECT COUNT(*) FROM grants", [], |r| r.get(0)).unwrap_or(-1);
        let name = c.query_row("SELECT value FROM preferences WHERE key='preferred_name'", [], |r| r.get(0)).ok();
        (n, name)
    }

    fn seeded(db: &Path) {
        let s = Store::open(db).unwrap();
        s.set_pref("preferred_name", "Rahul").unwrap();
        s.upsert_grant(&Grant::app("notepad")).unwrap();
    }

    /// The bug seen on the owner's PC: all data only in the WAL. Opening
    /// folds it into the main file, so the main file alone is enough later.
    #[test]
    fn open_checkpoints_so_the_main_file_alone_holds_the_data() {
        let d = tmpdir("ckpt");
        let db = d.join("zeno.db");
        {
            let s = Store::open(&db).unwrap();
            s.conn.pragma_update(None, "wal_autocheckpoint", 0).unwrap();
            s.set_pref("preferred_name", "Rahul").unwrap();
            std::mem::forget(s); // crash: never closed, never checkpointed
        }
        assert!(std::fs::metadata(d.join("zeno.db-wal")).unwrap().len() > 0);
        let s = Store::open(&db).unwrap();
        assert!(s.open_report().checkpointed);
        let only_main = tmpdir("ckpt-main");
        std::fs::copy(&db, only_main.join("zeno.db")).unwrap();
        assert_eq!(rows_of(&only_main.join("zeno.db")).1.as_deref(), Some("Rahul"), "main file holds the data without its WAL");
        drop(s);
        let _ = std::fs::remove_dir_all(&d);
        let _ = std::fs::remove_dir_all(&only_main);
    }

    /// WAL lost: the main file is an empty page. ZENO must restore the newest
    /// verified backup, not start empty, and keep the empty file aside.
    #[test]
    fn lost_wal_restores_the_newest_backup_instead_of_starting_empty() {
        let d = tmpdir("lostwal");
        let db = d.join("zeno.db");
        seeded(&db);
        {
            let s = Store::open(&db).unwrap();
            s.backup_now("auto").unwrap();
        }
        // Replace the database with an empty one-page file (what the PC had without its WAL).
        for f in ["zeno.db", "zeno.db-wal", "zeno.db-shm"] {
            let _ = std::fs::remove_file(d.join(f));
        }
        {
            let c = Connection::open(&db).unwrap();
            c.execute_batch("PRAGMA user_version=0; VACUUM;").unwrap();
        }
        let s = Store::open(&db).unwrap();
        let r = s.open_report().clone();
        assert!(r.restored_from.as_deref().unwrap_or("").contains(".auto-"), "{r:?}");
        assert!(r.moved_aside.iter().any(|m| m.contains(".orphan-")), "{r:?}");
        assert_eq!(s.get_pref("preferred_name").unwrap().as_deref(), Some("Rahul"));
        assert_eq!(s.load_grants().unwrap().len(), 1);
        drop(s);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_wal_without_its_database_is_kept_aside_and_a_backup_restored() {
        let d = tmpdir("walonly");
        let db = d.join("zeno.db");
        seeded(&db);
        Store::open(&db).unwrap().backup_now("manual").unwrap();
        std::fs::remove_file(&db).unwrap();
        std::fs::write(d.join("zeno.db-wal"), vec![7u8; 4096]).unwrap();
        let s = Store::open(&db).unwrap();
        let r = s.open_report().clone();
        assert!(r.moved_aside.iter().any(|m| m.ends_with("-wal")), "{r:?}");
        assert!(r.restored_from.is_some(), "{r:?}");
        assert_eq!(s.get_pref("preferred_name").unwrap().as_deref(), Some("Rahul"));
        drop(s);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_first_start_without_backups_creates_a_new_database() {
        let d = tmpdir("fresh");
        let s = Store::open(&d.join("zeno.db")).unwrap();
        assert!(s.open_report().restored_from.is_none());
        assert_eq!(s.schema_version().unwrap(), LATEST_SCHEMA);
        drop(s);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn auto_backups_are_verified_and_only_three_are_kept() {
        let d = tmpdir("autobak");
        let db = d.join("zeno.db");
        seeded(&db);
        let s = Store::open(&db).unwrap();
        let b = s.backup_now("auto").unwrap();
        assert!(b.ok && b.user_rows >= 2);
        for i in 0..5 {
            std::fs::copy(&b.path, d.join(format!("zeno.db.auto-{}.bak", 1000 + i))).unwrap();
        }
        let newest = s.backup_now("auto").unwrap();
        assert!(Path::new(&newest.path).exists(), "the new copy is never pruned");
        let autos = list_backups(&db).into_iter().filter(|b| b.path.contains(".auto-")).count();
        assert_eq!(autos, AUTO_BACKUP_KEEP);
        assert!(s.auto_backup_if_due(3600).is_none(), "a fresh auto copy exists");
        drop(s);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn restore_moves_current_files_aside_and_keeps_the_backup_rows() {
        let d = tmpdir("restore");
        let db = d.join("zeno.db");
        seeded(&db);
        let b = Store::open(&db).unwrap().backup_now("manual").unwrap();
        {
            let s = Store::open(&db).unwrap();
            s.set_pref("preferred_name", "Changed").unwrap();
        }
        let moved = restore_backup(&db, Path::new(&b.path)).unwrap();
        assert!(moved.iter().any(|m| m.contains(".before-restore-")));
        let s = Store::open(&db).unwrap();
        assert_eq!(s.get_pref("preferred_name").unwrap().as_deref(), Some("Rahul"));
        drop(s);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_backup_from_a_newer_schema_is_never_used() {
        let d = tmpdir("newer");
        let db = d.join("zeno.db");
        seeded(&db);
        let b = Store::open(&db).unwrap().backup_now("manual").unwrap();
        {
            let c = Connection::open(&b.path).unwrap();
            c.execute("INSERT INTO schema_migrations(version, applied_at) VALUES (99, 'x')", []).unwrap();
        }
        assert!(restore_backup(&db, Path::new(&b.path)).is_err());
        for f in ["zeno.db", "zeno.db-wal", "zeno.db-shm"] {
            let _ = std::fs::remove_file(d.join(f));
        }
        let s = Store::open(&db).unwrap();
        assert!(s.open_report().restored_from.is_none(), "newer-schema copy skipped");
        drop(s);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn migrations_apply_and_reverse() {
        let mut s = Store::open_in_memory().unwrap();
        assert_eq!(s.schema_version().unwrap(), LATEST_SCHEMA);
        s.migrate_down(3).unwrap();
        assert_eq!(s.schema_version().unwrap(), 3);
        s.migrate_down(2).unwrap();
        assert_eq!(s.schema_version().unwrap(), 2);
        s.migrate_down(1).unwrap();
        assert_eq!(s.schema_version().unwrap(), 1);
        s.migrate_down(0).unwrap();
        assert_eq!(s.schema_version().unwrap(), 0);
        s.migrate_up().unwrap();
        assert_eq!(s.schema_version().unwrap(), LATEST_SCHEMA);
    }

    #[test]
    fn upgrade_backs_up_the_database_first_and_keeps_data() {
        let dir = std::env::temp_dir().join(format!("zeno-store-{}", ids::new_id("t")));
        std::fs::create_dir_all(&dir).unwrap();
        let db = dir.join("zeno.db");
        {
            let mut s = Store::open(&db).unwrap();
            s.set_pref("preferred_name", "Rahul").unwrap();
            s.migrate_down(2).unwrap();
        }
        let s = Store::open(&db).unwrap();
        assert_eq!(s.schema_version().unwrap(), LATEST_SCHEMA);
        assert_eq!(s.get_pref("preferred_name").unwrap().as_deref(), Some("Rahul"));
        let bak = backup_path(&db, 2);
        assert!(bak.exists(), "pre-migration copy kept at {}", bak.display());
        let old = Connection::open(&bak).unwrap();
        let v: i64 = old.query_row("SELECT MAX(version) FROM schema_migrations", [], |r| r.get(0)).unwrap();
        assert_eq!(v, 2);
        let name: String = old.query_row("SELECT value FROM preferences WHERE key='preferred_name'", [], |r| r.get(0)).unwrap();
        assert_eq!(name, "Rahul", "the backup holds the data, including pages that were still in the WAL");
        drop(old);
        drop(s);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Simulate a crash: data only in the WAL (connection never closed),
    /// files copied elsewhere as a disposable copy, then upgraded.
    #[test]
    fn upgrade_of_a_crash_left_wal_copy_keeps_every_row() {
        let base = std::env::temp_dir().join(format!("zeno-wal-{}", ids::new_id("t")));
        let (a, b) = (base.join("a"), base.join("b"));
        std::fs::create_dir_all(&a).unwrap();
        std::fs::create_dir_all(&b).unwrap();
        let src = a.join("zeno.db");
        let mut s = Store::open(&src).unwrap();
        s.migrate_down(2).unwrap();
        s.set_pref("preferred_name", "Test").unwrap();
        s.insert_task("task_x", "t", "typed").unwrap();
        s.upsert_grant(&Grant { id: "g1".into(), scope_kind: "app".into(), scope_value: "notepad".into(), expires_at: None }).unwrap();
        let wal = a.join("zeno.db-wal");
        assert!(std::fs::metadata(&wal).map(|m| m.len() > 0).unwrap_or(false), "data is still in the WAL");
        for f in ["zeno.db", "zeno.db-wal", "zeno.db-shm"] {
            if a.join(f).exists() {
                std::fs::copy(a.join(f), b.join(f)).unwrap();
            }
        }
        std::mem::forget(s); // like a killed process: never checkpointed
        let up = Store::open(&b.join("zeno.db")).unwrap();
        assert_eq!(up.schema_version().unwrap(), LATEST_SCHEMA);
        assert_eq!(user_rows(&up.conn), 3);
        assert_eq!(up.get_pref("preferred_name").unwrap().as_deref(), Some("Test"));
        let bak = Connection::open(backup_path(&b.join("zeno.db"), 2)).unwrap();
        assert_eq!(user_rows(&bak), 3);
        assert_eq!(schema_of(&bak), 2);
        drop(up);
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn an_existing_file_without_tables_is_moved_aside_not_reused() {
        let dir = std::env::temp_dir().join(format!("zeno-orphan-{}", ids::new_id("t")));
        std::fs::create_dir_all(&dir).unwrap();
        let db = dir.join("zeno.db");
        {
            let c = Connection::open(&db).unwrap();
            c.pragma_update(None, "journal_mode", "WAL").unwrap();
            c.execute_batch("CREATE TABLE t(x); DROP TABLE t;").unwrap();
        }
        assert!(std::fs::metadata(&db).unwrap().len() > 0);
        let s = Store::open(&db).unwrap();
        assert_eq!(s.schema_version().unwrap(), LATEST_SCHEMA);
        let orphans = std::fs::read_dir(&dir).unwrap().filter_map(|e| e.ok()).filter(|e| e.file_name().to_string_lossy().contains(".orphan-")).count();
        assert!(orphans >= 1, "the old file was kept aside");
        drop(s);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn migrations_are_one_transaction() {
        let mut s = Store::open_in_memory().unwrap();
        s.migrate_down(1).unwrap();
        s.set_pref("theme", "dark").unwrap();
        // Break migration 3 by pre-creating its table: the whole upgrade must roll back.
        s.conn.execute_batch("CREATE TABLE notifications(x);").unwrap();
        assert!(s.migrate_up().is_err());
        assert_eq!(s.schema_version().unwrap(), 1, "migration 2 was rolled back with 3");
        assert_eq!(s.get_pref("theme").unwrap().as_deref(), Some("dark"));
    }

    #[test]
    fn user_rows_counts_what_a_migration_must_keep() {
        let s = Store::open_in_memory().unwrap();
        assert_eq!(user_rows(&s.conn), 0);
        s.set_pref("theme", "dark").unwrap();
        s.insert_task("task_a", "t", "typed").unwrap();
        assert_eq!(user_rows(&s.conn), 2);
    }

    #[test]
    fn a_damaged_database_is_kept_aside_and_the_backup_restored() {
        let dir = std::env::temp_dir().join(format!("zeno-store-{}", ids::new_id("t")));
        std::fs::create_dir_all(&dir).unwrap();
        let db = dir.join("zeno.db");
        let junk = b"this is not a sqlite database at all, just junk bytes for the test....".to_vec();
        std::fs::write(&db, &junk).unwrap();
        // No backup yet: start new, but the damaged file is untouched beside it.
        let s = Store::open(&db).unwrap();
        assert!(s.report.damaged.is_some() && s.report.restored_from.is_none());
        let kept = s.report.moved_aside[0].clone();
        assert!(kept.contains(".damaged-"), "{kept}");
        assert_eq!(std::fs::read(&kept).unwrap(), junk);
        // With a verified backup the owner's data comes back.
        s.set_pref("preferred_name", "Asha").unwrap();
        s.backup_now("manual").unwrap();
        drop(s);
        let mut bytes = std::fs::read(&db).unwrap();
        for b in bytes.iter_mut().skip(4096).take(20_000) {
            *b ^= 0x5a;
        }
        std::fs::write(&db, &bytes).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(1100)); // names hold seconds
        let s = Store::open(&db).unwrap();
        assert!(s.report.damaged.is_some() && s.report.restored_from.is_some(), "{:?}", s.report);
        assert_eq!(s.get_pref("preferred_name").unwrap().as_deref(), Some("Asha"));
        assert_eq!(std::fs::read(&s.report.moved_aside[0]).unwrap(), bytes);
        drop(s);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn notifications_and_reminders_roundtrip_without_double_fire() {
        let s = Store::open_in_memory().unwrap();
        s.insert_notification("n1", "battery_low", Some("battery_low:battery"), "Low battery", "Battery is at 19%", "rule: battery_low", "2026-12-21T10:00:00Z", false).unwrap();
        let n = s.list_notifications(10).unwrap();
        assert_eq!(n.len(), 1);
        assert!(!n[0].read);
        assert_eq!(s.mark_notifications_read().unwrap(), 1);
        s.insert_reminder("r1", "stretch", "2000-01-01T00:00:00Z").unwrap();
        s.insert_reminder("r2", "call", "2999-01-01T00:00:00Z").unwrap();
        let missed = s.miss_overdue_reminders(120).unwrap();
        assert_eq!(missed.len(), 1);
        assert_eq!(missed[0].id, "r1");
        assert!(s.settle_reminder("r2", "fired").unwrap());
        assert!(!s.settle_reminder("r2", "fired").unwrap(), "a reminder fires once");
        assert!(s.list_reminders(true, 10).unwrap().is_empty());
    }

    #[test]
    fn foreign_keys_enforced() {
        let s = Store::open_in_memory().unwrap();
        assert!(s.insert_step("step_1", "task_missing", 1, 1, "notepad.verify_text").is_err());
    }

    #[test]
    fn unique_ordinal_per_revision() {
        let s = Store::open_in_memory().unwrap();
        s.insert_task("task_a", "t", "typed").unwrap();
        s.insert_step("step_1", "task_a", 1, 1, "x").unwrap();
        assert!(s.insert_step("step_2", "task_a", 1, 1, "x").is_err());
        s.insert_step("step_3", "task_a", 2, 1, "x").unwrap();
    }

    #[test]
    fn transitions_validated() {
        let mut s = Store::open_in_memory().unwrap();
        s.insert_task("task_a", "t", "typed").unwrap();
        assert!(s.transition("task_a", TaskState::Succeeded).is_err());
        s.transition("task_a", TaskState::Planning).unwrap();
        s.transition("task_a", TaskState::Executing).unwrap();
        s.transition("task_a", TaskState::Verifying).unwrap();
        s.transition("task_a", TaskState::Succeeded).unwrap();
        assert!(s.transition("task_a", TaskState::Executing).is_err());
    }

    #[test]
    fn restart_marks_interrupted_and_unknown_never_replays() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("zeno.db");
        {
            let mut s = Store::open(&path).unwrap();
            s.insert_task("task_a", "t", "typed").unwrap();
            s.transition("task_a", TaskState::Planning).unwrap();
            s.transition("task_a", TaskState::Executing).unwrap();
            s.insert_step("step_1", "task_a", 1, 1, "notepad.insert_literal_text").unwrap();
            s.record_intent("op_1", "step_1", "notepad.insert_literal_text", "digest").unwrap();
            // simulated crash: no resolve
        }
        let mut s = Store::open(&path).unwrap();
        let rep = s.recover_on_start().unwrap();
        assert_eq!(rep.interrupted_tasks, 1);
        assert_eq!(rep.unknown_intents, 1);
        assert_eq!(s.task_state("task_a").unwrap().as_deref(), Some("interrupted"));
        assert_eq!(s.intent_state("op_1").unwrap().as_deref(), Some("unknown"));
    }

    #[test]
    fn expired_grants_closed_on_start() {
        let mut s = Store::open_in_memory().unwrap();
        let mut g = Grant::app("notepad");
        g.expires_at = Some(ids::rfc3339(ids::now() - time::Duration::seconds(5)));
        s.upsert_grant(&g).unwrap();
        s.upsert_grant(&Grant::app("calculator")).unwrap();
        let rep = s.recover_on_start().unwrap();
        assert_eq!(rep.expired_grants, 1);
        assert_eq!(s.load_grants().unwrap().len(), 1);
    }

    #[test]
    fn routine_versions_are_kept_for_rollback() {
        let s = Store::open_in_memory().unwrap();
        assert_eq!(s.save_routine("work", "[1]").unwrap(), 1);
        assert_eq!(s.save_routine("work", "[1,2]").unwrap(), 2);
        assert_eq!(s.save_routine("work", "[1,2]").unwrap(), 2, "unchanged steps keep the version");
        let v = s.routine_versions("work").unwrap();
        assert_eq!(v.iter().map(|r| r.version).collect::<Vec<_>>(), vec![2, 1]);
        // Deleting and recreating continues the numbering (no reused ids).
        s.delete_routine("work").unwrap();
        assert_eq!(s.save_routine("work", "[9]").unwrap(), 3);
    }

    #[test]
    fn routines_are_versioned_and_jobs_interrupted_on_restart() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("z.db");
        {
            let s = Store::open(&p).unwrap();
            assert_eq!(s.save_routine("work mode", "[1]").unwrap(), 1);
            assert_eq!(s.save_routine("work mode", "[1]").unwrap(), 1, "unchanged keeps version");
            assert_eq!(s.save_routine("work mode", "[1,2]").unwrap(), 2);
            s.insert_job("job_1", None, "diagnostics", "Measure PC", None).unwrap();
        }
        let mut s = Store::open(&p).unwrap();
        s.recover_on_start().unwrap();
        assert_eq!(s.list_jobs(5).unwrap()[0].state, "interrupted");
        assert_eq!(s.list_routines().unwrap()[0].version, 2);
        assert!(s.delete_routine("work mode").unwrap());
        s.migrate_down(1).unwrap();
        assert_eq!(s.schema_version().unwrap(), 1);
    }

    #[test]
    fn a_schedule_advances_once_per_due_time() {
        let s = Store::open_in_memory().unwrap();
        s.insert_schedule("s1", "work mode", "{}", Some("2026-12-23T03:30:00Z")).unwrap();
        assert!(s.advance_schedule("s1", "2026-12-23T03:30:00Z", "x", "ran", Some("2026-12-24T03:30:00Z")).unwrap());
        assert!(!s.advance_schedule("s1", "2026-12-23T03:30:00Z", "x", "ran", Some("2026-12-24T03:30:00Z")).unwrap(), "a second tick for the same time does nothing");
        assert!(s.advance_schedule("s1", "2026-12-24T03:30:00Z", "y", "missed", None).unwrap());
        let r = &s.list_schedules().unwrap()[0];
        assert!(!r.active, "no next run: the schedule ends");
        assert_eq!(r.last_result.as_deref(), Some("missed"));
    }

    #[test]
    fn preferences_roundtrip() {
        let s = Store::open_in_memory().unwrap();
        s.set_pref("reply_style", "concise").unwrap();
        s.set_pref("reply_style", "silent").unwrap();
        assert_eq!(s.get_pref("reply_style").unwrap().as_deref(), Some("silent"));
    }
}
