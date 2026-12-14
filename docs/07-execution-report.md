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
