# Implementation Backlog — Endpoint Intelligence

> **Governing document:** `SOURCE_OF_TRUTH.md` (pinned by Abdullah
> 2026-12-13). Workstream naming follows plan §20 (A–O): A Repository &
> Governance, B Domain Foundation, C Windows Service, D Telemetry,
> E Event Processing, F Process Intelligence, G Network Intelligence,
> H File & System Intelligence, I Historical Intelligence,
> J Graph Intelligence, K Analytics & Detection, L AI Integration,
> M Control & Policy, N Desktop Experience, O Release. The numbered
> sections below predate the pinned plan and map onto A–O approximately
> (1≈C, 2≈B/C, 3≈B, 4–5≈E, 6≈D/F/G, 7≈N, 8≈E/K, 9≈J, 10≈H,
> 11≈K, 12≈K, 13≈K, 14≈L, 15≈M, 16≈O, 17≈A); round 1 implemented all workstreams A–O in code (2026-12-13); remaining
> items are verification/fix work in `06-known-limitations.md`, and the
> pinned plan wins on any conflict.

Workstreams with dependency-aware tasks. **No time-based phases**: order is
determined by dependencies (`DEPENDENCY_GRAPH.md`), not calendar estimates.
The MVP slice (confirmed 2026-12-13) comes first; deferred items are marked
**[deferred]** explicitly. Nothing in this backlog is started yet.

Legend: **MVP** = in the first implementation slice. **[deferred]** = designed
for, not in the MVP.

## 1. Service runtime — MVP

- Rust Windows Service skeleton: install/uninstall, start/stop, recovery on
  failure, independent of UI lifecycle.
- Least-privilege service identity: determine experimentally on real Windows
  which privileges ETW/IP Helper collection actually requires; document each
  privilege's justification. No automatic LocalSystem.
- Centralized configuration loading (see `TECHNICAL_REQUIREMENTS.md`):
  defaults in one place, environment-dependent values never hardcoded.
- Structured logging + audit log (service lifecycle, IPC auth decisions,
  privileged operations).
- Health reporting: collector status, provider availability, loss counters.

Depends on: nothing (foundation). Blocks: collectors, IPC, storage wiring.

## 2. IPC (Named Pipes + Protocol Buffers) — MVP

- Protobuf contract v1: connect/handshake with version negotiation, query,
  subscribe (live event stream), health.
- Named Pipe server with restrictive ACL; client authentication and
  per-operation authorization (read scope separate from privileged scope).
- Input validation for all requests; size/rate limits from centralized config.
- Tauri Native Host IPC client; reconnect/backoff behaviour when the service
  restarts or the UI disconnects.

Depends on: service runtime, contract definitions. Blocks: desktop UI.

## 3. Storage (SQLite) — MVP

- Schema for events (versioned envelope), entities, process instances,
  connections, health/loss records, audit log.
- Versioned migrations; WAL mode; single-writer discipline owned by the
  service.
- Retention enforcement hooks (policy values from config; defaults pending
  decision — see `PROJECT_CHARTER.md` open questions).
- Backup/recovery behaviour: corrupt-DB detection and recovery path that
  never silently discards history.

Depends on: event model (architecture baseline). Blocks: ingestion, query API.

## 4. Ingestion & normalization — MVP

- Collector-facing ingestion interface: collectors submit observations;
  ingestion validates, normalizes into the event envelope, assigns IDs and
  timestamps (`occurred_at` vs `observed_at`).
- Backpressure and bounded queues with explicit loss accounting when bounds
  are exceeded — loss is recorded, never silent.
- Deduplication where providers overlap (e.g. ETW event + IP Helper poll).

Depends on: storage, event model. Blocks: collectors going live.

## 5. Entity resolution — MVP

- Process instance identity: assign and maintain instance identity distinct
  from PID; PID-reuse-safe mapping from observations to instances.
- Entity identities for connections/endpoints; host identity.
- Attribution quality assignment (exact / inferred / unknown) with reasons.

Depends on: ingestion. Blocks: correlation, graph, UI correctness.

## 6. Collectors — process & network — MVP

- Process collector: start/exit, parentage, image identity, resource usage
  (CPU/RAM/Disk) via ETW + Windows Native APIs.
- Network collector: endpoints/connections via IP Helper (state) + ETW
  (events), attributed to process instances.
- Collector health/loss reporting into ingestion (provider failures, ETW
  buffer loss, permission errors).
- Short-lived process/connection handling: record observation limits honestly
  where events can be missed.

Depends on: service runtime, ingestion, entity resolution.

## 7. Desktop UI — MVP

- Tauri 2 shell + React/TypeScript app; Arabic RTL + English, centralized
  i18n strings.
- Process graph screen per `docs/mockups/01-process-graph.png`: parent →
  child graph, per-process CPU/RAM/Disk sparklines, selected-process panels
  (connections / resources / protocols; files panel only when file
  collection exists — no fake panels).
- Connections view and activity timeline from real stored data, with
  data-loss/unknown intervals shown honestly.
- Connection state handling: service down, reconnecting, permission denied —
  explicit UI states, no silent empty screens.
- Tabs beyond MVP scope (الملفات Files, التحقيق Investigation, التحكم
  Control) are not shown until their workstreams land — no fake functionality.

Depends on: IPC contract, query/subscription API.

## 8. Correlation — partially MVP, grows later

- MVP: link connections to process instances; parent→child process edges;
  timeline grouping by correlation ID.
- [deferred] Cross-domain correlation (process ↔ file ↔ network ↔ DNS),
  session/boot correlation, investigation-grade evidence chains.

Depends on: entity resolution, collectors.

## 9. Graph — MVP (process graph), [deferred] activity graph

- MVP: process graph layout/rendering for the UI, live updates via IPC
  subscription.
- [deferred] Full activity graph across entity types.

Depends on: correlation, UI.

## 10. File / system intelligence — [deferred]

- File activity collector and view; registry collector; services inventory;
  ports/traffic screens. Each lands with its own collector, schema additions,
  and UI — never as placeholder screens.

Depends on: ingestion, entity resolution, storage schema versioning.

## 11. Analytics (DuckDB / Parquet) — [deferred]

- DuckDB analytical layer derived from SQLite; Parquet historical exports.
- No uncontrolled concurrent writes: derived layers are fed from the source
  of truth, never competing writers.

Depends on: storage stability, retention policy.

## 12. Detection — [deferred]

- Detection rules over normalized events; detections screen. No malware
  claims; rules and their evidence must be inspectable.

Depends on: correlation, analytics (optional), UI investigation surfaces.

## 13. Investigation — [deferred]

- Investigation workspace: saved queries, evidence chains, export.
- Simple/Technical/Forensics presentation modes mature here.

Depends on: correlation, storage query depth, UI.

## 14. AI orchestration — [deferred]

- Hybrid local/cloud AI assistant with **read-only** investigation tools.
- Hard rules: AI never executes shell commands or SQL mutations, never
  modifies firewall policy, and cloud AI receives no raw telemetry without
  explicit consent (see `SECURITY_REQUIREMENTS.md`).

Depends on: investigation, query API, consent UX, security review.

## 15. Network control (WFP) — [deferred]

- Optional Control mode: WFP-based policy with explicit per-action/policy
  authorization, audit logging, rollback and emergency recovery.
- Never silently alter Windows Firewall; interaction with existing firewall
  state must be explicit and reversible.

Depends on: security model enforcement, audit, UI control surfaces, real-
Windows verification capacity.

## 16. Packaging & updates — MVP-minimal, then [deferred] hardening

- MVP: reproducible build on `windows-latest` CI; documented manual install
  for verification on a real Windows machine.
- [deferred] Installer, code signing, auto-update channel, uninstall
  cleanliness guarantees.

Depends on: service runtime, UI.

## 17. Testing — MVP, continuous

- Test infrastructure per `TEST_STRATEGY.md` from the first code: unit,
  contract, collector, Windows-integration, e2e, performance, security,
  recovery, data-accuracy.
- CI on `windows-latest`; real-Windows verification checklist for behaviour
  CI cannot prove.

Depends on: everything (gates everything).

## Graph-First UX Redesign (2026-12-14, branch `feature/graph-first-ux`)

Supersedes the dashboard/ribbon visual contract (see
`UX_DESIGN_SPEC.md`); backend capabilities are preserved, table-first
paths are removed from the primary experience. Dependency order:

- [x] A — UX contract docs (design spec, navigation model, entity
  visual mapping; old mockups marked superseded).
- [x] B — Typed graph contracts (`GraphEntity`/`GraphRelationship`/
  `GraphNeighborhood` in `ei-common`, query-payload contract,
  contract registry §5).
- [x] C — `graph_neighborhood` backend (device root, groups, scoped
  child/network/files groups, PID-supported services, honest file
  attribution, scoped resources, `at_ms`, bounded limit/truncation,
  additive protobuf fields; protocol v2 chunking preserved).
- [x] D — Navigation state machine (stack, Back exact-restore,
  breadcrumb, camera/filter/cursor preservation, search navigation).
- [x] E — Generic graph canvas (centered focus, typed nodes/edges,
  group expansion, bounded stable layout).
- [x] F — Process graph (device root, process node, parent/children,
  PID-safe identity, resources).
- [x] G — Network graph (connection groups, endpoints, DNS when
  available, flow/packet exploration when enabled).
- [x] H — File & service graph (real entities, unknown-attribution
  handling).
- [x] I — Timeline integration (compact time rail, Subscribe,
  playback, historical restoration, event-to-node linking).
- [x] J — AI contextual actions (graph-aware context, evidence-backed
  prompts, consent enforcement).
- [x] K — Legacy UI cleanup (tables/panels/ribbon out of the primary
  experience, translations, docs).
- [x] L — Verification (unit/component/integration, 2,500-process
  stress, §16 acceptance, Windows CI, real-Windows checks).
