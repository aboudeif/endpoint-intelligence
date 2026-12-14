## Endpoint Intelligence 0.1.0-alpha.3 (Windows x64)

Downloadable alpha: Windows Service + desktop app in one zip, so the
product can be tried on a real Windows 11 machine without building from
source.

**Fix in alpha.3:** alpha.2 authenticated, then service logs filled
with repeated `IPC frame error … The pipe has been ended (os error
-2147024787)` warnings. The desktop opened a fresh one-query pipe for
every parallel UI refresh query and overlapping refreshes could queue
behind slow collection, producing an authenticate/broken-pipe burst;
the server also treated a normal named-pipe client close as a frame
error and printed the HRESULT instead of Win32 error 109. The desktop
now shares one persistent, serialized IPC connection with
config-centralized reconnect backoff, the UI keeps one refresh in
flight and backs off after failures, normal disconnects are clean,
and executable hash/signer identity is cached instead of recomputed
for every process on every poll. The windows-CI smoke test drives the
real service through the shipped desktop PipeClient for two full UI
refresh query cycles and asserts one authentication and no frame
errors. **Do not use v0.1.0-alpha, v0.1.0-alpha.1, or
v0.1.0-alpha.2; superseded by this release.** Run instructions (Arabic + English) are in `README-RUN.md`
inside the zip: **console mode first, no install**.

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
