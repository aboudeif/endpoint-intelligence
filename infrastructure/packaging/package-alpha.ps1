# Package the Endpoint Intelligence Windows alpha zip.
# Usage (Windows / windows-latest, after release build):
#   .\infrastructure\packaging\package-alpha.ps1 [-Version 0.1.0-alpha]
#
# Produces:
#   dist\endpoint-intelligence-<version>-windows-x64.zip
#   dist\SHA256SUMS.txt          (hash of the zip, for download checks)
# The zip itself contains the service, installer CLI and desktop exes,
# README-RUN.md, LICENSE, manifest.json and an inner SHA256SUMS.txt
# covering the packaged files. Artifacts are UNSIGNED.
param(
    [string]$Version = "0.1.0-alpha"
)
$ErrorActionPreference = "Stop"
$Root = Resolve-Path (Join-Path $PSScriptRoot "..\..")
Push-Location $Root
try {
    $StageName = "endpoint-intelligence-$Version"
    $Dist = Join-Path $Root "dist"
    $Stage = Join-Path $Dist $StageName
    if (Test-Path $Stage) { Remove-Item $Stage -Recurse -Force }
    New-Item -ItemType Directory -Force -Path $Stage | Out-Null

    $Binaries = @(
        "endpoint-intelligence-service.exe",
        "endpoint-intelligence-installer.exe",
        "endpoint-intelligence-desktop.exe"
    )
    foreach ($exe in $Binaries) {
        $src = Join-Path $Root "target\release\$exe"
        if (-not (Test-Path $src)) { throw "missing release binary: $src" }
        Copy-Item $src $Stage
    }
    Copy-Item "infrastructure\packaging\README-RUN.md" $Stage
    Copy-Item "LICENSE" $Stage

    # Inner checksums + manifest over the packaged files.
    $Files = @()
    $Sums = @()
    foreach ($file in Get-ChildItem $Stage -File | Sort-Object Name) {
        $hash = (Get-FileHash $file.FullName -Algorithm SHA256).Hash.ToLower()
        $Sums += "$hash  $($file.Name)"
        $Files += [ordered]@{
            name       = $file.Name
            sha256     = $hash
            size_bytes = $file.Length
        }
    }
    $Sums | Set-Content (Join-Path $Stage "SHA256SUMS.txt") -Encoding ascii

    $Manifest = [ordered]@{
        schema     = 1
        product    = "Endpoint Intelligence"
        version    = $Version
        platform   = "windows-x64"
        commit     = $env:GITHUB_SHA
        built_at   = [DateTimeOffset]::UtcNow.ToString("o")
        signed     = $false
        notes      = "Unsigned alpha build; see README-RUN.md and infrastructure/signing/README.md"
        files      = $Files
    }
    $Manifest | ConvertTo-Json -Depth 4 |
        Set-Content (Join-Path $Stage "manifest.json") -Encoding utf8

    $ZipName = "endpoint-intelligence-$Version-windows-x64.zip"
    $Zip = Join-Path $Dist $ZipName
    if (Test-Path $Zip) { Remove-Item $Zip -Force }
    Compress-Archive -Path (Join-Path $Stage "*") -DestinationPath $Zip

    $ZipHash = (Get-FileHash $Zip -Algorithm SHA256).Hash.ToLower()
    "$ZipHash  $ZipName" | Set-Content (Join-Path $Dist "SHA256SUMS.txt") -Encoding ascii

    Write-Host "Packaged $Zip"
    Write-Host "SHA256 $ZipHash"
    Write-Host "WARNING: artifacts are unsigned (no code-signing certificate yet)."
}
finally {
    Pop-Location
}
