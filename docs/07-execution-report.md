# 07 — Execution report (implementation round 1, 2026-12-13)

One checklist, code priority, all workstreams A–O, no deferred tracks
(Abdullah's correction 2026-12-13 20:43 EET). Governing plan:
`SOURCE_OF_TRUTH.md`; visual contract: mockups 02 (ribbon workspace) and
01 (Arabic RTL).

## Implemented

Stages 1–11 of the checklist: foundation/contracts, service/storage,
collectors (process/network/ETW/WFP/packet/Sysmon), desktop UI, file/
registry/services/system intelligence, historical reconstruction/replay,
DuckDB/Parquet analytics, detection/investigation, AI orchestrator +
Prompt Generator, control/policy with approval + rollback, release
packaging/signing-readiness/update verification. Details:
`04-implementation-architecture.md`. Limits: `06-known-limitations.md`.

## Verification

Unit/contract tests across all Rust crates and the frontend, Windows
target compile checks, windows-latest CI (fmt/clippy/test + frontend
typecheck/test/build), §6 compliance audit, mockup-fidelity review.
Real Windows runtime behaviour remains for Abdullah's machine
(`05-testing-verification.md` checklist). No service was installed, no
firewall rule changed, no process terminated, no telemetry sent anywhere
during development (plan §25 boundaries held).

## State

Version 0.1.0 workspace. Unsigned artifacts. Next: real-Windows
verification + fix round, then ETW payload decoding and streaming UI.

## Windows alpha download (2026-12-14)

Abdullah approved a ready-to-download Windows version. Added
`.github/workflows/windows-build.yml` (workflow_dispatch, windows-latest)
+ `infrastructure/packaging/package-alpha.ps1` + `README-RUN.md`
(Arabic/English run instructions: console mode first, no install).
Build run 49173918221 SUCCESS; published prerelease **v0.1.0-alpha**
with `endpoint-intelligence-0.1.0-alpha-windows-x64.zip`
(6,918,413 bytes, SHA256
f959b8a54749c75a1237529ea395db7c429e726640b81329d80bc0c8a86303e4)
+ `SHA256SUMS.txt`. Zip contains service, desktop and installer-CLI
exes, README-RUN.md, LICENSE, manifest.json, inner SHA256SUMS.txt.
Unsigned alpha; SmartScreen will warn. Awaiting Abdullah's real-Windows
verification (console mode first; service install only with explicit
approval, prefer VM).

## Alpha.1 fix — desktop loaded localhost (2026-12-14)

Abdullah ran the v0.1.0-alpha desktop exe and got WebView error
"localhost refused to connect / ERR_CONNECTION_REFUSED". Root cause: the
windows-build workflow built the desktop with a raw `cargo build
--release`, which does not enable Tauri's `custom-protocol` feature
(the Tauri CLI enables it automatically), so the shipped binary loaded
the Vite `devUrl` (http://localhost:1420) instead of the embedded
frontend, even though the frontend had been built first.

Fix: `apps/desktop/src-tauri/Cargo.toml` now declares
`default = ["custom-protocol"]` (standard Tauri template shape), the
windows-build workflow builds the desktop with `--features
custom-protocol` explicitly, and two regression guards were added:
CI asserts the feature stays default, and the packaging workflow fails
if the built desktop exe contains the devUrl string. Republished as
prerelease **v0.1.0-alpha.1**; v0.1.0-alpha desktop is broken and
superseded. Real-Windows verification still pending Abdullah's rerun
(console mode first; service install only with explicit approval).

## Alpha.2 fix — pipe authentication before read (2026-12-14)

Abdullah's alpha.1 screenshot: UI loads, but "Service unavailable …
handshake read failed: io error: No process is on the other end of
the pipe. (os error 233)", zero entities. His service console
screenshot proved the service was running and listening, and every
client failed authentication: "ImpersonateNamedPipeClient: Unable to
impersonate using a named pipe until data has been read from that
pipe. (0x80070558)". Root cause (code bug, not a user step): the
accept loop impersonated the client before reading anything; Windows
requires the server to read from the pipe first, so every connection
was disconnected before the handshake response.

Fix: authentication is deferred into `serve_connection` and runs
after the first (handshake) frame is read; on authentication failure
the client continues as least-privilege Reader (pipe ACL still gates
connection; control requires Admin). The desktop client now opens
the pipe with SECURITY_SQOS_PRESENT | SECURITY_IMPERSONATION so its
token can be mapped to a role. A windows-CI integration smoke test
(`crates/windows-service/tests/pipe_smoke.rs`) spawns the real
service binary in console mode and completes handshake + status
query over the named pipe — the path that had never been exercised
end to end. Republished as prerelease **v0.1.0-alpha.2**; alpha and
alpha.1 superseded.


## Alpha.3 fix — broken-pipe reconnect burst (2026-12-14)

Abdullah's alpha.2 service console screenshot showed authentication
succeeding (`actor=MACHINE\Abdallah role="admin"`), followed by
repeated `IPC frame error; closing connection error=io error: The
pipe has been ended. (os error -2147024787)` warnings in a burst.
Diagnosis: framing and pipe mode were consistent (byte pipe, u32
big-endian length-prefixed protobuf on both ends), but the connection
lifecycle was not. The desktop opened a fresh pipe, handshook, ran one
query, and closed for every command; one UI refresh fans out to status
plus eleven parallel queries, and the 3-second interval could start
another refresh while the previous was still queued behind collection
work. On Windows, a server ReadFile after a normal client close fails
with ERROR_BROKEN_PIPE (109) rather than returning EOF, and the server
converted the HRESULT 0x8007006D directly to a raw OS error, producing
-2147024787. Process image SHA-256/Authenticode identity was also
recomputed for every process on every one-second poll while holding
the runtime lock, starving IPC queries and feeding the burst.

Fix: the shipped desktop client is now a shared ei-ipc-server
`PipeClient` holding one persistent, mutex-serialized connection,
handshaking once and applying config-centralized exponential reconnect
backoff (`ipc_reconnect_initial_delay_ms` /
`ipc_reconnect_max_delay_ms`) without automatically retrying requests.
The UI keeps at most one refresh in flight and backs off automatic
refresh after a failed status query (manual refresh bypasses backoff).
The server treats ERROR_BROKEN_PIPE / ERROR_PIPE_NOT_CONNECTED at a
frame boundary as clean EOF and reports real Win32 codes. Image
hash/signer identity is cached by path, length, and modification time.
The windows-CI pipe smoke test now uses the exact desktop PipeClient
and settings for status plus two full refresh query cycles and
process_details, asserting real payloads, exactly one authentication,
and no frame-error/broken-pipe log lines. Republished as prerelease
**v0.1.0-alpha.3**; alpha, alpha.1, and alpha.2 superseded.
Verification: main CI run 49211428064 SUCCESS (fmt, clippy, Rust tests
including the persistent-pipe smoke test, frontend typecheck/tests/
build); Windows build run 49212064912 SUCCESS; zip
`endpoint-intelligence-0.1.0-alpha.3-windows-x64.zip` 6,889,875 bytes,
SHA-256 `3da82bf7e4b70378f5fbc3befe90e5b3d0fe55ecbdf7d0296e7d85bf7d7531b2`,
re-downloaded and matched against `SHA256SUMS.txt` and the GitHub asset
digest. §6 compliance audit of changed files PASS (reconnect delays and
refresh backoff centralized in configuration/constants; no unexplained
magic numbers or hardcoded environment values).
- **Open:** Abdullah re-download alpha.3 + real-Windows verification.


## Alpha.4 fix — IPC response frame-size cap (2026-12-14)

Abdullah's alpha.3 screenshot (2026-12-14 11:06 EET) showed successful
authentication followed by repeated `IPC write failed; closing
connection error=frame of 5825029 bytes exceeds maximum 4194304 bytes`
warnings on every refresh. Diagnosis: `ipc_max_message_bytes` capped a
whole logical response at 4 MiB. The topology query returned every
active process and connection and duplicated each full record inside
graph entity attributes as well as in the top-level arrays; several
other list queries were also unbounded or weakly bounded. The windows-CI
runner's small process set kept its payload below the cap, so the smoke
test did not catch the real-machine failure.

Fix: IPC protocol v2 separates the wire-frame bound from the
assembled-response bound. Logical responses are split into bounded
chunk frames (preferred 1 MiB payload per chunk, always within the
configured 4 MiB default frame cap) with chunk index/count/total
metadata; the desktop `PipeClient` validates and assembles them under a
config-centralized 64 MiB assembled-response cap
(`ipc_max_response_bytes`, validated, hard maximum 256 MiB). Mixed
alpha.3/alpha.4 pairs fail the version handshake explicitly. Topology
entity attributes are now summaries (full process/connection records are
carried once), topology counts are reported with `truncated: false`,
and files/registry/services/detections/investigations/policies/search/
process-details/connections/timeline responses apply the query limit
with honest total/returned/truncated or limit-reached metadata; the UI
warns when a list reached the service limit. The windows-CI pipe smoke
test seeds 2,500 synthetic processes, 2,500 connections, 600 large
events, and 750 large records per record kind before starting the real
service, asserts topology and timeline payloads exceed the old 4 MiB
cap, drives two full refresh cycles through the shipped desktop client,
and asserts exactly one authentication and no "exceeds maximum", IPC
write-failure, frame-error, or broken-pipe log lines.
Verification: code commits `ad75928` + `a991979` (smoke-seed timestamp
fix after CI run 49252066263 showed retention pruned historical
synthetic events); main CI run 49253180882 SUCCESS (fmt, clippy, Rust
122 tests including the large-payload persistent-pipe smoke test,
frontend typecheck, Vitest 17/17, build); Windows build run 49254126018
SUCCESS; prerelease **v0.1.0-alpha.4** published, zip
`endpoint-intelligence-0.1.0-alpha.4-windows-x64.zip` 6,915,876 bytes,
SHA-256 `e8a386d985d9e4147205407c20755d4205eebad78b5d7efb6d3c01d85ff3e5e4`,
re-downloaded and matched against `SHA256SUMS.txt` (119 bytes, SHA-256
`a3f3b43816d509dc3b3a091667545fe56bd3729c7321bc738dfff3ccfcd8a8d6`) and
GitHub asset digests; zip contents verified. Alpha.3 release notes
marked SUPERSEDED. §6 compliance audit of changed files PASS (caps and
chunk sizes are named, validated, config-centralized constants with
rationale; synthetic smoke sizes are named constants; truncation text
is in en/ar i18n; no hardcoded environment values or secrets).
- **Open:** Abdullah re-download alpha.4 (service + desktop together;
  protocol v2 rejects mixed pairs) + real-Windows verification in
  console mode, no install.

## Alpha.5 fix — desktop white screen on first refresh (2026-12-14)

Abdullah's alpha.4 service log was clean (pipe listening, desktop
authenticated as admin, no IPC errors), but the entire desktop window
became a white frame as soon as it connected; refresh restored the
shell without drawing, then it went white again after the first data
cycle. Diagnosis found two compounding causes. (1) A deterministic
frontend/service contract mismatch threw during first-refresh render:
files and registry payloads carry `records` while the UI dereferenced
`activities`/`changes`, resources had no `series`, AI status was flat
while the UI dereferenced `local`/`cloud` objects, and status had no
`hostname`/`counts`; with no React error boundary, the throw blanked
the whole window. (2) Topology rendering was unbounded: reproducing
with the actual Topology component at 2,500 processes produced 2,500
node cards, 2,499 edges, 35,681 DOM nodes, and a 442,968 px canvas.

Fix: contract adapters for status/files/registry/services/resources/
detections/investigations/AI/policies/timeline guarantee every
array/object the render path dereferences; process/connection payloads
are sanitized and deduplicated; topology rendering is bounded
(144 nodes / 48 leaves / depth 24, named constants with rationale)
with honest hidden counts and focus-by-selection expansion; layout is
iterative and cycle-safe; a localized Arabic/English error boundary
and async-error surfacing ensure failures never present as a blank
white window; the one-second clock no longer rerenders the workspace
and per-process history is pruned. Regression tests render the app
shell, resolve the first refresh with the service's actual payload
shapes at 2,500-process scale, and assert bounded topology output with
no error boundary.

Verification: code commit `8694f81`; main CI run 49258405997 SUCCESS
(fmt, clippy, Rust 122 tests including large-payload persistent-pipe
smoke, frontend typecheck, Vitest 23/23, build); Windows build run
49259353562 SUCCESS; prerelease **v0.1.0-alpha.5** published, zip
`endpoint-intelligence-0.1.0-alpha.5-windows-x64.zip` 6,919,888 bytes,
SHA-256 `8ad1487b763740cade3b5120e461545a2ea5adadf32314dec489ddea426e3888`,
re-downloaded and matched against `SHA256SUMS.txt` (119 bytes, SHA-256
`66a48d93520be03c48026315cc9e86f73a3bc4faf3268ceef7b94a2bfa6a6457`) and
GitHub asset digests; zip contents verified. Alpha.4 release notes
marked SUPERSEDED. §6 compliance audit of changed files PASS (topology
caps are named constants with rationale; summary/error text is in
en/ar i18n; test scale values are named constants; no hardcoded
environment values or secrets).
- **Open:** Abdullah re-download alpha.5 (service + desktop together)
  + real-Windows verification in console mode, no install; report
  whether data loads without white screen and screenshot any error
  state.

### Alpha.6 addendum — numeric timestamp contract completion

Independent diagnostic review confirmed the alpha.5 root cause and
flagged that backend event/process timestamps are numeric epoch-ms and
collectors carry `collector_id`. Alpha.5's timeline adapter required
string timestamps and would have dropped real timeline events (no
crash, but lost data). Alpha.6 converts numeric epoch-ms timestamps to
ISO in the adapters, maps `collector_id` to collector name, stops
claiming local-AI availability from endpoint presence alone, and the
first-refresh regression test now includes a numeric-timestamp
`process.started` timeline event asserted visible. Verification:
commit `b720a77`; CI 49261325891 SUCCESS; Windows build 49262280626
SUCCESS; prerelease **v0.1.0-alpha.6**, zip 6,919,694 bytes, SHA-256
`ebace47631ad295334adff581e77eeb857d4e776b83ba09499e1a55c5c104c40`,
re-download matched `SHA256SUMS.txt` (119 bytes, SHA-256
`c96d592133c4b5effa7b9da21ff0b032b0fe98c32284c85cb15b17225c643739`) and
GitHub digests; alpha.5 notes marked SUPERSEDED; §6 PASS.
- **Open:** Abdullah re-download alpha.6 (service + desktop together),
  console mode, no install; confirm data + timeline load without
  white screen.

### Graph-First UX redesign + alpha.7 (branch `feature/graph-first-ux`)

Abdullah's Graph-First UX plan supersedes the dashboard/ribbon visual
contract: one graph, one focused entity, direct relationships,
progressive exploration, one Back button. Implemented on branch
`feature/graph-first-ux` (from `main` `4a91848`; **not merged** —
merge awaits Abdullah's visual approval): Tasks A–C UX contract docs,
typed graph contracts and the bounded `graph_neighborhood` backend
(commit `d5892ae`); Tasks D–K navigation state machine (Back
exact-restore of camera/filters/cursor/selection, breadcrumb, search
navigation), generic GraphCanvas, process/network/file/service graphs,
compact time rail with IPC Subscribe + playback + event-to-node
linking, contextual AI sheet with consent enforcement, and legacy
table/ribbon/panel cleanup (`2cd8b85`, `ee49ad2`); Task L verification
(`64ef71d`).

Task L verification against plan §16: §16.1 navigation — component
tests drill Device → Processes → process and Back restores each level,
search navigates into the entity graph, breadcrumb truncates to the
chosen level, camera/filters/cursor/selection restore exactly;
backend drill-down test covers Device → Processes → process → Network
→ connection → endpoint, and group nodes show direct members. §16.2
data integrity — group nodes are explicitly marked grouping nodes,
unattributed files carry no invented process edge, PID-reuse instances
stay distinct (connection/service attribution resolves per instance),
inferred links carry attribution indicators, unknown values render as
unknown, missing collectors produce honest unavailable states, unknown
entity is an error rather than an empty graph. §16.3 visual — first
refresh at 2,500-process scale renders the device graph with bounded
DOM, no table, no persistent AI panel/sidebar/inspector (legacy
components removed), Back/breadcrumb in the header; final visual
verdict is Abdullah's on the real app. §16.4 performance — retained
2,500-process stress (backend bounded + IPC-chunked neighborhood,
frontend bounded DOM 41 nodes for a 2,500-member group, first-refresh
render cycle) and extended it: 2,500-connection dense neighborhood
(process graph collapses to its Network group; group page bounded at
the 100-neighbor default with exact total/omitted counts and <1 MB
payload), 60-level deep navigation with exact breadcrumb/Back unwind,
200 repeated back/forward cycles, dense 100-neighbor layout bounded
and non-overlapping/deterministic. Local: Vitest 34/34, typecheck
clean; cargo touched crates 52 passed (common 7, graph-engine 14,
agent-runtime 9, ipc-server 10, storage-sqlite 5, ai-orchestrator 7),
fmt clean. Branch CI run 49373190720 SUCCESS on `64ef71d`
(windows-latest: fmt/clippy/workspace tests + frontend
typecheck/test/build). §6 audit PASS: graph bounds/intervals in
`constants.ts` with rationale, geometry in `theme.ts`, backend limits
named in `ei-common`; Task L centralized the remaining component-local
constants (node lines, wheel zoom, edge hit width, time-rail event
cap, AI prompt rows); user-facing strings in en/ar i18n; no hardcoded
environment values.

Alpha.7: Windows build run 49374516490 SUCCESS dispatched on the
branch ref; prerelease **v0.1.0-alpha.7** (tag pinned to branch commit
`64ef71d`, not `main`), zip
`endpoint-intelligence-0.1.0-alpha.7-windows-x64.zip` 7,151,750 bytes,
SHA-256
`b825eb1ce25676d7abaf5af3e403f3c97ff0781912a5af57aa29d9f92f2981e1`,
re-downloaded and matched against `SHA256SUMS.txt` (119 bytes, SHA-256
`b8a5c142bcc7c0a0510209f687f53dbc5be1b0e5dfb91c72301eeb5fbd7d76e0`) and
GitHub asset digests. `README-RUN.md` inside the zip carries the
Arabic + English graph-navigation retest steps (Device → Processes →
process → Network → connection → endpoint → Back exact restore,
breadcrumb, time rail, AI Help; service + desktop together, console
mode, no install, unsigned SmartScreen note). Alpha.6 remains the
`main` build, superseded only for testing the new interface.
- **Open:** Abdullah visual approval on real Windows 11 (console mode,
  no install): graph navigation retest per README-RUN, screenshots;
  merge to `main` only after his approval. Real-Windows telemetry
  behaviour (§16.5) remains his check — Linux/CI is not proof.

### Alpha.7 verification, screenshot, and merge (2026-12-14)

Abdullah ran alpha.7 on his real Windows 11 machine: the graph-first UI
works with real data (Services neighborhood + contextual AI Help). He
provided an anonymized/blurred screenshot, added to the repo as
`docs/images/graph-first-services.jpg` and embedded in README with an
honest caption (commit `b1e892bb` on `feature/graph-first-ux`, branch
CI 49393704074 SUCCESS). He then approved merging the same day
(23:11 EET; further edits/fixes to follow): merge commit `9832636e`
into `main`, history preserved, feature branch kept. No new release
was cut — alpha.7 already contains this content. `main` is now the
graph-first build; alpha.6 is superseded.
