## Endpoint Intelligence 0.1.0-alpha.6 (Windows x64)

Downloadable alpha: Windows Service + desktop app in one zip, so the
product can be tried on a real Windows 11 machine without building from
source.

**Fix in alpha.6:** alpha.4 connected cleanly on a real Windows machine
(service authenticated the desktop, no IPC errors), but the desktop
turned into a completely white frame as soon as the first refresh
delivered real-machine data; refreshing briefly restored the shell
without drawing, then it went white again. The topology view rendered
every process as a DOM card on an unbounded canvas — at 2,500 processes
that is 2,500 cards, ~35,700 DOM nodes, and a ~443,000px-wide canvas —
and the app had no render error boundary, so a first-data render
failure/freeze blanked the whole window. A deterministic
frontend/service contract mismatch also threw on first data: files and
registry payloads carry `records` (the UI dereferenced
activities/changes), resources had no `series`, AI status was flat
(the UI dereferenced local/cloud objects), and status had no
hostname/counts. Alpha.5 adds contract adapters guaranteeing every
array/object the render path dereferences, and its first-refresh test
uses the service's actual payload shapes at 2,500-process scale.
Alpha.5 also bounds topology
rendering (144 nodes / 48 leaves / depth 24, config-centralized) with
lazy-expansion hidden-branch counts and selected-process focus, adds a
localized React error boundary with visible error details instead of a
blank screen, surfaces async interface errors, sanitizes malformed or
duplicate process/connection records before render, and stops the
one-second clock from re-rendering the whole workspace. Regression
tests render the actual App shell through a first refresh and the
Topology component at 2,500-process scale, asserting bounded DOM/canvas
and no error boundary. **Do not use v0.1.0-alpha.4 or earlier;
superseded by this release.** Run instructions (Arabic + English) are
in `README-RUN.md` inside the zip: **console mode first, no install**.
Use the alpha.6 service and desktop together.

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

Alpha.6 additionally completes the contract adapters for numeric epoch-ms event/process timestamps and collector IDs, so timeline events are preserved rather than dropped.
