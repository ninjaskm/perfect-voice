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

- `2026-12-13-v0.001-dsp-core` — 13/12/2026 — v0.001 DSP core, project
  skeleton, installer decisions and documents redone with the author's
  skills, all in English.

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
