# Execution Log — Endpoint Intelligence

Chronological record of completed work units. Each entry states what was
done, what was verified, and what remains open. Entries are added when work
completes, not when it starts. Current state lives in `EXECUTION_STATE.md`;
this file is the history behind it.

## 2026-12-13 — Phase 0 setup (foundation)

- **Decisions confirmed by Abdullah:** repository
  `aboudeif/endpoint-intelligence` (public), Apache-2.0, open-source manager
  project **OSP-2026-006** (Drive folder + registry row), MVP slice =
  Windows Service + process/network collectors + SQLite event store +
  named-pipe IPC + Tauri UI (process graph / connections / timeline per the
  Arabic RTL mockup). WFP control, AI, DuckDB/Parquet, and file/registry
  collectors deferred to later workstreams.
- **Delivered:** repository seeded with README (mockup as visual contract,
  honest "no code yet" status), LICENSE, and the foundation documentation
  set in `docs/`; Drive folder `PROJECT-006-Endpoint-Intelligence` with
  Technical Requirements + docs 01–03, byte-verified; registry row 6
  (In Progress / Discovery/Foundation, 5%, v0.0.0).
- **Verified:** repository visibility, license detection, About/topics, and
  HEAD read back from GitHub; Drive uploads byte-verified; registry row read
  back. §6 compliance check passed for the documentation set.
- **Not done / open:** no code, no build, no CI, no release. Implementation
  round 1 (scaffolding, IPC contract, SQLite schema, service skeleton,
  `windows-latest` CI) awaits Abdullah's go-ahead. Windows-behaviour
  verification requires CI + a real Windows 11 machine; the Linux
  development VM cannot verify the service, ETW, IP Helper, or WFP.

## 2026-12-13 — Comprehensive plan pinned as source of truth

- **Decision by Abdullah:** the comprehensive plan (Product Vision, System
  Architecture & Engineering Execution Plan, 27 sections) is the governing
  source of truth, superseding the earlier directive summary where they
  differ. Saved verbatim as `docs/SOURCE_OF_TRUTH.md`; the mockup remains
  the visual contract.
- **Delivered:** `SOURCE_OF_TRUTH.md` added; governance set completed to
  the 14 documents required by plan §21 (`EXECUTION_LOG.md`,
  `TECHNICAL_DEBT.md`, `RELEASE_READINESS.md` added); governing-document
  references added to README, charter, architecture baseline, and backlog
  (workstreams mapped to plan §20 A–O).
- **Not done / open:** full backlog reconciliation against the pinned plan
  is round-1 work. No code, no CI, no release; implementation round 1
  still awaits Abdullah's go-ahead.

## 2026-12-13 — Implementation round 1 (all workstreams A–O)

- **Directive:** one checklist, code priority, §6 Technical Requirements,
  single verification at end; no deferred workstreams (Abdullah
  correction 20:43 EET). Mockup 02 is the visual contract.
- **Delivered:** full monorepo implementation (25 Rust crates + Tauri/
  React desktop), contracts, CI on windows-latest, docs 04–07.
- **Verification:** Rust + frontend tests, Windows-target compile checks,
  §6 audit, mockup-fidelity review. Real-Windows behaviour pending
  Abdullah's machine; §25 boundaries held (no install/firewall/process/
  cloud actions taken).

## 2026-12-14 — Windows alpha download package

- **Directive:** Abdullah approved a ready-to-download Windows version
  (service + desktop) to try without building from source.
- **Delivered:** windows-build workflow + packaging script + bilingual
  README-RUN; build run 49173918221 SUCCESS on windows-latest;
  prerelease v0.1.0-alpha published with zip (6,918,413 bytes,
  SHA256 f959b8a5…03e4) + SHA256SUMS.txt; download hash and zip
  contents verified against the release asset digest.
- **Open:** Abdullah's real-Windows verification; artifacts unsigned.

## 2026-12-14 — Alpha.1 fix (desktop localhost bug)

- **Incident:** v0.1.0-alpha desktop exe showed "localhost refused to
  connect" on Abdullah's machine. Cause: raw `cargo build` in the
  packaging workflow without Tauri's `custom-protocol` feature, so the
  binary loaded the Vite devUrl instead of embedded frontend assets.
- **Fix:** `custom-protocol` is now a default feature of the desktop
  crate; workflow builds it explicitly; CI config guard + binary
  devUrl-string guard added; republished as v0.1.0-alpha.1.
- **Open:** Abdullah re-download + real-Windows verification.

## 2026-12-14 — Alpha.2 fix (pipe authentication before read)

- **Incident:** alpha.1 UI loaded but service unavailable, os error
  233 on handshake read. Service console showed every client failing
  ImpersonateNamedPipeClient (0x80070558: impersonation before reading
  pipe data). Code bug, not a user step.
- **Fix:** authenticate after first frame read in serve_connection;
  Reader fallback on auth failure; desktop SQOS impersonation flags;
  windows-CI pipe smoke test (console service + handshake + query).
- **Open:** Abdullah re-download alpha.2 + real-Windows verification.


## 2026-12-14 — Alpha.3 fix (broken-pipe reconnect burst)

- **Incident:** alpha.2 service console authenticated the desktop as
  admin, then logged repeated `IPC frame error … The pipe has been
  ended (os error -2147024787)` warnings in a burst.
- **Cause:** fresh one-query pipe per desktop command + parallel,
  overlapping UI refreshes; Windows reports normal client close to the
  server as ERROR_BROKEN_PIPE, and the server misreported the HRESULT
  as a raw OS error. Per-poll executable hash/signer recomputation
  under the runtime lock starved queries.
- **Fix:** persistent serialized desktop PipeClient with
  config-centralized reconnect backoff; single-flight UI refresh with
  failure backoff; clean disconnect handling and Win32 error codes;
  cached image identity; smoke test uses shipped client for two full
  refresh cycles and asserts one auth/no frame errors.
- **Verified:** CI 49211428064 SUCCESS; Windows build 49212064912
  SUCCESS; alpha.3 zip 6,889,875 bytes SHA-256
  `3da82bf7e4b70378f5fbc3befe90e5b3d0fe55ecbdf7d0296e7d85bf7d7531b2`
  re-download matched; alpha.2 notes marked SUPERSEDED; §6 PASS.
- **Open:** Abdullah re-download alpha.3 + real-Windows verification.


## 2026-12-14 — Alpha.4 fix (IPC response frame-size cap)

- **Incident:** alpha.3 authenticated on Abdullah's Windows machine,
  then every refresh failed with `frame of 5825029 bytes exceeds
  maximum 4194304 bytes`.
- **Cause:** whole logical query responses were capped at one 4 MiB IPC
  frame; topology returned all active processes/connections with full
  records duplicated in entity attributes, and several list queries
  were unbounded/weakly bounded. CI's small runner process set hid it.
- **Fix:** IPC protocol v2 chunked logical responses (1 MiB preferred
  chunks, 4 MiB frame cap kept, config-centralized 64 MiB assembled
  cap); summary topology attributes, complete topology with counts;
  honest pagination metadata + UI truncation warning; smoke test seeds
  2,500 processes/connections and large events/records above the old
  cap through the shipped PipeClient refresh cycle.
- **Verified:** CI 49253180882 SUCCESS (Rust 122 tests incl. smoke,
  Vitest 17/17); Windows build 49254126018 SUCCESS; alpha.4 zip
  6,915,876 bytes SHA-256
  `e8a386d985d9e4147205407c20755d4205eebad78b5d7efb6d3c01d85ff3e5e4`
  re-download matched SHA256SUMS + GitHub digest; alpha.3 notes marked
  SUPERSEDED; §6 PASS.
- **Open:** Abdullah re-download alpha.4 (service + desktop together) +
  real-Windows verification, console mode, no install.

## 2026-12-14 — Alpha.5 fix (desktop white screen on first refresh)

- **Incident:** alpha.4 service log clean, but desktop became a white
  frame on connect/first refresh; refresh restored shell without data,
  then white again.
- **Cause:** deterministic frontend/service contract mismatch threw in
  render (files/registry `records` vs activities/changes, resources
  without `series`, flat AI status vs local/cloud, status without
  hostname/counts) with no error boundary; unbounded topology render
  compounded it (2,500 processes → 35,681 DOM nodes, 442,968 px canvas
  in reproduction).
- **Fix:** contract adapters for all query payloads, payload
  sanitization/dedupe, bounded topology (144 nodes/48 leaves/depth 24)
  with hidden counts, localized error boundary + async error surfacing,
  isolated clock, pruned history.
- **Verified:** commit `8694f81`; CI 49258405997 SUCCESS (Rust 122,
  Vitest 23/23 incl. shell→first-refresh backend-shape large-scale
  test); Windows build 49259353562 SUCCESS; alpha.5 zip 6,919,888 bytes
  SHA-256 `8ad1487b763740cade3b5120e461545a2ea5adadf32314dec489ddea426e3888`
  re-download matched SHA256SUMS + GitHub digest; alpha.4 notes marked
  SUPERSEDED; §6 PASS.
- **Open:** Abdullah re-download alpha.5 (service + desktop together) +
  real-Windows verification, console mode, no install.

## 2026-12-14 — Alpha.6 addendum (numeric timestamps)

- Diagnostic review confirmed alpha.5 root cause; backend timestamps
  are numeric epoch-ms and collectors carry `collector_id`. Alpha.5
  timeline adapter would drop numeric-timestamp events.
- Fix: epoch-ms→ISO conversion in adapters, `collector_id` mapping,
  honest local-AI availability; regression test asserts numeric
  timeline event visible.
- Verified: commit `b720a77`; CI 49261325891 SUCCESS; Windows build
  49262280626 SUCCESS; alpha.6 zip 6,919,694 bytes SHA-256
  `ebace47631ad295334adff581e77eeb857d4e776b83ba09499e1a55c5c104c40`
  re-download matched; alpha.5 SUPERSEDED; §6 PASS.
- Open: Abdullah re-download alpha.6 + real-Windows verification.

## 2026-12-14 — Graph-First UX (Tasks A–L) + alpha.7 from branch

- Branch `feature/graph-first-ux` from `main` `4a91848`; no merge
  without Abdullah visual approval. A–C `d5892ae`, D–K `2cd8b85` +
  `ee49ad2`, L verification + alpha.7 packaging `64ef71d`.
- §16 audit: navigation/data-integrity/visual/performance covered by
  tests (see `07-execution-report.md`); 2,500-process stress retained
  and extended (2,500 connections, 60-level deep nav, 200 back/forward
  cycles, dense layout). Vitest 34/34; cargo touched crates 52 passed;
  branch CI 49373190720 SUCCESS; §6 PASS.
- Windows build 49374516490 SUCCESS (dispatched on branch ref);
  prerelease v0.1.0-alpha.7 tagged at `64ef71d`, zip 7,151,750 bytes
  SHA-256 `b825eb1ce25676d7abaf5af3e403f3c97ff0781912a5af57aa29d9f92f2981e1`
  re-download matched SHA256SUMS (119 bytes,
  `b8a5c142bcc7c0a0510209f687f53dbc5be1b0e5dfb91c72301eeb5fbd7d76e0`).
  Alpha.6 stays the `main` build.
- Open: Abdullah real-Windows graph retest + visual approval; merge
  decision after that.

## 2026-12-14 — Alpha.7 real-Windows screenshot in README

- Abdullah tested alpha.7 on his Windows 11 machine: graph-first UI works
  (Services neighborhood + contextual AI Help with real data). He sent an
  anonymized/blurred screenshot and asked to update the repo README with it.
- Added `docs/images/graph-first-services.jpg` (as provided, unedited) and
  embedded it in README's graph-first section with an honest caption;
  README status now states alpha.7 is on `feature/graph-first-ux` awaiting
  explicit merge approval (`main` still alpha.6). No merge performed.
- Superseded same day by merge approval below.

## 2026-12-14 — Graph-first merged to main

- Abdullah approved the merge (2026-12-14 23:11 EET: merge now; further
  edits/fixes later). Merge commit `9832636e` (`feature/graph-first-ux`
  `b1e892bb` incl. screenshot README commit, branch CI 49393704074
  SUCCESS, into `main` `4a918481`). History preserved; feature branch
  kept (not deleted).
- `main` is now the graph-first UI; alpha.7 prerelease already published
  from branch content — no new release cut for the merge.
- Open: Abdullah's follow-up edits/fixes round; real-Windows human
  checklist items beyond the verified graph/AI-Help screenshot.
