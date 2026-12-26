$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
Set-Location $root

$exe = Join-Path $root 'target\release\perfect-voice.exe'
if (-not (Test-Path $exe)) {
    throw 'target\release\perfect-voice.exe not found. Run .\scripts\build.ps1 first.'
}
if (Test-Path (Join-Path $root 'src\shell\pipeline\weights-music.rnn')) {
    Write-Warning 'Personal music model present: this installer embeds it. Local test only, never publish this build.'
}

$iscc = $null
$cmd = Get-Command iscc -ErrorAction SilentlyContinue
if ($cmd) { $iscc = $cmd.Source }
if (-not $iscc) {
    $candidate = Join-Path ${env:ProgramFiles(x86)} 'Inno Setup 6\ISCC.exe'
    if (Test-Path $candidate) { $iscc = $candidate }
}
if (-not $iscc) {
    throw 'Inno Setup 6 not found. Install it with: winget install JRSoftware.InnoSetup'
}

$version = (Get-Content (Join-Path $root 'VERSION') -Raw).Trim()
& $iscc "/DAppVersion=$version" (Join-Path $root 'installer\perfect-voice.iss')
if ($LASTEXITCODE -ne 0) { throw "ISCC failed with exit code $LASTEXITCODE" }

$setup = Join-Path $root "dist\PerfectVoice-Setup-$version.exe"
if (-not (Test-Path $setup)) { throw "installer not found after ISCC: $setup" }
$hash = (Get-FileHash $setup -Algorithm SHA256).Hash
Write-Host "artifact: $setup"
Write-Host "version: $version"
Write-Host "sha256: $hash"
Write-Host "PERFECT_VOICE_INSTALLER_OK $version"
