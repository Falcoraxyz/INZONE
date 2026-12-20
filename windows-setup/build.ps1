# Builds the browser, then the installer that carries it, and puts the result
# in the repository root as INZONE-Setup-<version>.exe.
#
# When INZONE_SIGN_CERT (a .pfx path or a certificate thumbprint) is set, both
# inzone.exe and the installer are signed - the app first, since the installer
# embeds it. See sign.ps1.
$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
$version = "0.1.0"

Push-Location $root
try {
    cargo build --release
    $app = Join-Path $root "target\release\inzone.exe"
    & (Join-Path $PSScriptRoot "sign.ps1") -File $app

    cargo build --release --manifest-path (Join-Path $PSScriptRoot "Cargo.toml")
    $built = Join-Path $PSScriptRoot "target\release\inzone-setup.exe"
    $out = Join-Path $root "INZONE-Setup-$version.exe"
    Copy-Item $built $out -Force
    & (Join-Path $PSScriptRoot "sign.ps1") -File $out
    Write-Host "Installer: $out"
} finally {
    Pop-Location
}
