//! Perfect Voice: virtual microphone for Discord and games.
//!
//! `dsp` is the pure audio core (no UI, no operating system, no
//! network). `shell` is everything around it: CLI, device selection,
//! format conversion and, on Windows, the WASAPI capture/render loop
//! feeding VB-CABLE. The shell feeds the core 48 kHz mono `f32`
//! frames. See CONTEXTO.md and docs/specs/ for the contracts.

pub mod dsp;
pub mod shell;

/// Product version, derived from the VERSION file by build.rs.
pub const VERSION: &str = env!("PERFECT_VOICE_VERSION");

/// Product name shown to users.
pub const NAME: &str = "Perfect Voice";
