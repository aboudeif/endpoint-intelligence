# Execution State — Endpoint Intelligence

Last updated: 2026-12-13 (comprehensive plan pinned as source of truth).

## Current state

- **Phase 0 / foundation.** Documentation set written; **no code exists**.
  No build, no tests, no CI, no release. Nothing is implemented or verified.
- Decisions confirmed 2026-12-13: repository `aboudeif/endpoint-intelligence`
  (public), Apache-2.0, open-source manager project **OSP-2026-006**, MVP
  slice as defined in `PROJECT_CHARTER.md` / `IMPLEMENTATION_BACKLOG.md`.
- **Governing plan pinned 2026-12-13:** `docs/SOURCE_OF_TRUTH.md` (27
  sections, verbatim) is the source of truth, superseding the earlier
  directive summary. Governance set completed to the 14 documents of
  plan §21. Awaiting Abdullah's go-ahead for implementation round 1.
- Visual contract recorded: `docs/mockups/01-process-graph.png` (Arabic RTL
  process graph / connections / timeline).
- Architecture baseline, contracts direction, module registry, test strategy,
  security requirements, quality gates, and technical requirements are
  recorded in this `docs/` set. All modules and contracts are
  **planned / not started**.

## Environment constraint

Development VM is Linux: Windows Service, ETW, IP Helper, and WFP cannot run
or be verified there. Verification path is GitHub Actions `windows-latest`
CI + a real Windows 11 machine. See `KNOWN_ISSUES.md`.

## Next: implementation round 1 scope

Dependency-ordered per `DEPENDENCY_GRAPH.md`; round 1 establishes the spine
the MVP hangs on:

1. Repository scaffolding: Rust workspace (service + Native Host crates),
   Tauri 2 + React/TypeScript frontend shell, centralized config module,
   i18n resources (Arabic/English) — §6-compliant from the first commit.
2. Contract definitions: event envelope types and IPC protobuf v1
   (handshake, health, query, subscribe), registered in
   `CONTRACT_REGISTRY.md`.
3. Storage: SQLite schema + migrations for events/entities/process
   instances/connections/health-loss/audit.
4. Service runtime skeleton: install/start/stop/recovery, least-privilege
   identity investigation on real Windows, logging/audit, health.
5. IPC server: Named Pipe with restrictive ACL, authentication, read-scope
   authorization, input validation; Native Host client with reconnect.
6. CI on `windows-latest`: build + unit/contract tests gating from day one.

Collectors (process/network), ingestion, entity resolution, correlation, and
the graph/connections/timeline UI follow in dependency order within the MVP
slice. Deferred workstreams (WFP control, AI, DuckDB/Parquet, file/registry
collectors) remain deferred and are not started opportunistically.

## Open decisions carried forward

From `PROJECT_CHARTER.md`: service identity model (experiment on real
Windows), retention defaults, signing/installer approach, AI consent model
(deferred workstream). Each is decided before its dependent work starts and
recorded in the charter decisions log.
