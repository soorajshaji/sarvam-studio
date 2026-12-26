# Builds the static Linux `sarvam-studio` binaries (amd64 and arm64) that exported images carry.
# Needs: rustup targets x86_64/aarch64-unknown-linux-musl, cargo-zigbuild, and zig on PATH
#   rustup target add x86_64-unknown-linux-musl aarch64-unknown-linux-musl
#   cargo install cargo-zigbuild      (zig: https://ziglang.org/download/)
# Output: dist-linux/sarvam-studio-linux-amd64 and dist-linux/sarvam-studio-linux-arm64
param([ValidateSet('both', 'amd64', 'arm64')][string]$Arch = 'both')
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot -Parent
Set-Location $root
$env:CARGO_PROFILE_RELEASE_STRIP = 'true'
$targets = @{ amd64 = 'x86_64-unknown-linux-musl'; arm64 = 'aarch64-unknown-linux-musl' }
New-Item -ItemType Directory -Force dist-linux | Out-Null
foreach ($a in $targets.Keys) {
    if ($Arch -ne 'both' -and $Arch -ne $a) { continue }
    $t = $targets[$a]
    cargo zigbuild -p sarvam-studio-server --release --target $t
    if ($LASTEXITCODE) { throw "build for $t failed" }
    Copy-Item "target/$t/release/sarvam-studio" "dist-linux/sarvam-studio-linux-$a" -Force
    "built dist-linux/sarvam-studio-linux-$a"
}
