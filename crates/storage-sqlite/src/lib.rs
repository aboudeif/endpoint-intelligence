//! SQLite event store — the source of truth (plan §9.1).
//!
//! One writer discipline: the store owns a single connection behind a mutex;
//! analytics must work on snapshots/exports, never concurrent writers (§9.4).
//! Inserts deduplicate on the stable `event_id` (at-least-once delivery,
//! §7.3). Migrations are embedded from `database/migrations/` so the shipped
//! binary and the reviewed SQL files can never drift apart.

use ei_common::{
    now_ms, CollectorHealth, ConnectionRecord, EventEnvelope, ProcessInstance, MS_PER_DAY,
};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::Path;
use std::sync::Mutex;
use thiserror::Error;

/// Busy timeout: a reader (UI query) must not fail instantly while a batch
/// insert commits; 5 s is far above observed commit times.
pub const BUSY_TIMEOUT_MS: u32 = 5_000;
/// Default page size for timeline queries when the caller sets no limit.
pub const DEFAULT_QUERY_LIMIT: usize = 500;
/// Hard cap on rows per query so one request cannot exhaust IPC frames.
pub const MAX_QUERY_LIMIT: usize = 10_000;
/// Current embedded schema version (matches the highest migration file).
pub const SCHEMA_VERSION: i64 = 1;

const MIGRATION_0001: &str = include_str!("../../../database/migrations/0001_initial.sql");

/// Record kinds accepted by the generic records table. An allowlist (not
/// free text) keeps table-kind typos from silently creating shadow domains.
pub const RECORD_KINDS: &[&str] = &[
    "detections",
    "investigations",
    "policies",
    "evidence",
    "file_activities",
    "registry",
    "services",
    "dns",
    "relationships",
    "hosts",
    "executables",
    "sockets",
    "drivers",
    "devices",
    "system_events",
    "baselines",
    "ai_analyses",
];

#[derive(Debug, Error)]
pub enum StorageError {
    #[error("sqlite error: {0}")]
    Sqlite(#[from] rusqlite::Error),
    #[error("serialization error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
    #[error("unknown record kind: {0}")]
    UnknownRecordKind(String),
    #[error("store lock poisoned")]
    LockPoisoned,
}

pub type Result<T> = std::result::Result<T, StorageError>;

/// Filter for [`EventStore::query_events`]. All fields optional; results are
/// ordered by `occurred_at` ascending (timeline order).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct EventFilter {
    pub since_ms: Option<i64>,
    pub until_ms: Option<i64>,
    pub entity_id: Option<String>,
    pub process_instance_id: Option<String>,
    pub event_type: Option<String>,
    pub limit: Option<usize>,
    /// Newest first instead of timeline order, for bounded
    /// most-recent scans (e.g. file graph construction).
    #[serde(default)]
    pub newest_first: bool,
}

impl EventFilter {
    pub fn new() -> Self {
        Self::default()
    }
    fn effective_limit(&self) -> usize {
        match self.limit {
            Some(0) | None => DEFAULT_QUERY_LIMIT,
            Some(n) => n.min(MAX_QUERY_LIMIT),
        }
    }
}

/// One audit-log row (plan §13.4, §18: control/policy actions are audited).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AuditEntry {
    pub id: i64,
    pub actor: String,
    pub action: String,
    pub detail: Value,
    pub created_at: i64,
}

/// Outcome of a retention prune.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PruneStats {
    pub events_deleted: usize,
    pub audit_deleted: usize,
    pub cutoff_ms: i64,
}

pub struct EventStore {
    conn: Mutex<Connection>,
}

impl EventStore {
    /// Opens (creating if needed) the database at `path`, enables WAL and
    /// applies embedded migrations. Parent directories are created.
    pub fn open(path: impl AsRef<Path>) -> Result<EventStore> {
        let path = path.as_ref();
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent)?;
            }
        }
        let conn = Connection::open(path)?;
        Self::init(conn, true)
    }

    /// In-memory store for tests and ephemeral tooling. Same schema/migrations.
    pub fn open_in_memory() -> Result<EventStore> {
        let conn = Connection::open_in_memory()?;
        Self::init(conn, false)
    }

    fn init(conn: Connection, wal: bool) -> Result<EventStore> {
        if wal {
            // WAL: readers (UI) never block the single writer (§9.4).
            let _: String = conn.query_row("PRAGMA journal_mode=WAL", [], |r| r.get(0))?;
            conn.execute_batch("PRAGMA synchronous=NORMAL;")?;
        }
        conn.execute_batch(&format!(
            "PRAGMA foreign_keys=ON; PRAGMA busy_timeout={BUSY_TIMEOUT_MS};"
        ))?;
        conn.execute_batch(MIGRATION_0001)?;
        conn.execute(
            "INSERT OR IGNORE INTO schema_migrations (version, applied_at) VALUES (?1, ?2)",
            params![SCHEMA_VERSION, now_ms()],
        )?;
        Ok(EventStore {
            conn: Mutex::new(conn),
        })
    }

    fn lock(&self) -> Result<std::sync::MutexGuard<'_, Connection>> {
        self.conn.lock().map_err(|_| StorageError::LockPoisoned)
    }

    // -- Events ------------------------------------------------------------

    /// Inserts one event; returns true if stored, false if an event with the
    /// same `event_id` already existed (dedup, plan §7.3).
    pub fn insert_event(&self, event: &EventEnvelope) -> Result<bool> {
        Ok(self.insert_events(std::slice::from_ref(event))? == 1)
    }

    /// Batch insert in one transaction. Returns how many were newly stored;
    /// duplicates (same `event_id`) are ignored, not errors.
    pub fn insert_events(&self, events: &[EventEnvelope]) -> Result<usize> {
        let mut conn = self.lock()?;
        let tx = conn.transaction()?;
        let mut inserted = 0usize;
        {
            let mut stmt = tx.prepare(
                "INSERT OR IGNORE INTO events (event_id, schema_version, event_type, \
                 occurred_at, observed_at, ingested_at, source_id, provider, host_id, \
                 entity_type, entity_id, process_instance_id, correlation_id, envelope_json) \
                 VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14)",
            )?;
            for e in events {
                let json = serde_json::to_string(e)?;
                inserted += stmt.execute(params![
                    e.event_id,
                    e.schema_version,
                    e.event_type,
                    e.occurred_at,
                    e.observed_at,
                    e.ingested_at,
                    e.source_id,
                    e.provider,
                    e.host_id,
                    e.entity_type,
                    e.entity_id,
                    e.process_instance_id,
                    e.correlation_id,
                    json
                ])?;
            }
        }
        tx.commit()?;
        Ok(inserted)
    }

    pub fn query_events(&self, filter: &EventFilter) -> Result<Vec<EventEnvelope>> {
        let conn = self.lock()?;
        let mut sql = String::from("SELECT envelope_json FROM events WHERE 1=1");
        let mut args: Vec<Box<dyn rusqlite::ToSql>> = Vec::new();
        if let Some(since) = filter.since_ms {
            sql.push_str(" AND occurred_at >= ?");
            args.push(Box::new(since));
        }
        if let Some(until) = filter.until_ms {
            sql.push_str(" AND occurred_at <= ?");
            args.push(Box::new(until));
        }
        if let Some(entity) = &filter.entity_id {
            sql.push_str(" AND entity_id = ?");
            args.push(Box::new(entity.clone()));
        }
        if let Some(pid) = &filter.process_instance_id {
            sql.push_str(" AND process_instance_id = ?");
            args.push(Box::new(pid.clone()));
        }
        if let Some(kind) = &filter.event_type {
            sql.push_str(" AND event_type = ?");
            args.push(Box::new(kind.clone()));
        }
        sql.push_str(if filter.newest_first {
            " ORDER BY occurred_at DESC, event_id DESC LIMIT ?"
        } else {
            " ORDER BY occurred_at ASC, event_id ASC LIMIT ?"
        });
        args.push(Box::new(filter.effective_limit() as i64));
        let mut stmt = conn.prepare(&sql)?;
        let rows = stmt.query_map(
            rusqlite::params_from_iter(args.iter().map(|a| a.as_ref())),
            |row| row.get::<_, String>(0),
        )?;
        let mut out = Vec::new();
        for row in rows {
            out.push(serde_json::from_str(&row?)?);
        }
        Ok(out)
    }

    pub fn count_events(&self) -> Result<u64> {
        let conn = self.lock()?;
        let n: i64 = conn.query_row("SELECT COUNT(*) FROM events", [], |r| r.get(0))?;
        Ok(n as u64)
    }

    // -- Process instances ---------------------------------------------------

    pub fn upsert_process_instance(&self, process: &ProcessInstance) -> Result<()> {
        let conn = self.lock()?;
        conn.execute(
            "INSERT INTO process_instances (instance_id, pid, parent_instance_id, parent_pid, \
             name, started_at, exited_at, status, process_json) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9) \
             ON CONFLICT(instance_id) DO UPDATE SET pid=excluded.pid, \
             parent_instance_id=excluded.parent_instance_id, parent_pid=excluded.parent_pid, \
             name=excluded.name, started_at=excluded.started_at, exited_at=excluded.exited_at, \
             status=excluded.status, process_json=excluded.process_json",
            params![
                process.instance_id, process.pid, process.parent_instance_id, process.parent_pid,
                process.name, process.started_at, process.exited_at, process.status,
                serde_json::to_string(process)?
            ],
        )?;
        Ok(())
    }

    /// All process instances, newest first; `active_only` excludes exited.
    pub fn list_process_instances(&self, active_only: bool) -> Result<Vec<ProcessInstance>> {
        let conn = self.lock()?;
        let sql = if active_only {
            "SELECT process_json FROM process_instances WHERE exited_at IS NULL \
             ORDER BY started_at DESC"
        } else {
            "SELECT process_json FROM process_instances ORDER BY started_at DESC"
        };
        let mut stmt = conn.prepare(sql)?;
        let rows = stmt.query_map([], |row| row.get::<_, String>(0))?;
        let mut out = Vec::new();
        for row in rows {
            out.push(serde_json::from_str(&row?)?);
        }
        Ok(out)
    }

    pub fn get_process_instance(&self, instance_id: &str) -> Result<Option<ProcessInstance>> {
        let conn = self.lock()?;
        let json: Option<String> = conn
            .query_row(
                "SELECT process_json FROM process_instances WHERE instance_id = ?1",
                params![instance_id],
                |r| r.get(0),
            )
            .optional()?;
        match json {
            Some(text) => Ok(Some(serde_json::from_str(&text)?)),
            None => Ok(None),
        }
    }

    // -- Connections ---------------------------------------------------------

    pub fn upsert_connection(&self, connection: &ConnectionRecord) -> Result<()> {
        let conn = self.lock()?;
        conn.execute(
            "INSERT INTO connections (id, process_instance_id, pid, protocol, state, \
             first_seen, last_seen, connection_json) VALUES (?1,?2,?3,?4,?5,?6,?7,?8) \
             ON CONFLICT(id) DO UPDATE SET process_instance_id=excluded.process_instance_id, \
             pid=excluded.pid, protocol=excluded.protocol, state=excluded.state, \
             first_seen=excluded.first_seen, last_seen=excluded.last_seen, \
             connection_json=excluded.connection_json",
            params![
                connection.id,
                connection.process_instance_id,
                connection.pid,
                connection.protocol,
                connection.state,
                connection.first_seen,
                connection.last_seen,
                serde_json::to_string(connection)?
            ],
        )?;
        Ok(())
    }

    /// Connections, most recently seen first; optionally only one process's.
    pub fn list_connections(
        &self,
        process_instance_id: Option<&str>,
    ) -> Result<Vec<ConnectionRecord>> {
        let conn = self.lock()?;
        let mut out = Vec::new();
        match process_instance_id {
            Some(id) => {
                let mut stmt = conn.prepare(
                    "SELECT connection_json FROM connections WHERE process_instance_id = ?1 \
                     ORDER BY last_seen DESC",
                )?;
                let rows = stmt.query_map(params![id], |row| row.get::<_, String>(0))?;
                for row in rows {
                    out.push(serde_json::from_str(&row?)?);
                }
            }
            None => {
                let mut stmt = conn
                    .prepare("SELECT connection_json FROM connections ORDER BY last_seen DESC")?;
                let rows = stmt.query_map([], |row| row.get::<_, String>(0))?;
                for row in rows {
                    out.push(serde_json::from_str(&row?)?);
                }
            }
        }
        Ok(out)
    }

    // -- Collector health ------------------------------------------------------

    pub fn record_health(&self, health: &CollectorHealth) -> Result<()> {
        let conn = self.lock()?;
        conn.execute(
            "INSERT INTO collector_health (collector_id, status, last_event_at, events_total, \
             events_lost, message, updated_at) VALUES (?1,?2,?3,?4,?5,?6,?7) \
             ON CONFLICT(collector_id) DO UPDATE SET status=excluded.status, \
             last_event_at=excluded.last_event_at, events_total=excluded.events_total, \
             events_lost=excluded.events_lost, message=excluded.message, \
             updated_at=excluded.updated_at",
            params![
                health.collector_id,
                health.status,
                health.last_event_at,
                health.events_total,
                health.events_lost,
                health.message,
                now_ms()
            ],
        )?;
        Ok(())
    }

    pub fn list_health(&self) -> Result<Vec<CollectorHealth>> {
        let conn = self.lock()?;
        let mut stmt = conn.prepare(
            "SELECT collector_id, status, last_event_at, events_total, events_lost, message \
             FROM collector_health ORDER BY collector_id ASC",
        )?;
        let rows = stmt.query_map([], |row| {
            Ok(CollectorHealth {
                collector_id: row.get(0)?,
                status: row.get(1)?,
                last_event_at: row.get(2)?,
                events_total: row.get::<_, i64>(3)? as u64,
                events_lost: row.get::<_, i64>(4)? as u64,
                message: row.get(5)?,
            })
        })?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    // -- Audit -----------------------------------------------------------------

    /// Appends an audit entry; returns its row id.
    pub fn audit(&self, actor: &str, action: &str, detail_json: &Value) -> Result<i64> {
        let conn = self.lock()?;
        conn.execute(
            "INSERT INTO audit_log (actor, action, detail_json, created_at) VALUES (?1,?2,?3,?4)",
            params![actor, action, serde_json::to_string(detail_json)?, now_ms()],
        )?;
        Ok(conn.last_insert_rowid())
    }

    /// Most recent audit entries first.
    pub fn list_audit(&self, limit: usize) -> Result<Vec<AuditEntry>> {
        let limit = if limit == 0 {
            DEFAULT_QUERY_LIMIT
        } else {
            limit.min(MAX_QUERY_LIMIT)
        };
        let conn = self.lock()?;
        let mut stmt = conn.prepare(
            "SELECT id, actor, action, detail_json, created_at FROM audit_log \
             ORDER BY id DESC LIMIT ?1",
        )?;
        let rows = stmt.query_map(params![limit as i64], |row| {
            let detail: String = row.get(3)?;
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                detail,
                row.get::<_, i64>(4)?,
            ))
        })?;
        let mut out = Vec::new();
        for row in rows {
            let (id, actor, action, detail, created_at) = row?;
            out.push(AuditEntry {
                id,
                actor,
                action,
                detail: serde_json::from_str(&detail)?,
                created_at,
            });
        }
        Ok(out)
    }

    // -- Generic records ---------------------------------------------------------

    fn check_kind(kind: &str) -> Result<()> {
        if RECORD_KINDS.contains(&kind) {
            Ok(())
        } else {
            Err(StorageError::UnknownRecordKind(kind.to_string()))
        }
    }

    pub fn put_record(&self, table_kind: &str, id: &str, json: &Value) -> Result<()> {
        Self::check_kind(table_kind)?;
        let conn = self.lock()?;
        conn.execute(
            "INSERT INTO records (kind, id, json, updated_at) VALUES (?1,?2,?3,?4) \
             ON CONFLICT(kind, id) DO UPDATE SET json=excluded.json, updated_at=excluded.updated_at",
            params![table_kind, id, serde_json::to_string(json)?, now_ms()],
        )?;
        Ok(())
    }

    pub fn get_record(&self, table_kind: &str, id: &str) -> Result<Option<Value>> {
        Self::check_kind(table_kind)?;
        let conn = self.lock()?;
        let json: Option<String> = conn
            .query_row(
                "SELECT json FROM records WHERE kind = ?1 AND id = ?2",
                params![table_kind, id],
                |r| r.get(0),
            )
            .optional()?;
        match json {
            Some(text) => Ok(Some(serde_json::from_str(&text)?)),
            None => Ok(None),
        }
    }

    /// All records of a kind, most recently updated first.
    pub fn list_records(&self, table_kind: &str) -> Result<Vec<Value>> {
        Self::check_kind(table_kind)?;
        let conn = self.lock()?;
        let mut stmt = conn
            .prepare("SELECT json FROM records WHERE kind = ?1 ORDER BY updated_at DESC, id ASC")?;
        let rows = stmt.query_map(params![table_kind], |row| row.get::<_, String>(0))?;
        let mut out = Vec::new();
        for row in rows {
            out.push(serde_json::from_str(&row?)?);
        }
        Ok(out)
    }

    pub fn delete_record(&self, table_kind: &str, id: &str) -> Result<bool> {
        Self::check_kind(table_kind)?;
        let conn = self.lock()?;
        let n = conn.execute(
            "DELETE FROM records WHERE kind = ?1 AND id = ?2",
            params![table_kind, id],
        )?;
        Ok(n > 0)
    }

    // -- Maintenance -------------------------------------------------------------

    /// Deletes events (and audit entries) older than the retention window
    /// ending at `now_ms`. Process/connection history is kept: it is the
    /// compact summary the timeline degrades to (§9.5). Destructive retention
    /// changes require user approval upstream (plan §25).
    pub fn prune_retention(&self, retention_days: u32, now_ms: i64) -> Result<PruneStats> {
        let cutoff_ms = now_ms - retention_days as i64 * MS_PER_DAY;
        let conn = self.lock()?;
        let events_deleted = conn.execute(
            "DELETE FROM events WHERE occurred_at < ?1",
            params![cutoff_ms],
        )?;
        let audit_deleted = conn.execute(
            "DELETE FROM audit_log WHERE created_at < ?1",
            params![cutoff_ms],
        )?;
        Ok(PruneStats {
            events_deleted,
            audit_deleted,
            cutoff_ms,
        })
    }

    /// SQLite `PRAGMA integrity_check` (plan §9.4).
    pub fn integrity_check(&self) -> Result<bool> {
        let conn = self.lock()?;
        let result: String = conn.query_row("PRAGMA integrity_check", [], |r| r.get(0))?;
        Ok(result == "ok")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ei_common::{entity_kinds, event_types, Attribution};
    use serde_json::json;

    fn event(id: &str, occurred_at: i64) -> EventEnvelope {
        let mut e = EventEnvelope::new(
            event_types::PROCESS_CREATED,
            "etw",
            "kernel",
            "host-1",
            entity_kinds::PROCESS_INSTANCE,
            "proc-1",
            json!({"pid": 7}),
        )
        .with_occurred_at(occurred_at)
        .with_process_instance_id("proc-1");
        e.event_id = id.to_string();
        e
    }

    #[test]
    fn insert_dedups_by_event_id() {
        let store = EventStore::open_in_memory().unwrap();
        assert!(store.insert_event(&event("e1", 100)).unwrap());
        assert!(!store.insert_event(&event("e1", 100)).unwrap());
        assert_eq!(
            store
                .insert_events(&[event("e2", 200), event("e2", 200), event("e3", 300)])
                .unwrap(),
            2
        );
        assert_eq!(store.count_events().unwrap(), 3);
    }

    #[test]
    fn query_filters_and_orders() {
        let store = EventStore::open_in_memory().unwrap();
        store
            .insert_events(&[event("e3", 300), event("e1", 100), event("e2", 200)])
            .unwrap();
        let all = store.query_events(&EventFilter::default()).unwrap();
        assert_eq!(
            all.iter().map(|e| e.event_id.as_str()).collect::<Vec<_>>(),
            ["e1", "e2", "e3"]
        );
        let window = store
            .query_events(&EventFilter {
                since_ms: Some(150),
                until_ms: Some(250),
                ..Default::default()
            })
            .unwrap();
        assert_eq!(window.len(), 1);
        let by_process = store
            .query_events(&EventFilter {
                process_instance_id: Some("proc-1".into()),
                limit: Some(2),
                ..Default::default()
            })
            .unwrap();
        assert_eq!(by_process.len(), 2);
        let none = store
            .query_events(&EventFilter {
                event_type: Some(event_types::DNS_QUERY.into()),
                ..Default::default()
            })
            .unwrap();
        assert!(none.is_empty());
    }

    #[test]
    fn process_and_connection_round_trip() {
        let store = EventStore::open_in_memory().unwrap();
        let mut p = ProcessInstance::new("proc-1", 7, "app.exe", 100);
        store.upsert_process_instance(&p).unwrap();
        p.cpu_percent = 12.5;
        store.upsert_process_instance(&p).unwrap();
        assert_eq!(
            store
                .get_process_instance("proc-1")
                .unwrap()
                .unwrap()
                .cpu_percent,
            12.5
        );
        assert_eq!(store.list_process_instances(true).unwrap().len(), 1);
        p.exited_at = Some(500);
        p.status = ei_common::process_status::EXITED.to_string();
        store.upsert_process_instance(&p).unwrap();
        assert!(store.list_process_instances(true).unwrap().is_empty());
        assert_eq!(store.list_process_instances(false).unwrap().len(), 1);
        assert!(store.get_process_instance("missing").unwrap().is_none());

        let mut c = ConnectionRecord::new("conn-1", "tcp", "10.0.0.2", 51000);
        c.process_instance_id = Some("proc-1".into());
        c.attribution = Attribution::Exact;
        store.upsert_connection(&c).unwrap();
        assert_eq!(store.list_connections(None).unwrap().len(), 1);
        assert_eq!(store.list_connections(Some("proc-1")).unwrap().len(), 1);
        assert!(store.list_connections(Some("other")).unwrap().is_empty());
    }

    #[test]
    fn health_audit_records_and_prune() {
        let store = EventStore::open_in_memory().unwrap();
        let mut h = CollectorHealth::new("etw", ei_common::collector_status::HEALTHY);
        h.events_total = 10;
        h.events_lost = 1;
        store.record_health(&h).unwrap();
        h.events_total = 20;
        store.record_health(&h).unwrap();
        let health = store.list_health().unwrap();
        assert_eq!(health.len(), 1);
        assert_eq!(health[0].events_total, 20);

        let id = store
            .audit("user", "control.kill_process", &json!({"pid": 7}))
            .unwrap();
        assert!(id > 0);
        let audit = store.list_audit(10).unwrap();
        assert_eq!(audit[0].action, "control.kill_process");
        assert_eq!(audit[0].detail["pid"], 7);

        store
            .put_record("detections", "d1", &json!({"id": "d1", "severity": "high"}))
            .unwrap();
        store
            .put_record("detections", "d1", &json!({"id": "d1", "severity": "low"}))
            .unwrap();
        assert_eq!(
            store.get_record("detections", "d1").unwrap().unwrap()["severity"],
            "low"
        );
        assert_eq!(store.list_records("detections").unwrap().len(), 1);
        assert!(store.delete_record("detections", "d1").unwrap());
        assert!(!store.delete_record("detections", "d1").unwrap());
        assert!(store.put_record("secrets", "x", &json!({})).is_err());

        let now = 100 * MS_PER_DAY;
        store
            .insert_events(&[event("old", now - 40 * MS_PER_DAY), event("new", now)])
            .unwrap();
        let stats = store.prune_retention(30, now).unwrap();
        assert_eq!(stats.events_deleted, 1);
        assert_eq!(store.count_events().unwrap(), 1);
        assert!(store.integrity_check().unwrap());
    }

    #[test]
    fn file_backed_store_persists_and_uses_wal() {
        let dir = std::env::temp_dir().join(format!("ei-storage-test-{}", std::process::id()));
        let path = dir.join("nested").join("test.db");
        {
            let store = EventStore::open(&path).unwrap();
            store.insert_event(&event("e1", 100)).unwrap();
        }
        let store = EventStore::open(&path).unwrap();
        assert_eq!(store.count_events().unwrap(), 1);
        drop(store);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
