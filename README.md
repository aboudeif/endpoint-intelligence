# Endpoint Intelligence

**Windows Endpoint Intelligence Platform** — (monitoring and analysing device behaviour).

Endpoint Intelligence is an open-source platform for understanding what a
Windows 11 machine is actually doing: which processes ran, what spawned what,
which network connections each process opened, what resources it consumed, and
how all of that unfolded over time. It is built for two audiences at once —
ordinary users who want a clear, honest picture of their own device, and
investigators who need attributable, time-ordered evidence they can reason
about.

Project ID: **OSP-2026-006** (open-source manager registry).
Repository: `aboudeif/endpoint-intelligence` (public).
License: **Apache-2.0**.

> **Governing documents:** [`docs/SOURCE_OF_TRUTH.md`](docs/SOURCE_OF_TRUTH.md)
> — the comprehensive plan pinned by Abdullah on 2026-12-13 as the source of
> truth for this project — and, for UX, the graph-first redesign approved
> 2026-12-14: [`docs/UX_DESIGN_SPEC.md`](docs/UX_DESIGN_SPEC.md),
> [`docs/GRAPH_NAVIGATION_MODEL.md`](docs/GRAPH_NAVIGATION_MODEL.md),
> [`docs/GRAPH_ENTITY_VISUAL_MAPPING.md`](docs/GRAPH_ENTITY_VISUAL_MAPPING.md).
> The earlier dashboard mockups in `docs/mockups/` are superseded
> (historical references only).

## Status: graph-first UX (alpha.7) on `feature/graph-first-ux` — awaiting merge approval

The full workstream set A–O from the pinned plan is implemented in code:
Rust Windows Service + agent runtime, ETW/IP Helper/WFP/packet/Sysmon/file/
registry/system collectors, SQLite event store, DuckDB analytics + Parquet
export, detection + investigation engines, AI orchestrator with prompt
generator, WFP control engine with approval workflow, and the Tauri desktop
app in Arabic and English. The graph-first UX redesign (alpha.7) lives on
the `feature/graph-first-ux` branch and is awaiting Abdullah's explicit
approval before merging to `main` (which still carries the alpha.6 build);
Abdullah verified alpha.7 on his real Windows 11 machine on 2026-12-14.

Honest verification state: pure logic is unit-tested, the frontend is
typechecked/tested/built, and Windows-target code is compile-checked.
Windows-native runtime behaviour (ETW sessions, IP Helper tables, WFP,
named-pipe ACLs, SCM lifecycle) can only be proven on a real Windows 11
machine — see `docs/05-testing-verification.md` for the checklist. Nothing
here claims proof that was not executed. Observation is the default;
control, cloud AI, packet capture, WFP observation and Sysmon are off by
default and require explicit opt-in. Release artifacts are currently
unsigned (see `infrastructure/signing/`).

Current state is tracked in [docs/EXECUTION_STATE.md](docs/EXECUTION_STATE.md).

## Visual direction — graph-first

The graph is the application: a focused entity in the center, its
direct neighbors around it, click any node to enter its topology,
Back restores the previous graph exactly. No permanent sidebar,
inspector, tables, dashboard panels, or persistent AI/timeline
panels. Minimal header (Back, breadcrumb, Live, search, settings),
full-window canvas, compact bottom toolbar. Clean white,
Apple-inspired minimalism; English primary, Arabic RTL supported.
See `docs/UX_DESIGN_SPEC.md`.

![Graph-first exploration in alpha.7: the Services neighborhood with
contextual AI Help open, running on a real Windows 11 machine
(anonymized screenshot)](docs/images/graph-first-services.jpg)

*Alpha.7 on a real Windows 11 machine (2026-12-14, anonymized): the
Services graph neighborhood — focused entity in the center, direct
neighbors around it — with the contextual AI Help sheet open. Identifiers
and counts are blurred by the owner before publication.*

No screen may ship with fake
functionality: a visible control must do real work or not be shown,
and values come from real collector payloads, never mock data.

## Architecture summary

- **Platform:** Windows 11 x64.
- **Desktop UI:** Tauri 2 shell, React + TypeScript frontend. The frontend
  never calls privileged Windows APIs directly.
- **Backend:** Rust. A Windows Service with a lifecycle independent of the UI
  does collection and storage; a Tauri Native Host bridges the UI to it.
- **IPC:** secure Named Pipes between UI/host and service, with a versioned
  Protocol Buffers contract.
- **Collection:** Windows Native APIs + Event Tracing for Windows (ETW) for
  process/system events; IP Helper + ETW for network state and connections.
- **Storage:** SQLite is the source of truth. DuckDB (analytics) and Parquet
  (historical exports) are later additions, not parallel writers.
- **Shape:** modular monolith, event-driven. **Observation is the default
  mode**; Control (e.g. Windows Filtering Platform policy) is optional and
  requires explicit authorization — see
  [docs/SECURITY_REQUIREMENTS.md](docs/SECURITY_REQUIREMENTS.md).
- **Event model:** every event carries a versioned envelope (identity,
  timestamps, provider, host/entity/process-instance identity, correlation,
  attribution quality, evidence reference). Process instance identity is
  distinct from PID, so PID reuse cannot silently merge two processes.

Full baseline: [docs/ARCHITECTURE_BASELINE.md](docs/ARCHITECTURE_BASELINE.md).

## MVP scope (first implementation slice)

Confirmed 2026-12-13:

1. Rust Windows Service (independent lifecycle, least-privilege identity).
2. Process collector (lifecycle + resource usage) and network collector
   (connections via IP Helper + ETW).
3. SQLite event store as source of truth.
4. Named-pipe IPC with a versioned Protocol Buffers contract.
5. Tauri UI: process graph, connections, and activity timeline per the mockup.

## Deferred workstreams (explicitly not in the MVP)

- Windows Filtering Platform (WFP) network control / firewall policy.
- AI investigation assistant (local/cloud hybrid, read-only tools).
- DuckDB analytics and Parquet historical exports.
- File and registry collectors.
- The remaining screens from the full 15-screen vision (dashboard, ports,
  traffic, file activity, services, activity graph, detections, firewall
  policy, settings/retention, etc.) beyond the MVP graph/connections/timeline.

Deferred means designed-for but not built; see
[docs/IMPLEMENTATION_BACKLOG.md](docs/IMPLEMENTATION_BACKLOG.md) for the
dependency-aware breakdown.

## Build and verification — honest note

Development happens partly on a **Linux build VM, where the Windows Service,
ETW, IP Helper, and WFP cannot run or be verified at all**. Linux/WSL builds
are not proof of Windows correctness.

The verification path is:

1. **GitHub Actions `windows-latest` CI** for building and running automated
   tests on real Windows.
2. **A real Windows 11 machine** for behavioural verification of collection,
   service lifecycle, IPC security, and UI behaviour.

Until code exists and those checks run, no feature should be described as
implemented or tested. See [docs/TEST_STRATEGY.md](docs/TEST_STRATEGY.md) and
[docs/QUALITY_GATES.md](docs/QUALITY_GATES.md).

## Documentation

| Document | Contents |
| --- | --- |
| [docs/PROJECT_CHARTER.md](docs/PROJECT_CHARTER.md) | Purpose, users, scope, success criteria, decisions |
| [docs/ARCHITECTURE_BASELINE.md](docs/ARCHITECTURE_BASELINE.md) | Mandatory architecture and event model |
| [docs/IMPLEMENTATION_BACKLOG.md](docs/IMPLEMENTATION_BACKLOG.md) | Workstreams and dependency-aware tasks |
| [docs/DEPENDENCY_GRAPH.md](docs/DEPENDENCY_GRAPH.md) | Dependency order between workstreams |
| [docs/MODULE_REGISTRY.md](docs/MODULE_REGISTRY.md) | Planned modules and interfaces |
| [docs/CONTRACT_REGISTRY.md](docs/CONTRACT_REGISTRY.md) | IPC, event, and config contracts |
| [docs/TEST_STRATEGY.md](docs/TEST_STRATEGY.md) | Testing approach and required cases |
| [docs/SECURITY_REQUIREMENTS.md](docs/SECURITY_REQUIREMENTS.md) | Security model and hard rules |
| [docs/QUALITY_GATES.md](docs/QUALITY_GATES.md) | Gates every change must pass |
| [docs/EXECUTION_STATE.md](docs/EXECUTION_STATE.md) | Current state and next step |
| [docs/KNOWN_ISSUES.md](docs/KNOWN_ISSUES.md) | Known limitations and gaps |
| [docs/TECHNICAL_REQUIREMENTS.md](docs/TECHNICAL_REQUIREMENTS.md) | Per-project technical requirements |

## License

Apache License 2.0. See the `LICENSE` file in this repository.
