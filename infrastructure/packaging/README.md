# Packaging

Endpoint Intelligence ships as a Windows 11 x64 package containing:

| Artifact | Source | Notes |
| --- | --- | --- |
| `endpoint-intelligence-service.exe` | `crates/windows-service` | Windows Service + console mode |
| `endpoint-intelligence-installer.exe` | `apps/service-installer` | install/uninstall/start/stop/status CLI |
| Desktop app (Tauri) | `apps/desktop` | separate workstream |
| `config.example.toml` | generated from `ei-configuration` defaults | copy to the data dir and edit |

## Build

On Windows (or `windows-latest` CI):

```powershell
.\infrastructure\packaging\build.ps1            # release build + stage artifacts
.\infrastructure\packaging\build.ps1 -Version 0.1.0
```

The script builds the service and installer in release mode, stages them
under `dist\endpoint-intelligence-<version>\`, writes `SHA256SUMS.txt`, and
emits an update manifest (`update-manifest.json`, format in
`infrastructure/update/README.md`) whose hash/size the in-app verifier
(`ei-agent-runtime::update`) checks before any update is applied.

## Honest status

- Artifacts are **unsigned** until a code-signing certificate exists; see
  `infrastructure/signing/README.md`. Windows SmartScreen will warn.
- The MSI/NSIS installer is a skeleton (`infrastructure/installer/`); the
  supported install path today is the installer CLI with explicit `--yes`.
- The service registers under the configured account (default
  `NT AUTHORITY\LocalService`), auto-start, restart-on-failure with
  backoff. It never silently uses LocalSystem.
