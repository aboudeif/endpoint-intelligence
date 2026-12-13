# Test Strategy — Endpoint Intelligence

No code and no tests exist yet. This strategy binds implementation from the
first commit: a feature is not "done" until its tests exist and have actually
run in an environment capable of proving the claim.

## Honesty rules

- **Never mark an unexecuted test as passing.** Reports distinguish: passed,
  failed, not run, and cannot-run-here (with reason).
- **Real Windows is required** to prove Windows Service, ETW, IP Helper, and
  WFP behaviour. The Linux development VM cannot run any of these;
  Linux/WSL builds are not proof of Windows correctness.
- Verification path: GitHub Actions **`windows-latest`** CI for automated
  build/tests, plus a **real Windows 11 machine** for behavioural checks CI
  cannot cover (service install under real ACLs, ETW provider behaviour,
  UI interaction). Human-check items are listed explicitly, never implied
  done.

## Test levels

| Level | What it proves | Where it runs |
| --- | --- | --- |
| Unit | Pure logic: normalization, entity resolution rules, config validation, formatting | Anywhere (incl. Linux for platform-independent code) |
| Contract | IPC protobuf compatibility across supported versions; event-envelope schema conformance; config contract | CI (windows-latest); contract fixtures versioned |
| Collector | Each collector against recorded/synthetic provider data; health/loss reporting paths | Windows for real providers; fixtures elsewhere |
| Windows integration | Service install/start/stop/restart, Named Pipe ACL + auth, ETW session lifecycle, IP Helper reads, SQLite persistence across restarts | `windows-latest` CI + real Windows machine |
| End-to-end | UI ↔ Native Host ↔ IPC ↔ service ↔ storage: graph/connections/timeline from real collected data | Real Windows (CI where feasible) |
| Performance | Collection overhead, ingestion throughput, query latency on realistic event volumes; resource use of the service itself | Windows; budgets defined from measurements, not invented |
| Security | Unauthorized IPC clients rejected; privilege boundaries; input validation/fuzzing of IPC surface; audit completeness | Windows + unit/fuzz anywhere |
| Recovery | Service crash/restart, DB corruption, UI disconnect/reconnect, (later) policy rollback | Windows |
| Data accuracy | Attribution correctness, PID-reuse handling, timestamp integrity, loss accounting vs. ground truth scenarios | Windows with scripted ground-truth workloads |

## Required cases (MVP)

Each must exist as an automated test where automatable, or an explicit
real-Windows checklist item where not:

1. **PID reuse:** a process exits and its PID is reused; the two instances
   have distinct process-instance identities and separate histories — no
   merged graph node, no inherited connections.
2. **Short-lived connections/processes:** entities that live briefly are
   either captured or their possible absence is honestly bounded (observation
   method + loss/gap records); the UI never claims completeness it cannot
   prove.
3. **Event loss:** simulated ETW buffer overflow / provider failure produces
   counted data-loss records with time ranges, surfaced in health and
   timeline — never silent gaps.
4. **Service restart:** collection resumes after restart; stored history is
   intact; the downtime interval is recorded as a gap; UI reconnects without
   manual intervention.
5. **DB recovery:** corrupted/locked SQLite database is detected; recovery
   path preserves history where possible and reports exactly what was lost
   where not. No silent truncation.
6. **UI disconnect:** closing/killing the UI does not affect collection;
   reopening shows continuous history including the disconnected interval.
7. **IPC authorization:** an unauthorized local client cannot connect, query,
   or subscribe; an authorized read client cannot invoke privileged
   operations.
8. **Attribution uncertainty:** where connection→process attribution is
   inferred rather than exact, quality markers say so end-to-end (storage →
   IPC → UI).
9. **Clock/timestamp integrity:** `occurred_at` vs `observed_at` remain
   distinct and ordered sensibly under buffering delay.
10. **Config validation:** invalid config fails loudly at startup; defaults
    come from the centralized config definition only.

## Required cases (deferred workstreams, when they land)

- **Policy rollback / emergency recovery** (WFP control): an applied policy
  can be rolled back completely; emergency recovery restores prior network
  state even after service failure mid-apply.
- **AI tool boundary:** AI tools cannot execute shell commands, SQL
  mutations, or firewall changes — tested as negative cases, not just by
  design review; cloud path sends no raw telemetry without consent.
- **Analytics derivation:** DuckDB/Parquet outputs reconcile with the SQLite
  source of truth; no concurrent-writer corruption.
- **File/registry collectors:** same loss/attribution honesty cases as
  process/network collectors.

## CI

- `windows-latest` is the gating CI environment for build + automated tests.
- Linux jobs, if any, cover only platform-independent logic and are labelled
  as such; a green Linux job never substitutes for Windows verification.
- Test counts and results are reported from actual runs. Flaky tests are
  fixed or quarantined with a recorded issue — never silently retried into
  green.
