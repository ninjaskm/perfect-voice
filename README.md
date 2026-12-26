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
- [For AI](#for-ai)
- [The central idea](#the-central-idea)
- [How it will work](#how-it-will-work)
- [Build and test](#build-and-test)
- [Repository map](#repository-map)
- [Glossary](#glossary)
- [Documentation](#documentation)
- [Limitations](#limitations)
- [Privacy](#privacy)
- [Version](#version)
- [License](#license)

## For AI

Reading order: this README, then [CONTEXTO.md](CONTEXTO.md) (stable
rules and decisions), then [PENDENCIAS.md](PENDENCIAS.md) (open work),
then [CHANGELOG.md](CHANGELOG.md) (dated records) and the specs in
`docs/specs/`.

Permanent prohibitions, summarized (full rules in CONTEXTO.md §8):

- Never open or commit `.env`, keystores, `.jks`, service accounts or
  personal data.
- Never redistribute the VB-CABLE driver binary without VB-Audio's
  written permission for VB-CABLE.
- Never announce as ready what is not implemented and verified.

Commands for the author go in complete, ready-to-paste PowerShell blocks
with real values; the full list is in [Comandos.md](Comandos.md).

If documents conflict, the most recently measured fact wins: warn the
author and fix the stale text in the same task, or record the fix as a
pending item. Full conflict rule in CONTEXTO.md §2.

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

## How it will work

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

The goal is a single-install experience: one installer for Perfect Voice
that also sets up VB-CABLE. If VB-CABLE is missing, it will prompt you,
download it from the official VB-Audio source, verify it, and launch its
installer visibly with attribution and a donation notice. If VB-CABLE is
already installed, it will offer **Keep existing** (default) or
**Update/reinstall**; it will never force an update on a working setup.
The VB-CABLE driver binary is not bundled: that would need VB-Audio's
written permission/distributor terms for VB-CABLE, so the official-source
download is the decided route. Full installer flow in CONTEXTO.md §4.

## Build and test

Requirements: [Rust](https://rustup.rs/) stable with the MSVC toolchain,
plus Visual Studio Build Tools with the C++ workload (without its
`link.exe`, `cargo test` fails on Windows).

Summary of the entry commands (full list, with prerequisites and the
author's real paths, in [Comandos.md](Comandos.md)):

```powershell
git clone https://github.com/ninjaskm/perfect-voice.git
cd perfect-voice
powershell -ExecutionPolicy Bypass -File .\scripts\test.ps1
powershell -ExecutionPolicy Bypass -File .\scripts\verify.ps1
powershell -ExecutionPolicy Bypass -File .\scripts\build.ps1
powershell -ExecutionPolicy Bypass -File .\scripts\run.ps1
```

Run the built executable directly to list devices or route with gain
(full list in [Comandos.md](Comandos.md)):

```powershell
.\target\release\perfect-voice.exe --list-devices
.\target\release\perfect-voice.exe --gain-db 12
```

Or with Cargo directly: `cargo test`, `cargo build --release`.

## Repository map

Access levels: **free** = open anytime; **on task** = open only when the
task needs it; **never** = never open or commit.

- `README.md` — this entry point. Free.
- `CONTEXTO.md` — stable rules, decisions, architecture and contracts.
  Free, read by section.
- `PENDENCIAS.md` — open work only, with acceptance criteria. Free.
- `CHANGELOG.md` — dated records, newest first. Free, read by its quick
  index.
- `HISTORY.md` — archive of old changelog entries. On task.
- `AGENTS.md` — repository rules for any agent. Free.
- `Comandos.md` — complete ready-to-paste commands. Free.
- `VERSION` — single source of the product version. Free.
- `Cargo.toml`, `Cargo.lock`, `build.rs` — Cargo package and the version
  mapping check. On task.
- `LICENSE` — MIT license. Free.
- `src/` — Rust code. `src/dsp/` is the pure DSP core (high-pass, gate,
  tone EQ, gain, limiter); `src/shell/` is the CLI, device selection,
  format conversion and the Windows WASAPI routing loop;
  `src/lib.rs` and `src/main.rs` wire them together. On task.
- `scripts/` — PowerShell and shell build/test/verify/run scripts,
  fail-fast with a final OK line. On task.
- `docs/specs/` — one spec per module/feature (`SPEC-001-<slug>.md`).
  On task.
- `.github/workflows/` — CI on `windows-latest`. On task.
- `.gitignore`, `.gitattributes`, `.editorconfig` — repository settings;
  `.gitignore` covers only secrets and generated files. On task.
- `target/` — generated build output, outside Git. Never commit.
- `.env`, keystores, `.jks`, service accounts, personal data — never
  open, never commit, wherever they appear.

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
- **Version** — the product version in `VERSION` (`0.001`, rising by
  `0.001` per delivery). Cargo's `0.0.1` is only the semver mapping of
  the same version, not a second version.

## Documentation

- `README.md` (this file) — overview, status in one phrase, entry path.
- `CONTEXTO.md` — stable rules, decisions, architecture, contracts,
  commands and frequent problems.
- `PENDENCIAS.md` — open work only, grouped, each item with owner and
  acceptance criterion.
- `CHANGELOG.md` — dated records of what was done, measured or decided.
- `HISTORY.md` — archived old changelog entries, indexed by subject.
- `docs/specs/` — per-module specifications; only an approved spec
  authorizes implementing that module.
- `AGENTS.md` — repository rules for agents; `Comandos.md` — commands.

## Limitations

v0.002 routes the microphone through the voice chain into CABLE Input
from the console; echo cancellation, noise removal, tray UI and the
installer do not exist yet and are tracked in
[PENDENCIAS.md](PENDENCIAS.md). Device disappearance stops routing
with a clear error instead of reconnecting automatically.
Windows only. VB-CABLE is a separate VB-Audio product with its own
license and donation model.

## Privacy

Everything runs locally: no account, no cloud, no audio leaves the
machine. This is a design rule recorded in CONTEXTO.md §3, not a
marketing claim; any future feature that would send audio or data out
needs the author's explicit decision first.

## Version

The product version lives in the [VERSION](VERSION) file (currently
`0.002`) and rises by `0.001` per delivery. Cargo needs semver, so
`0.002` maps to Cargo `0.0.2`; `build.rs` and `scripts/verify.*` fail if
they ever disagree. Full rule in CONTEXTO.md §6.

## License

[MIT](LICENSE) © 2026 Matheus Cavalcanti Campos. VB-CABLE is a separate
product by VB-Audio and keeps its own license.
