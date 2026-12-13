# Release Readiness — Endpoint Intelligence

What must be true before any release/tag, and the current distance from it.
No release exists yet, and none is implied by this file.

## Current state (2026-12-13)

- **Not releasable.** Foundation documentation only: no code, no build, no
  CI, no installer, no version. Repository version is v0.0.0 in the
  open-source manager registry.

## Release gate (all required, per `QUALITY_GATES.md`)

1. Gates 1–7 pass on the release commit, including build + tests on
   GitHub Actions `windows-latest`.
2. Human verification on a real Windows 11 machine for the release scope:
   service install/start/stop/recovery under real ACLs, process and
   network collection against known activity, IPC authentication and
   reconnect, UI graph/connections/timeline on real data (Arabic RTL and
   English), recorded with date and result.
3. `EXECUTION_STATE.md`, `EXECUTION_LOG.md`, and `KNOWN_ISSUES.md` reflect
   reality; README status section claims only what is implemented and
   verified. Deferred workstreams (WFP control, AI, DuckDB/Parquet,
   file/registry collectors) are not claimed.
4. §6 Technical Requirements compliance verified for the release tree.
5. Security review against `SECURITY_REQUIREMENTS.md`: least-privilege
   service identity justified privilege by privilege, IPC scopes separated,
   audit complete, no silent firewall changes.
6. Data-integrity invariants tested: PID-reuse safety, attribution-quality
   propagation, event-loss accounting, schema migration from the previous
   version without silently discarding history.
7. Install/uninstall path documented and tested, including what happens to
   the local event database on uninstall. Code signing and auto-update are
   open decisions (`PROJECT_CHARTER.md`); if a release ships unsigned, that
   fact and the SmartScreen/Gatekeeper-equivalent workaround are documented
   in the release notes, never hidden.
8. Abdullah's explicit approval for the release/tag. Implementation
   go-ahead does not imply release approval.

## First release shape (planned, not promised)

The first releasable slice is the confirmed MVP: observation-only Windows
Service, process/network collectors, SQLite event store, named-pipe IPC,
Tauri UI with process graph, connections, and timeline. Control mode, AI,
and analytics ship only in later releases under their own gates.
