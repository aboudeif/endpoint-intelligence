# Execution State — Endpoint Intelligence

Last updated: 2026-12-14 (alpha.3 broken-pipe fix published).

## Current state

- **Implementation round 1 complete in code** — one checklist, all
  workstreams A–O, no deferred tracks (Abdullah 2026-12-13). Rust service
  + collectors + SQLite/DuckDB/Parquet + detection/investigation + AI
  orchestrator + control engine + Tauri ribbon workspace (ar/en).
  See `04-implementation-architecture.md` and `07-execution-report.md`.
- Verification: unit/contract tests, Windows-target compile checks,
  windows-latest CI. Real Windows runtime behaviour NOT yet verified —
  checklist in `05-testing-verification.md`. Limits in
  `06-known-limitations.md`. Artifacts unsigned; version 0.1.0.
- Governing plan: `SOURCE_OF_TRUTH.md`. Visual contract: mockups 02
  (ribbon workspace) + 01 (Arabic RTL).
- **Windows alpha download ready:** prerelease **v0.1.0-alpha.3**
  (service + desktop zip, unsigned, README-RUN ar/en). Alpha desktop
  loaded Vite devUrl (localhost); alpha.1 dropped every pipe client
  (impersonation before read, 0x80070558 → client os error 233);
  alpha.2 authenticated but fresh one-query connections plus
  overlapping refreshes produced an ERROR_BROKEN_PIPE log burst. All
  superseded. Alpha.3 uses one persistent desktop PipeClient with
  reconnect backoff, single-flight UI refresh, clean server disconnect
  handling, and cached image identity; windows-CI smoke drives two
  full UI refresh cycles through the shipped client. Awaiting
  Abdullah's real-Windows verification (console mode first; install
  only with explicit approval).
- Next: Abdullah real-Windows verification + fix round; ETW TDH payload
  decoding; subscribe streaming; approval-token issuance; installer.

## Environment constraint

Development VM is Linux: Windows Service, ETW, IP Helper, and WFP cannot run
or be verified there. Verification path is GitHub Actions `windows-latest`
CI + a real Windows 11 machine. See `KNOWN_ISSUES.md`.

