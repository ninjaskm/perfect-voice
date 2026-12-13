$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
Set-Location $root

function Assert-Contains([string]$Path, [string]$Text) {
    $count = @(Select-String -Path $Path -SimpleMatch $Text).Count
    if ($count -lt 1) { throw "verify: '$Text' not found in $Path" }
}

$version = (Get-Content (Join-Path $root 'VERSION') -Raw).Trim()
if ($version -notmatch '^(\d+)\.(\d{3})$') { throw "verify: VERSION '$version' must look like 0.001" }
$cargoVersion = "$($Matches[1]).0.$([int]$Matches[2])"

Assert-Contains (Join-Path $root 'Cargo.toml') "version = `"$cargoVersion`""
Assert-Contains (Join-Path $root 'README.md') $version
Assert-Contains (Join-Path $root 'CHANGELOG.md') $version
Assert-Contains (Join-Path $root 'LICENSE') 'MIT License'

foreach ($file in @('README.md','CONTEXTO.md','PENDENCIAS.md','CHANGELOG.md','AGENTS.md','Comandos.md','LICENSE','Cargo.toml','build.rs','src\lib.rs','src\main.rs')) {
    if (-not (Test-Path (Join-Path $root $file))) { throw "verify: missing $file" }
}

# Forbidden files must never be tracked by git (local ignored copies are ok).
if (Test-Path (Join-Path $root '.git')) {
    $tracked = git ls-files
    if ($LASTEXITCODE -ne 0) { throw 'verify: git ls-files failed' }
    foreach ($bad in @('.env','keystore','.jks')) {
        if ($tracked | Where-Object { $_ -like "*$bad*" }) { throw "verify: forbidden tracked file matching $bad" }
    }
}

Write-Host "PERFECT_VOICE_VERIFY_OK $version"
