# CHANGELOG — Perfect Voice

Dated records of what was done, measured or decided, newest first.
Product version lives in the `VERSION` file.

## How to use

- This file owns dated records. Open work discovered while recording
  becomes an item in PENDENCIAS.md; a stable rule born from a record goes
  summarized and undated into CONTEXTO.md.
- Read through the quick index; do not read the whole file.
- Archive file: `HISTORY.md`, holding old entries moved without text
  changes, indexed by subject. It starts empty.
- Archiving trigger, both conditions together: this file passes 20 KB
  **and** the entries to move are older than 30 days. Above the size
  limit without old-enough entries, record that situation in one line
  here instead of letting the rule lie.
- New entry format: title with day, month and year plus subject; one
  line with the stable identifier (`YYYY-MM-DD-short-subject`) and the
  one-line summary; items each starting with a legend tag.
- Verifiable identifiers (commit hashes, versions, sizes, percentages,
  measurement method) go inside the items whenever they exist. A
  measurement without method counts as a report, not as measured.
- Old entries are never edited to change the fact; a correction enters
  as a new item in the correction day's entry, pointing at the corrected
  entry.

## Certainty legend

- **measured** — verified by test, measurement or direct reading, with
  method.
- **inference** — indirect conclusion; never becomes fact without
  measurement.
- **unverified** — stated without checking.
- **decided** — author's decision, recorded on the day it was made.
- **done** — work delivered and checked as described in the item.
- **author report** — the author's word without measurement.

## Quick index

- `2026-12-29-v0.003-installer-vb-cable-download` — 29/12/2026 —
  v0.003 installer downloads VB-CABLE from the official VB-Audio
  source when missing (P6.1 slice 2) and first public release.

- `2026-12-13-v0.002-wasapi-routing` — 13/12/2026 — v0.002 WASAPI
  capture and VB-CABLE routing (SPEC-002), console CLI, P1.1 awaiting
  the author's real-machine validation.
- `2026-12-13-v0.001-dsp-core` — 13/12/2026 — v0.001 DSP core, project
  skeleton, installer decisions and documents redone with the author's
  skills, all in English.

## 29/12/2026 — v0.003: installer VB-CABLE download and first release

`2026-12-29-v0.003-installer-vb-cable-download` — P6.1 slice 2:
the installer now completes the VB-CABLE flow instead of only
detecting it, and the release workflow publishes the Setup.

- [done] Installer: VB-CABLE present keeps the existing install by
  default with reinstall as an option; missing downloads the
  official VB-Audio Pack 46, verifies its SHA-256 (measured on the
  file served by download.vb-audio.com on 2026-12-29), extracts it
  and opens the official VB-CABLE setup visibly as administrator.
  No internet or hash mismatch deletes the download, runs nothing,
  and offers retry or continuing without VB-CABLE. After a driver
  install the wizard asks for the Windows restart and Perfect
  Voice opens by itself exactly once after it (RunOnce).
- [done] README and release notes carry the full download
  directions: Setup asset, SmartScreen, VB-CABLE step, restart,
  CABLE Output in Discord/game.
- [unverified] The missing-VB-CABLE install path on a real Windows
  machine without VB-CABLE (VM/Windows Sandbox proof still open in
  P6.1); CI proves the installer compiles, not the driver flow.
- [done] Version bumped to 0.003 (Cargo 0.0.3) across VERSION,
  Cargo.toml, README and this entry.

## 13/12/2026 — v0.002: WASAPI capture and VB-CABLE routing

`2026-12-13-v0.002-wasapi-routing` — P1.1 implemented as SPEC-002:
console routing from the real microphone to CABLE Input; P1.1 stays
open until the author's Discord/game test and his word.

- [decided] Author approved starting P1.1 on 2026-12-13; SPEC-002
  (`docs/specs/SPEC-002-wasapi-vb-cable-routing.md`) records the
  contract, requirements and acceptance criteria before the code.
- [done] Windows shell in `src/shell/`: pure CLI parsing
  (`--list-devices`, `--mic`, `--output`, `--gain-db`, `--bass-db`,
  `--treble-db`, `--version`, `--help`), device selection by name
  part, format conversion (float32 and 16/24/32-bit PCM, downmix,
  upmix, streaming linear resampling) and the 48 kHz mono pipeline
  with a half-second latency cap and peak metering; the COM/WASAPI
  loop (`src/shell/windows.rs`, official Microsoft `windows` crate)
  captures in shared mode, runs the voice chain and renders to
  CABLE Input, with clear English errors for missing VB-CABLE,
  missing microphone and devices disappearing mid-stream.
- [measured] 64 unit tests green in the agent's Linux VM (the 32 DSP
  tests from v0.001 plus 32 new shell tests: CLI, selection,
  conversion, pipeline), clippy clean on Linux and on the
  `x86_64-pc-windows-gnu` target, and `cargo check` for that Windows
  target passing, all measured 2026-12-13.
- [author report] On the author's PC the same day: Build Tools C++
  installed, verify OK 0.001, 32 tests green, release build OK and
  the public repository created with the first commit pushed
  (`9816d21`).
- [unverified] Real Windows MSVC compilation of v0.002, end-to-end
  latency and the Discord/game listening test: none measured yet;
  the author's build and voice test are the proof, and P1.1 does not
  close without them and his word.
- [done] Version bumped to 0.002 (Cargo 0.0.2) across VERSION,
  Cargo.toml, README and this entry; CI smoke test now runs
  `--version` because running with no arguments starts routing.

## 13/12/2026 — v0.001: DSP core and project skeleton

`2026-12-13-v0.001-dsp-core` — First slice: project skeleton and tested
DSP core; not yet a usable microphone.

- [decided] Product: Perfect Voice, author's own open project for
  GitHub/stars, Rust, UI and all documents in English, for Discord and
  games; controllable gain that can go very high, noise removal,
  speaker/headphone echo cancellation and bass/treble tone.
- [decided] VB-CABLE for v1 and MIT license. Installer flow: single
  install downloading VB-CABLE from the official VB-Audio source with
  verification and attribution, Keep existing as default when already
  installed, desktop and Start Menu shortcuts, and after the reboot the
  app opens exactly once on first-run setup. No Docker: native Windows
  app. Detail in CONTEXTO.md §4.
- [done] Pure-Rust DSP core in small files per function: high-pass,
  noise gate, bass/treble tone EQ (RBJ shelves), controllable gain from
  -12 to +40 dB and safety limiter, with fail-fast validation.
- [measured] 32 unit tests green (happy path, invalid input, edges),
  clippy clean and release build succeeding, measured in the agent's
  Linux VM; the extracted zip was re-verified there with the same
  result.
- [unverified] Windows compilation, PowerShell scripts on the author's
  PC and GitHub CI: the author's first test run stopped on the missing
  MSVC `link.exe` (Build Tools C++ workload), and the repository does
  not exist yet, so CI has not run.
- [done] `VERSION` as single source (0.001), Cargo semver mapping
  (0.0.1) checked in `build.rs` and the verify scripts; PowerShell and
  shell build/test/verify/run scripts, fail-fast with a final OK line;
  GitHub Actions CI for `windows-latest`.
- [done] Documents redone following the author's four documentation
  skills (`readme_para_ia`, `contexto_projeto_ia`,
  `pendencias_projeto_ia`, `changelog_para_ia`), all in English by the
  author's decision: README with status, contents, For AI, central idea,
  repository map and glossary; CONTEXTO with numbered sections,
  certainty legend, unbreakable-rules table and index; PENDENCIAS with
  suggested next action and items carrying action, owner and completion
  criterion; this CHANGELOG with how-to-use, legend and quick index,
  plus the empty `HISTORY.md` archive. The first versions of the four
  documents had not followed the skills; this entry records the fix.
- [done] AGENTS.md gained the rule that the four documents follow the
  author's documentation skills, so the next agent reads them before
  writing.
- [unverified] Open product questions still pending the author: final
  gain ceiling, EQ/preset scope, start-with-Windows default and
  first-run voice test style (PENDENCIAS.md P5.1.a to P5.1.c).
