## Endpoint Intelligence 0.1.0-alpha.4 (Windows x64)

Downloadable alpha: Windows Service + desktop app in one zip, so the
product can be tried on a real Windows 11 machine without building from
source.

**Fix in alpha.4:** alpha.3 authenticated on a real Windows machine,
then every refresh failed with `IPC write failed; closing connection
error=frame of 5825029 bytes exceeds maximum 4194304 bytes`. The service
sent each query response as one IPC frame, so a real machine's topology
payload (all active processes and connections, with full records
duplicated inside graph entity attributes) exceeded the 4 MiB frame cap;
CI passed only because the runner has few processes. IPC protocol v2
now splits logical responses into bounded chunk frames (4 MiB frame cap
kept; 64 MiB assembled-response cap, both config-centralized and
validated) and the desktop client assembles them. Topology entity
attributes are summaries with full records carried once, topology is
not truncated, and other list responses apply the query limit with
honest total/returned/truncated metadata shown in the UI. The windows-CI
smoke test seeds 2,500 synthetic processes and 2,500 connections plus
large events/records so topology and timeline payloads exceed the old
4 MiB cap, drives two full refresh cycles through the shipped desktop
PipeClient, and asserts one authentication and no "exceeds maximum" or
frame-error log lines. **Do not use v0.1.0-alpha.3 or earlier;
superseded by this release.** Run instructions (Arabic + English) are
in `README-RUN.md` inside the zip: **console mode first, no install**.
Use the alpha.4 service and desktop together: protocol v2 intentionally
rejects mixed alpha.3/alpha.4 pairs instead of mis-parsing chunked
responses.

### Honest status

- **Alpha and unsigned.** No code-signing certificate yet, so
  SmartScreen will warn (More info → Run anyway). Verify the download
  against `SHA256SUMS.txt`.
- **Real-Windows verification is pending.** CI on windows-latest builds
  and tests the code (Rust tests + frontend tests green), but live
  collection behaviour has not yet been proven on a real machine.
  Findings and screenshots from this alpha are the next step.
- Service installation is **not** part of this trial; it needs explicit
  approval and preferably an isolated Windows VM. The service registers
  as LocalService, never silently LocalSystem.
- Cloud AI, control actions, WFP observation, packet capture and Sysmon
  are off by default.

### Known limitations

- ETW payloads not fully decoded (header-only); event loss counted/shown.
- IP Helper snapshots: short-lived connections can be missed, byte
  counts unavailable, DNS hostnames unobserved.
- File activity process attribution unknown; GPU metrics not collected.
- Desktop approval token is a placeholder; MSI installer not built.
- Full list: `docs/06-known-limitations.md` in the repository.

### Contents

`endpoint-intelligence-service.exe`, `endpoint-intelligence-desktop.exe`,
`endpoint-intelligence-installer.exe`, `README-RUN.md`, `LICENSE`,
`manifest.json`, `SHA256SUMS.txt` (inner file hashes). Desktop app needs
WebView2 (ships with Windows 11).
