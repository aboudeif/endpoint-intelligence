# IPC Query Payload Contract

The desktop app talks to the Windows Service over named pipes using the
protobuf messages in `contracts/protobuf/endpoint_intelligence.proto`
(implemented in `crates/ipc-server`). This document is the contract for the
JSON inside `QueryResponse.payload_json`, `HealthResponse.collectors_json`,
`EventNotification.event_json` and `ControlRequest.params_json` /
`ControlResponse.result_json`.

Conventions for every payload:

- Field names are `snake_case`, exactly as the Rust structs in `ei-common`
  serialize. The frontend must not rename them.
- All timestamps are epoch milliseconds (UTC), suffixed `_at` or `_ms`.
- Unknown/unavailable values are `null` (or `"unknown"` for status strings),
  never invented numbers. Estimated values carry `is_estimated: true` or an
  `attribution` of `"inferred"`/`"unknown"` and must be labelled in the UI.
- `QueryRequest.process_instance_id` empty string = not process-scoped.
  `since_ms`/`until_ms` of `0` = unbounded. `limit` of `0` = server default.
- On error, `QueryResponse.ok` is `false`, `error` is a human-readable
  message and `payload_json` is `"{}"`. Errors are never disguised as
  empty-but-successful results.
- List responses that apply `limit` carry page metadata (`page`, or a
  list-specific `*_page`): `{ "total": N, "returned": M, "limit": L,
  "truncated": bool }`. Truncation is never silent. Timeline page metadata
  uses `limit_reached` because its store query is limit-bounded.
- Transport chunking is separate from semantic pagination: a complete
  logical response larger than one IPC frame is split into bounded chunk
  frames and assembled by the client (protocol v2).

## Shared object shapes (ei-common)

### ProcessInstance
```json
{
  "instance_id": "proc-4212-1735689600000", "pid": 4212,
  "parent_instance_id": "proc-1000-1735689000000", "parent_pid": 1000,
  "name": "chrome.exe", "path": "C:\\...\\chrome.exe",
  "command_line": "...", "user": "DESKTOP\\abdullah", "session_id": 1,
  "integrity": "medium", "architecture": "x64",
  "image_hash": "sha256:...", "signer": "Google LLC",
  "started_at": 1735689600000, "exited_at": null, "exit_status": null,
  "cpu_percent": 3.2, "memory_bytes": 268435456,
  "disk_read_bps": 0, "disk_write_bps": 1024,
  "net_rx_bps": 4096, "net_tx_bps": 512,
  "thread_count": 42, "status": "running"
}
```
`status` is `"running"`, `"exited"` or `"unknown"`. `instance_id` is the
identity; `pid` alone is never an identity (PID reuse).

### ConnectionRecord
```json
{
  "id": "conn-...", "process_instance_id": "proc-4212-...", "pid": 4212,
  "protocol": "tcp", "local_addr": "192.168.1.20", "local_port": 51000,
  "remote_addr": "93.184.216.34", "remote_port": 443, "state": "established",
  "bytes_sent": 12345, "bytes_received": 67890,
  "first_seen": 1735689600000, "last_seen": 1735689660000,
  "attribution": "exact"
}
```
`attribution` is `"exact"`, `"inferred"` or `"unknown"`. UDP records use
`state: "unknown"` (UDP has no connection state).

### EventEnvelope
See `contracts/events/event-envelope.schema.json`.

### Entity / Relationship (graph)
```json
{ "id": "proc-4212-...", "kind": "process_instance", "label": "chrome.exe",
  "attributes": { "...": "summary fields; full records are in topology processes/connections" } }
{ "id": "rel:parent_of:a->b", "from": "a", "to": "b", "kind": "PARENT_OF",
  "valid_from": 1735689600000, "valid_to": null,
  "observed_at": 1735689600000, "source_event_id": null,
  "confidence": 1.0, "attribution_method": "observed" }
```
Relationship kinds are the §8.2 constants (`PARENT_OF`, `CONNECTS_TO`,
`READS_FILE`, `WRITES_FILE`, `MODIFIES_REGISTRY`, `USES_SERVICE`,
`DEPENDS_ON`, `CORRELATED_WITH`, ...). Entity kinds are the §8.1 constants
(`host`, `process_instance`, `connection`, `network_endpoint`, `file`,
`registry_key`, `service`, `detection`, ...).

### CollectorHealth
```json
{ "collector_id": "etw", "status": "healthy", "last_event_at": 1735689660000,
  "events_total": 123456, "events_lost": 0, "message": null }
```
`status`: `healthy` | `degraded` | `stopped` | `error` | `disabled` |
`unknown`. `events_lost > 0` must be surfaced to the user.

## Query kinds

### `status`
Service/host overview for the workspace header and status bar.
```json
{
  "host": { "host_id": "...", "hostname": "DESKTOP-...", "os_version": "Windows 11 ..." },
  "service": { "status": "ok", "protocol_version": 1, "profile": "standard",
               "control_enabled": false, "started_at": 1735689000000 },
  "collectors": [ "CollectorHealth..." ],
  "counts": { "processes": 128, "connections": 64, "events": 123456,
              "detections": 2, "events_lost": 0 },
  "generated_at": 1735689660000
}
```

### `topology`
Graph for the topology canvas. With `until_ms` set, the topology is
reconstructed as of that timestamp; otherwise it is the live topology.
```json
{ "entities": [ "Entity (summary attributes)..." ],
  "relationships": [ "Relationship..." ],
  "processes": [ "ProcessInstance..." ],
  "connections": [ "ConnectionRecord..." ],
  "counts": { "processes": 128, "connections": 64,
              "entities": 220, "relationships": 260 },
  "truncated": false, "generated_at": 1735689660000 }
```
Topology is not semantically truncated; chunked transport carries the
complete graph and `counts` reports complete totals.

### `process_details`
Requires `process_instance_id`. `process` is `null` when unknown.
```json
{ "process": "ProcessInstance | null",
  "parent": "ProcessInstance | null",
  "children": [ "ProcessInstance..." ],
  "connections": [ "ConnectionRecord..." ],
  "events": [ "EventEnvelope (most recent first, limit applies)..." ] }
```

### `timeline`
Events in `[since_ms, until_ms]`, optionally process-scoped, oldest first.
Telemetry gaps are included as `telemetry.gap` events and also listed
separately so the UI can warn that the timeline is incomplete.
```json
{ "events": [ "EventEnvelope..." ],
  "gaps": [ { "source_id": "etw", "gap_start_ms": 0, "gap_end_ms": 0 } ],
  "complete": true }
```
`complete` is `false` whenever `gaps` is non-empty.

### `connections`
```json
{ "connections": [ "ConnectionRecord (most recently seen first)..." ] }
```
Process-scoped when `process_instance_id` is set.

### `files`
File activities (records kind `file_activities`), newest first:
```json
{ "file_activities": [
  { "id": "...", "process_instance_id": "proc-...", "pid": 4212,
    "path": "C:\\Users\\...\\file.txt",
    "operation": "created|modified|deleted|renamed|read|written",
    "occurred_at": 1735689660000, "attribution": "inferred",
    "size_bytes": 1234, "detail": "..." } ] }
```

### `registry`
Registry activities (records kind `registry`), newest first:
```json
{ "registry_activities": [
  { "id": "...", "process_instance_id": "proc-...", "pid": 4212,
    "key_path": "HKCU\\Software\\...", "value_name": "Run",
    "operation": "set|delete|create_key|delete_key",
    "occurred_at": 1735689660000, "attribution": "exact" } ] }
```

### `services`
```json
{ "services": [
  { "id": "...", "name": "Spooler", "display_name": "Print Spooler",
    "status": "running|stopped|paused|unknown",
    "start_type": "automatic|manual|disabled|unknown",
    "process_instance_id": "proc-... | null", "pid": 1234,
    "binary_path": "C:\\Windows\\System32\\spoolsv.exe" } ] }
```

### `resources`
Per-process resource snapshot plus host totals.
```json
{ "processes": [ "ProcessInstance..." ],
  "totals": { "cpu_percent": 23.5, "memory_bytes": 8589934592,
              "disk_read_bps": 0, "disk_write_bps": 0,
              "net_rx_bps": 0, "net_tx_bps": 0 },
  "sampled_at": 1735689660000 }
```

### `detections`
```json
{ "detections": [
  { "id": "...", "rule_id": "...", "title": "...",
    "severity": "info|low|medium|high|critical",
    "process_instance_id": "proc-... | null",
    "event_ids": ["..."], "explanation": "...",
    "confidence": 0.8, "detected_at": 1735689660000,
    "status": "open|acknowledged|dismissed" } ] }
```

### `investigations`
```json
{ "investigations": [
  { "id": "...", "title": "...", "status": "open|closed",
    "created_at": 1735689660000, "updated_at": 1735689660000,
    "event_ids": ["..."], "detection_ids": ["..."],
    "evidence_ids": ["..."], "summary": "..." } ] }
```

### `ai_status`
```json
{ "local": { "endpoint": "http://127.0.0.1:11434", "available": true,
             "model": "llama3.1 | null" },
  "cloud": { "enabled": false, "endpoint": "", "available": false,
             "model": null },
  "raw_telemetry_sharing": false }
```
`raw_telemetry_sharing` is only ever `true` with explicit user consent.

### `policies`
```json
{ "policies": [
  { "id": "...", "name": "...", "kind": "firewall|process|collection",
    "enabled": true, "created_at": 1735689660000, "updated_at": 1735689660000,
    "definition": { "...": "policy-kind-specific" } } ],
  "control_enabled": false }
```

### `search`
Uses `QueryRequest.search` (case-insensitive substring over process
names/paths, entity labels and event types/payload text).
```json
{ "query": "chrome",
  "processes": [ "ProcessInstance..." ],
  "entities": [ "Entity..." ],
  "events": [ "EventEnvelope..." ] }
```

## Health
`HealthResponse.status` is `"ok"`, `"degraded"` (some collector degraded or
events lost) or `"error"`. `collectors_json` is a JSON array of
CollectorHealth.

## Subscriptions
`SubscribeRequest.cursor_event_id` is the last event id the client saw
(empty = live only). The server replays stored events after the cursor,
then streams `EventNotification`s whose `event_json` is one EventEnvelope.
A `telemetry.gap` notification means the stream has a known hole; the UI
must warn instead of presenting a complete timeline.

## Control actions
`ControlRequest.action` values (Admin role + `control_enabled` required;
destructive actions also require a single-use `approval_token` and are
audit-logged):

| action | params_json | destructive |
| --- | --- | --- |
| `kill_process` | `{"process_instance_id": "...", "pid": 4212}` | yes |
| `suspend_process` | `{"process_instance_id": "...", "pid": 4212}` | yes |
| `resume_process` | `{"process_instance_id": "...", "pid": 4212}` | no |
| `set_profile` | `{"profile": "standard|deep|forensic"}` | no |
| `set_retention` | `{"retention_days": 30}` | shortening: yes |
| `policy_create` / `policy_update` | `{"policy": { ... }}` | no (Operator+) |
| `policy_delete` | `{"policy_id": "..."}` | yes |
| `firewall_rule_add` / `firewall_rule_remove` | `{"rule": { ... }}` | yes |

`ControlResponse.result_json` is `{"applied": true, "detail": "..."}` on
success; on failure `ok` is `false` and `error` explains why (including
"approval required" and "control is disabled").
