# Technical Debt — Endpoint Intelligence

Deliberate shortcuts and known structural compromises, recorded when they
are taken — not discovered later. An entry is removed only when the debt is
paid and verified. At Phase 0 there is no code, so there is no code debt;
the entries below are the structural risks accepted by the current plan.

## Accepted structural risks

- **Verification asymmetry.** Development happens on a Linux VM where the
  Windows Service, ETW, IP Helper, and WFP cannot run. Until
  `windows-latest` CI and real-machine checks are routine, Windows-specific
  code will be written ahead of its verification. Mitigation: CI gates from
  the first code commit (`QUALITY_GATES.md` Gate 1); human Windows checks
  recorded per round. Debt is paid down only when that loop is proven, not
  when CI first turns green.
- **Service identity undecided.** Least-privilege identity vs. the
  privileges ETW/IP Helper actually require is an open experiment
  (`KNOWN_ISSUES.md`). Any scaffolding written before that experiment may
  need rework around install, ACLs, and provider access. Do not paper over
  this by defaulting to LocalSystem.
- **Retention and size caps undecided.** Storage schema work in round 1 must
  keep retention policy in centralized config with no hardcoded defaults
  baked into migrations, or the eventual decision becomes a migration debt.
- **Contract-first risk.** The IPC protobuf v1 and event envelope are
  designed before any collector exists. Expect at least one versioned
  revision once real ETW/IP Helper payloads land; the versioning discipline
  in `CONTRACT_REGISTRY.md` exists so that revision is cheap, not so it
  never happens.

## Rules

- Every shortcut taken in implementation gets an entry here in the same
  change, with the reason and the condition that would repay it.
- Debt that affects security, attribution correctness, or data integrity is
  not acceptable debt: it blocks the change instead
  (`SECURITY_REQUIREMENTS.md`, `QUALITY_GATES.md` Gates 4 and 6).
