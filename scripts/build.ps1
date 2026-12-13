$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
Set-Location $root
if (-not (Get-Command cargo -ErrorAction SilentlyContinue)) { throw 'cargo not found. Install Rust from https://rustup.rs/ (stable, MSVC toolchain).' }
& (Join-Path $PSScriptRoot 'verify.ps1')
cargo build --release
if ($LASTEXITCODE -ne 0) { throw "cargo build failed with exit code $LASTEXITCODE" }
$version = (Get-Content (Join-Path $root 'VERSION') -Raw).Trim()
$exe = Join-Path $root 'target\release\perfect-voice.exe'
if (-not (Test-Path $exe)) { throw "release exe not found: $exe" }
$hash = (Get-FileHash $exe -Algorithm SHA256).Hash
Write-Host "artifact: $exe"
Write-Host "version: $version"
Write-Host "sha256: $hash"
Write-Host "PERFECT_VOICE_BUILD_OK $version"
