# SPEC-003 — Visual app, echo cancellation and noise removal

- Status: approved for implementation by the author on 2026-12-13
  (PENDENCIAS.md P4.1, P3.1, P2.1 and the essential part of P5.1);
  implemented in the working tree on top of v0.002, awaiting the
  author's real-screen and real-room validation. No PENDENCIAS item
  closes without his word.
- Spec version: 0.001. Last revision: 2026-12-13.
- Modules affected: `src/shell/` (GUI, settings, shared live state,
  WASAPI engine), `src/dsp/echo.rs` (new), `src/dsp/chain.rs`,
  `src/main.rs`, `Cargo.toml`. SPEC-001 (DSP core) and SPEC-002
  (routing) contracts are consumed, not changed.
- Certainty legend: measured / inference / unverified / decided, as in
  CONTEXTO.md §2. Numbers below cite their source; a number without a
  source is unverified and is not a rule.

## Objective and scope

Perfect Voice becomes a visual Windows app the author can regulate
live: an English egui panel with microphone and speaker/headphone
reference selection, gain/bass/treble sliders, echo cancellation and
RNNoise noise-removal toggles, live level meters, one-click presets,
settings saved between launches, optional start with Windows and a
tray icon. The processed voice keeps flowing into **CABLE Input** so
Discord and games hear it on **CABLE Output** (SPEC-002).

Out of scope for this spec:

- The single installer and VB-CABLE download flow (P6.1): the panel
  only reports clearly when VB-CABLE is missing.
- Compressor/AGC (P8.1) and any release publishing (P7.1).
- WebRTC AEC3: plan B only if the author's real-room test fails the
  pure-Rust canceller (decided, CONTEXTO.md §4); the interface in this
  spec is what AEC3 would have to keep.
- Closing P1.1/P2.1/P3.1/P4.1/P5.1: only the author's word closes
  them, after his tests below.

## Functional requirements

- RF-01 — With no arguments (double click) the executable opens the
  GUI panel. The existing CLI keeps working: `--help`, `--version`,
  `--list-devices`, and routing flags (`--mic`, `--output`,
  `--gain-db`, `--bass-db`, `--treble-db`) route in the console until
  Ctrl+C; `--route` forces console routing, `--echo`, `--noise` and
  `--reference "<name part>"` enable the new stages from the CLI.
- RF-02 — The panel is a fixed-size English window, fully visible at
  100% zoom without scrolling or clipped essential information:
  microphone selector, speaker/headphone reference selector, fixed
  CABLE Input output with a clear missing-VB-CABLE state, Start/Stop,
  status line and input/output meters.
- RF-03 — Gain (-12 to +40 dB), Bass and Treble (-12 to +12 dB)
  sliders, echo and noise toggles and the noise-strength slider apply
  live to the running audio thread without restarting routing.
- RF-04 — Echo cancellation uses WASAPI loopback of the chosen
  reference output and a pure-Rust adaptive canceller
  (`src/dsp/echo.rs`, NLMS) before noise removal, per the pipeline
  order in CONTEXTO.md §5. Speakers/Headphones mode changes how hard
  it adapts; headphones mode is lighter so the voice is not damaged.
- RF-05 — Noise removal is RNNoise via the `nnnoiseless` crate at
  48 kHz (decided, CONTEXTO.md §4), after echo cancellation, with an
  on/off toggle and a strength blend.
- RF-06 — Presets Natural, Loud and Clear apply gain/tone/echo/noise
  values in one click. Settings (devices, sliders, toggles, preset
  values, start-with-Windows) persist in
  `%APPDATA%\PerfectVoice\settings.txt` and return on reopen.
- RF-07 — Start with Windows is off by default; enabling it writes
  the per-user Run registry value, disabling removes it.
- RF-08 — A tray icon offers Open and Quit; closing the window hides
  it to the tray instead of stopping the microphone, Quit stops
  routing and exits cleanly.
- RF-09 — A device disappearing mid-stream stops routing and shows a
  clear English error in the panel; the app never presents dead air
  as working.

## Non-functional requirements

- Latency: the SPEC-002 budget stands (shared-mode WASAPI, ring
  capped at 0.5 s). Echo and RNNoise work on the same 10 ms contract
  frames and add no extra buffering beyond one frame. Real latency on
  the author's PC is **unverified** until his test.
- Privacy: everything local (decided, CONTEXTO.md §3). The only file
  written is the settings file; no audio content is logged or saved.
- Robustness: settings are validated at load and at every change
  (fail-fast); a corrupt settings file is reported and defaults are
  used only after the error is shown, never silently. Sliders cannot
  produce out-of-range values by construction.
- CPU: one audio thread plus the GUI thread; live settings cross via
  atomics, meters via atomics, so the panel never blocks audio.

## Business rules

- RN-01 — Pipeline order is echo -> noise -> high-pass -> gate ->
  tone -> gain -> limiter (decided, CONTEXTO.md §5). Example: friends
  at -20 dBFS through the speakers enter the microphone at -26 dBFS;
  the canceller subtracts its estimate before the +12 dB gain, so the
  echo is not amplified by the gain stage.
- RN-02 — Ranges: gain -12 to +40 dB, tone -12 to +12 dB (SPEC-001),
  noise strength 0 to 1. Presets: Natural (0/0/0 dB), Loud
  (+18/+2/+2 dB), Clear (+12/-2/+5 dB), all with echo and noise on.
  These preset values are a starting point for the author's ear, not
  a decided final (P5.1.c stays open).
- RN-03 — The canceller is NLMS over the reference history; when the
  microphone level is far above the reference level (double-talk),
  adaptation freezes so the author's own voice is not learned as
  echo. Synthetic proof lives in `src/dsp/echo.rs` tests; real-room
  proof is the author's P2.1 test.
- RN-04 — Settings file is plain `key=value` lines, validated field
  by field; unknown keys and out-of-range values are errors, never
  silent defaults.

## Input/output contracts

Live settings (GUI -> audio thread, `src/shell/shared.rs`):

| Field | Type | Restriction | Error when invalid |
|---|---|---|---|
| gain_db | f32 | -12 to +40 | rejected before reaching the chain |
| bass_db / treble_db | f32 | -12 to +12 | rejected before reaching the chain |
| echo_enabled / noise_enabled | bool | — | — |
| noise_strength | f32 | 0 to 1 | rejected at settings validation |
| echo_mode | Speakers/Headphones | — | unknown value rejected at load |

Settings file (`%APPDATA%\PerfectVoice\settings.txt`): keys `mic`,
`reference`, `gain_db`, `bass_db`, `treble_db`, `echo`, `noise`,
`noise_strength`, `echo_mode`, `start_with_windows`. Device values
are full endpoint names; a saved device that no longer exists falls
back to the Windows default with the status line saying so.

Audio contract unchanged: 48 kHz mono `f32`, 480-sample frames
(CONTEXTO.md §5). Reference loopback is decoded and resampled to the
same contract before the canceller.

## Validation and fail-fast

CLI values, settings file values and preset values are validated
before any device opens. WASAPI failures (missing VB-CABLE, missing
microphone, invalidated device) become a visible English status in
the panel and a non-zero exit in CLI mode. No error is swallowed:
tray creation failure is reported in the status line and the window
close button then exits the app instead of hiding it.

## Acceptance criteria and test coverage

- CA-01 — Scenario: author opens the app at 100% zoom; action: adjust
  every slider and toggle while speaking in Discord; expected:
  everything visible without scrolling, changes heard live, meters
  moving. Proof: author's real-screen test (P4.1); **unverified**
  until he reports.
- CA-02 — Scenario: fan/keyboard noise audible; action: toggle noise
  removal on and off while speaking; expected: background drops
  clearly without a robotic voice. Proof: author's comparison
  (P3.1); frame handling unit-tested in `src/shell/pipeline.rs`.
- CA-03 — Scenario: friends/video through the speakers, microphone
  open in the same room, then headphones; action: talk normally,
  including over the friends; expected: friends do not hear
  themselves back, author's voice stays clear. Proof: author's
  real-room test (P2.1); synthetic echo reduction unit-tested in
  `src/dsp/echo.rs`. If the real test fails, AEC3 replaces the
  engine behind the same interface.
- CA-04 — Scenario: settings adjusted, app closed and reopened;
  action: reopen; expected: devices, sliders, toggles and preset
  values return as left. Proof: settings round-trip unit tests in
  `src/shell/settings.rs` plus the author's reopen test (P5.1).
- CA-05 — Scenario: VB-CABLE missing; action: open the app; expected:
  clear missing-VB-CABLE state with the official source named, Start
  disabled or failing with the same message, never silent. Proof:
  author's test or device-selection unit tests (SPEC-002 CA-02).
- CA-06 — Scenario: the 64 tests from v0.002; action: `cargo test`;
  expected: all green beside the new tests. Proof: measured in the
  agent VM and on the author's PC.

## Dependencies and impact

- Depends on: SPEC-001 chain, SPEC-002 routing, `eframe`/`egui`
  (decided UI, CONTEXTO.md §4), `nnnoiseless` (decided RNNoise),
  `tray-icon` (Windows only), the official `windows` crate.
- Depended on by: P6.1 installer first-run setup reuses this panel;
  P8.1 compressor inserts before the limiter in the same pipeline.
  Changing the live-settings contract or the settings file format
  breaks saved settings and must revise this spec first.
- Non-Windows builds keep compiling and testing the pure logic; the
  GUI and WASAPI layers are Windows-only and the binary says so.

## Observability and restrictions

Status line in the panel plus console output in CLI mode: chosen
devices, settings, peaks and errors with module, action and reason.
No audio content or personal data is recorded. Restriction:
shared-mode WASAPI loopback is the reference source; if the chosen
reference is not the device actually playing the friends' voices,
cancellation has nothing to subtract and the panel cannot detect
that — the author picks the reference he hears.

## References

- CONTEXTO.md §3 (product), §4 (VB-CABLE, egui, tray, RNNoise, AEC
  plan B), §5 (pipeline order and contract).
- PENDENCIAS.md P2.1, P3.1, P4.1, P5.1 (actions and criteria).
- SPEC-001 (ranges), SPEC-002 (routing and device selection).
- Code: `src/dsp/echo.rs`, `src/shell/settings.rs`,
  `src/shell/shared.rs`, `src/shell/pipeline.rs`,
  `src/shell/windows.rs`, `src/shell/gui.rs`, `src/main.rs`.
