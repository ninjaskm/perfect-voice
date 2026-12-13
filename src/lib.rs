//! Perfect Voice DSP core.
//!
//! Pure audio logic only: no UI, no operating-system audio, no network.
//! The Windows shell (WASAPI capture, echo cancellation, noise removal,
//! VB-CABLE routing, tray UI) will feed this core 48 kHz mono `f32`
//! frames. See CONTEXTO.md for the module contract.

pub mod dsp;

/// Product version, derived from the VERSION file by build.rs.
pub const VERSION: &str = env!("PERFECT_VOICE_VERSION");

/// Product name shown to users.
pub const NAME: &str = "Perfect Voice";
