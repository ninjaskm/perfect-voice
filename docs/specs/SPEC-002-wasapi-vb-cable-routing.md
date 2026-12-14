# SPEC-002 — WASAPI capture and VB-CABLE routing

- Status: approved for implementation by the author on 2026-12-13
  (PENDENCIAS.md P1.1); implemented in v0.002, awaiting the author's
  real-machine validation. P1.1 stays open until his word.
- Spec version: 0.001. Last revision: 2026-12-13.
- Modules affected: `src/shell/` (new), `src/main.rs`, `src/lib.rs`,
  `Cargo.toml`. The DSP core (`src/dsp/`, SPEC-001) is consumed, not
  changed.
- Certainty legend: measured / inference / unverified / decided, as in
  CONTEXTO.md §2. Numbers below cite their source; a number without a
  source is unverified and is not a rule.

## Objective and scope

Perfect Voice captures the real microphone through WASAPI, runs it
through the existing voice chain (high-pass, gate, bass/treble EQ,
controllable gain, limiter) and renders the result into the VB-CABLE
**CABLE Input** endpoint, so Discord and games picking **CABLE Output**
as their microphone hear the processed voice. This slice is a console
program with a small English CLI; it is the first usable microphone.

Out of scope for this spec:

- Echo cancellation (P2.1) and RNNoise noise removal (P3.1): the
  pipeline order in CONTEXTO.md §5 reserves their place before the tone
  EQ, but they do not exist yet and are not claimed.
- Tray/graphical interface (P4.1), saved settings and presets (P5.1),
  installer and VB-CABLE download flow (P6.1).
- Automatic reconnection when a device disappears: this slice stops
  with a clear error instead (the P1.1 criterion accepts either).
- Bundling or redistributing the VB-CABLE binary (forbidden without
  VB-Audio's written permission, CONTEXTO.md §4).

## Functional requirements

- RF-01 — `src/shell/windows.rs` enumerates active WASAPI capture and
  render endpoints with friendly names and marks the Windows default
  of each kind. `--list-devices` prints both lists and exits.
- RF-02 — Device selection (`src/shell/device.rs`, pure logic): with
  no name given, the capture side uses the Windows default microphone;
  the render side defaults to the first endpoint whose name contains
  `CABLE Input`. A name argument matches by case-insensitive substring;
  an exact full-name match wins over substring matches.
- RF-03 — Capture runs in WASAPI shared mode with the endpoint's own
  mix format; samples are decoded to mono `f32`, resampled to the
  48 kHz contract rate (CONTEXTO.md §5) and processed by
  `VoiceChain` in 10 ms frames (480 samples).
- RF-04 — Processed audio is resampled to the render endpoint's mix
  rate, duplicated to its channel count, encoded in its mix format
  and rendered to the selected output (CABLE Input by default).
- RF-05 — The CLI (`src/shell/cli.rs`, pure logic) accepts `--help`,
  `--version`, `--list-devices`, `--mic "<name part>"`,
  `--output "<name part>"`, `--gain-db <dB>`, `--bass-db <dB>` and
  `--treble-db <dB>`. With no arguments it routes the default
  microphone to CABLE Input at 0 dB gain and flat tone until Ctrl+C.
- RF-06 — While routing, the program prints the chosen devices once
  and the input/output peak level in dBFS once per second, so the
  author can see capture is alive without opening Discord.
- RF-07 — Missing VB-CABLE, missing microphone, ambiguous or unknown
  device name and a device disappearing mid-stream each stop the
  program with a clear English error and a non-zero exit code. The
  VB-CABLE error names the official source
  (https://vb-audio.com/Cable/) and the restart step.

## Non-functional requirements

- Latency: shared-mode WASAPI with the engine's default buffer; the
  internal ring is capped at 0.5 s of audio and drops the oldest
  samples beyond that, so latency can never grow without bound. The
  real end-to-end latency on the author's PC is **unverified** until
  his Discord/game test (P1.1 criterion: game-acceptable).
- Privacy: everything local, no account, no cloud, no audio leaves
  the machine (decided, CONTEXTO.md §3). The program writes no files.
- Robustness: invalid settings are rejected before any device opens
  (fail-fast, CONTEXTO.md §5); non-finite samples become silence in
  the DSP core; render underrun renders silence, never garbage.
- CPU: one polling thread, 2 ms sleep between polls; conversion and
  resampling are linear-time per sample.

## Business rules

- RN-01 — Gain range is -12 to +40 dB and each tone slider is -12 to
  +12 dB (source: `src/dsp/gain.rs`, `src/dsp/tone.rs`, SPEC-001).
  The CLI rejects values outside, including NaN and infinity, before
  opening devices. Example: `--gain-db 41` fails with
  `gain_db must be between -12 and 40, got 41`; `--gain-db 12`
  multiplies amplitude by 10^(12/20) ≈ 3.98 before the limiter.
- RN-02 — The audio contract between shell and core is 48 kHz mono
  `f32` in 10 ms frames (decided, CONTEXTO.md §5). Whatever the
  endpoint mix format is (rate, channels, 16/24/32-bit integer or
  32-bit float), conversion happens in the shell
  (`src/shell/convert.rs`), never inside `src/dsp/`.
- RN-03 — Downmix is the arithmetic mean of the channels; upmix
  duplicates the mono sample to every channel. Example: a stereo
  frame (0.6, 0.2) becomes mono 0.4; mono 0.4 rendered to stereo
  becomes (0.4, 0.4). Integer samples scale by 2^(bits-1): 16-bit
  16384 becomes 0.5, and 0.5 encodes back to 16384.
- RN-04 — Resampling is linear interpolation between neighbouring
  samples, streaming, with the fractional position carried across
  packets. Example: 24 kHz input (0.0, 1.0) resampled to 48 kHz
  yields (0.0, 0.5, 1.0, …) as more input arrives.
- RN-05 — The limiter stays the last block and its ceiling is the
  chain default -1 dBFS (source: `src/dsp/chain.rs`); extreme gain
  therefore cannot clip the CABLE Input feed.

## Input/output contracts

CLI arguments (input, validated in `src/shell/cli.rs`):

| Field | Type | Required | Restriction | Error when invalid |
|---|---|---|---|---|
| `--mic` | text | no | non-empty name part | unknown/ambiguous device error listing candidates |
| `--output` | text | no (default `CABLE Input`) | non-empty name part | VB-CABLE missing error, or unknown/ambiguous listing |
| `--gain-db` | number | no (default 0) | -12 to +40, finite | `gain_db must be between -12 and 40, got <value>` |
| `--bass-db` | number | no (default 0) | -12 to +12, finite | `bass_db must be between -12 and 12, got <value>` |
| `--treble-db` | number | no (default 0) | -12 to +12, finite | `treble_db must be between -12 and 12, got <value>` |
| `--list-devices`, `--help`, `--version` | flag | no | no value | unknown argument error with usage hint |

Endpoint format (input/output of `src/shell/convert.rs`): sample rate
8 000–192 000 Hz, 1–8 channels, sample kind float32 or integer
16/24/32-bit. Anything else is rejected with a clear error naming the
unsupported format; byte buffers whose length is not a whole number
of frames are rejected, never partially decoded.

Audio to the DSP core: mono `f32` at 48 kHz, 480-sample frames,
samples sanitized by the core. Audio from the core: same shape,
limiter ceiling -1 dBFS.

## Validation and fail-fast

External data is validated at the boundary: CLI values before device
access, endpoint formats before stream start, device names against
the enumerated list before activation. No error is swallowed: every
WASAPI failure becomes a printed English message with the failing
step and a non-zero exit. A device invalidated mid-stream
(`AUDCLNT_E_DEVICE_INVALIDATED`) stops routing with a message naming
the side (microphone or output) instead of silent dead air.

## Acceptance criteria and test coverage

- CA-01 — Scenario: VB-CABLE installed, Perfect Voice running with
  default devices; action: speak and watch Discord with CABLE Output
  as microphone; expected: processed voice heard without dropouts,
  peak lines moving once per second. Proof: author's real-machine
  test (P1.1 criterion); not provable in the agent VM (**unverified**
  until he reports).
- CA-02 — Scenario: VB-CABLE not installed; action: run with no
  arguments; expected: clear error naming VB-CABLE, the official
  link and the restart step, non-zero exit. Proof: device-selection
  unit tests in `src/shell/device.rs` plus the author's run.
- CA-03 — Scenario: `--list-devices`; action: run it; expected:
  capture and render endpoints listed with the default of each kind
  marked. Proof: author's run; selection logic unit-tested.
- CA-04 — Scenario: invalid CLI values (`--gain-db 41`,
  `--bass-db nan`, unknown flag, missing value); action: run;
  expected: rejection before any device opens, message naming the
  field and range. Proof: unit tests in `src/shell/cli.rs`.
- CA-05 — Scenario: endpoint formats differ from the contract
  (44.1 kHz stereo 16-bit microphone, 48 kHz stereo float CABLE
  Input); action: route; expected: conversion to/from 48 kHz mono
  `f32` without pitch shift or channel swap. Proof: unit tests in
  `src/shell/convert.rs` (decode/encode round-trip, downmix/upmix,
  resample up/down/same-rate, invalid format and ragged buffer
  rejection) plus the author's listening test.
- CA-06 — Scenario: device disappears or the Windows default changes
  mid-stream; action: unplug/change and keep talking; expected:
  either routing continues on the explicitly chosen device, or a
  clear error stops the program — never silent dead air presented as
  working. Proof: author's test; error mapping in
  `src/shell/windows.rs`.
- CA-07 — Scenario: the 32 DSP tests from v0.001; action: run
  `cargo test`; expected: all still green beside the new shell
  tests. Proof: measured in the agent VM and on the author's PC.

## Dependencies and impact

- Depends on: `src/dsp/` VoiceChain contract (SPEC-001), the official
  Microsoft `windows` crate (WASAPI/COM bindings, Windows target
  only), VB-CABLE installed by the user from VB-Audio.
- Depended on by: P2.1 echo cancellation and P3.1 noise removal
  insert before the tone EQ inside this routing; P4.1 tray UI drives
  the same selection/settings; P6.1 installer reuses endpoint
  detection. Changing the CLI flags or the 48 kHz mono contract
  breaks those items and this spec must be revised first.
- Non-Windows builds keep compiling: the COM layer is
  `#[cfg(windows)]` and the binary reports that routing needs
  Windows. Pure shell logic (CLI, conversion, selection, pipeline)
  is platform-independent and unit-tested everywhere.

## Observability and restrictions

Console output only: chosen devices, settings, one peak line per
second, and errors with module, action and reason. No audio content,
device serials or personal data are logged. Restriction: shared-mode
WASAPI only in this slice; exclusive mode, event-driven buffers and
own signed driver are later decisions, not silent upgrades.

## References

- CONTEXTO.md §3 (product), §4 (VB-CABLE), §5 (architecture and
  contract), §6 (version).
- PENDENCIAS.md P1.1 (action, owner, completion criterion).
- SPEC-001 (DSP core contract and ranges).
- Code: `src/shell/cli.rs`, `src/shell/convert.rs`,
  `src/shell/device.rs`, `src/shell/pipeline.rs`,
  `src/shell/windows.rs`, `src/main.rs`.
