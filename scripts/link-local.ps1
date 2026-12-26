# Use a local sarvam-sdk checkout instead of the pinned release, to change both at once.
#   ./scripts/link-local.ps1              # uses ../sarvam-sdk
#   ./scripts/link-local.ps1 -Unlink      # back to the release in Cargo.toml
# Writes .cargo/config.toml, which git ignores, so a link is never committed.
param([string]$Sdk = '../sarvam-sdk', [switch]$Unlink)
$ErrorActionPreference = 'Stop'
Set-Location (Split-Path $PSScriptRoot -Parent)
$cfg = '.cargo/config.toml'

if ($Unlink) {
    Remove-Item $cfg -ErrorAction SilentlyContinue
    cargo update -p sarvam-sdk -p sarvam-agent-kit -p sarvam-mock
    'Using the released SDK again.'
    return
}

$path = (Resolve-Path $Sdk).Path.Replace('\', '/')
if (-not (Test-Path "$path/crates/sarvam-sdk/Cargo.toml")) { throw "$path is not a sarvam-sdk checkout" }
New-Item -ItemType Directory -Force .cargo | Out-Null
@"
# Written by scripts/link-local.ps1. Remove with: ./scripts/link-local.ps1 -Unlink
[patch."https://github.com/soorajshaji/sarvam-sdk"]
sarvam-sdk = { path = "$path/crates/sarvam-sdk" }
sarvam-agent-kit = { path = "$path/crates/sarvam-agent-kit" }
sarvam-mock = { path = "$path/crates/dev/sarvam-mock" }
"@ | Set-Content $cfg
"Linked to $path. Cargo.lock will change while linked; scripts/release.ps1 refuses to run until you unlink."
