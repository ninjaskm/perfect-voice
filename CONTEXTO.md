# CONTEXTO — Perfect Voice

Last structural revision: 2026-12-13. Section numbering: version 1.

This file is the project's fixed context: owner of the rules, the
author's decisions in force, the architecture, the contracts and the
frequent problems. It does **not** hold dated records (they live in
CHANGELOG.md), open work (it lives in PENDENCIAS.md), or fast-changing
state (Git state, counts, installed versions are checked on the spot).

## 1. How to read

Reading order: README.md, this file, PENDENCIAS.md, CHANGELOG.md and the
specs in `docs/specs/`.

Mandatory core: §2 (conventions), §3 (product) and §5 (architecture and
contract). Open only the sections the task needs; the index in §2 says
when each section should be read.

Fallback plan: if the reading tool fails or the file arrives truncated,
ask the author for the named sections you need. Never assume the content
of what you did not read.

## 2. Conventions, unbreakable rules and index

Certainty legend, valid across the project's whole document system:

- **measured** — verified by test, measurement or direct reading, with
  the method recorded where the fact lives.
- **inference** — conclusion from indirect evidence; never becomes fact
  without measurement.
- **unverified** — stated without checking; treat as hypothesis.
- **decided** — author's decision in force.
- Promoting inference or unverified to fact is forbidden.

Fast-changing data (Git state, installed version, audio endpoints
present, IP, counts) is checked at task time and never recorded here as
stable fact.

Document conflict rule: the most recently measured fact wins; the AI
warns the author and fixes the stale text in the same task, or records
the fix as a pending item. Sibling files repeat only the short version
of this rule.

Section numbering: numbers in the file's physical order, core together
at the start, occasional reference at the end. A new section enters its
block and the index is adjusted in the same edit; renumbering requires
sweeping pointers across the whole repository.

### Unbreakable rules

1. Never open or commit `.env`, keystores, `.jks`, service accounts or
   personal data. Detail: §8.
2. Never redistribute the VB-CABLE binary without VB-Audio's written
   permission for VB-CABLE. Detail: §4.
3. Gain is controllable by the user, with a very high ceiling; never a
   fixed maximum boost. Detail: §3.
4. Main gain after cleanup and EQ; limiter always last. Detail: §5.
5. DSP core is pure logic: no UI, operating system, network or
   database. Detail: §5.
6. Invalid configuration is rejected at construction (fail-fast), never
   becomes a silent default. Detail: §5.
7. Audio contract between shell and core: 48 kHz mono `f32`, 10 ms
   frames. Detail: §5.
8. Single version in the `VERSION` file, rising +0.001 per delivery;
   disagreement with Cargo breaks the build. Detail: §6.
9. Never announce as ready what is not implemented and verified.
   Detail: §3.
10. No PENDENCIAS item closes without Matheus's word.
    Detail: PENDENCIAS.md, how to use.
11. Everything local: no account, no cloud, no audio leaves the machine.
    Detail: §3.
12. UI and all project documents in English. Detail: §3.
13. The four documents follow the author's documentation skills
    (`readme_para_ia`, `contexto_projeto_ia`, `pendencias_projeto_ia`,
    `changelog_para_ia`). Detail: AGENTS.md.

### Index

Core (always read):

- §1 How to read — on a cold arrival at the project.
- §2 Conventions, unbreakable rules and index — before any task.
- §3 Product — before deciding scope, features or public text.
- §5 Architecture and contract — before touching code or connecting
  modules.

Frequent use:

- §4 Single installer and VB-CABLE — on any install, distribution or
  licensing task.
- §6 Version — on every delivery, bump or artifact check.

Occasional reference:

- §7 Environments and paths — when building a command for the author's
  PC or checking where something lives.
- §8 Prohibitions — when touching `.gitignore`, secrets or personal
  data.
- §9 Frequent problems — when a command or build fails on Windows.

## 3. Product

- Name: **Perfect Voice** (decided). Repository and folder:
  `perfect-voice`. The microphone other apps see is VB-CABLE's
  **CABLE Output**, not a device named Perfect Voice.
- Author's own open project on GitHub to earn stars; not a fork or copy
  of XMic/Kriuk, which were research references only.
- Audience: people who use Discord and games on Windows and want a
  louder, clearer voice. UI and all project documents in English
  (decided).
- Core features: controllable gain that can go very high (-12 to +40 dB,
  ceiling to be confirmed by the author before it becomes final), noise
  removal, speaker and headphone echo cancellation (friends' voices
  leaving the speakers must not return through the microphone) and
  bass/treble tone for clarity.
- Everything local, no account, no cloud. Any future feature that would
  send audio or data out needs the author's explicit decision first.
- Permanent honest state: a feature is only announced as ready after it
  is implemented and verified; what is missing lives in PENDENCIAS.md.

## 4. Single installer and VB-CABLE

Flow decided by the author: single-install experience downloading
VB-CABLE from the official source, without bundling the binary.

- The installer/executable detects the **CABLE Input** / **CABLE Output**
  endpoints (and the driver version when it can be read reliably).
- **Missing:** clear English prompt explaining VB-CABLE is required; on
  accept, downloads from the official VB-Audio source, verifies
  checksum/signature before running, opens the official installer
  visibly with attribution and a donation notice to VB-Audio, handles
  administrator prompt and reboot, then continues setup.
- **Present:** default **Keep existing**, with **Update/reinstall** as an
  option. Updating can require uninstall + reboot + install + reboot,
  so never force an update on a working install.
- **Unknown version:** keep the existing install.
- **No internet / download failed:** clear error, official link and a
  retry button; never a silent failure.
- **Invalid checksum/signature:** do not run it, delete the download,
  warn clearly and offer to download again from the official source.
- **User declines:** Perfect Voice still installs, but the virtual
  microphone stays unavailable with a clear in-app setup prompt until
  VB-CABLE is installed.
- **Shortcuts:** the installer creates a **Perfect Voice** desktop
  shortcut (checkbox checked by default) and a Start Menu shortcut,
  pointing at the installed executable with the app icon; uninstalling
  removes both.
- **After the VB-CABLE reboot:** Perfect Voice opens by itself exactly
  once (RunOnce or equivalent) on the first-run microphone setup screen:
  choose the real microphone, speaker/headphone reference, test gain and
  tone, and confirm CABLE Output selection in Discord/game. Once setup
  is complete, it does not reopen on every boot and is not forced again.
- **Licensing (recorded caution):** do not bundle or redistribute the
  VB-CABLE driver binary in the repository or release until VB-Audio's
  written permission/distributor terms for VB-CABLE specifically are
  confirmed. The official general terms restrict making applications
  available to the public, and distributor licences cover combined
  products up to the purchased quantity; the public licensing page
  explicitly covers embedding Voicemeeter, not clearly VB-CABLE. That is
  why the approved route is downloading from the official source on the
  user's machine, with verification and attribution.

Related technical decisions:

- **Rust** (decided), light executable, no Electron/WebView, no Docker:
  the app needs direct access to the microphone, sound card and the
  VB-CABLE driver on Windows.
- **VB-CABLE for v1** instead of its own driver: Windows only accepts a
  new microphone through a signed driver; a signed in-house driver is a
  later phase, if it ever makes sense.
- **MIT license** (decided).
- **Echo:** pure-Rust adaptive canceller first; if the real-room test
  fails it, swap the engine for WebRTC AEC3 without changing the
  interface.
- **Noise:** RNNoise via the `nnnoiseless` crate.
- **UI:** egui, Windows tray, in English.

## 5. Architecture and contract between modules

Target pipeline, in this order:

```text
real microphone (WASAPI)
  -> echo cancellation (reference: loopback of the chosen speakers/headphones)
  -> noise removal (RNNoise)
  -> high-pass -> noise gate -> bass/treble EQ -> gain -> limiter
  -> CABLE Input (VB-CABLE) -> CABLE Output in Discord/game
```

Audio contract between the Windows shell and the DSP core:

- Format: **48 kHz, mono, `f32`**, samples in `[-1.0, 1.0]`.
- **10 ms frames (480 samples)**.
- The DSP core (`src/dsp/`) is pure logic: it imports no UI, operating
  system, network or database. It receives samples and validated
  settings and returns processed samples.
- Small files per function; OOP/traits/generics only with a real trigger
  (2+ implementations, mock in tests, logic repeated for 2+ types).
- Invalid configuration is rejected at construction (fail-fast), never
  becomes a silent default. Non-finite samples (NaN/infinity) become
  silence.
- Main gain sits after cleanup and EQ, so noise is not amplified; the
  limiter is always the last block and guarantees the output ceiling.
- Contract before code: a new module connecting two sides defines input,
  output and errors before implementing, and checks who depends on it.

## 6. Version

- Single source: the `VERSION` file, format `0.001`, rising `+0.001` per
  delivery.
- Cargo mapping: `0.001` -> `0.0.1` (major . 0 . thousandths without
  leading zeros), because Cargo requires semver. `build.rs` reads
  `VERSION`, injects `PERFECT_VOICE_VERSION` into the code and **fails
  the build** if `Cargo.toml` disagrees with the mapping.
  `scripts/verify.*` checks the same outside the build, plus
  README/CHANGELOG.
- Delivery artifact name follows the version:
  `perfect-voice-0.001.zip`.

## 7. Environments and paths

- Author's PC: `C:\Users\teteu\Desktop\perfect-voice` (Windows,
  PowerShell). The folder is `perfect-voice`, not `PerfectVoice`.
- Prerequisites on the author's PC: Rust stable with the MSVC toolchain
  and Visual Studio Build Tools with the C++ workload (the `link.exe`).
- Public repository: `ninjaskm/perfect-voice` (the author creates it,
  commits and pushes; an agent does not push without specific approval).
  The remote HEAD is the source of truth once the repository exists; a
  stale local copy is marked as such and never used as an editing base.
- CI: GitHub Actions on `windows-latest` on every push (tests,
  verification, release build and executable smoke test).
- Complete ready-to-paste commands live in Comandos.md; this section
  does not duplicate the list.

## 8. Prohibitions

- Never open or commit `.env`, keystores, `.jks`, service accounts or
  personal data.
- `.gitignore` only with secrets and generated files (`target/`); code,
  docs and scripts stay in the repository.
- Do not redistribute the VB-CABLE driver without written permission
  (see §4).

## 9. Frequent problems

- **`link.exe` not found in `cargo test`:** Rust is installed, but the
  MSVC linker is missing. Install Visual Studio Build Tools with the C++
  workload using the command in Comandos.md and run the test again.
  VS Code does not replace Build Tools.
- **`.ps1` script blocked for being unsigned:** the author's PC execution
  policy blocks unsigned scripts. Call them with
  `powershell -ExecutionPolicy Bypass -File .\scripts\<script>.ps1`,
  which allows only that execution without changing the system policy.
- **Folder not found when pasting a command:** check the real folder
  name on the author's PC (§7) before blaming the machine; a wrong path
  in the block is a defect of the block, not of the PC.
