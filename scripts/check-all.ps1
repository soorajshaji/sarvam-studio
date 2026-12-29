# Rebuild everything from your current files and run every check CI runs. Changes nothing in git.
#   ./scripts/check-all.ps1
#   ./scripts/check-all.ps1 -Stop        # close a running Studio app and server first
#   ./scripts/check-all.ps1 -Jobs 4      # more parallel Rust builds (default 2, which suits a PC with little memory)
#   ./scripts/check-all.ps1 -Install     # pnpm install first, after package.json or Cargo.toml changed
param([int]$Jobs = 2, [switch]$Install, [switch]$Stop)
$ErrorActionPreference = 'Stop'
Set-Location (Split-Path $PSScriptRoot -Parent)
# Windows can't replace a program that is running, so the build would fail halfway.
$running = @(Get-Process -Name 'sarvam-studio', 'sarvam-studio-app' -ErrorAction SilentlyContinue)
if ($running) {
    if (-not $Stop) {
        "Sarvam Studio is running ($(($running | ForEach-Object { "$($_.ProcessName) $($_.Id)" }) -join ', '))."
        'Close the app, or run this again with -Stop, so the new build can replace it.'
        exit 1
    }
    $running | Stop-Process -Force
    Start-Sleep -Seconds 2
}
$failed = @()
function Step([string]$name, [scriptblock]$run) {
    "`n== $name"
    try {
        & $run
        $ok = -not $LASTEXITCODE
    } catch {
        $_.Exception.Message
        $ok = $false
    }
    if (-not $ok) {
        $script:failed += $name
        "FAILED: $name"
    }
}
if ($Install) { Step 'pnpm install' { pnpm install } }
Step 'chat page and server' { ./scripts/build-sidecar.ps1 -Debug }
Step 'clippy' { cargo clippy -j $Jobs --workspace --all-targets -- -D warnings }
Step 'Rust tests' { cargo test -j $Jobs --workspace }
Step 'JS tests' { pnpm -r test }
Step 'npm package build' { pnpm --filter sarvam-studio build }
"`n----"
if ($failed) {
    "Failed: $($failed -join ', ')"
    exit 1
}
'All checks passed. Start the app with: cd apps/studio; pnpm tauri dev'
