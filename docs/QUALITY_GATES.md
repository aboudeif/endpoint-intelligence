# Quality Gates — Endpoint Intelligence

Gates every change must pass before it is reported as done. A gate that could
not run is reported as not run, with the reason — never implied green.

## Gate 1 — Build & tests on Windows

- Build succeeds and the automated test suite passes on GitHub Actions
  **`windows-latest`** CI.
- Behaviour CI cannot prove (service install under real ACLs, ETW provider
  behaviour, UI interaction, WFP when it lands) is verified on a real
  Windows 11 machine and recorded as a human check with date and result.
- Linux/WSL results may supplement but never substitute: the Linux
  development VM cannot run the Windows Service, ETW, IP Helper, or WFP.

## Gate 2 — Technical Requirements §6 compliance

Verified as part of every implementation round and before any publication
(standing rule, 2026-12-08). Applied to this project in
`TECHNICAL_REQUIREMENTS.md`:

- No unexplained magic numbers — numeric literals with meaning are named
  constants with rationale, or config values.
- No hardcoded environment-dependent values (paths, pipe names, limits,
  endpoints) at call sites.
- Centralized config/defaults: one definition site per default.
- Data separate from code: rule definitions, defaults tables, and similar
  data live in data/config modules, not embedded in logic.
- No hardcoded user-facing strings: all UI text goes through centralized
  i18n resources (Arabic RTL + English).

## Gate 3 — Honest reporting

- Status claims match evidence: implemented vs. planned vs. deferred are
  never blurred; unexecuted tests are never reported passing; mockup values
  are never presented as captured data.
- Known limitations and failed checks are reported in the same message as
  successes, and recorded in `KNOWN_ISSUES.md`.
- Documentation is updated in the same change as the code it describes
  (module/contract registries, execution state, backlog status).

## Gate 4 — Security review

- Changes touching privilege, IPC, authorization, control, AI tooling, or
  data handling are checked against `SECURITY_REQUIREMENTS.md` explicitly:
  least privilege preserved, scopes separated, input validated, audit
  complete, no silent firewall changes, AI boundaries intact.
- New dependencies: stated reason, license compatible with Apache-2.0
  distribution, audit clean in CI.

## Gate 5 — No fake functionality

- Every visible UI control works on real data. Screens/panels for deferred
  workstreams (files, investigation, control, AI, detections) are absent
  until their backend exists — not placeholdered.
- Empty, loading, disconnected, and permission-denied states are explicit UI
  states, not blank screens.

## Gate 6 — Data-integrity invariants

- PID-reuse safety, attribution-quality propagation, and data-loss accounting
  have passing tests for any change touching collectors, ingestion, entity
  resolution, or storage (see `TEST_STRATEGY.md` required cases).
- Schema/contract changes are versioned with migrations; stored history is
  never silently discarded by an upgrade.

## Gate 7 — Accessibility & i18n

- Arabic RTL layout is verified visually (not assumed from CSS), English LTR
  likewise; strings come from i18n resources in both languages — no
  untranslated hardcoded fallbacks in shipped UI.
- Keyboard navigation and focus visibility for primary flows; colour is never
  the only carrier of status meaning (process state, attribution quality,
  loss indicators).

## Publication gate

Before any release/tag: Gates 1–7 pass, `EXECUTION_STATE.md` and
`KNOWN_ISSUES.md` reflect reality, README status section is accurate, and
human Windows checks for the release scope are recorded. No release claims
features from deferred workstreams.
