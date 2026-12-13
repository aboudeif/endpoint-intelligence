# Known Issues & Limitations — Endpoint Intelligence

Recorded honestly from Phase 0. Items are removed only when resolved and
verified, not when work merely starts.

## Verification gap (structural)

- **Linux development VM:** the Windows Service, ETW, IP Helper, and WFP
  cannot run or be verified on the build VM. All Windows-behaviour claims are
  design intent until proven via GitHub Actions `windows-latest` CI and a
  real Windows 11 machine. Linux/WSL builds are not proof of Windows
  correctness. This gap affects every workstream and is the project's
  largest standing risk.
- CI (`windows-latest`) proves build and automated tests, not real-machine
  behaviour: service ACLs under real user accounts, ETW provider quirks,
  driver/filter interactions, and UI feel still need human checks on
  physical Windows hardware.

## Platform behaviour uncertainties (to resolve by experiment)

- **ETW permission variability:** which ETW sessions/providers are accessible
  to a least-privilege service identity (vs. requiring elevation or specific
  group membership) is not yet established. The service identity model
  depends on this; assuming LocalSystem to dodge the question is explicitly
  disallowed (`SECURITY_REQUIREMENTS.md`).
- **Attribution incompleteness:** connection→process attribution and
  short-lived process/connection capture have inherent limits depending on
  provider and timing. The design records attribution quality and loss, but
  completeness can never be claimed absolutely; UI copy must reflect that.
- **Event loss under load:** ETW buffers can overflow on busy machines.
  Loss accounting is designed in, but acceptable loss rates and buffer
  sizing are unknown until measured on real workloads — no numbers are
  claimed in advance.

## Scope limitations (by decision, 2026-12-13)

- **Deferred workstreams are absent, not partial:** WFP network control, AI
  assistant, DuckDB/Parquet analytics/exports, file/registry collectors, and
  the non-MVP screens (dashboard, ports, traffic, file activity, services,
  activity graph, detections, firewall policy, settings/retention) do not
  exist until their workstreams land. The UI must not placeholder them.
- **Windows 11 x64 only** in the baseline; no other OS/architecture is
  promised.
- **Single endpoint:** no fleet/multi-machine management.
- **Not an antivirus/EDR:** no malware-detection claims; future detection
  rules are inspectable heuristics over observed events, nothing more.

## Open decisions (see PROJECT_CHARTER.md)

- Service identity model; retention defaults and size caps; code signing and
  installer technology; AI consent flow (deferred). Each blocks its dependent
  workstream until decided.

## Documentation-state note

- At Phase 0 there is no code, so there are no code defects to list. This
  file will accumulate real issues from implementation round 1 onward;
  an empty defect list before code exists is accurate, not an oversight.
