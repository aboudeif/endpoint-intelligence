# Project Charter — Endpoint Intelligence

Project ID: OSP-2026-006 · Repository: `aboudeif/endpoint-intelligence`
(public) · License: Apache-2.0 · Platform: Windows 11 x64

> **Governing document:** `SOURCE_OF_TRUTH.md` (same directory) — the
> comprehensive plan pinned by Abdullah on 2026-12-13. This charter is
> subordinate to it; where they differ, the pinned plan wins.

## Purpose

Give the owner of a Windows 11 machine a truthful, understandable record of
what the machine did: which processes ran and what spawned them, which network
connections each process opened, what resources it consumed, and how activity
unfolded over time — presented as a process graph, connections view, and
activity timeline (see `docs/mockups/01-process-graph.png`).

The platform is observational by default. It explains behaviour; it does not
silently change the system it observes. Any future control capability (for
example network policy via Windows Filtering Platform) is a separate,
explicitly authorized mode, never a side effect of monitoring.

## Users

1. **Ordinary users** — want to know what is running on their device, why it
   is slow or busy, and what is talking to the network, in plain language
   (Arabic RTL and English), without needing forensic expertise.
2. **Investigators / technical users** — want attributable, time-ordered,
   exportable evidence: stable entity identities, correlation across process
   and network events, explicit attribution quality, and honest reporting of
   gaps (event loss, incomplete attribution) rather than a smoothed-over story.

The UI therefore plans Simple / Technical / Forensics presentation modes over
the same underlying data. Modes change presentation depth, never the facts.

## Scope

### In scope — MVP slice (first implementation)

- Rust Windows Service with lifecycle independent of the UI, running with a
  least-privilege identity (not automatic LocalSystem).
- Process collector: lifecycle (start/exit, parentage) and resource usage.
- Network collector: connections/endpoints via IP Helper + ETW.
- SQLite event store as the single source of truth.
- Secure Named Pipes IPC with a versioned Protocol Buffers contract between
  the Tauri Native Host / UI and the service.
- Tauri 2 + React/TypeScript UI: process graph, connections, activity
  timeline, per the mockup. Arabic RTL and English.

### In scope — later workstreams (designed-for, deferred)

- File, registry, and broader system collectors; services view.
- DuckDB analytics and Parquet historical exports.
- Detection rules and an investigation workspace.
- Hybrid local/cloud AI investigation assistant with read-only tools.
- Optional, explicitly authorized network control via WFP.
- Remaining screens of the 15-screen vision (dashboard, process
  explorer/details, network, ports, traffic, file activity, services,
  timeline, activity graph, investigation, detections, AI assistant, firewall
  policy, settings/retention).
- Packaging, signing, and update mechanisms.

### Non-goals

- Not an antivirus/EDR replacement and makes no malware-detection claims.
- No silent modification of Windows Firewall or any system policy — ever.
- No cloud upload of raw telemetry without explicit user consent.
- No fake functionality: no placeholder screens, invented data, or controls
  that do nothing. If it is visible, it works; if it does not work yet, it is
  not shown.
- No support target beyond Windows 11 x64 in the baseline. Other platforms
  are not promised.
- No multi-machine/fleet management in the baseline; this is a single-endpoint
  platform.

## Success criteria

The MVP is successful when, verified on real Windows (CI `windows-latest` plus
a physical Windows 11 machine):

1. The service installs, starts, stops, and restarts cleanly, independent of
   whether the UI is open, under a least-privilege identity.
2. Process start/exit and parent→child relationships are recorded with
   process-instance identity that survives PID reuse without merging distinct
   processes.
3. Network connections are attributed to the correct process instance, with
   attribution quality recorded where attribution is uncertain.
4. Events persist in SQLite across service and UI restarts, with no silent
   data loss: loss, when it happens, is detected, counted, and surfaced.
5. The UI shows the process graph, connections, and timeline from real stored
   data only, in Arabic RTL and English, and reconnects cleanly after service
   or UI restarts.
6. IPC is authenticated and authorized; an unauthorized local client cannot
   read telemetry or invoke privileged operations.
7. Quality gates pass, including Technical Requirements §6 compliance
   (see `QUALITY_GATES.md` and `TECHNICAL_REQUIREMENTS.md`).

Broader success (post-MVP) is measured per workstream in
`IMPLEMENTATION_BACKLOG.md`; no criterion may be marked met on the basis of
Linux/WSL builds alone.

## Decisions log

| Date | Decision | Confirmed by |
| --- | --- | --- |
| 2026-12-13 | Project created from the Autonomous Engineering Execution Directive + process-graph mockup; Arabic RTL UI is the visual contract. | Abdullah |
| 2026-12-13 | Repository `aboudeif/endpoint-intelligence`, **public**. | Abdullah |
| 2026-12-13 | License **Apache-2.0**. | Abdullah |
| 2026-12-13 | Inside the open-source manager as **OSP-2026-006**. | Abdullah |
| 2026-12-13 | MVP slice: Windows Service + process/network collectors + SQLite event store + named-pipe IPC + Tauri UI (process graph/connections/timeline). | Abdullah |
| 2026-12-13 | Deferred: WFP control, AI assistant, DuckDB/Parquet, file/registry collectors. | Abdullah |
| 2026-12-13 | Verification path: GitHub Actions `windows-latest` CI + Abdullah's Windows machine; the Linux build VM cannot verify Windows behaviour. | Recorded constraint |

## Open questions

Recorded here rather than silently assumed; each needs a decision before the
workstream that depends on it starts:

1. Service identity: which least-privilege account model (virtual service
   account vs. dedicated local account) and which privileges ETW collection
   actually requires on Windows 11 — to be established by experiment on real
   Windows, not assumed.
2. Retention defaults: how long raw events are kept, and size caps, before
   settings/retention UI exists.
3. Code signing and installer technology for distribution (packaging
   workstream).
4. Whether the AI assistant (deferred) ships local-only first, and what
   explicit-consent flow governs any cloud use.
