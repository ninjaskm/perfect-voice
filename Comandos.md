# Comandos — Perfect Voice

Real path on Matheus's PC: `C:\Users\teteu\Desktop\perfect-voice`

Prerequisite: Rust stable with the MSVC toolchain (https://rustup.rs/)
and Visual Studio Build Tools with the C++ workload (without its
`link.exe`, `cargo test` fails). To install Build Tools:

```powershell
winget install --id Microsoft.VisualStudio.2022.BuildTools -e --source winget --accept-source-agreements --accept-package-agreements --override "--passive --wait --norestart --add Microsoft.VisualStudio.Workload.VCTools --includeRecommended"
```

The `.ps1` scripts are unsigned, so the commands call PowerShell with
`-ExecutionPolicy Bypass` for that execution only, without changing the
system policy.

## Test

```powershell
cd C:\Users\teteu\Desktop\perfect-voice; powershell -ExecutionPolicy Bypass -File .\scripts\test.ps1
```

## Verify version and project

```powershell
cd C:\Users\teteu\Desktop\perfect-voice; powershell -ExecutionPolicy Bypass -File .\scripts\verify.ps1
```

## Build release

```powershell
cd C:\Users\teteu\Desktop\perfect-voice; powershell -ExecutionPolicy Bypass -File .\scripts\build.ps1
```

## Run

```powershell
cd C:\Users\teteu\Desktop\perfect-voice; powershell -ExecutionPolicy Bypass -File .\scripts\run.ps1
```

## Check the version

```powershell
Get-Content C:\Users\teteu\Desktop\perfect-voice\VERSION
Select-String -Path C:\Users\teteu\Desktop\perfect-voice\Cargo.toml -SimpleMatch 'version = "0.0.1"'
```
