## Endpoint Intelligence 0.1.0-alpha.2 (Windows x64)

Downloadable alpha: Windows Service + desktop app in one zip, so the
product can be tried on a real Windows 11 machine without building from
source.

**Fix in alpha.2:** in alpha.1 the desktop loaded but every service
connection was dropped during authentication ("Service unavailable …
os error 233"): the service impersonated the pipe client before
reading any data, which Windows refuses (0x80070558). Authentication
now happens after the handshake frame is read, the desktop client
requests impersonation-level SQOS, and a windows-CI smoke test starts
the real service and completes handshake + query. Alpha.1 also fixed
the v0.1.0-alpha "localhost refused to connect" desktop.
**Do not use v0.1.0-alpha or v0.1.0-alpha.1; superseded by this
release.** Run instructions (Arabic + English) are in `README-RUN.md`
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
