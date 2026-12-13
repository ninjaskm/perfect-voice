# SPEC-001 — DSP core

Status: implemented in v0.001. The Windows shell is specified by the open
items in PENDENCIAS.md, not here.

## Contract

- Input/output: mono `f32` samples in `[-1.0, 1.0]`, processed in place.
- Sample rate is part of the settings (48 kHz in production use).
- Settings are validated at construction; invalid settings return
  `DspError` and no block is created. Non-finite samples become silence.
- The core imports nothing from UI, OS audio, network or storage.

## Blocks, in chain order

1. `Biquad::high_pass` — RBJ high-pass, default 80 Hz, Q 0.707.
2. `NoiseGate` — threshold in dBFS, 2 ms attack, 120 ms release, smoothed
   gain so it never clicks. Optional.
3. `ToneEq` — low shelf at 200 Hz (Bass) and high shelf at 4 kHz
   (Treble), each -12 to +12 dB.
4. `Gain` — -12 to +40 dB, linear factor `10^(dB/20)`.
5. `Limiter` — hard ceiling in dBFS (default -1), always last, so extreme
   gain can never clip past the ceiling.

Echo cancellation and RNNoise will be inserted before the tone EQ, behind
the same sample contract, when P2/P3 land.

## Acceptance

- Unit tests cover identity at 0 dB, +20 dB = 10x, +40 dB = 100x, limiter
  ceiling at extreme gain, shelf/high-pass steady-state behaviour, gate
  open/closed, silence at max gain, and rejection of out-of-range and
  non-finite settings.
- `cargo test` green on Windows CI and locally.
