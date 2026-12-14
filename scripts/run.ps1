$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
Set-Location $root
if (-not (Get-Command cargo -ErrorAction SilentlyContinue)) { throw 'cargo not found. Install Rust from https://rustup.rs/ (stable, MSVC toolchain).' }
cargo run --release -- @args
if ($LASTEXITCODE -ne 0) { throw "cargo run failed with exit code $LASTEXITCODE" }
Write-Host 'PERFECT_VOICE_RUN_OK'
