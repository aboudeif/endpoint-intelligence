# Endpoint Intelligence — Desktop UI

Tauri 2 + React + TypeScript workspace implementing the ribbon UI from
`docs/mockups/02-main-workspace.png` (English) with Arabic RTL support
(mockup 01): topology canvas, details panel, timeline dock, AI Insights,
and Home / Processes / Network / Files / Services / Resources / Timeline /
Investigation / AI Assistant / Control sections.

## Data path (no placeholder data)

The frontend never accesses privileged Windows APIs. It invokes three Tauri
commands implemented in `src-tauri/src/lib.rs`:

- `get_status()` — typed wrapper over the `status` query.
- `query(kind, params)` — generic service query (`status`, `topology`,
  `process_details`, `timeline`, `connections`, `files`, `registry`,
  `services`, `resources`, `detections`, `investigations`, `ai_status`,
  `policies`, `search`; `ai_ask` is forwarded as a control action).
- `control(action, params, approval)` — control actions; the UI only sets
  `approval` after an explicit confirm dialog (plan §25).

The shell speaks the `ei-ipc-server` contract (length-prefixed protobuf
envelopes, handshake first) to the Windows Service named pipe from
`ei-configuration` (default `\\.\pipe\endpoint-intelligence`, override with
`EI_PIPE_NAME`). On non-Windows builds, in browser dev mode, or when the
pipe is unreachable, every command returns
`{ ok: false, error: "service_unavailable", message }` and the UI shows an
explicit connection-state banner with empty panels — never fabricated rows.

## Develop

From the repository root (npm workspace):

```sh
npm install
npm run desktop:dev        # Vite UI only; shows the service-unavailable state
npm run desktop:typecheck
npm run desktop:test       # vitest: layout, i18n parity, formatting, prompt builder
npm run desktop:build      # tsc + vite production build
```

The full desktop app (`cargo tauri dev` / `cargo tauri build` in
`src-tauri/`) targets Windows 11, where the service pipe exists.

## Conventions (Technical Requirements §6)

- All user-facing strings live in `src/i18n.ts` (English + Arabic, key
  parity enforced by tests); components reference keys only.
- Layout/color/risk constants live in `src/theme.ts`; polling and other
  tunables in `src/constants.ts`; payload types in `src/types.ts`.
- The topology layout algorithm (`src/layout.ts`) and AI prompt builder
  (`src/prompt.ts`) are pure and unit-tested.
