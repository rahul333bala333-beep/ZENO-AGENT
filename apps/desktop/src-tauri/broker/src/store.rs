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
];

pub const LATEST_SCHEMA: i64 = 4;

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

impl Store {
    /// Open the database file. Before applying a migration to an existing
    /// database, copy it to `<name>.v<old>.bak`; if the migration fails the
    /// copy is restored and the error returned (the app reports it instead
    /// of running on a half-migrated schema).
    pub fn open(path: &Path) -> Result<Self, StoreError> {
        let existed = path.exists() && std::fs::metadata(path).map(|m| m.len() > 0).unwrap_or(false);
        let mut backup: Option<std::path::PathBuf> = None;
        if existed {
            let conn = Connection::open(path)?;
            let v: Option<i64> = conn.query_row("SELECT COALESCE(MAX(version),0) FROM schema_migrations", [], |r| r.get(0)).ok();
            if let Some(v) = v.filter(|v| *v < LATEST_SCHEMA) {
                // A consistent copy that includes pages still in the WAL.
                let b = backup_path(path, v);
                let _ = std::fs::remove_file(&b);
                conn.execute("VACUUM INTO ?1", params![b.to_string_lossy()]).map_err(|e| StoreError::Backup(e.to_string()))?;
                drop(conn);
                backup = Some(b);
            }
        }
        let opened = Connection::open(path).map_err(StoreError::from).and_then(Self::init).and_then(|s| {
            // A migration must never come out emptier than it went in: if the
            // backup holds grants, preferences or tasks and the migrated
            // database holds none, treat it as a failed migration.
            match &backup {
                Some(b) if user_rows(&s.conn) == 0 && Connection::open(b).map(|c| user_rows(&c)).unwrap_or(0) > 0 => {
                    Err(StoreError::Backup("the upgraded database came out empty; the previous copy was restored".into()))
                }
                _ => Ok(s),
            }
        });
        match opened {
            Ok(s) => Ok(s),
            Err(e) => {
                if let Some(b) = &backup {
                    // Drop the half-migrated WAL so it can't be replayed onto the restored copy.
                    let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                    let _ = std::fs::remove_file(path.with_file_name(format!("{name}-wal")));
                    let _ = std::fs::remove_file(path.with_file_name(format!("{name}-shm")));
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
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS schema_migrations (version INTEGER PRIMARY KEY, applied_at TEXT NOT NULL);",
        )?;
        let mut s = Store { conn };
        s.migrate_up()?;
        Ok(s)
    }

    pub fn schema_version(&self) -> Result<i64, StoreError> {
        Ok(self
            .conn
            .query_row("SELECT COALESCE(MAX(version),0) FROM schema_migrations", [], |r| r.get(0))?)
    }

    pub fn migrate_up(&mut self) -> Result<(), StoreError> {
        let current = self.schema_version()?;
        for m in MIGRATIONS.iter().filter(|m| m.version > current) {
            let tx = self.conn.transaction()?;
            tx.execute_batch(m.up)?;
            tx.execute(
                "INSERT INTO schema_migrations(version, applied_at) VALUES (?1, ?2)",
                params![m.version, ids::now_rfc3339()],
            )?;
            tx.commit()?;
        }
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

#[cfg(test)]
mod tests {
    use super::*;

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

    #[test]
    fn user_rows_counts_what_a_migration_must_keep() {
        let s = Store::open_in_memory().unwrap();
        assert_eq!(user_rows(&s.conn), 0);
        s.set_pref("theme", "dark").unwrap();
        s.insert_task("task_a", "t", "typed").unwrap();
        assert_eq!(user_rows(&s.conn), 2);
    }

    #[test]
    fn a_corrupt_database_is_reported_not_silently_replaced() {
        let dir = std::env::temp_dir().join(format!("zeno-store-{}", ids::new_id("t")));
        std::fs::create_dir_all(&dir).unwrap();
        let db = dir.join("zeno.db");
        let junk = b"this is not a sqlite database at all, just junk bytes for the test....".to_vec();
        std::fs::write(&db, &junk).unwrap();
        assert!(Store::open(&db).is_err());
        assert_eq!(std::fs::read(&db).unwrap(), junk);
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
    fn preferences_roundtrip() {
        let s = Store::open_in_memory().unwrap();
        s.set_pref("reply_style", "concise").unwrap();
        s.set_pref("reply_style", "silent").unwrap();
        assert_eq!(s.get_pref("reply_style").unwrap().as_deref(), Some("silent"));
    }
}
