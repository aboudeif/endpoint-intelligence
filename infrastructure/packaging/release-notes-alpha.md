## Endpoint Intelligence 0.1.0-alpha.7 (Windows x64) — Graph-First UX

Downloadable alpha: Windows Service + desktop app in one zip, so the
product can be tried on a real Windows 11 machine without building from
source.

**What alpha.7 is:** the Graph-First UX redesign, built from the
`feature/graph-first-ux` branch (not merged to `main` — awaiting visual
approval). Alpha.6 remains the `main` build and is superseded only for
testing the new interface; use the alpha.7 service and desktop together
from this zip.

The dashboard/ribbon/table interface is replaced by one continuous
graph exploration workflow: the Device graph dominates at startup
(counted Processes / Network / Files / Services / Resources groups, no
sidebar, no table, no permanent inspector, no large AI panel). Clicking
a group shows its direct members; clicking a Process, Connection,
endpoint, File or Service enters that entity's own graph. Back restores
the previous graph exactly (zoom, pan, filters, historical cursor);
the breadcrumb jumps to any earlier level. A compact time rail
(Activity) links events to their entity graphs with historical cursor
and playback, and AI Help opens a contextual sheet for the focused
entity (cloud AI stays disabled without explicit consent). Every
visible node is real collected data or an explicitly marked grouping
node; inferred links carry attribution indicators; unknown values are
shown as unknown, never invented. Graph queries are bounded (default
100 neighbors, exact total/omitted counts) and rendering is bounded,
verified at 2,500-process and 2,500-connection scale in tests.

**Retest steps** (full Arabic + English version in `README-RUN.md`
inside the zip): run the service in **console mode, no install**, then
the desktop; Device → Processes → a process → Network → a connection →
the endpoint; Back step by step verifying exact restore; breadcrumb
jump; Activity time rail (event click, historical cursor, playback,
back to Live); AI Help contextual sheet; Arabic RTL toggle; search
navigation.

### Honest status

- **Alpha and unsigned.** No code-signing certificate yet, so
  SmartScreen will warn (More info → Run anyway). Verify the download
  against `SHA256SUMS.txt`.
- **Real-Windows verification is pending.** CI on windows-latest builds
  and tests the code (Rust tests + frontend tests green), but live
  graph navigation on a real machine is exactly what this alpha is for.
  Findings and screenshots from this alpha decide the merge to `main`.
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
