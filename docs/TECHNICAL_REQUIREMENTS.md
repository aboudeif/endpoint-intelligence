# Technical Requirements — Endpoint Intelligence (OSP-2026-006)

Per-project Technical Requirements, following the open-source manager
pattern. §6 compliance is verified in every implementation round and before
any publication (standing rule, 2026-12-08); see `QUALITY_GATES.md` Gate 2.

## Stack constraints

- **Platform:** Windows 11 x64.
- **Backend/service:** Rust. Windows Service with independent lifecycle;
  least-privilege identity (no automatic LocalSystem).
- **Frontend:** Tauri 2 shell, React + TypeScript. The frontend never calls
  privileged Windows APIs directly; all system data flows via Native Host →
  Named Pipes IPC → service.
- **IPC contract:** Protocol Buffers, explicitly versioned and negotiated.
- **Collection:** Windows Native APIs + ETW; network via IP Helper + ETW;
  WFP only in the deferred, explicitly authorized control workstream.
- **Storage:** SQLite source of truth; DuckDB/Parquet later as derived
  layers, never uncontrolled concurrent writers.
- **Shape:** modular monolith, event-driven; Observation default, Control
  optional and authorized.
- **License:** Apache-2.0; dependency licenses must be compatible.
- **Verification:** `windows-latest` CI + real Windows 11 machine. The Linux
  development VM cannot verify Windows behaviour; Linux/WSL builds are not
  proof.

## §6 rules applied to this project

### Centralized config and defaults

- One `config` module defines every configuration value and its default:
  data directory, pipe name, queue bounds, message size/rate limits,
  retention, collector toggles, log levels. Call sites consume typed config;
  they never embed their own defaults.
- Environment-dependent values (paths, pipe names, endpoints, limits) are
  never hardcoded outside the config definition.
- Config is validated at startup; invalid values fail loudly with actionable
  errors — no silent fallback to a different behaviour.

### Named constants with rationale

- No unexplained magic numbers. A numeric literal with meaning (buffer size,
  timeout, threshold, protocol constant) is a named constant whose name or
  adjacent comment states what it is and why that value. Protocol-mandated
  values cite the protocol; tuned values state the tuning basis or are marked
  provisional pending measurement.
- The same rule applies to string literals with semantic weight (provider
  names/GUIDs, event type identifiers): defined once in the owning module,
  referenced everywhere else.

### Data separate from code

- Data tables — provider definitions, event-type registrations, default
  retention policies, future detection rules — live in data/config modules
  or data files, not interleaved with logic.
- Generated code (protobuf) is a build artifact, never hand-edited or
  committed as source of truth; the `.proto` definitions are the source.

### i18n: no hardcoded user-facing strings

- All user-facing strings live in centralized i18n resources, Arabic and
  English, with RTL layout support as a first-class requirement (the mockup
  is Arabic RTL).
- Components reference message keys; they never embed display text. Error
  messages shown to users are localized; internal logs may be English but
  must not leak raw internals to the UI.
- Numbers, dates, and units are formatted per locale through shared
  formatting helpers, not ad-hoc string building.

### Code organization

- Module boundaries per `MODULE_REGISTRY.md` are enforced by crate/package
  structure where practical, not by convention alone.
- Collectors emit observations; ingestion normalizes; entity resolution owns
  identity; storage owns persistence; UI consumes only the IPC contract.
  Cross-boundary shortcuts are defects.
- Event/contract/schema versions are explicit constants in their owning
  modules and registered in `CONTRACT_REGISTRY.md`.

### Testing and honesty

- Tests per `TEST_STRATEGY.md` land with the code they cover; unexecuted
  tests are never reported passing; Windows-only behaviour is verified on
  Windows or reported as unverified.
- No fake functionality: UI surfaces exist only when backed by real data and
  working operations.

## Exceptions

None recorded. If a §6 rule genuinely cannot be met somewhere (e.g. a
platform API demanding a literal), the exception is documented at the site
and in this file with rationale — silent violations are defects.
