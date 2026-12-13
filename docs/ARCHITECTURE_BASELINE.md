# Architecture Baseline — Endpoint Intelligence

This document records the **mandatory** architecture from the governing
plan, `SOURCE_OF_TRUTH.md` (pinned by Abdullah 2026-12-13, superseding the
earlier directive summary). Deviations require an explicit decision recorded in
`PROJECT_CHARTER.md`, not silent drift. Nothing here is implemented yet; this
is the baseline implementation must conform to.

## Platform and stack

- **OS:** Windows 11 x64 only (baseline).
- **Desktop UI:** Tauri 2 shell; React + TypeScript frontend.
- **Backend:** Rust (service, collectors, storage, IPC).
- **IPC contract:** Protocol Buffers, versioned.
- **Storage:** SQLite (source of truth); DuckDB and Parquet are later,
  derived layers.
- **Collection:** Windows Native APIs + ETW; network via IP Helper + ETW.
- **Optional control:** Windows Filtering Platform (WFP), explicit
  authorization only, deferred beyond the MVP.

## Component model

```
┌─────────────────────────────┐        ┌──────────────────────────────┐
│  Tauri UI (React/TS)        │        │  Windows Service (Rust)      │
│  - process graph            │        │  - collectors (ETW, IP Help.)│
│  - connections              │◄──────►│  - ingestion / normalization │
│  - activity timeline        │  Named │  - entity resolution         │
│  - Arabic RTL + English     │  Pipes │  - SQLite event store        │
│                             │  +     │  - query / subscription API  │
│  Tauri Native Host (Rust)   │  Proto │  - audit log                 │
│  - IPC client, no privilege │  Buffers│ - (later) control, AI tools │
└─────────────────────────────┘        └──────────────────────────────┘
        unprivileged, per-user            independent lifecycle,
                                          least-privilege identity
```

Rules:

- The **frontend never calls privileged Windows APIs directly**. All
  privileged or system-wide data flows through the Native Host → IPC →
  service path, where it is authenticated and authorized.
- The **service lifecycle is independent of the UI**. Closing the UI does not
  stop collection; starting the UI does not start collection. The UI is a
  client that connects, queries, and subscribes.
- The service runs with a **least-privilege identity — not automatic
  LocalSystem**. The exact account model is an open question to settle by
  experiment on real Windows (see `PROJECT_CHARTER.md`); whatever is chosen,
  each requested privilege must be justified by a concrete collection need.
- **Modular monolith:** one deployable service composed of modules with
  explicit boundaries (see `MODULE_REGISTRY.md`), not a fleet of
  microservices. **Event-driven** internally: collectors emit events;
  ingestion, storage, correlation, and UI subscriptions consume them.

## Modes: Observation default, Control optional

- **Observation mode (default):** collect, store, correlate, present. No
  system state is changed.
- **Control mode (optional, deferred):** actions that change system state
  (e.g. WFP network policy) require explicit user authorization per action or
  per clearly-scoped policy, are audit-logged, and support rollback/emergency
  recovery. Control is never enabled implicitly by installing or opening the
  app. See `SECURITY_REQUIREMENTS.md`.

## Collection

- **Process intelligence:** process start/exit, parentage, image identity, and
  resource usage (CPU/RAM/Disk), via ETW and Windows Native APIs.
- **Network intelligence:** endpoints and connections via IP Helper (state)
  and ETW (events), attributed to process instances.
- **Later:** file, registry, and system collectors; services inventory.
- Collectors must report their own health: provider availability, permission
  failures, dropped/lost events. **Telemetry failures are never silently
  discarded** — they become first-class health/loss records.

## Event model

Every stored event uses a **versioned event envelope**. Minimum fields:

| Field | Meaning |
| --- | --- |
| `event_id` | Globally unique ID for this event record. |
| `schema_version` | Version of the envelope + payload schema. |
| `event_type` | Normalized type (e.g. process started, connection opened). |
| `occurred_at` | When the observed thing happened (source timestamp). |
| `observed_at` | When the platform observed/recorded it. Distinct from `occurred_at`; clock and buffering delays stay visible. |
| `source_provider` | Which collector/provider produced it (e.g. specific ETW provider, IP Helper poll). |
| `host_identity` | Stable identity of the machine the event belongs to. |
| `entity_identity` | Identity of the entity the event is about (process instance, connection, file, …). |
| `process_instance_identity` | Identity of the specific process *instance*, distinct from PID (see below). |
| `correlation_id` | Links related events (e.g. connection ↔ process ↔ DNS) where correlation is established. |
| `confidence` / attribution quality | How certain the attribution is (e.g. exact, inferred, unknown) and why. |
| `evidence_ref` | Reference to supporting raw evidence, where retained. |
| `payload` | Normalized, schema-versioned event-specific data. |

### PID-reuse safety

A PID is **not** an identity: Windows reuses PIDs, and a reused PID must never
merge two different processes into one history. Process instance identity is
therefore a distinct, platform-assigned identity bound to one process
lifetime (anchored by start time and corroborating attributes), and every
process-related event references the instance identity, with PID carried only
as an observed attribute. Entity resolution owns this mapping; collectors
report observations, they do not invent identities.

### Attribution quality and data-loss tracking

- Attribution (e.g. "this connection belongs to that process instance") is
  recorded with a quality/confidence marker. Uncertain attribution is shown
  as uncertain in the UI, never presented as fact.
- Short-lived connections and processes may be missed between observations;
  the model records observation method and gaps so absence of evidence is not
  presented as evidence of absence.
- Event loss (ETW buffer overflow, provider failure, service downtime) is
  counted and surfaced as data-loss records with time ranges, so timelines
  can show "unknown" intervals honestly.

## Storage

- **SQLite is the single source of truth** for events and entities.
- **DuckDB** (analytics) and **Parquet** (historical exports) are later,
  derived layers fed from SQLite — **no uncontrolled concurrent writes** from
  multiple stores, and no second writer competing with the service.
- Writes are owned by the service. The UI never opens the database file
  directly; it queries through IPC.
- Schema changes are versioned migrations; the event envelope's
  `schema_version` and the storage schema version are tracked separately.

## IPC

- **Transport:** Windows Named Pipes with an ACL that restricts access to
  authorized local principals; the pipe is not world-accessible.
- **Contract:** Protocol Buffers messages, versioned; incompatible changes
  bump the contract version and are negotiated at connect time.
- **Authentication/authorization:** every connection is authenticated (client
  identity) and each operation authorized; read (query/subscribe) and
  privileged/control operations are separate authorization scopes.
- **Input validation:** all IPC input is validated in the service as
  untrusted, regardless of the client being "our" UI.
- Details and status: `CONTRACT_REGISTRY.md`.

## Module boundaries

Planned modules, ownership, and interfaces are registered in
`MODULE_REGISTRY.md`. Boundary rules:

- Collectors depend on the event model and ingestion interface only; they do
  not write storage directly.
- Entity resolution and correlation consume normalized events; they do not
  call collectors.
- Storage exposes an internal repository interface; only the service's
  ingestion path writes.
- The UI depends only on the IPC contract, never on service internals.
- Control and AI modules (deferred) sit behind the same authorization and
  audit boundary as any privileged operation; AI gets read-only investigation
  tools (see `SECURITY_REQUIREMENTS.md`).

## UI baseline

- Arabic RTL and English; all user-facing strings centralized for i18n (see
  `TECHNICAL_REQUIREMENTS.md`).
- MVP screens: process graph (parent → child, per-process CPU/RAM/Disk
  sparklines), connections, activity timeline — per
  `docs/mockups/01-process-graph.png`.
- Full vision: 15 screens (dashboard, process explorer/tree/details, network,
  ports, traffic, file activity, services, timeline, activity graph,
  investigation, detections, AI assistant, firewall policy,
  settings/retention) with Simple/Technical/Forensics modes.
- **No fake functionality:** visible controls must work on real data.

## Security model summary

Least privilege; privileged operations separated from observation;
authenticated/authorized IPC; untrusted-input validation everywhere; control
actions need explicit authorization + audit + rollback; Windows Firewall is
never silently altered; AI never executes shell/SQL mutations or modifies
firewall policy; cloud AI receives no raw telemetry without explicit consent.
Full requirements: `SECURITY_REQUIREMENTS.md`.

## Verification honesty

The development VM is Linux: the Windows Service, ETW, IP Helper, and WFP
cannot run or be verified there. Architecture claims about Windows behaviour
are design intent until verified via GitHub Actions `windows-latest` CI and a
real Windows 11 machine. Linux/WSL builds are not proof of Windows
correctness.
