# Move to another sarvam-sdk release.
#   ./scripts/upgrade-sdk.ps1 0.2.0
# Read the SDK's CHANGELOG.md "Upgrading" notes for that version first.
param([Parameter(Mandatory)][ValidatePattern('^\d+\.\d+\.\d+$')][string]$Version)
$ErrorActionPreference = 'Stop'
Set-Location (Split-Path $PSScriptRoot -Parent)
if (Test-Path .cargo/config.toml) { throw 'Unlink first: ./scripts/link-local.ps1 -Unlink' }

$toml = Get-Content Cargo.toml -Raw
$new = [regex]::Replace($toml, '(sarvam-sdk", tag = )"v[^"]+"', "`${1}""v$Version""")
if ($new -eq $toml) { throw "No sarvam-sdk tag found in Cargo.toml, or it is already v$Version." }
Set-Content Cargo.toml $new -NoNewline

cargo update -p sarvam-sdk -p sarvam-agent-kit -p sarvam-mock
if ($LASTEXITCODE) { throw "cargo update failed. Does https://github.com/soorajshaji/sarvam-sdk have the tag v$Version?" }
cargo check --workspace --all-targets
if ($LASTEXITCODE) { throw 'The new SDK needs code changes; see its CHANGELOG.md.' }
"Now on sarvam-sdk v$Version. Run the tests, then commit Cargo.toml and Cargo.lock."
