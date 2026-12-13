# Module Registry — Endpoint Intelligence

Planned modules of the modular monolith. **Status of every module:
planned / not started** — no code exists yet (Phase 0, foundation docs only).
Update this registry in the same change that creates or reshapes a module;
a module not listed here does not exist by design.

Ownership: single-maintainer project at foundation stage; "owner" records the
responsible workstream (see `IMPLEMENTATION_BACKLOG.md`), to be refined as
contributors join.

| Module | Workstream | Responsibility | Key interfaces | Status |
| --- | --- | --- | --- | --- |
| `service-runtime` | Service runtime | Windows Service lifecycle (install/start/stop/recovery), least-privilege identity, config loading, logging/audit, health | Hosts all service-side modules; exposes health | Planned |
| `config` | Service runtime | Centralized configuration + defaults; no hardcoded environment-dependent values elsewhere | Typed config consumed by all modules | Planned |
| `event-model` | Ingestion | Versioned event envelope types, normalized payload schemas, attribution-quality types | Envelope types shared by collectors/ingestion/storage/IPC | Planned |
| `ingestion` | Ingestion & normalization | Validate + normalize collector observations into envelopes; IDs, timestamps, dedup, backpressure, loss accounting | `submit(observation)` in; normalized events out | Planned |
| `entity-resolution` | Entity resolution | Process-instance identity (≠ PID), entity identities, host identity, attribution quality | Resolve observation → entity/instance IDs | Planned |
| `collector-process` | Collectors | Process lifecycle, parentage, image identity, CPU/RAM/Disk usage via ETW + Native APIs | Emits observations to ingestion; health reports | Planned |
| `collector-network` | Collectors | Endpoints/connections via IP Helper + ETW, process attribution | Emits observations to ingestion; health reports | Planned |
| `collector-file` | File/system intelligence | File activity collection | Emits observations to ingestion | Planned [deferred] |
| `collector-registry` | File/system intelligence | Registry activity collection | Emits observations to ingestion | Planned [deferred] |
| `collector-system` | File/system intelligence | Services inventory, system state | Emits observations to ingestion | Planned [deferred] |
| `storage-sqlite` | Storage | SQLite source of truth: schema, migrations, single-writer discipline, retention, recovery | Internal repository interface; ingestion writes, query reads | Planned |
| `analytics-duckdb` | Analytics | Derived analytical queries over exported/attached data | Read-only over derived data | Planned [deferred] |
| `export-parquet` | Analytics | Historical Parquet exports from SQLite | Export jobs; no write-back | Planned [deferred] |
| `correlation` | Correlation | Link events/entities: parent→child, connection↔process, cross-domain chains | Consumes normalized events; emits links/correlation IDs | Planned (core MVP) |
| `graph` | Graph | Graph model for process graph (MVP) and activity graph (later) | Query interface over correlation output | Planned (process graph MVP) |
| `detection` | Detection | Inspectable detection rules over normalized events | Rule definitions as data; findings as events | Planned [deferred] |
| `investigation` | Investigation | Saved queries, evidence chains, export | Read-only query/tool interface | Planned [deferred] |
| `ai-orchestration` | AI orchestration | Local/cloud AI assistant over read-only investigation tools; consent enforcement | Read-only tools only; no shell/SQL mutation, no firewall access | Planned [deferred] |
| `network-control-wfp` | Network control | Optional WFP policy control with authorization, audit, rollback | Privileged operations behind authorization scope | Planned [deferred] |
| `ipc-contract` | IPC | Protocol Buffers definitions, versioning, generated code | Contract consumed by service + Native Host | Planned |
| `ipc-server` | IPC | Named Pipe server: ACL, authentication, authorization, validation, query/subscribe | Protobuf messages over Named Pipes | Planned |
| `native-host` | IPC / UI | Tauri-side Rust bridge: IPC client, reconnect logic; no privileged APIs | Tauri commands/events ↔ IPC contract | Planned |
| `ui` | Desktop UI | React/TypeScript frontend: process graph, connections, timeline; Arabic RTL + English | Consumes Native Host interface only | Planned |
| `packaging` | Packaging & updates | Build/install artifacts; later installer, signing, updates | CI-produced artifacts | Planned (minimal MVP) |

## Boundary rules

- Collectors depend only on `event-model` + `ingestion` interface; never on
  storage directly.
- `entity-resolution` and `correlation` consume normalized events; they never
  call collectors.
- Only `ingestion` writes through `storage-sqlite`; `ui` never opens the
  database — all reads go through `ipc-server`.
- `ui` depends only on `native-host` / `ipc-contract`, never on service
  internals. The frontend calls no privileged Windows APIs.
- `ai-orchestration` and `network-control-wfp` sit behind the same
  authorization + audit boundary as any privileged operation; AI tooling is
  read-only by construction (see `SECURITY_REQUIREMENTS.md`).
- Cross-module data (rule definitions, defaults, strings) lives in data/config
  modules, not embedded in logic (see `TECHNICAL_REQUIREMENTS.md`).
