# Graph Entity & Relationship Visual Mapping

Node/edge mapping for every graph entity kind, the attributes the
backend supplies for each (see `contracts/json-schema/query-payloads.md`
for the wire contract), and how relationships are rendered. The UI
must not invent relationships or values the backend cannot establish.

## 1. Entity kinds and node contents

Kinds are the typed `GraphEntityKind` set. "Backend today" states
what graph construction actually emits; kinds without a collector are
contract-ready but produce honest unavailable states, not fake nodes.

| Kind | Node shows | Key attributes | Backend today |
| --- | --- | --- | --- |
| `host` (Device root) | Device/host name, process & connection counts | `host_id`, `hostname`, `process_count`, `running_process_count`, `connection_count`, `service_count` | Yes — root entity `host:<host_id>` |
| `group` | Group label + member count (e.g. "Child Processes — 4 processes"); availability when relevant | `group_kind`, `member_kind`, `member_count`, `scope_entity_id`, plus per-group extras below | Yes — derived UI grouping, `is_group: true` |
| `process_instance` | App icon, executable name, PID, running status, CPU %, memory, disk R/W, network ↑/↓ | `pid`, `status`, `cpu_percent`, `memory_bytes`, `disk_read_bps`, `disk_write_bps`, `net_rx_bps`, `net_tx_bps`, `thread_count`, `started_at`, `exited_at`, `path` | Yes. Identity is the instance id, never PID alone |
| `connection` | Protocol (TCP/UDP), local & remote endpoint + ports, state, bytes sent/received, first/last seen, attribution confidence | `protocol`, `local_addr/port`, `remote_addr/port`, `state`, `bytes_sent/received`, `first_seen`, `last_seen`, `attribution`, `pid` | Yes |
| `network_endpoint` | Domain or IP, address, port, protocol(s), DNS observation when available, related flows | `address`, `port`, `protocols`, `connection_count`, `hostname` (null until DNS data exists — never invented from an IP) | Yes (hostname null today) |
| `file` | File name, short path, size, last operation, timestamp, associated process only when attribution is supported | `path`, `action`, `size_bytes`, `first/last_observed_at_ms`, `activity_count`, `associated_process_instance_id`, `attribution` | Yes, from file-activity events; watcher attribution is unknown |
| `service` / `driver` | Service name, status, PID when available, start type, associated process if known | `name`, `display_name`, `state`, `start_type`, `pid`, `binary_path`, `dependencies`, `process_instance_id`, `process_attribution` | Yes (Windows SCM; unavailable state elsewhere) |
| `resource` | Current values + small trend; scope always labeled process-level vs host aggregate | `scope` (`process` / `host_aggregate_of_observed_processes`), `scope_entity_id`, CPU/memory/disk/network values, `observed_at_ms` | Yes. Host values are the aggregate of observed processes, never presented as a measured system total |
| `thread`, `module`, `handle`, `memory_region` | Identity + owning process when collected | — | Not emitted: no collector supplies real identities yet (`thread_count` is a process attribute). No placeholder nodes |
| `executable`, `registry_key`, `device`, `network_interface`, `socket`, `network_flow`, `dns_observation`, `packet_observation`, `event` | Per-kind identity + observed facts when collected | — | Contract kinds; emitted only when real data exists. Flows/packets are grouped (`Network Flows (12)`, `Packets Captured (742)`), never hundreds of thousands of nodes; packet capture stays opt-in per collection profile |

### Group kinds (`attributes.group_kind`)

| Group | Id shape | Members | Extra attributes |
| --- | --- | --- | --- |
| Processes | `group:processes` | All known process instances | `running_count`, `exited_count` |
| Child Processes | `group:child_processes:<process-id>` | Direct children | — |
| Network (device) | `group:network` | All connections | `unattributed_count` |
| Network (process) | `group:network:<process-id>` | That process's connections | `protocols` |
| Files (device) | `group:files` | All observed files | `unattributed_count`, `status_detail` |
| Files (process) | `group:files:<process-id>` | Reliably attributed files only | — |
| Services | `group:services` | Services + drivers | `availability` (`available`/`unavailable`), `status_detail` |

Scoped groups exist only when they have members. Device groups always
exist so the root shape is stable; an unavailable collector says so in
`availability`/`status_detail` instead of implying "none exist".

## 2. Relationships and edge rendering

Every edge has direction, a human-readable label, its type, and
attribution quality when relevant. Meaning is never carried by color
alone: line style, direction, labels, and a compact optional legend
distinguish kinds. Inferred relationships are visually distinct from
directly observed ones (e.g. dashed + attribution badge).

| Kind | Meaning / label | Attribution |
| --- | --- | --- |
| `PARENT_OF` | Parent process → child ("Started by" from the child's view) | Observed |
| `CREATED_BY`, `CHILD_OF`, `RUNS_AS` | Creation / inverse parent / identity | As recorded |
| `CONNECTS_TO` | Process → connection → remote endpoint | Exact when the source attributes the connection; inferred (`pid_time_overlap`) for single PID+time matches; absent when ambiguous/unattributed |
| `READS_FILE` / `WRITES_FILE` | Process → file | Only with reliable attribution. Mutation actions map to `WRITES_FILE`; reads are never claimed by the file watcher. Non-mutation sightings use `CORRELATED_WITH` |
| `MODIFIES_REGISTRY` | Process → registry key | Only with reliable attribution |
| `LOADS_MODULE`, `OWNS_HANDLE`, `BINDS_SOCKET`, `LISTENS_ON`, `SENDS_TO`, `RECEIVES_FROM` | Module/handle/socket/flow relations | Only when collected |
| `USES_SERVICE` | Process uses a service | As recorded |
| `HOSTS_SERVICE` | Process instance hosts a service/driver | Inferred (`pid_match`) only when exactly one alive instance carries the service PID; ambiguous PID reuse produces no edge |
| `DEPENDS_ON` | Service → service dependency | Observed (SCM) |
| `CONSUMES_RESOURCE` | Entity → its scoped resource node | Process: observed. Host aggregate: correlation, labeled by `scope` |
| `OBSERVED_IN`, `CORRELATED_WITH` | Observation / derived association | Labeled derived |
| `CONTAINS` | Device/group/process → group/member | Derived UI grouping (`attribution_method: derived_grouping`); never rendered as an observed OS relationship |

The user must be able to answer from the graph: Who started this
process? What did it start? What did it connect to? What did it read
or write? Which resources did it consume?

## 3. Grouping rule in neighborhoods

Expanding a process represents child processes, connections, and
attributed files by their scoped group nodes instead of listing every
member; the parent process, hosted services, and the resource node
are direct neighbors. Expanding a group lists its members plus its
scope context. A member does not bounce back to a containing group.
Explicitly filtering by a member entity kind (or by relationship
kinds excluding `CONTAINS`) reaches members directly. See
`GRAPH_NAVIGATION_MODEL.md` §4.

## 4. Status, attribution, confidence

- `status`: lifecycle/state string (`running`, `exited`, connection
  state, service state) or null when unknown.
- `attribution`: `exact` / `inferred` / `unknown` or null. Unknown
  attribution stays explicitly unknown in the UI.
- `confidence`: 0.0–1.0 or null; inferred edges carry < 1.0 and
  their `attribution_method` (`observed`, `pid_time_overlap`,
  `pid_match`, `snapshot`, `correlation`, `derived_grouping`,
  `unknown`).

## 5. Historical rendering

With `at_ms`, entities/relationships are reconstructed from temporal
validity (`valid_from`/`valid_to`, process lifetimes, connection
windows). Current-snapshot data (service inventory, resource values)
is not presented at past instants. Group `member_count`s are
recomputed for the instant.
