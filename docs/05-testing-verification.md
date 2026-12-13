# 05 — Testing & verification

## What is proven where

| Layer | Evidence | Where |
|---|---|---|
| Pure logic (envelope, config, storage, ingestion, graph, correlation, IPC framing/auth, detection, investigation, AI redaction/tools, control state machine, update verifier) | Rust unit/contract tests | Linux + windows-latest CI |
| Windows API code (ETW, IP Helper, WFP, SCM, named pipes, registry, Sysmon) | `cargo check --target x86_64-pc-windows-msvc` + windows-latest CI build/test | Compile proof only |
| Frontend (layout, i18n parity, prompt builder, formatting, timeline) | Vitest + typecheck + Vite build | Linux + windows-latest CI |
| Real collection behaviour | **Not yet proven** | Abdullah's Windows 11 machine (checklist below) |

CI (`.github/workflows/ci.yml`, windows-latest): `cargo fmt --check`,
`cargo clippy --workspace --all-targets -D warnings`, `cargo test
--workspace`, frontend typecheck/test/build.

Performance: analytics load helper covers 100/1k/5k/50k-event shapes
(`#[ignore]` perf test in `ei-analytics-duckdb`); plan §17 targets
(CPU <3%, RAM <200 MB, UI latency <1 s) are initial targets to measure on
reference hardware, not guarantees. DuckDB bundled compile is slow on
first build (tens of minutes on shared CPU); CI caches it.

## Manual verification checklist (Abdullah's Windows 11 machine)

Nothing below installs or changes anything without your explicit approval
(plan §25). Prefer an isolated Windows VM for privileged steps.

1. Build: `cargo build --release -p ei-windows-service -p ei-service-installer`
   and `npm ci && npm run desktop:build`; build the Tauri app with
   `cargo tauri build` (or run `cargo tauri dev`).
2. Console mode first (no install): run the service binary in console
   mode as your user; confirm logs, SQLite creation, collector health.
3. Start the desktop app; confirm Live status, process topology with real
   parent/child edges, connections attributed to processes, timeline
   events appearing, Arabic RTL toggle, search/filter, details panel.
4. Spawn/kill a process (e.g. notepad) and confirm start/exit events and
   PID-reuse safety over time; open/close a network connection and
   confirm attribution quality labels.
5. Check ETW health: lost events/buffers counters; note permission
   errors if the account lacks rights (document which account worked).
6. Service install (only with your approval): installer CLI with `--yes`,
   verify account is LocalService (not LocalSystem), recovery actions,
   UI reconnect after service restart, event continuity while UI closed.
7. Optional, each behind its config flag + approval: WFP observation,
   Sysmon adapter (if Sysmon installed), packet capture (pktmon),
   local AI endpoint (Ollama), control policy apply + rollback in a VM.
8. Report back: screenshots vs mockup 02, collector health values, any
   permission failures, CPU/RAM of the agent at Standard profile.

## Known test gaps

No Windows integration/e2e execution yet; Tauri shell compile-verified in
CI only; AI adapters untested against a live model endpoint; installer
(WiX skeleton) not built; load targets not measured on reference hardware.
