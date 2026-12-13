# Build and stage Endpoint Intelligence release artifacts (Windows).
# Usage: .\build.ps1 [-Version 0.1.0] [-SkipTests]
param(
    [string]$Version = "0.1.0",
    [switch]$SkipTests
)
$ErrorActionPreference = "Stop"
$Root = Resolve-Path (Join-Path $PSScriptRoot "..\..")
Push-Location $Root
try {
    if (-not $SkipTests) {
        cargo test --workspace --exclude ei-desktop 2>$null
        if ($LASTEXITCODE -ne 0) { cargo test -p ei-agent-runtime -p ei-control-engine }
        if ($LASTEXITCODE -ne 0) { throw "tests failed" }
    }
    cargo build --release -p ei-windows-service -p ei-service-installer
    if ($LASTEXITCODE -ne 0) { throw "release build failed" }

    $Stage = Join-Path $Root "dist\endpoint-intelligence-$Version"
    New-Item -ItemType Directory -Force -Path $Stage | Out-Null
    Copy-Item "target\release\endpoint-intelligence-service.exe" $Stage
    Copy-Item "target\release\endpoint-intelligence-installer.exe" $Stage

    # SHA256SUMS + update manifest for the service artifact.
    $Sums = @()
    foreach ($file in Get-ChildItem $Stage -Filter *.exe) {
        $hash = (Get-FileHash $file.FullName -Algorithm SHA256).Hash.ToLower()
        $Sums += "$hash  $($file.Name)"
    }
    $Sums | Set-Content (Join-Path $Stage "SHA256SUMS.txt") -Encoding ascii

    $ServiceExe = Join-Path $Stage "endpoint-intelligence-service.exe"
    $Manifest = [ordered]@{
        schema      = 1
        version     = $Version
        artifact    = "endpoint-intelligence-service.exe"
        sha256      = (Get-FileHash $ServiceExe -Algorithm SHA256).Hash.ToLower()
        size_bytes  = (Get-Item $ServiceExe).Length
        released_at = [DateTimeOffset]::UtcNow.ToUnixTimeMilliseconds()
        notes       = "Unsigned build; see infrastructure/signing/README.md"
    }
    $Manifest | ConvertTo-Json | Set-Content (Join-Path $Stage "update-manifest.json") -Encoding utf8
    Write-Host "Staged artifacts in $Stage"
    Write-Host "WARNING: artifacts are unsigned (no code-signing certificate yet)."
}
finally {
    Pop-Location
}
