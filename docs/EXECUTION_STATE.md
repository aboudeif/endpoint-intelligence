# Execution State — Endpoint Intelligence

Last updated: 2026-12-14 (alpha.6 white-screen + numeric-timestamp fix published).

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
- **Windows alpha download ready:** prerelease **v0.1.0-alpha.6**
  (service + desktop zip, unsigned, README-RUN ar/en). Alpha desktop
  loaded Vite devUrl (localhost); alpha.1 dropped every pipe client
  (impersonation before read, 0x80070558 → client os error 233);
  alpha.2 authenticated but fresh one-query connections plus
  overlapping refreshes produced an ERROR_BROKEN_PIPE log burst;
  alpha.3 authenticated on a real machine but its ~5.8 MiB topology
  response exceeded the 4 MiB single-frame IPC cap on every refresh;
  alpha.4 IPC was clean but the desktop white-screened on first refresh
  (frontend/service contract mismatch + unbounded topology render, no
  error boundary). All superseded. Alpha.6 keeps IPC protocol v2
  chunked responses and adds contract adapters, payload sanitization,
  bounded topology rendering with hidden counts, and a localized error
  boundary. Use alpha.6 service + desktop together (alpha.5 superseded: timeline adapter dropped numeric epoch-ms events). Awaiting Abdullah's real-Windows verification (console mode
  first; install only with explicit approval).
- Next: Abdullah real-Windows verification + fix round; ETW TDH payload
  decoding; subscribe streaming; approval-token issuance; installer.

## Environment constraint

Development VM is Linux: Windows Service, ETW, IP Helper, and WFP cannot run
or be verified there. Verification path is GitHub Actions `windows-latest`
CI + a real Windows 11 machine. See `KNOWN_ISSUES.md`.


## Graph-first redesign (2026-12-14, branch `feature/graph-first-ux`)

- Abdullah approved the graph-first UX redesign and continuing work
  on this repo (2026-12-14 11:07 EET, despite the execution-risk
  notice on the fresh clone — noted, continuing per approval).
  No merge to `main` without his visual approval; alpha.7 prerelease
  is cut from the branch when verification passes.
- Visual contract: `UX_DESIGN_SPEC.md` + `GRAPH_NAVIGATION_MODEL.md`
  + `GRAPH_ENTITY_VISUAL_MAPPING.md`; dashboard mockups superseded.
- Tasks A–C (UX docs, typed graph contracts, `graph_neighborhood`
  backend with device/groups/scoped groups, `at_ms`, bounded
  limit/truncation, additive protobuf fields, protocol v2 preserved)
  implemented with Rust tests incl. 2,500-process bounded/chunked
  neighborhood. Tasks D–L (frontend navigation/canvas/graphs,
  timeline, AI, cleanup, verification) follow in dependency order —
  see `IMPLEMENTATION_BACKLOG.md`.
