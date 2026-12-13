-- Endpoint Intelligence initial schema (plan §9.1: SQLite is the source of
-- truth). Full domain objects are stored as JSON in `*_json` columns so the
-- envelope/process/connection contracts can evolve under schema_version,
-- while indexed scalar columns serve the hot query paths (timeline,
-- per-process history, dedup by stable event id — plan §7.3).

CREATE TABLE IF NOT EXISTS schema_migrations (
    version     INTEGER PRIMARY KEY,
    applied_at  INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS events (
    event_id            TEXT PRIMARY KEY,
    schema_version      INTEGER NOT NULL,
    event_type          TEXT NOT NULL,
    occurred_at         INTEGER NOT NULL,
    observed_at         INTEGER NOT NULL,
    ingested_at         INTEGER NOT NULL,
    source_id           TEXT NOT NULL,
    provider            TEXT NOT NULL,
    host_id             TEXT NOT NULL,
    entity_type         TEXT NOT NULL,
    entity_id           TEXT NOT NULL,
    process_instance_id TEXT,
    correlation_id      TEXT,
    envelope_json       TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_events_occurred_at ON events (occurred_at);
CREATE INDEX IF NOT EXISTS idx_events_entity ON events (entity_id, occurred_at);
CREATE INDEX IF NOT EXISTS idx_events_process ON events (process_instance_id, occurred_at);
CREATE INDEX IF NOT EXISTS idx_events_type ON events (event_type, occurred_at);
CREATE INDEX IF NOT EXISTS idx_events_correlation ON events (correlation_id);

CREATE TABLE IF NOT EXISTS process_instances (
    instance_id       TEXT PRIMARY KEY,
    pid               INTEGER NOT NULL,
    parent_instance_id TEXT,
    parent_pid        INTEGER,
    name              TEXT NOT NULL,
    started_at        INTEGER NOT NULL,
    exited_at         INTEGER,
    status            TEXT NOT NULL,
    process_json      TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_processes_pid_started ON process_instances (pid, started_at);
CREATE INDEX IF NOT EXISTS idx_processes_started ON process_instances (started_at);

CREATE TABLE IF NOT EXISTS connections (
    id                  TEXT PRIMARY KEY,
    process_instance_id TEXT,
    pid                 INTEGER,
    protocol            TEXT NOT NULL,
    state               TEXT NOT NULL,
    first_seen          INTEGER NOT NULL,
    last_seen           INTEGER NOT NULL,
    connection_json     TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_connections_process ON connections (process_instance_id, last_seen);
CREATE INDEX IF NOT EXISTS idx_connections_last_seen ON connections (last_seen);

CREATE TABLE IF NOT EXISTS collector_health (
    collector_id  TEXT PRIMARY KEY,
    status        TEXT NOT NULL,
    last_event_at INTEGER,
    events_total  INTEGER NOT NULL DEFAULT 0,
    events_lost   INTEGER NOT NULL DEFAULT 0,
    message       TEXT,
    updated_at    INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS audit_log (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    actor       TEXT NOT NULL,
    action      TEXT NOT NULL,
    detail_json TEXT NOT NULL,
    created_at  INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_audit_created ON audit_log (created_at);

-- Generic JSON records for lower-volume domains (plan §9.1): detections,
-- investigations, policies, evidence metadata, file activities, registry
-- activities, services, DNS observations, relationships, hosts, etc.
-- The `kind` allowlist is enforced in ei-storage-sqlite.
CREATE TABLE IF NOT EXISTS records (
    kind       TEXT NOT NULL,
    id         TEXT NOT NULL,
    json       TEXT NOT NULL,
    updated_at INTEGER NOT NULL,
    PRIMARY KEY (kind, id)
);
CREATE INDEX IF NOT EXISTS idx_records_kind_updated ON records (kind, updated_at);
