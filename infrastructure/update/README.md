# Update mechanism

## Design

- Updates are **never silent and never forced** (plan §25). The app may
  check for a newer manifest and offer the update; applying it is an
  explicit user action.
- A release publishes `update-manifest.json` next to the artifacts (see
  `infrastructure/packaging/build.ps1`).
- Before anything is installed, the downloaded artifact is verified
  against the manifest by `ei_agent_runtime::update`
  (`parse_manifest` + `verify_artifact` + `is_newer`): schema version,
  strict `MAJOR.MINOR.PATCH` ordering (downgrades refused), plain artifact
  file name (no path traversal), exact size, and SHA-256.
- Applying an update = stop service → replace binaries → start service,
  via the installer CLI with explicit confirmation; the previous binaries
  are kept until the new service reports healthy, so a failed update can
  roll back by restoring them.
- **Authenticity limitation (honest):** until code signing exists
  (`infrastructure/signing/README.md`), the manifest hash proves the
  artifact matches the manifest, not that the publisher produced it. The
  manifest must therefore be fetched over HTTPS from the project's release
  page, and the UI must not claim publisher verification.

## Manifest format (schema 1)

```json
{
  "schema": 1,
  "version": "0.2.0",
  "artifact": "endpoint-intelligence-service.exe",
  "sha256": "<64 lowercase hex chars>",
  "size_bytes": 1234567,
  "released_at": 1765000000000,
  "notes": "human-readable release notes"
}
```

Field rules are enforced by the verifier and unit-tested in
`crates/agent-runtime/src/update.rs`. Changing the format requires bumping
`schema` and updating the verifier in the same change.
