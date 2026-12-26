# Perfect Voice

**Open-source virtual microphone for Discord and games, with extreme
controllable gain, noise removal, echo cancellation and voice tone
control.**

Names that can confuse: the public name is **Perfect Voice**, the
repository and folder are `perfect-voice`, and the Cargo package is
`perfect-voice`. The virtual microphone other apps see is not named
Perfect Voice: it is **CABLE Output**, created by VB-CABLE (see
[How it will work](#how-it-will-work)).

Perfect Voice takes your real microphone, cleans it up, lets you turn the
gain up as far as +40 dB without clipping, shapes the tone with simple
Bass/Treble controls, and sends the result to a virtual microphone that
Discord, games and any other app can pick as their input. Everything runs
locally on your PC. No account, no cloud, no audio leaves the machine.

## Status

Current state: **v0.002** - visual panel and tray icon, WASAPI capture
and VB-CABLE routing, WebRTC AEC3 echo cancellation, RNNoise noise
removal, noise gate, Bass/Treble tone, gain up to +40 dB, compressor,
limiter, presets, saved settings and a built-in voice test. What is
missing (the single installer is the big one) lives in
[PENDENCIAS.md](PENDENCIAS.md); dated records live in
[CHANGELOG.md](CHANGELOG.md).

## Download

Windows 10/11, 64-bit. No account, everything runs locally.

1. Download `PerfectVoice-Setup-<version>.exe` from the
   [latest release](https://github.com/ninjaskm/perfect-voice/releases/latest)
   and open it. It is not code-signed yet, so Windows SmartScreen may
   warn on first run: **More info -> Run anyway**.
2. The installer checks for [VB-CABLE](https://vb-audio.com/Cable/)
   (free, by VB-Audio), which creates the virtual microphone: Perfect
   Voice sends your processed voice into **CABLE Input** and other
   apps hear it from **CABLE Output**. If VB-CABLE is already
   installed, it is kept exactly as it is.
3. In Discord (or your game), pick **CABLE Output** as the microphone.

## Contents

- [Status](#status)
- [Download](#download)
- [The central idea](#the-central-idea)
- [How it works](#how-it-works)
- [Build and test](#build-and-test)
- [Repository map](#repository-map)
- [Glossary](#glossary)
- [Documentation](#documentation)
- [Limitations](#limitations)
- [Privacy](#privacy)
- [Version](#version)
- [License](#license)

## The central idea

Gain goes **after** cleanup, not before. Intuition says "my mic is too
quiet, turn it up first"; the pipeline does the opposite. At +40 dB the
signal is multiplied by 100, so turning up first would also multiply the
fan noise, the keyboard and your friends' voices bouncing off the
speakers by 100, and no cleanup afterwards could separate them from your
voice. Perfect Voice cancels echo and removes noise while the signal is
still quiet and separable, shapes the tone, and only then applies the
controllable gain, with a limiter as the last block so the output never
clips. Detail and contract in CONTEXTO.md §5.

## How it works

```text
Real microphone
  -> echo cancellation (reference: what your speakers/headphones play,
     so your friends' voices never bounce back through your mic)
  -> noise removal (RNNoise)
  -> high-pass + noise gate
  -> tone EQ (Bass / Treble)
  -> gain (-12 to +40 dB)
  -> limiter (never clips)
  -> CABLE Input (VB-CABLE)
  -> CABLE Output  <- pick this as the microphone in Discord / your game
```

Windows only lets a signed driver create a new selectable microphone, so
Perfect Voice routes through [VB-CABLE](https://vb-audio.com/Cable/) by
VB-Audio instead of shipping its own driver. You install VB-CABLE once;
Perfect Voice sends processed audio into **CABLE Input**, and apps hear it
from **CABLE Output**.

The installer checks for VB-CABLE and keeps an existing install
exactly as it is. The VB-CABLE driver is never bundled with Perfect
Voice; it always comes from VB-Audio's official source.

## Build and test

Requirements: [Rust](https://rustup.rs/) stable with the MSVC toolchain,
plus Visual Studio Build Tools with the C++ workload (without its
`link.exe`, `cargo test` fails on Windows).

Entry commands:

```powershell
git clone https://github.com/ninjaskm/perfect-voice.git
cd perfect-voice
powershell -ExecutionPolicy Bypass -File .\scripts\test.ps1
powershell -ExecutionPolicy Bypass -File .\scripts\verify.ps1
powershell -ExecutionPolicy Bypass -File .\scripts\build.ps1
powershell -ExecutionPolicy Bypass -File .\scripts\run.ps1
```

Run the built executable directly to list devices or route with gain:

```powershell
.\target\release\perfect-voice.exe --list-devices
.\target\release\perfect-voice.exe --gain-db 12
```

Or with Cargo directly: `cargo test`, `cargo build --release`.

## Repository map

- `src/dsp/` — pure DSP core: gain, tone EQ, gate, compressor,
  limiter, echo and noise stages. No UI, no operating system.
- `src/shell/` — Windows shell: WASAPI capture/render, device
  selection, the routing pipeline, panel and tray.
- `installer/` — Inno Setup script for the Windows installer.
- `scripts/` — build, test, verify, run and installer scripts.
- `docs/specs/` — per-module specifications.
- `.github/workflows/` — CI and release automation.
- `CONTEXTO.md`, `PENDENCIAS.md`, `CHANGELOG.md` — project decisions,
  open work and dated records (in Portuguese/English mix, kept as the
  project's working notes).

## Glossary

- **CABLE Input / CABLE Output** — the two VB-CABLE endpoints. Perfect
  Voice sends processed audio into CABLE Input; Discord and games pick
  CABLE Output as the microphone. Sending to CABLE Output or picking
  CABLE Input in the game are the classic swapped mistakes.
- **Gain** — controllable amplification in dB, from -12 to +40 dB. It is
  not a fixed boost: the user sets it, and +40 dB is only the ceiling.
- **Limiter** — the last DSP block; it caps the output so extreme gain
  never clips. It is not a compressor (that is a later, optional item).
- **Echo** — friends' voices leaving the speakers and re-entering the
  microphone, so they hear themselves. It is not room reverb.
- **Reference** — the loopback signal of what the chosen speakers or
  headphones are playing; echo cancellation subtracts it from the mic.
- **Version** — the product version in `VERSION` (currently `0.002`).
  Cargo's `0.0.2` is only the semver mapping of the same version, not a
  second version.

## Documentation

- `CONTEXTO.md` — stable rules, decisions and architecture.
- `PENDENCIAS.md` — open work, with acceptance criteria.
- `CHANGELOG.md` — dated records of what was done and decided.
- `docs/specs/` — per-module specifications.

## Limitations

Windows 10/11 64-bit only, and VB-CABLE (a separate VB-Audio product
with its own license and donation model) is required for the virtual
microphone. The installer is not code-signed yet, so SmartScreen may
warn on first run. Open work is tracked in
[PENDENCIAS.md](PENDENCIAS.md).

## Privacy

Everything runs locally: no account, no cloud, no audio leaves the
machine.

## Version

The product version lives in the [VERSION](VERSION) file (currently
`0.002`). Cargo needs semver, so `0.002` maps to Cargo `0.0.2`;
`build.rs` fails the build if they ever disagree.

## License

[MIT](LICENSE) © 2026 Matheus Cavalcanti Campos. VB-CABLE is a separate
product by VB-Audio and keeps its own license.
