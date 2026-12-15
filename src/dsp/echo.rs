//! Adaptive echo cancellation: pure-Rust NLMS over the speaker
//! reference history. The microphone frame and the reference frame
//! arrive aligned to the 48 kHz contract (CONTEXTO.md §5); the
//! filter learns the room path from speakers to microphone and
//! subtracts its estimate, so friends' voices do not return.
//!
//! This is the first engine decided in CONTEXTO.md §4. If the
//! author's real-room test fails it, WebRTC AEC3 replaces this
//! module behind the same interface.

use super::{check_range, sanitize, DspError};

/// Filter length: 2048 taps at 48 kHz cover about 43 ms of room
/// path, enough for speaker-to-microphone delay plus early
/// reflections in a normal room.
pub const ECHO_TAPS: usize = 2048;

/// How hard the canceller adapts. Speakers mode adapts faster
/// because the echo is loud; headphones mode is lighter so a small
/// leak never damages the voice (PENDENCIAS.md P2.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EchoMode {
    Speakers,
    Headphones,
}

impl EchoMode {
    fn step_size(self) -> f32 {
        match self {
            EchoMode::Speakers => 1.2,
            EchoMode::Headphones => 0.5,
        }
    }
}

/// NLMS adaptive echo canceller with double-talk protection.
#[derive(Debug, Clone, PartialEq)]
pub struct EchoCanceller {
    weights: Vec<f32>,
    /// Reference history, newest sample last.
    history: Vec<f32>,
    mode: EchoMode,
    /// Running reference power for the NLMS normalization.
    power: f32,
}

impl EchoCanceller {
    pub fn new(mode: EchoMode) -> Self {
        Self::with_taps(mode, ECHO_TAPS)
    }

    pub fn with_taps(mode: EchoMode, taps: usize) -> Self {
        let taps = taps.max(1);
        Self {
            weights: vec![0.0; taps],
            history: vec![0.0; taps],
            mode,
            power: 0.0,
        }
    }

    pub fn set_mode(&mut self, mode: EchoMode) {
        self.mode = mode;
    }

    pub fn mode(&self) -> EchoMode {
        self.mode
    }

    /// Validates a step size override; kept for tests and tuning.
    pub fn check_step_size(step: f32) -> Result<f32, DspError> {
        check_range("echo_step_size", step, 0.0, 2.0)
    }

    /// Cancels echo in one microphone frame using the matching
    /// reference frame. Both frames are contract-rate mono; the
    /// shorter one bounds the work and extra microphone samples
    /// pass through sanitized.
    pub fn process(&mut self, microphone: &mut [f32], reference: &[f32]) {
        let step = self.mode.step_size();
        let taps = self.weights.len();
        for (index, sample) in microphone.iter_mut().enumerate() {
            let mic = sanitize(*sample);
            let reference_sample = reference.get(index).copied().map(sanitize).unwrap_or(0.0);
            // Shift the reference history and append the new sample.
            self.history.copy_within(1.., 0);
            self.history[taps - 1] = reference_sample;
            self.power += (reference_sample * reference_sample - self.power) / 512.0;

            // Echo estimate: dot product, newest reference first.
            let mut estimate = 0.0f32;
            for tap in 0..taps {
                estimate += self.weights[tap] * self.history[taps - 1 - tap];
            }
            let error = mic - estimate;
            *sample = error;

            // Double-talk protection: when the microphone is far
            // louder than anything the reference could explain, the
            // author is talking; freeze adaptation so his voice is
            // not learned as echo.
            let reference_level = self.power.sqrt();
            let double_talk = mic.abs() > 4.0 * reference_level + 0.05;
            if double_talk || reference_level < 1e-5 {
                continue;
            }
            // NLMS update with leakage so stale paths fade out.
            let norm = step / (self.power * taps as f32 + 1e-6);
            for tap in 0..taps {
                let input = self.history[taps - 1 - tap];
                self.weights[tap] = 0.999999 * self.weights[tap] + norm * error * input;
            }
        }
        // Divergence guard: a corrupted or runaway filter must
        // never learn to cancel the author's voice itself, which
        // is heard as the voice vanishing mid-call. A healthy
        // room path keeps the weight energy modest; beyond the
        // limit the filter restarts clean instead of eating voice.
        let energy: f32 = self.weights.iter().map(|w| w * w).sum();
        if !energy.is_finite() || energy > 4.0 {
            self.weights.iter_mut().for_each(|w| *w = 0.0);
            self.power = 0.0;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn noise(seed: &mut u32) -> f32 {
        // Small deterministic pseudo-random source for tests.
        *seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        ((*seed >> 9) as f32 / (1 << 23) as f32) - 1.0
    }

    fn rms(samples: &[f32]) -> f32 {
        (samples.iter().map(|s| s * s).sum::<f32>() / samples.len() as f32).sqrt()
    }

    #[test]
    fn known_echo_is_reduced() {
        // Reference noise reaches the microphone delayed by 200
        // samples and scaled by 0.5, with no voice on top. After
        // adaptation the residual must be far below the echo.
        let total = 48_000 * 2;
        let mut seed = 42u32;
        let reference: Vec<f32> = (0..total).map(|_| 0.4 * noise(&mut seed)).collect();
        let mut microphone: Vec<f32> = (0..total)
            .map(|i| {
                if i >= 200 {
                    0.5 * reference[i - 200]
                } else {
                    0.0
                }
            })
            .collect();
        let echo_rms = rms(&microphone[total - 48_000..]);
        let mut canceller = EchoCanceller::new(EchoMode::Speakers);
        for frame in 0..total / 480 {
            let start = frame * 480;
            canceller.process(
                &mut microphone[start..start + 480],
                &reference[start..start + 480],
            );
        }
        let residual_rms = rms(&microphone[total - 48_000..]);
        assert!(
            residual_rms < echo_rms * 0.25,
            "echo {echo_rms} residual {residual_rms}"
        );
    }

    #[test]
    fn voice_without_echo_passes() {
        // Silent reference: the voice must pass untouched.
        let mut canceller = EchoCanceller::new(EchoMode::Speakers);
        let mut microphone: Vec<f32> = (0..4_800)
            .map(|i| 0.3 * (2.0 * std::f32::consts::PI * 220.0 * i as f32 / 48_000.0).sin())
            .collect();
        let original = microphone.clone();
        let reference = vec![0.0; 4_800];
        for frame in 0..10 {
            let start = frame * 480;
            canceller.process(
                &mut microphone[start..start + 480],
                &reference[start..start + 480],
            );
        }
        assert_eq!(microphone, original);
    }

    #[test]
    fn double_talk_voice_is_not_learned_away() {
        // Loud voice over quiet reference: output keeps the voice.
        let mut canceller = EchoCanceller::new(EchoMode::Speakers);
        let mut seed = 7u32;
        let reference: Vec<f32> = (0..48_000).map(|_| 0.01 * noise(&mut seed)).collect();
        let mut microphone: Vec<f32> = (0..48_000)
            .map(|i| 0.4 * (2.0 * std::f32::consts::PI * 180.0 * i as f32 / 48_000.0).sin())
            .collect();
        for frame in 0..100 {
            let start = frame * 480;
            canceller.process(
                &mut microphone[start..start + 480],
                &reference[start..start + 480],
            );
        }
        let out_rms = rms(&microphone[24_000..]);
        assert!(out_rms > 0.2, "voice rms {out_rms}");
    }

    #[test]
    fn runaway_weights_are_reset_instead_of_eating_voice() {
        // Corrupt the filter directly, then feed voice over a
        // quiet reference: the guard must clear the weights and
        // the voice must survive.
        let mut canceller = EchoCanceller::new(EchoMode::Speakers);
        canceller.weights.iter_mut().for_each(|w| *w = 1.0);
        let mut microphone: Vec<f32> = (0..4_800)
            .map(|i| 0.3 * (2.0 * std::f32::consts::PI * 220.0 * i as f32 / 48_000.0).sin())
            .collect();
        let reference = vec![0.0; 4_800];
        canceller.process(&mut microphone, &reference);
        assert!(canceller.weights.iter().all(|w| *w == 0.0));
        assert!(rms(&microphone) > 0.15, "voice rms {}", rms(&microphone));
    }

    #[test]
    fn non_finite_and_short_reference_are_safe() {
        let mut canceller = EchoCanceller::with_taps(EchoMode::Headphones, 64);
        let mut microphone = vec![f32::NAN, f32::INFINITY, 0.5, -0.5];
        canceller.process(&mut microphone, &[0.1]);
        assert!(microphone.iter().all(|s| s.is_finite()));
        assert!(EchoCanceller::check_step_size(2.1).is_err());
        assert!(EchoCanceller::check_step_size(f32::NAN).is_err());
        assert!(EchoCanceller::check_step_size(0.5).is_ok());
    }
}
