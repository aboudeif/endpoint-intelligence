//! DuckDB analytics store (SOURCE_OF_TRUTH §9.2, §9.3, §9.4, §17).
//!
//! SQLite is the source of truth; this is a *derived* store. Imports are
//! idempotent (delete-by-`event_id`, then insert), so re-importing a
//! snapshot never double-counts. [`AnalyticsEngine::snapshot_from_sqlite`]
//! only *reads* through the store's query API — DuckDB never writes to
//! SQLite and there are no concurrent writers (§9.4). Historical export is
//! Parquet partitioned by date and event type (§9.3).

use std::path::Path;
use std::time::Instant;

use duckdb::{params, Connection};
use ei_common::EventEnvelope;
use ei_storage_sqlite::{EventFilter, EventStore, MAX_QUERY_LIMIT};
use serde::{Deserialize, Serialize};

#[derive(Debug, thiserror::Error)]
pub enum AnalyticsError {
    #[error("duckdb error: {0}")]
    DuckDb(#[from] duckdb::Error),
    #[error("sqlite snapshot error: {0}")]
    Storage(#[from] ei_storage_sqlite::StorageError),
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
    #[error("invalid argument: {0}")]
    Invalid(String),
}

pub type Result<T> = std::result::Result<T, AnalyticsError>;

/// Tunables. Bounds exist so one analytics call cannot pull an unbounded
/// history into memory (§17 performance targets are measured, not assumed).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AnalyticsConfig {
    /// Page size when snapshotting from SQLite (store caps at its own max).
    pub snapshot_page_size: usize,
    /// Safety stop for snapshot import: 1M events per snapshot call.
    pub snapshot_max_events: usize,
    /// Default row cap for aggregation results returned to callers.
    pub default_result_limit: usize,
}

impl Default for AnalyticsConfig {
    fn default() -> Self {
        Self {
            snapshot_page_size: MAX_QUERY_LIMIT,
            snapshot_max_events: 1_000_000,
            default_result_limit: 100,
        }
    }
}

const SCHEMA_SQL: &str = "
CREATE TABLE IF NOT EXISTS events (
    event_id VARCHAR PRIMARY KEY,
    schema_version INTEGER,
    event_type VARCHAR NOT NULL,
    occurred_at BIGINT NOT NULL,
    observed_at BIGINT,
    ingested_at BIGINT,
    source_id VARCHAR,
    provider VARCHAR,
    host_id VARCHAR,
    entity_type VARCHAR,
    entity_id VARCHAR,
    process_instance_id VARCHAR,
    correlation_id VARCHAR,
    attribution VARCHAR,
    confidence DOUBLE,
    is_estimated BOOLEAN,
    cpu_percent DOUBLE,
    memory_bytes BIGINT,
    bytes_sent BIGINT,
    bytes_received BIGINT,
    payload VARCHAR
);
CREATE INDEX IF NOT EXISTS idx_events_occurred ON events(occurred_at);
CREATE INDEX IF NOT EXISTS idx_events_type ON events(event_type);
CREATE INDEX IF NOT EXISTS idx_events_process ON events(process_instance_id);
";

/// Extract a numeric payload field, accepting the alias spellings used by
/// different collectors. Returns `None` when absent — never invents a zero
/// for a metric nobody measured.
fn payload_number(payload: &serde_json::Value, keys: &[&str]) -> Option<f64> {
    keys.iter()
        .find_map(|k| payload.get(*k).and_then(|v| v.as_f64()))
}

pub struct AnalyticsEngine {
    conn: Connection,
    config: AnalyticsConfig,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ResourceTrendPoint {
    pub bucket_start_ms: i64,
    pub sample_count: i64,
    pub avg_cpu_percent: Option<f64>,
    pub max_cpu_percent: Option<f64>,
    pub avg_memory_bytes: Option<f64>,
    pub max_memory_bytes: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TrafficByProcess {
    pub process_instance_id: Option<String>,
    pub entity_id: String,
    pub event_count: i64,
    pub total_bytes_sent: i64,
    pub total_bytes_received: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EventTypeCount {
    pub event_type: String,
    pub event_count: i64,
    pub first_seen_ms: Option<i64>,
    pub last_seen_ms: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProcessCpuRank {
    pub process_instance_id: Option<String>,
    pub entity_id: String,
    pub sample_count: i64,
    pub avg_cpu_percent: f64,
    pub max_cpu_percent: f64,
    pub avg_memory_bytes: Option<f64>,
}

impl AnalyticsEngine {
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        Self::with_config(Connection::open(path)?, AnalyticsConfig::default())
    }

    pub fn open_in_memory() -> Result<Self> {
        Self::with_config(Connection::open_in_memory()?, AnalyticsConfig::default())
    }

    fn with_config(conn: Connection, config: AnalyticsConfig) -> Result<Self> {
        conn.execute_batch(SCHEMA_SQL)?;
        Ok(Self { conn, config })
    }

    pub fn config(&self) -> &AnalyticsConfig {
        &self.config
    }

    /// Idempotent import: an event_id that already exists is replaced.
    /// Returns the number of events imported.
    pub fn import_events(&mut self, events: &[EventEnvelope]) -> Result<usize> {
        let tx = self.conn.transaction()?;
        {
            let mut delete = tx.prepare("DELETE FROM events WHERE event_id = ?1")?;
            let mut insert = tx.prepare(
                "INSERT INTO events (
                    event_id, schema_version, event_type, occurred_at, observed_at,
                    ingested_at, source_id, provider, host_id, entity_type, entity_id,
                    process_instance_id, correlation_id, attribution, confidence,
                    is_estimated, cpu_percent, memory_bytes, bytes_sent,
                    bytes_received, payload
                 ) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,?18,?19,?20,?21)",
            )?;
            for e in events {
                delete.execute(params![e.event_id])?;
                let cpu = payload_number(&e.payload, &["cpu_percent", "cpu"]);
                let mem = payload_number(&e.payload, &["memory_bytes", "working_set_bytes"])
                    .map(|v| v as i64);
                let sent = payload_number(&e.payload, &["bytes_sent", "net_tx_bytes", "tx_bytes"])
                    .map(|v| v as i64);
                let recv =
                    payload_number(&e.payload, &["bytes_received", "net_rx_bytes", "rx_bytes"])
                        .map(|v| v as i64);
                insert.execute(params![
                    e.event_id,
                    e.schema_version as i64,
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
                    e.attribution.as_str(),
                    e.confidence,
                    e.is_estimated,
                    cpu,
                    mem,
                    sent,
                    recv,
                    e.payload.to_string(),
                ])?;
            }
        }
        tx.commit()?;
        Ok(events.len())
    }

    /// Read-only snapshot import from the SQLite source of truth. Pages by
    /// time window using the store's own query cap; stops at
    /// `snapshot_max_events` and reports how many were imported so a
    /// truncated snapshot is visible, not silent.
    pub fn snapshot_from_sqlite(&mut self, store: &EventStore) -> Result<usize> {
        let page = self.config.snapshot_page_size.min(MAX_QUERY_LIMIT).max(1);
        let mut since: Option<i64> = None;
        let mut total = 0usize;
        loop {
            let filter = EventFilter {
                since_ms: since,
                limit: Some(page),
                ..Default::default()
            };
            let events = store.query_events(&filter)?;
            if events.is_empty() {
                break;
            }
            let last_occurred = events.iter().map(|e| e.occurred_at).max();
            let count = events.len();
            total += self.import_events(&events)?;
            if total >= self.config.snapshot_max_events {
                tracing::warn!(
                    total,
                    cap = self.config.snapshot_max_events,
                    "snapshot import stopped at configured cap"
                );
                break;
            }
            if count < page {
                break;
            }
            // Advance past the last timestamp seen. Events sharing that exact
            // millisecond across a page boundary may be re-read; import is
            // idempotent, so correctness holds (only a little extra work).
            match last_occurred {
                Some(t) if since.map(|s| t > s).unwrap_or(true) => since = Some(t),
                _ => break,
            }
        }
        Ok(total)
    }

    pub fn event_count(&self) -> Result<i64> {
        let mut stmt = self.conn.prepare("SELECT count(*) FROM events")?;
        let n: i64 = stmt.query_row([], |row| row.get(0))?;
        Ok(n)
    }

    /// Resource trend for one process instance, bucketed by `bucket_ms`
    /// (e.g. 60_000 for per-minute). Only events carrying resource metrics
    /// contribute; missing metrics stay NULL, not zero.
    pub fn resource_trends(
        &self,
        process_instance_id: &str,
        bucket_ms: i64,
    ) -> Result<Vec<ResourceTrendPoint>> {
        if bucket_ms <= 0 {
            return Err(AnalyticsError::Invalid("bucket_ms must be positive".into()));
        }
        let mut stmt = self.conn.prepare(
            "SELECT (occurred_at // ?2) * ?2 AS bucket,
                    count(*), avg(cpu_percent), max(cpu_percent),
                    avg(memory_bytes), max(memory_bytes)
             FROM events
             WHERE process_instance_id = ?1
               AND (cpu_percent IS NOT NULL OR memory_bytes IS NOT NULL)
             GROUP BY bucket ORDER BY bucket",
        )?;
        let rows = stmt.query_map(params![process_instance_id, bucket_ms], |row| {
            Ok(ResourceTrendPoint {
                bucket_start_ms: row.get(0)?,
                sample_count: row.get(1)?,
                avg_cpu_percent: row.get(2)?,
                max_cpu_percent: row.get(3)?,
                avg_memory_bytes: row.get(4)?,
                max_memory_bytes: row.get(5)?,
            })
        })?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    pub fn traffic_by_process(&self, limit: Option<usize>) -> Result<Vec<TrafficByProcess>> {
        let limit = limit.unwrap_or(self.config.default_result_limit) as i64;
        let mut stmt = self.conn.prepare(
            "SELECT process_instance_id, entity_id, count(*),
                    coalesce(sum(bytes_sent), 0), coalesce(sum(bytes_received), 0)
             FROM events
             WHERE bytes_sent IS NOT NULL OR bytes_received IS NOT NULL
             GROUP BY process_instance_id, entity_id
             ORDER BY (coalesce(sum(bytes_sent),0) + coalesce(sum(bytes_received),0)) DESC
             LIMIT ?1",
        )?;
        let rows = stmt.query_map(params![limit], |row| {
            Ok(TrafficByProcess {
                process_instance_id: row.get(0)?,
                entity_id: row.get(1)?,
                event_count: row.get(2)?,
                total_bytes_sent: row.get(3)?,
                total_bytes_received: row.get(4)?,
            })
        })?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    pub fn event_counts_by_type(&self) -> Result<Vec<EventTypeCount>> {
        let mut stmt = self.conn.prepare(
            "SELECT event_type, count(*), min(occurred_at), max(occurred_at)
             FROM events GROUP BY event_type ORDER BY count(*) DESC, event_type",
        )?;
        let rows = stmt.query_map([], |row| {
            Ok(EventTypeCount {
                event_type: row.get(0)?,
                event_count: row.get(1)?,
                first_seen_ms: row.get(2)?,
                last_seen_ms: row.get(3)?,
            })
        })?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    pub fn top_processes_by_cpu(&self, limit: Option<usize>) -> Result<Vec<ProcessCpuRank>> {
        let limit = limit.unwrap_or(self.config.default_result_limit) as i64;
        let mut stmt = self.conn.prepare(
            "SELECT process_instance_id, entity_id, count(*),
                    avg(cpu_percent), max(cpu_percent), avg(memory_bytes)
             FROM events WHERE cpu_percent IS NOT NULL
             GROUP BY process_instance_id, entity_id
             ORDER BY avg(cpu_percent) DESC LIMIT ?1",
        )?;
        let rows = stmt.query_map(params![limit], |row| {
            Ok(ProcessCpuRank {
                process_instance_id: row.get(0)?,
                entity_id: row.get(1)?,
                sample_count: row.get(2)?,
                avg_cpu_percent: row.get(3)?,
                max_cpu_percent: row.get(4)?,
                avg_memory_bytes: row.get(5)?,
            })
        })?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    /// Export all events to Parquet partitioned by `event_date/event_type`
    /// (§9.3). `dir` is created if needed. Returns the number of parquet
    /// files written.
    pub fn export_parquet(&self, dir: impl AsRef<Path>) -> Result<usize> {
        let dir = dir.as_ref();
        std::fs::create_dir_all(dir)?;
        // Single quotes in the path are escaped for the SQL literal; the
        // path comes from operator configuration, not remote input.
        let escaped = dir.display().to_string().replace('\'', "''");
        let sql = format!(
            "COPY (
                SELECT *,
                       CAST(epoch_ms(occurred_at) AS DATE) AS event_date
                FROM events
             ) TO '{escaped}'
             (FORMAT PARQUET, PARTITION_BY (event_date, event_type), OVERWRITE_OR_IGNORE)"
        );
        self.conn.execute_batch(&sql)?;
        Ok(count_parquet_files(dir))
    }

    /// Count rows readable back from a partitioned Parquet export — used to
    /// verify an export round-trips.
    pub fn count_parquet_rows(&self, dir: impl AsRef<Path>) -> Result<i64> {
        let pattern = format!(
            "{}/**/*.parquet",
            dir.as_ref().display().to_string().replace('\'', "''")
        );
        let sql =
            format!("SELECT count(*) FROM read_parquet('{pattern}', hive_partitioning = true)");
        let mut stmt = self.conn.prepare(&sql)?;
        let n: i64 = stmt.query_row([], |row| row.get(0))?;
        Ok(n)
    }
}

fn count_parquet_files(dir: &Path) -> usize {
    let mut count = 0;
    let mut stack = vec![dir.to_path_buf()];
    while let Some(current) = stack.pop() {
        if let Ok(entries) = std::fs::read_dir(&current) {
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_dir() {
                    stack.push(path);
                } else if path.extension().map(|e| e == "parquet").unwrap_or(false) {
                    count += 1;
                }
            }
        }
    }
    count
}

// ---------------------------------------------------------------------------
// Load / performance helper (§17: 100 / 1,000 / 5,000 events-per-second shapes)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LoadBenchmarkResult {
    pub event_count: usize,
    pub ingest_ms: u128,
    pub ingest_events_per_sec: f64,
    pub aggregation_ms: u128,
    pub stored_event_count: i64,
}

/// Generate synthetic resource-sample events spread over `span_ms`, shaped
/// like real collector output. Deterministic (seeded by index) so runs are
/// comparable.
pub fn generate_synthetic_events(count: usize, base_ms: i64, span_ms: i64) -> Vec<EventEnvelope> {
    // Distinct synthetic processes: enough to make grouping meaningful
    // without every event being its own group.
    const SYNTHETIC_PROCESSES: usize = 16;
    (0..count)
        .map(|i| {
            let proc = i % SYNTHETIC_PROCESSES;
            let occurred = if count > 1 {
                base_ms + (span_ms * i as i64) / (count as i64 - 1)
            } else {
                base_ms
            };
            let mut e = EventEnvelope::new(
                ei_common::event_types::RESOURCE_SAMPLE,
                "load-benchmark",
                "synthetic",
                "benchmark-host",
                ei_common::entity_kinds::PROCESS_INSTANCE,
                format!("synthetic-process-{proc}"),
                serde_json::json!({
                    "cpu_percent": (i % 100) as f64,
                    "memory_bytes": 1_000_000 + (i % 1000) as u64 * 1024,
                    "bytes_sent": (i % 500) as u64 * 100,
                    "bytes_received": (i % 700) as u64 * 100,
                }),
            );
            e.event_id = format!("synthetic-{i}");
            e.occurred_at = occurred;
            e.observed_at = occurred;
            e.ingested_at = occurred;
            e.process_instance_id = Some(format!("synthetic-process-{proc}"));
            e
        })
        .collect()
}

/// Ingest `count` synthetic events and time ingest + a representative
/// aggregation set. Runnable from tests (`#[ignore]`d perf test) or a CLI.
pub fn run_load_benchmark(
    engine: &mut AnalyticsEngine,
    count: usize,
) -> Result<LoadBenchmarkResult> {
    /// One synthetic hour of telemetry per benchmark run.
    const BENCHMARK_SPAN_MS: i64 = 3_600_000;
    let events = generate_synthetic_events(count, 1_700_000_000_000, BENCHMARK_SPAN_MS);
    let start = Instant::now();
    engine.import_events(&events)?;
    let ingest = start.elapsed();
    let agg_start = Instant::now();
    let _ = engine.event_counts_by_type()?;
    let _ = engine.top_processes_by_cpu(Some(10))?;
    let _ = engine.traffic_by_process(Some(10))?;
    let _ = engine.resource_trends("synthetic-process-0", 60_000)?;
    let aggregation = agg_start.elapsed();
    Ok(LoadBenchmarkResult {
        event_count: count,
        ingest_ms: ingest.as_millis(),
        ingest_events_per_sec: if ingest.as_secs_f64() > 0.0 {
            count as f64 / ingest.as_secs_f64()
        } else {
            f64::INFINITY
        },
        aggregation_ms: aggregation.as_millis(),
        stored_event_count: engine.event_count()?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn event(id: &str, event_type: &str, at: i64, payload: serde_json::Value) -> EventEnvelope {
        let mut e = EventEnvelope::new(
            event_type,
            "test",
            "test-provider",
            "host-1",
            "process_instance",
            "proc-1",
            payload,
        );
        e.event_id = id.to_string();
        e.occurred_at = at;
        e.observed_at = at;
        e.ingested_at = at;
        e.process_instance_id = Some("proc-1".to_string());
        e
    }

    #[test]
    fn import_is_idempotent_and_aggregations_work() {
        let mut engine = AnalyticsEngine::open_in_memory().unwrap();
        let events = vec![
            event(
                "e1",
                "resource.sample",
                60_000,
                serde_json::json!({"cpu_percent": 10.0, "memory_bytes": 1000, "bytes_sent": 100, "bytes_received": 200}),
            ),
            event(
                "e2",
                "resource.sample",
                90_000,
                serde_json::json!({"cpu_percent": 30.0, "memory_bytes": 3000, "bytes_sent": 300, "bytes_received": 400}),
            ),
            event(
                "e3",
                "process.created",
                120_000,
                serde_json::json!({"name": "x.exe"}),
            ),
        ];
        engine.import_events(&events).unwrap();
        engine.import_events(&events).unwrap(); // re-import: no double count
        assert_eq!(engine.event_count().unwrap(), 3);

        let trends = engine.resource_trends("proc-1", 60_000).unwrap();
        assert_eq!(trends.len(), 1);
        assert_eq!(trends[0].bucket_start_ms, 60_000);
        assert_eq!(trends[0].sample_count, 2);
        assert_eq!(trends[0].avg_cpu_percent, Some(20.0));

        let traffic = engine.traffic_by_process(None).unwrap();
        assert_eq!(traffic[0].total_bytes_sent, 400);
        assert_eq!(traffic[0].total_bytes_received, 600);

        let counts = engine.event_counts_by_type().unwrap();
        assert_eq!(counts[0].event_type, "resource.sample");
        assert_eq!(counts[0].event_count, 2);

        let top = engine.top_processes_by_cpu(None).unwrap();
        assert_eq!(top[0].avg_cpu_percent, 20.0);
        assert_eq!(top[0].max_cpu_percent, 30.0);
    }

    #[test]
    fn parquet_export_round_trips() {
        let mut engine = AnalyticsEngine::open_in_memory().unwrap();
        let day_ms = 86_400_000;
        let events = vec![
            event(
                "p1",
                "resource.sample",
                day_ms,
                serde_json::json!({"cpu_percent": 5.0}),
            ),
            event("p2", "process.created", day_ms * 2, serde_json::json!({})),
        ];
        engine.import_events(&events).unwrap();
        let dir = std::env::temp_dir().join(format!("ei-parquet-{}", uuid::Uuid::new_v4()));
        let files = engine.export_parquet(&dir).unwrap();
        assert!(files >= 2, "expected partitioned files, got {files}");
        assert_eq!(engine.count_parquet_rows(&dir).unwrap(), 2);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn snapshot_from_sqlite_imports_without_writing_back() {
        let store = EventStore::open_in_memory().unwrap();
        let events = vec![
            event(
                "s1",
                "resource.sample",
                1_000,
                serde_json::json!({"cpu_percent": 1.0}),
            ),
            event(
                "s2",
                "resource.sample",
                2_000,
                serde_json::json!({"cpu_percent": 2.0}),
            ),
        ];
        store.insert_events(&events).unwrap();
        let mut engine = AnalyticsEngine::open_in_memory().unwrap();
        let imported = engine.snapshot_from_sqlite(&store).unwrap();
        assert_eq!(imported, 2);
        assert_eq!(engine.event_count().unwrap(), 2);
        // Second snapshot is idempotent.
        engine.snapshot_from_sqlite(&store).unwrap();
        assert_eq!(engine.event_count().unwrap(), 2);
    }

    #[test]
    fn synthetic_generation_is_deterministic() {
        let a = generate_synthetic_events(100, 0, 100_000);
        let b = generate_synthetic_events(100, 0, 100_000);
        assert_eq!(a.len(), 100);
        assert_eq!(a[42].event_id, b[42].event_id);
        assert_eq!(a[42].occurred_at, b[42].occurred_at);
    }

    /// §17 load shapes: 100 / 1,000 / 5,000 events-per-second equivalents.
    /// Ignored by default (heavy); run with `-- --ignored`.
    #[test]
    #[ignore = "performance benchmark; run explicitly"]
    fn load_benchmark_shapes() {
        for count in [100usize, 1_000, 5_000, 50_000] {
            let mut engine = AnalyticsEngine::open_in_memory().unwrap();
            let result = run_load_benchmark(&mut engine, count).unwrap();
            println!("{result:?}");
            assert_eq!(result.stored_event_count, count as i64);
        }
    }
}
