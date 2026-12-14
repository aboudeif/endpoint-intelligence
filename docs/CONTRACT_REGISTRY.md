# Contract Registry — Endpoint Intelligence

Contracts are defined before their consumers (see `DEPENDENCY_GRAPH.md`) and
versioned explicitly.

> **Current state (2026-12-14):** the IPC, event-envelope and config
> contracts below are implemented (`contracts/protobuf/`,
> `contracts/events/`, `contracts/json-schema/query-payloads.md`,
> `crates/ipc-server`, `crates/common`, `crates/configuration`); the
> "planned" wording in §§1–3 is the original direction record. The
> graph-first contract (§5) is implemented on
> `feature/graph-first-ux`.

## 1. IPC contract — planned (MVP)

- **Transport:** Windows Named Pipes, ACL-restricted to authorized local
  principals.
- **Encoding:** Protocol Buffers. Message definitions live in the
  `ipc-contract` module; generated code is a build artifact, never
  hand-edited.
- **Versioning:** the contract carries an explicit version, negotiated in a
  connect/handshake exchange. Incompatible changes bump the major contract
  version; a client and service with incompatible versions fail loudly with
  a clear error, never silently misinterpret messages.
- **Operations (MVP direction):** handshake/version negotiation, health,
  query (processes, connections, timeline ranges), subscribe (live event
  stream), unsubscribe/disconnect.
- **Authorization scopes:** read operations (query/subscribe/health) are a
  separate scope from privileged/control operations. MVP ships read scope
  only; control operations arrive with the deferred WFP workstream and their
  own scope.
- **Validation:** the service treats all IPC input as untrusted — message
  size limits, field validation, and rate limits come from centralized
  config, not literals scattered in handlers.
- **Errors:** structured error codes/messages in the contract; no raw
  internal errors or stack traces leaked to clients.

## 2. Event envelope contract — planned (MVP)

The versioned envelope every stored event carries (full field list in
`ARCHITECTURE_BASELINE.md`): event ID, schema version, event type,
occurrence/observation timestamps, source provider, host identity, entity
identity, process-instance identity (distinct from PID), correlation ID,
confidence/attribution quality, evidence reference, normalized payload.

- **Versioning:** `schema_version` versions the envelope + payload schema
  together. Payload schemas per `event_type` are registered here as they are
  defined; adding a type or a backward-compatible field is a minor change,
  changing meaning of an existing field is a major change requiring a new
  version and a migration story for stored events.
- **Timestamps:** UTC epoch-based storage; presentation converts to the
  user's zone in the UI. `occurred_at` and `observed_at` are never conflated.
- **Identity:** process-instance identity is assigned by entity resolution;
  collectors report PIDs and observations only.
- **Loss/health records** are events too, under the same envelope, so gaps
  are queryable alongside the data they affect.

## 3. Config contract — planned (MVP)

- One centralized configuration definition with documented defaults
  (`config` module). Environment-dependent values (paths, pipe name, limits,
  retention) come from config, never hardcoded at call sites.
- Config is validated at startup; invalid config fails loudly with an
  actionable error rather than falling back silently.
- The config format and file location are decided in implementation round 1
  and recorded here when chosen; until then, no format is promised.
- Secrets, if any ever exist (e.g. future cloud-AI credentials), never live
  in the general config file or in the repository.

## 4. Future contracts — planned [deferred]

| Contract | Direction | Status |
| --- | --- | --- |
| Detection rule format | Rules as data, inspectable, versioned | Planned [deferred] |
| Investigation export format | Evidence chain export with envelope fidelity | Planned [deferred] |
| AI tool interface | Read-only investigation tools; no shell/SQL mutation surface | Planned [deferred] |
| WFP control operations | Privileged IPC scope; authorization + audit + rollback payloads | Planned [deferred] |
| Parquet export schema | Derived from event envelope; versioned with it | Planned [deferred] |

## Change rules

- A contract change updates this registry in the same change.
- Breaking changes require a version bump and a recorded decision; consumers
  are never broken silently.
- Contract tests (see `TEST_STRATEGY.md`) pin compatibility for every
  supported version pair.

## 5. Graph contract — implemented (graph-first redesign)

- **Types:** `GraphEntity`, `GraphRelationship`, `GraphNeighborhood`,
  `GraphNeighborhoodRequest`, `GraphEntityKind`,
  `GraphRelationshipKind` in `crates/common/src/graph.rs`. Kinds are
  enums; no loose-record core contract. `attributes` is the only
  extensible part, with per-kind fields documented in
  `docs/GRAPH_ENTITY_VISUAL_MAPPING.md`.
- **Query:** `graph_neighborhood` over the existing IPC query channel.
  `QueryRequest` protobuf fields 8–12 (`center_entity_id`, `depth`,
  `relationship_kinds`, `entity_kinds`, `at_ms`) are additive;
  protocol version stays 2 and mixed-version handshake behavior is
  unchanged (a v1 client is still rejected explicitly; a v2 client
  that never sets the new fields is unaffected). `limit` reuses
  field 6 with graph semantics (default 100, hard cap 1000,
  depth default 1 / max 3 — named constants in `ei-common`).
- **Semantics:** device root + derived group entities
  (`is_group`/`member_count`), scoped child/network/files groups,
  PID-supported service hosting, file edges only with reliable
  attribution, correctly scoped resource nodes, historical `at_ms`
  via temporal validity, exact truncation counts. Wire shape and id
  conventions: `contracts/json-schema/query-payloads.md`
  (`graph_neighborhood`).
- **Compatibility:** additive only. Existing query kinds, collectors,
  event store, IPC security and chunked responses are preserved.
