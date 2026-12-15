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

## Open the visual app (panel with sliders, echo and noise)

Double-click `target\release\perfect-voice.exe`, or:

```powershell
C:\Users\teteu\Desktop\perfect-voice\target\release\perfect-voice.exe
```

Closing the window keeps it in the tray; Quit from the tray icon
stops it. Settings are saved in `%APPDATA%\PerfectVoice\settings.txt`.

## Run in the console (route microphone to CABLE Input until Ctrl+C)

```powershell
cd C:\Users\teteu\Desktop\perfect-voice; powershell -ExecutionPolicy Bypass -File .\scripts\run.ps1 --gain-db 12 --echo --noise
```

## List audio devices

```powershell
C:\Users\teteu\Desktop\perfect-voice\target\release\perfect-voice.exe --list-devices
```

## Route with gain and tone (built executable)

```powershell
C:\Users\teteu\Desktop\perfect-voice\target\release\perfect-voice.exe --gain-db 12
```

Pick a specific microphone by name part (see --list-devices):

```powershell
C:\Users\teteu\Desktop\perfect-voice\target\release\perfect-voice.exe --mic "Microphone (Realtek" --gain-db 12 --treble-db 3 --echo --noise --reference "Speakers"
```

In Discord or the game, pick **CABLE Output** as the microphone.
If VB-CABLE is missing, the program says so and points to the
official page https://vb-audio.com/Cable/ (install, restart
Windows, run again).

## Check the version

```powershell
Get-Content C:\Users\teteu\Desktop\perfect-voice\VERSION
Select-String -Path C:\Users\teteu\Desktop\perfect-voice\Cargo.toml -SimpleMatch 'version = "0.0.2"'
```
