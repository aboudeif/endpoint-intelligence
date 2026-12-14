# Execution State — Endpoint Intelligence

Last updated: 2026-12-14 (graph-first UX alpha.7 verified by Abdullah on real Windows 11 and merged to `main`, merge `9832636e`).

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


## Graph-first redesign (2026-12-14, merged to `main`)

- Abdullah approved the graph-first UX redesign and continuing work
  on this repo (2026-12-14 11:07 EET, despite the execution-risk
  notice on the fresh clone — noted, continuing per approval).
  Abdullah verified alpha.7 on his real Windows 11 machine (Services
  graph + contextual AI Help screenshot, anonymized, now in README)
  and approved merging on 2026-12-14 23:11 EET; merge commit
  `9832636e`, feature branch kept, further edits/fixes to follow.
- Visual contract: `UX_DESIGN_SPEC.md` + `GRAPH_NAVIGATION_MODEL.md`
  + `GRAPH_ENTITY_VISUAL_MAPPING.md`; dashboard mockups superseded.
- Tasks A–L complete on the branch: UX docs, typed graph contracts,
  `graph_neighborhood` backend (device/groups/scoped groups, `at_ms`,
  bounded limit/truncation, additive protobuf fields, protocol v2
  preserved), navigation state machine (Back exact-restore, breadcrumb,
  search), GraphCanvas, process/network/file/service graphs, time rail
  + Subscribe/playback, contextual AI sheet, legacy cleanup, and Task L
  §16 verification (2,500-process stress retained + extended:
  2,500 connections, deep/repeated navigation, dense layout; Vitest
  34/34, cargo touched crates 52, branch CI 49373190720 SUCCESS, §6
  PASS). Commits `d5892ae` (A–C), `2cd8b85`/`ee49ad2` (D–K),
  `64ef71d` (L + alpha.7 packaging).
- **Alpha.7 download ready:** prerelease
  **v0.1.0-alpha.7** tagged at `64ef71d`, zip 7,151,750 bytes SHA-256
  `b825eb1ce25676d7abaf5af3e403f3c97ff0781912a5af57aa29d9f92f2981e1`
  (re-download verified). `main` is now graph-first (alpha.7 content);
  no new release was cut for the merge. Next: Abdullah's follow-up
  edits/fixes; remaining real-Windows human checklist items.
