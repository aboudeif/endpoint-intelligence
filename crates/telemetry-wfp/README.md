# ei-telemetry-wfp

User-mode WFP observation (plan §6.3): engine open + net-event
subscription, **off by default** (`wfp_observation_enabled`).

- The `Win32_NetworkManagement_WindowsFilteringPlatform` bindings are not
  in the root workspace feature list; this crate enables them via feature
  union in its own `Cargo.toml`, so the root manifest is untouched.
- Observation only. Adding/removing filters is control and lives in
  `ei-control-engine` behind authorization + approval.
- Limitation: WFP net events only exist for audited traffic (drop/allow
  auditing depends on system policy and filter configuration). An empty
  stream means "no audited events", not "no traffic".
- Non-Windows: honest `Unavailable`; disabled: `Disabled` health, no events.
