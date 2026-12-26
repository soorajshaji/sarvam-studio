# Cut a release: set the version everywhere, run the checks, commit and tag. Never pushes.
#   ./scripts/release.ps1 0.2.0
# Then: git push origin main v0.2.0   (the release workflow builds the binaries and the npm package)
param([Parameter(Mandatory)][ValidatePattern('^\d+\.\d+\.\d+$')][string]$Version)
$ErrorActionPreference = 'Stop'
Set-Location (Split-Path $PSScriptRoot -Parent)

if (Test-Path .cargo/config.toml) { throw 'A local SDK is linked. Unlink first: ./scripts/link-local.ps1 -Unlink' }
if (git status --porcelain) { throw 'Commit or stash your changes first.' }
if (git tag --list "v$Version") { throw "v$Version already exists." }
if (-not (Select-String -Path CHANGELOG.md -Pattern "^## \[$([regex]::Escape($Version))\]" -Quiet)) {
    throw "Add a '## [$Version]' section to CHANGELOG.md first."
}

# Cargo.toml is the source; every other manifest gets the same number.
$toml = Get-Content Cargo.toml -Raw
Set-Content Cargo.toml ([regex]::Replace($toml, '(?m)^(version\s*=\s*)"[^"]+"', "`${1}""$Version""", 1)) -NoNewline
foreach ($f in 'package.json', 'packages/studio-ui/package.json', 'packages/studio-chat/package.json', 'apps/studio/package.json', 'apps/studio/src-tauri/tauri.conf.json') {
    $t = Get-Content $f -Raw
    Set-Content $f ([regex]::Replace($t, '"version":\s*"[^"]+"', """version"": ""$Version""", 1)) -NoNewline
}
(Get-Content CHANGELOG.md -Raw).Replace("## [$Version] - unreleased", "## [$Version] - $(Get-Date -Format yyyy-MM-dd)") | Set-Content CHANGELOG.md -NoNewline

./scripts/build-sidecar.ps1 -Debug
cargo test --workspace
if ($LASTEXITCODE) { throw 'Rust tests failed; nothing was committed.' }
pnpm -r test
if ($LASTEXITCODE) { throw 'UI tests failed; nothing was committed.' }
pnpm --filter sarvam-studio build
if ($LASTEXITCODE) { throw 'The package build failed; nothing was committed.' }

git add -A
if (git status --porcelain) {
    git commit -q -m "Release v$Version"
    if ($LASTEXITCODE) { throw 'git commit failed.' }
}
git tag -a "v$Version" -m "v$Version"
if ($LASTEXITCODE) { throw 'git tag failed.' }
"Tagged v$Version. Push with: git push origin main v$Version"
