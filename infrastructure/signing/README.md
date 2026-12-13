# Code signing

## Current status: unsigned

No code-signing certificate exists for Endpoint Intelligence yet. Release
artifacts are **unsigned**: Windows SmartScreen will warn on first run, and
the update manifest hash proves integrity against the manifest only, not
publisher authenticity. This is stated in the packaging README, the update
manifest notes, and must be stated in any release announcement. Do not
claim signed/trusted status anywhere until this file says otherwise.

## When a certificate exists

1. Obtain an OV/EV code-signing certificate (or Azure Trusted Signing) in
   the publisher's name. Store it in the CI secret store / HSM — never in
   the repository.
2. Sign every shipped `.exe` (and the installer) with SHA-256 and an RFC
   3161 timestamp:

   ```powershell
   signtool sign /fd SHA256 /tr http://timestamp.digicert.com /td SHA256 `
       /a dist\endpoint-intelligence-<version>\endpoint-intelligence-service.exe
   signtool verify /pa /v dist\endpoint-intelligence-<version>\endpoint-intelligence-service.exe
   ```

   (`/a` selects the best certificate from the store; in CI use the
   provider's documented non-interactive flow.)
3. Sign **before** computing `SHA256SUMS.txt` and `update-manifest.json`
   in `build.ps1` — signing changes the bytes.
4. Add a CI gate that fails the release if `signtool verify` fails.
5. Update this file with the certificate subject, issuer, and expiry, and
   remove the "unsigned" warnings from packaging/update docs in the same
   change.
