# Installer

## Supported path today: installer CLI

```powershell
# Elevated PowerShell. --yes is the explicit confirmation (plan §25);
# without it the installer refuses before touching the system.
.\endpoint-intelligence-installer.exe install --yes
.\endpoint-intelligence-installer.exe start --yes
.\endpoint-intelligence-installer.exe status
.\endpoint-intelligence-installer.exe stop --yes
.\endpoint-intelligence-installer.exe uninstall --yes
```

The service registers as `EndpointIntelligence`, auto-start,
restart-on-failure with backoff, running as the configured account
(default `NT AUTHORITY\LocalService` — never LocalSystem silently).
Configuration is read from `--config PATH`, `EI_*` environment overrides,
or defaults (see `ei-configuration`).

## Skeleton: WiX MSI

`endpoint-intelligence.wxs` is a starting skeleton for a future MSI. It is
**not built or tested yet** (no WiX toolchain in the current pipeline) and
must not be shipped until it is built on Windows, installs/uninstalls
cleanly on a clean Windows 11 VM, and preserves the same guarantees as the
CLI (least-privilege account, explicit confirmation, clean removal).
