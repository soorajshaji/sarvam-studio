# Builds the chat page and the sarvam-studio server, and copies the server
# next to the Studio app as its Tauri sidecar.
#   ./scripts/build-sidecar.ps1            # release
#   ./scripts/build-sidecar.ps1 -Debug
param([switch]$Debug)
$ErrorActionPreference = 'Stop'
Set-Location (Split-Path $PSScriptRoot -Parent)

pnpm --filter studio-chat build
if ($LASTEXITCODE) { throw 'chat page build failed' }
$profile = if ($Debug) { 'debug' } else { 'release' }
$cargoArgs = @('build', '-p', 'sarvam-studio-server') + $(if ($Debug) { @() } else { @('--release') })
cargo @cargoArgs
if ($LASTEXITCODE) { throw 'sarvam-studio build failed' }

$triple = (rustc -vV | Select-String '^host: (.+)$').Matches[0].Groups[1].Value
$ext = if ($IsWindows -or $env:OS -eq 'Windows_NT') { '.exe' } else { '' }
New-Item -ItemType Directory -Force apps/studio/src-tauri/binaries | Out-Null
Copy-Item "target/$profile/sarvam-studio$ext" "apps/studio/src-tauri/binaries/sarvam-studio-$triple$ext" -Force
"sidecar: sarvam-studio-$triple$ext ($profile)"
