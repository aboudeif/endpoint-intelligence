# 04 — Implementation architecture (round 1)

Governing document: `SOURCE_OF_TRUTH.md`. This file records how the pinned
plan was implemented; where code and plan differ, the plan wins and the
difference is a bug or a documented limitation (`06-known-limitations.md`).

## Layout (plan §14)

Monorepo: Cargo workspace (25 crates) + npm workspace (`apps/desktop`).

- `apps/desktop` — Tauri 2 + React/TypeScript/Vite workspace UI.
- `apps/service-installer` — privileged install/uninstall/status CLI
  (`--yes` required for privileged operations, plan §25).
- `crates/common` — event envelope (§7.1), graph entities/relationships
  (§8), process/connection/health records, centralized vocabularies.
- `crates/configuration` — single config source (TOML + `EI_*` env
  overrides), collection profiles (§16), safe defaults (cloud AI, control,
  WFP observation, packet capture, Sysmon all off).
- `crates/storage-sqlite` — SQLite source of truth, WAL, migrations,
  dedup by event id, retention pruning, integrity check, generic records.
- `crates/event-normalizer`, `crates/event-ingestion` — validation,
  normalization, bounded buffers, explicit loss accounting, telemetry-gap
  events, PID-reuse-safe entity resolution.
- `crates/graph-engine`, `crates/correlation-engine` — temporal graph
  model, topology reconstruction, attribution-aware linkage.
- `crates/ipc-server` — protobuf contract v1 (prost), length-prefixed
  framing, handshake/versioning, role authorization, rate limiting.
- Collectors: `telemetry` (trait/health), `telemetry-etw` (Kernel-Process
  provider), `telemetry-iphelper` + `network-intelligence`,
  `process-intelligence`, `file-intelligence` (notify watcher + registry
  watcher), `system-intelligence` (SCM services/drivers), `telemetry-wfp`
  (user-mode net events), `telemetry-packet` (pktmon adapter),
  `telemetry-sysmon` (read-only event-log adapter).
- `crates/analytics-duckdb` — derived DuckDB analytics + partitioned
  Parquet export; never writes SQLite.
- `crates/detection-engine`, `crates/investigation-engine` — behavioral
  baselines, seven anomaly rules (§10.3), evidence-linked detections,
  investigations, replay, historical topology.
- `crates/ai-orchestrator` — local/cloud adapters, consent + redaction,
  context builder, Prompt Generator, evidence validator, read-only tool
  registry (§11.8). No shell/SQL/control tools exist by design.
- `crates/control-engine` — policy model, approval state machine,
  single-use approval tokens, WFP filter management, rollback, audit.
- `crates/agent-runtime` — wiring: collectors → ingestion → storage →
  query/control handlers, profile gating, update-manifest verification.
- `crates/windows-service` — SCM service + console mode, least-privilege
  account from config (default LocalService, never silent LocalSystem),
  named-pipe server with restrictive ACL and role mapping.
- `contracts/` — protobuf, event JSON schema, query payload contract.
- `database/migrations/` — SQLite schema. `ai/` — prompts/tools/policies/
  evaluations. `infrastructure/` — packaging/signing/installer/update.

## Data flow

Collectors → normalization → validation → dedup → ingestion (bounded,
loss-accounted) → SQLite → graph/correlation → IPC query/subscribe →
Tauri host → React workspace. DuckDB imports snapshots read-only.
UI failure never stops the service; reconnect replays by cursor.

## Security posture

Observation by default. Control, cloud telemetry, packet capture and
privileged service changes require explicit approval (plan §12.2/§25) and
are audit-logged. AI tools are read-only; AI cannot execute commands, run
SQL mutations, or modify firewall policy. Named-pipe ACL admits SYSTEM,
Administrators and interactive users; token groups map to Reader/Admin;
per-operation authorization is enforced server-side.
