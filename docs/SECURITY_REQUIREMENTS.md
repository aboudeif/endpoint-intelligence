# Security Requirements — Endpoint Intelligence

Endpoint Intelligence observes sensitive system behaviour and may one day
control network policy. These requirements are hard rules, not aspirations.
No code exists yet; implementation must conform from the first commit, and
security tests (see `TEST_STRATEGY.md`) must prove the boundaries.

## Privilege model

- **Least privilege:** the Windows Service runs with the minimum identity and
  privileges its collection actually requires. **No automatic LocalSystem.**
  Every requested privilege is justified in writing by a concrete need,
  established by experiment on real Windows where behaviour is uncertain
  (e.g. ETW session permissions).
- **Privileged-operation separation:** observation (collect/store/query) and
  control (change system state) are separate code paths, separate IPC
  authorization scopes, and — where the platform allows — separate privilege
  contexts. A bug or compromise in the read path must not yield control.
- The Tauri frontend and Native Host run unprivileged as the user and never
  call privileged Windows APIs directly.

## IPC security

- Named Pipes are created with an ACL restricted to authorized local
  principals; never world-accessible, never default-ACL by accident.
- Every connection is **authenticated** (client identity established, not
  assumed from the pipe name) and every operation **authorized** against its
  scope (read vs. privileged/control).
- All IPC input is **validated as untrusted**: size limits, field ranges,
  enum values, rate limits — from centralized config, enforced in the
  service regardless of client.
- Errors returned to clients are structured and minimal; no internal paths,
  stack traces, or telemetry leak through error messages.

## Data protection

- Telemetry (process, network, later file/registry activity) is sensitive
  personal data about the machine's user. It is stored locally under ACLs
  that restrict access to the service identity and authorized users; the
  database file is never world-readable and never committed to git
  (`.gitignore` covers DB artifacts).
- No telemetry leaves the machine by default. Any future export or cloud
  feature is explicit, user-initiated, and scoped.
- Retention limits bound how much history accumulates; deletion actually
  deletes (including derived analytics/exports when they exist).

## Control actions (deferred WFP workstream — rules bind now)

- Control mode is **opt-in**; installing or opening the app never enables it.
- Every control action requires **explicit authorization** — per action or
  per clearly-scoped, user-approved policy — and is **audit-logged** with
  who/what/when/result.
- **Never silently alter Windows Firewall.** Interaction with existing
  firewall state is explicit, visible, and reversible; the platform does not
  fight or bypass the user's existing policy behind their back.
- Every applied change supports **rollback**, and an **emergency recovery**
  path restores prior network state even if the service fails mid-apply.
  A control feature without tested rollback does not ship.

## AI boundaries (deferred AI workstream — rules bind now)

- AI investigation tools are **read-only by construction**: the tool surface
  contains no shell execution, no SQL mutation, and no firewall/policy
  modification capability. This is enforced by the interface, not by prompt
  instructions.
- AI never executes shell commands, never runs SQL mutations, and never
  modifies firewall policy — alone or as a step in a chain. Suggested
  actions are presented to the user, who decides and acts through the normal
  authorized paths.
- **Cloud AI receives no raw telemetry without explicit consent.** Consent is
  specific (what data, to whom, for what), revocable, and off by default.
  Local-only operation must remain fully functional.
- AI output is labelled as generated analysis with its evidence references;
  it is never presented as observed fact.

## Audit

- Security-relevant events are audit-logged: service lifecycle, IPC
  authentication/authorization decisions (including denials), config changes,
  control actions and rollbacks, consent grants/revocations.
- Audit records use the same integrity expectations as telemetry: append-only
  from the application's perspective, tamper-evident where feasible, and
  never silently discarded.

## Supply chain & build

- Dependencies are pinned and audited in CI; new dependencies need a stated
  reason (see `QUALITY_GATES.md`).
- Release artifacts are built in CI from tagged source; signing is part of
  the deferred packaging workstream and its absence is stated honestly until
  then.
- No secrets in the repository, config samples, or logs.

## Verification honesty

Security claims about Windows ACLs, service identity, ETW permissions, and
WFP behaviour can only be verified on real Windows (`windows-latest` CI + a
physical Windows 11 machine). Design intent in this document is not evidence;
each requirement needs a corresponding test or checklist item before it is
described as met.
