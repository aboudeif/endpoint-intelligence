# Dependency Graph — Endpoint Intelligence

Dependency order between workstreams from `IMPLEMENTATION_BACKLOG.md`.
An arrow `A → B` means **B depends on A** (A must exist, at least in minimal
form, before B can be built honestly). No time-based phases: this graph, not
a calendar, determines sequencing. **[deferred]** = beyond the MVP slice.

## Graph

```
                        ┌────────────────────┐
                        │  Event model +     │
                        │  architecture      │
                        │  baseline (docs)   │
                        └─────────┬──────────┘
                                  │
              ┌───────────────────┼────────────────────┐
              ▼                   ▼                    ▼
     ┌────────────────┐  ┌────────────────┐  ┌──────────────────┐
     │ Service runtime│  │ Storage        │  │ Contract         │
     │ (MVP)          │  │ SQLite (MVP)   │  │ definitions:     │
     └───────┬────────┘  └───────┬────────┘  │ protobuf, event, │
             │                   │           │ config (MVP)     │
             │                   ▼           └────────┬─────────┘
             │          ┌────────────────┐            │
             │          │ Ingestion &    │            │
             │          │ normalization  │            │
             │          │ (MVP)          │            │
             │          └───────┬────────┘            │
             │                  ▼                     │
             │          ┌────────────────┐            │
             │          │ Entity         │            │
             │          │ resolution     │            │
             │          │ (MVP)          │            │
             │          └───────┬────────┘            │
             ▼                  ▼                     ▼
     ┌───────────────────────────────────────────────────────┐
     │ Collectors: process + network (MVP)                   │
     │ IPC server: Named Pipes + protobuf (MVP)              │
     └───────────────────────┬───────────────────────────────┘
                             ▼
     ┌───────────────────────────────────────────────────────┐
     │ Correlation (MVP core) → Process graph (MVP)          │
     └───────────────────────┬───────────────────────────────┘
                             ▼
     ┌───────────────────────────────────────────────────────┐
     │ Desktop UI: graph / connections / timeline (MVP)      │
     └───────────────────────┬───────────────────────────────┘
                             ▼
     ┌───────────────────────────────────────────────────────┐
     │ Packaging-minimal + windows-latest CI (MVP)           │
     └───────────────────────────────────────────────────────┘

  Deferred branches (each depends on the MVP core above):

     File/registry/system collectors [deferred]
        → file activity, services, ports/traffic screens
     DuckDB analytics + Parquet exports [deferred]
        → (feeds) detection, investigation depth
     Correlation (full cross-domain) [deferred]
        → activity graph, detection, investigation
     Detection [deferred] → investigation workspace [deferred]
        → AI orchestration (read-only tools) [deferred]
     Security enforcement + audit + rollback machinery
        → WFP network control [deferred]
     Installer / signing / auto-update [deferred]

  Testing (all levels) depends on — and gates — every workstream above.
```

## Ordering rules

1. **Contracts before consumers.** The event envelope, IPC protobuf contract,
   and config contract are defined (and versioned) before collectors or UI
   code depends on them. See `CONTRACT_REGISTRY.md`.
2. **Storage before ingestion before collectors.** Collectors never write
   storage directly; they emit observations into ingestion, which normalizes
   into the envelope and persists via the storage layer.
3. **Entity resolution before correlation and graph.** Nothing may present
   process/connection relationships until process-instance identity is
   PID-reuse-safe; otherwise the graph would confidently show wrong history.
4. **IPC before UI.** The UI is built against the real contract and real
   service responses — never against mock data that later has to be
   "swapped in". (Mockup values are design reference only.)
5. **Security machinery before control.** WFP control [deferred] may not
   start until authorization, audit, and rollback/emergency-recovery
   mechanisms exist and are tested. Observation never waits on control.
6. **Investigation before AI.** The AI assistant [deferred] consumes
   read-only investigation tools; those tools, and the consent model for any
   cloud use, must exist first.
7. **Analytics is derived, never parallel.** DuckDB/Parquet [deferred] depend
   on a stable SQLite source of truth and retention policy; they never become
   competing writers.

## Critical path to MVP

Event model → storage schema → ingestion → entity resolution → process/network
collectors → correlation core → IPC query/subscribe → UI graph/connections/
timeline → `windows-latest` CI + real-Windows verification.

Service runtime and contract definitions proceed in parallel with the storage
chain; they converge at collectors + IPC server.

## Graph-first redesign dependency order (2026-12-14)

```
A UX contract docs
  └─> B Typed graph contracts (ei-common)
        └─> C graph_neighborhood backend (graph-engine → agent-runtime
        │     → ipc-server/protobuf; collectors/store/security preserved)
        │     └─> D Navigation state machine
        │           └─> E Generic graph canvas
        │                 ├─> F Process graph
        │                 ├─> G Network graph
        │                 └─> H File & service graph
        │                       ├─> I Timeline integration
        │                       └─> J AI contextual actions
        └─────────────────────────────> K Legacy UI cleanup
                                          └─> L Verification
```

A–C are the contract/backend foundation: no frontend graph work
starts from untyped payloads or dashboard state. D–K consume the
`graph_neighborhood` contract exactly as documented in
`contracts/json-schema/query-payloads.md`.
