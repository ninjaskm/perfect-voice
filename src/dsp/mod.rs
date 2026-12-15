//! Small, single-purpose DSP blocks. Each block validates its settings
//! at construction (fail fast) and then processes `f32` samples in place.

pub mod biquad;
pub mod chain;
pub mod compressor;
pub mod echo;
pub mod error;
pub mod gain;
pub mod gate;
pub mod limiter;
pub mod suppress;
pub mod tone;

pub use chain::{ChainSettings, VoiceChain};
pub use compressor::Compressor;
pub use echo::{EchoCanceller, EchoMode};
pub use error::DspError;
pub use gain::Gain;
pub use gate::NoiseGate;
pub use limiter::Limiter;
pub use suppress::SpeakerSuppressor;
pub use tone::ToneEq;

/// A non-finite sample must never reach the output: it becomes silence.
pub(crate) fn sanitize(sample: f32) -> f32 {
    if sample.is_finite() {
        sample
    } else {
        0.0
    }
}

/// Shared validation for a finite value inside an inclusive range.
pub(crate) fn check_range(
    name: &'static str,
    value: f32,
    min: f32,
    max: f32,
) -> Result<f32, DspError> {
    if !value.is_finite() || value < min || value > max {
        return Err(DspError::OutOfRange {
            name,
            value,
            min,
            max,
        });
    }
    Ok(value)
}
