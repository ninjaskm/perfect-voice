# PENDENCIAS — Perfect Voice

Scope: only open work lives here. Dated records live in CHANGELOG.md,
stable rules live in CONTEXTO.md and the overview lives in README.md.

Updated on 2026-12-13. Sources reread in this edit: README.md,
CONTEXTO.md, CHANGELOG.md, SPEC-002 and the author's decisions
recorded in CONTEXTO.md §3 and §4.

## Certainty legend

- **measured** — verified by test, measurement or direct reading.
- **inference** — indirect conclusion; never becomes fact without
  measurement.
- **unverified** — stated without checking; treat as hypothesis.
- **decided** — author's decision in force, with the date in one or two
  lines in the item.
- Promoting inference to fact is forbidden.

## How to use

- Each item has a citable ID in group.number format (e.g. P1.1); an open
  decision inside an item gets a letter sub-ID (e.g. P5.1.a).
- Every item carries action, owner and completion criterion (scenario,
  action, expected result), plus dependencies when they exist.
- Owner distinguishes what only the author does (access, device,
  decision, commit and push) from what the AI executes with its tools
  (code, tests, documents, ready-to-paste commands).
- A completed item leaves this file in the same edit in which it ends,
  becomes a dated record in CHANGELOG.md and a summarized rule in
  CONTEXTO.md if permanent. No item closes without Matheus's word; a
  green test alone does not close an item.
- Working conventions: one functional slice at a time, validated before
  the next; commands for the author always in a complete ready-to-paste
  PowerShell block, with verification in the same block.

## Suggested next action

1. P1.1 — implemented in v0.002 (SPEC-002); author validates on his
   PC (build, --list-devices, Discord with CABLE Output) and closes
   the item with his word.
2. P2.1 — echo cancellation with a real-room test, the product's biggest
   technical risk.
3. P7.1 — repository created and first push done (`9816d21`); confirm
   CI green on Windows, release still depends on a stable version.

## P1 — Capture and routing

Decided context: VB-CABLE is the v1 route for the virtual microphone
(CONTEXTO.md §4); processed audio goes into CABLE Input and apps listen
on CABLE Output.

### P1.1 — WASAPI capture and VB-CABLE routing

- Action: capture the real microphone via WASAPI, run it through the DSP
  core under the 48 kHz mono `f32` contract in 10 ms frames
  (CONTEXTO.md §5) and render to CABLE Input, with device selection and
  a clear error when a device disappears or the Windows default
  changes.
- Owner: AI implements and tests the logic; author validates on his PC
  with real Discord/game and closes the item.
- Completion criterion: scenario with VB-CABLE installed and Perfect
  Voice open; action of selecting the real microphone and CABLE Input
  and speaking; expected result is Discord/game with CABLE Output as
  microphone hearing the processed voice without dropouts and with
  game-acceptable latency, changing the default device without breaking
  the flow (clear error or reconnection), and missing VB-CABLE showing
  install instructions instead of failing silently.
- Dependencies: none; it is the base for P2.1, P3.1 and P4.1.

## P2 — Echo cancellation

Decided context: echo must work with both speakers and headphones;
friends' voices leaving the speakers must not return through the
microphone. Initial engine: pure-Rust adaptive canceller with the chosen
output's loopback as reference; WebRTC AEC3 is plan B without changing
the interface (CONTEXTO.md §4).

### P2.1 — Speaker and headphone echo cancellation

- Action: implement the adaptive canceller using the chosen output's
  loopback as reference, with lighter handling in headphone mode so the
  voice is not damaged.
- Owner: AI implements with logic tests; author runs the real-room test
  in both scenarios and closes the item.
- Completion criterion: scenario with friends speaking through the
  speakers and the microphone open in the same room, then the same with
  headphones; action of talking normally, including talking over the
  friends; expected result is friends not hearing their own voices back
  and the author's voice staying clear in both scenarios. If the real
  test fails the pure-Rust engine, swap in WebRTC AEC3 keeping the same
  interface and repeat the criterion.
- Dependencies: P1.1.

## P3 — Noise removal

Decided context: RNNoise via the `nnnoiseless` crate, at 48 kHz, within
P1.1's latency budget.

### P3.1 — Noise removal with RNNoise

- Action: integrate RNNoise into the pipeline after echo cancellation,
  with a strength control and on/off toggle.
- Owner: AI implements and tests; author compares on/off in his real
  environment and closes the item.
- Completion criterion: scenario with fan, keyboard and background noise
  audible; action of turning removal on and speaking, then off to
  compare; expected result is background noise dropping clearly without
  making the voice robotic.
- Dependencies: P1.1; enters the pipeline after P2.1.

## P4 — Interface

Decided context: egui, Windows tray, UI in English (CONTEXTO.md §4).
Screen changes require before/after visual checking on the real screen
at 100%.

### P4.1 — Tray interface in English (egui)

- Action: tray panel with device selection, gain/bass/treble sliders,
  echo and noise toggles and a live level meter.
- Owner: AI implements and delivers the visual check; author approves on
  his real screen and closes the item.
- Completion criterion: scenario with Perfect Voice running at 100%
  zoom; action of opening the panel and adjusting everything while
  watching the meter; expected result is everything visible without
  scrolling or clipped essential information, sliders responding live,
  and before/after approved by the author.
- Dependencies: P1.1.

## P5 — Settings and presets

Context: presets and autostart still have open author decisions,
recorded as sub-items below; nothing here is decided beyond what is
marked as decided.

### P5.1 — Presets, saved settings and start with Windows

- Action: persist gain/EQ/devices between launches, one-click presets
  and an option to start with Windows in the tray.
- Owner: AI implements; author decides the sub-items and validates by
  restarting Windows.
- Completion criterion: scenario with gain/EQ adjusted and the program
  closed; action of reopening (and restarting Windows, if autostart is
  on); expected result is settings and preset returning as they were,
  presets applying in one click, and monitoring your own voice being
  optional and off by default with speakers.
- Dependencies: P4.1.
- Open decisions:
  - P5.1.a — start with Windows in the tray by default, or only from the
    shortcut?
  - P5.1.b — first-run voice test: record and listen, live meter, or
    both?
  - P5.1.c — final gain ceiling (+40 dB is the implemented value, not
    yet confirmed by the author as final) and EQ/preset scope.

## P6 — Single installer

Decided context: download VB-CABLE from the official source, never
bundle the binary without written permission; Keep existing is the
default when already installed; after reboot the app opens exactly once
on first-run setup; desktop and Start Menu shortcuts (CONTEXTO.md §4).

### P6.1 — Installer with VB-CABLE detection

- Action: implement CABLE Input/Output endpoint detection and the full
  install, update, decline, download-failure and after-reboot resume
  flow.
- Owner: AI implements; author validates in the real scenarios on his PC
  and closes the item.
- Completion criterion, per scenario:
  - Without VB-CABLE: clear English prompt; on accept, downloads from
    the official source, verifies checksum/signature, opens the official
    installer visibly with attribution and donation notice, handles
    administrator and reboot, and continues until the virtual microphone
    works.
  - With VB-CABLE working: detects the endpoints (and version when it
    can be read reliably) and offers Keep existing as default and
    Update/reinstall as an option, without forcing an update.
  - Unreadable version: keeps the existing install.
  - No internet or download failed: clear error with official link and
    retry; never a silent failure and never pretending it is ready.
  - User declines: Perfect Voice installs, the virtual microphone stays
    unavailable and the app shows a clear setup prompt.
  - Invalid checksum/signature: does not run it, deletes the download,
    warns and offers to download again from the official source.
  - After reboot: opens by itself exactly once on first-run setup (real
    microphone, speaker/headphone reference, gain and tone test, CABLE
    Output confirmation); once complete, it does not reopen on every
    boot and is not forced again.
  - Install complete: Perfect Voice desktop shortcut (checkbox checked
    by default) and Start Menu shortcut, with the app icon; uninstalling
    removes both.
- Dependencies: P4.1 (first-run setup screen).
- Licensing gate: the driver binary only ships bundled after VB-Audio's
  written permission for VB-CABLE; until then the official-download flow
  applies. See CONTEXTO.md §4.

## P7 — Publishing

Decided context: open project on GitHub to earn stars, MIT license,
README in English.

### P7.1 — Public repository, green CI and release

- Action: create the public `ninjaskm/perfect-voice` repository, first
  commit and push, check CI on Windows and, with an author-approved
  stable version, publish a release with a ready `.exe` and a README
  with screenshot/GIF.
- Owner: author creates the repository, commits, pushes and publishes;
  AI prepares the files and checks the result on GitHub.
- Completion criterion: scenario with an author-approved stable version;
  action of publishing the release; expected result is a new user
  downloading, installing and using it without compiling, CI green on
  the tag push, and the SmartScreen warning documented until code
  signing exists.
- Dependencies: P6.1 for the installer release; the repository and CI
  can move earlier, in parallel with P1.1.

## P8 — Extreme-gain quality

Context: the current limiter guarantees the ceiling; compressor/AGC is a
quality improvement, not a v1 requirement.

### P8.1 — Compressor/AGC for more musical extreme gain

- Action: compressor before the limiter, with logic tests for attack,
  release and edges before entering the pipeline.
- Owner: AI implements and tests; author compares by listening and
  closes the item.
- Completion criterion: scenario with gain above +25 dB and voice
  varying between whisper and shout; action of speaking at both extremes
  with the current limiter and then with the compressor; expected result
  is stable perceived volume without the limiter's hard cut.
- Dependencies: P1.1.

## Suggested order by risk

Group order, highest risk first: P2 (real-room echo), P1 (capture and
routing), P6 (installer and licensing), P3 (noise), P4 (interface), P5
(settings), P7 (publishing), P8 (quality). Current priority lives only
in the suggested next action at the start of this file.

## Quick references

- Rules and contracts: CONTEXTO.md §2 and §5.
- Installer flow and licensing: CONTEXTO.md §4.
- Ready-to-paste commands: Comandos.md.
- DSP core specification: `docs/specs/SPEC-001-dsp-core.md`.
- Routing specification: `docs/specs/SPEC-002-wasapi-vb-cable-routing.md`.
