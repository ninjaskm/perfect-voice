//! The routing pipeline between the endpoints: microphone samples
//! and speaker reference in, processed render samples out. Pure
//! logic over the DSP core, so frame handling, echo/noise stages,
//! the latency cap and peak metering are tested without hardware.
//!
//! Order (CONTEXTO.md §5): echo cancellation -> RNNoise noise
//! removal -> high-pass -> gate -> tone -> gain -> limiter ->
//! residual speaker-audio suppression (after the gain, so echo
//! residue is never re-amplified by up to +40 dB).

use super::convert::{ConvertError, Resampler};
use super::shared::LiveSettings;
use crate::dsp::{ChainSettings, DspError, EchoCanceller, SpeakerSuppressor, VoiceChain};
use std::collections::VecDeque;
use std::fmt;

/// Contract rate between shell and core (CONTEXTO.md §5).
pub const CONTRACT_RATE: u32 = 48_000;
/// Contract frame: 10 ms at 48 kHz.
pub const FRAME_SAMPLES: usize = 480;
/// The render ring never holds more than half a second, so a stall
/// can never turn into growing latency; oldest audio drops first.
pub const MAX_RING_SECONDS: f32 = 0.5;
/// Reference audio kept for alignment. Capped at 100 ms: the
/// NLMS filter covers about 43 ms of room path, so a reference
/// queue allowed to lag half a second would pair the microphone
/// with speaker audio far outside the filter and cancellation
/// would silently stop working. Oldest reference drops first.
const MAX_REFERENCE_SAMPLES: usize = 4_800;

#[derive(Debug)]
pub enum PipelineError {
    Convert(ConvertError),
    Dsp(DspError),
}

impl fmt::Display for PipelineError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            PipelineError::Convert(err) => write!(f, "{err}"),
            PipelineError::Dsp(err) => write!(f, "{err}"),
        }
    }
}

impl std::error::Error for PipelineError {}

impl From<ConvertError> for PipelineError {
    fn from(err: ConvertError) -> Self {
        PipelineError::Convert(err)
    }
}

impl From<DspError> for PipelineError {
    fn from(err: DspError) -> Self {
        PipelineError::Dsp(err)
    }
}

pub struct Pipeline {
    input_resampler: Resampler,
    reference_resampler: Resampler,
    output_resampler: Resampler,
    echo: EchoCanceller,
    suppressor: SpeakerSuppressor,
    denoise: Option<Box<nnnoiseless::DenoiseState<'static>>>,
    chain: VoiceChain,
    live: LiveSettings,
    /// Contract-rate microphone samples waiting for a full frame.
    pending: Vec<f32>,
    /// Contract-rate reference samples waiting to pair with frames.
    reference: VecDeque<f32>,
    /// Processed mono samples at the render rate, ready to encode.
    ring: VecDeque<f32>,
    max_ring: usize,
    input_peak: f32,
    output_peak: f32,
    reference_peak: f32,
}

impl Pipeline {
    pub fn new(
        capture_rate: u32,
        render_rate: u32,
        reference_rate: u32,
        live: LiveSettings,
    ) -> Result<Self, PipelineError> {
        let settings = ChainSettings {
            sample_rate: CONTRACT_RATE as f32,
            gain_db: live.gain_db,
            bass_db: live.bass_db,
            treble_db: live.treble_db,
            ..ChainSettings::default()
        };
        let mut echo = EchoCanceller::new(live.echo_mode);
        echo.set_voice_over_speakers(live.voice_over_speakers);
        let mut suppressor = SpeakerSuppressor::new();
        suppressor.set_voice_over_speakers(live.voice_over_speakers);
        Ok(Self {
            input_resampler: Resampler::new(capture_rate, CONTRACT_RATE)?,
            reference_resampler: Resampler::new(reference_rate, CONTRACT_RATE)?,
            output_resampler: Resampler::new(CONTRACT_RATE, render_rate)?,
            echo,
            suppressor,
            denoise: if live.noise_enabled {
                Some(nnnoiseless::DenoiseState::new())
            } else {
                None
            },
            chain: VoiceChain::new(settings)?,
            live,
            pending: Vec::with_capacity(FRAME_SAMPLES * 2),
            reference: VecDeque::new(),
            ring: VecDeque::new(),
            max_ring: (render_rate as f32 * MAX_RING_SECONDS) as usize,
            input_peak: 0.0,
            output_peak: 0.0,
            reference_peak: 0.0,
        })
    }

    /// Applies live panel controls. Invalid values are rejected and
    /// the previous settings keep running.
    pub fn set_live(&mut self, live: LiveSettings) -> Result<(), PipelineError> {
        self.chain.set_gain_db(live.gain_db)?;
        self.chain.set_tone_db(live.bass_db, live.treble_db)?;
        if live.noise_strength < 0.0
            || live.noise_strength > 1.0
            || !live.noise_strength.is_finite()
        {
            return Err(PipelineError::Dsp(DspError::OutOfRange {
                name: "noise_strength",
                value: live.noise_strength,
                min: 0.0,
                max: 1.0,
            }));
        }
        self.echo.set_mode(live.echo_mode);
        self.echo.set_voice_over_speakers(live.voice_over_speakers);
        self.suppressor
            .set_voice_over_speakers(live.voice_over_speakers);
        if live.noise_enabled && self.denoise.is_none() {
            self.denoise = Some(nnnoiseless::DenoiseState::new());
        }
        if !live.noise_enabled {
            self.denoise = None;
        }
        self.live = live;
        Ok(())
    }

    /// Feeds decoded mono reference samples (what the speakers or
    /// headphones are playing) at the reference endpoint rate.
    pub fn push_reference(&mut self, mono: &[f32]) {
        for sample in mono {
            if sample.is_finite() {
                self.reference_peak = self.reference_peak.max(sample.abs());
            }
        }
        let mut contract = Vec::new();
        self.reference_resampler.process(mono, &mut contract);
        self.reference.extend(contract);
        while self.reference.len() > MAX_REFERENCE_SAMPLES {
            self.reference.pop_front();
        }
    }

    /// Feeds decoded mono capture samples at the capture rate.
    pub fn push_capture(&mut self, mono: &[f32]) {
        for sample in mono {
            if sample.is_finite() {
                self.input_peak = self.input_peak.max(sample.abs());
            }
        }
        let mut contract = Vec::new();
        self.input_resampler.process(mono, &mut contract);
        self.pending.extend_from_slice(&contract);
        while self.pending.len() >= FRAME_SAMPLES {
            let mut frame: Vec<f32> = self.pending.drain(..FRAME_SAMPLES).collect();
            self.process_frame(&mut frame);
            for sample in &frame {
                self.output_peak = self.output_peak.max(sample.abs());
            }
            let mut rendered = Vec::new();
            self.output_resampler.process(&frame, &mut rendered);
            self.ring.extend(rendered);
        }
        // Latency cap: drop the oldest audio beyond half a second.
        while self.ring.len() > self.max_ring {
            self.ring.pop_front();
        }
    }

    fn process_frame(&mut self, frame: &mut [f32]) {
        // Pair the frame with the oldest reference samples; missing
        // reference is silence, so cancellation simply does nothing.
        let mut reference = [0.0f32; FRAME_SAMPLES];
        for slot in reference.iter_mut() {
            *slot = self.reference.pop_front().unwrap_or(0.0);
        }
        if self.live.echo_enabled {
            self.echo.process(frame, &reference);
        }
        if self.live.noise_enabled {
            if let Some(denoise) = self.denoise.as_mut() {
                // RNNoise works in i16 scale at 48 kHz, 480 samples.
                let scaled: Vec<f32> = frame
                    .iter()
                    .map(|s| {
                        if s.is_finite() {
                            s.clamp(-1.0, 1.0) * 32_767.0
                        } else {
                            0.0
                        }
                    })
                    .collect();
                let mut cleaned = [0.0f32; FRAME_SAMPLES];
                denoise.process_frame(&mut cleaned, &scaled);
                let strength = self.live.noise_strength;
                let dry_rms = frame_rms(frame);
                for (sample, wet) in frame.iter_mut().zip(cleaned.iter()) {
                    let wet = (wet / 32_767.0).clamp(-1.0, 1.0);
                    *sample = *sample * (1.0 - strength) + wet * strength;
                }
                // Voice floor: at high strength RNNoise can decide
                // a quiet voice is noise and erase it, which the
                // friend hears as the voice vanishing or going
                // quiet (author's report, 2026-12-13). When the
                // dry frame clearly carries sound, the blend may
                // never drop it below a third of its level.
                let blended_rms = frame_rms(frame);
                let floor_rms = dry_rms * 0.35;
                if dry_rms > 0.003 && blended_rms < floor_rms {
                    let scale = if blended_rms > 1e-6 {
                        (floor_rms / blended_rms).min(8.0)
                    } else {
                        0.0
                    };
                    if scale > 1.0 {
                        for sample in frame.iter_mut() {
                            *sample = (*sample * scale).clamp(-1.0, 1.0);
                        }
                    }
                }
            }
        }
        // Natural-scale level before the gain chain: this is what
        // the suppressor compares against the speaker reference
        // to tell echo residue from the author's voice.
        let microphone_rms = (frame
            .iter()
            .map(|s| if s.is_finite() { s * s } else { 0.0 })
            .sum::<f32>()
            / frame.len().max(1) as f32)
            .sqrt();
        self.chain.process(frame);
        if self.live.remove_speaker_audio {
            self.suppressor.process(frame, microphone_rms, &reference);
        } else {
            self.suppressor.reset();
        }
    }

    /// Takes up to `frames` mono render samples; missing samples are
    /// silence (underrun), never stale audio repeated.
    pub fn fill_render(&mut self, frames: usize) -> Vec<f32> {
        let mut out = Vec::with_capacity(frames);
        for _ in 0..frames {
            out.push(self.ring.pop_front().unwrap_or(0.0));
        }
        out
    }

    pub fn buffered_frames(&self) -> usize {
        self.ring.len()
    }

    /// Peak levels since the last call, in dBFS, resetting the meter.
    /// Silence reports -120 dBFS instead of negative infinity.
    pub fn take_peaks_db(&mut self) -> (f32, f32) {
        let (input_db, output_db, _, _) = self.take_levels();
        (input_db, output_db)
    }

    /// Everything the watchdog and the meters need: input,
    /// output and reference peaks in dBFS plus the suppressor's
    /// current attenuation. Resets the peak meters.
    pub fn take_levels(&mut self) -> (f32, f32, f32, f32) {
        let levels = (
            peak_db(self.input_peak),
            peak_db(self.output_peak),
            peak_db(self.reference_peak),
            self.suppressor.gain(),
        );
        self.input_peak = 0.0;
        self.output_peak = 0.0;
        self.reference_peak = 0.0;
        levels
    }
}

fn frame_rms(frame: &[f32]) -> f32 {
    if frame.is_empty() {
        return 0.0;
    }
    (frame
        .iter()
        .map(|s| if s.is_finite() { s * s } else { 0.0 })
        .sum::<f32>()
        / frame.len() as f32)
        .sqrt()
}

fn peak_db(peak: f32) -> f32 {
    if peak <= 0.0 {
        -120.0
    } else {
        (20.0 * peak.log10()).max(-120.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dsp::EchoMode;

    fn live(gain_db: f32) -> LiveSettings {
        LiveSettings {
            gain_db,
            bass_db: 0.0,
            treble_db: 0.0,
            echo_enabled: false,
            echo_mode: EchoMode::Speakers,
            remove_speaker_audio: false,
            voice_over_speakers: false,
            noise_enabled: false,
            noise_strength: 0.8,
        }
    }

    fn sine(amplitude: f32, samples: usize, rate: u32) -> Vec<f32> {
        (0..samples)
            .map(|i| {
                amplitude * (2.0 * std::f32::consts::PI * 440.0 * i as f32 / rate as f32).sin()
            })
            .collect()
    }

    #[test]
    fn voice_flows_from_capture_to_render() {
        let mut pipeline = Pipeline::new(48_000, 48_000, 48_000, live(0.0)).unwrap();
        pipeline.push_capture(&sine(0.3, 48_000, 48_000));
        let out = pipeline.fill_render(24_000);
        let peak = out[12_000..].iter().fold(0.0f32, |p, s| p.max(s.abs()));
        assert!(peak > 0.2 && peak < 0.35, "peak {peak}");
    }

    #[test]
    fn gain_makes_quiet_voice_louder() {
        let mut pipeline = Pipeline::new(48_000, 48_000, 48_000, live(20.0)).unwrap();
        pipeline.push_capture(&sine(0.01, 48_000, 48_000));
        let out = pipeline.fill_render(24_000);
        let peak = out[12_000..].iter().fold(0.0f32, |p, s| p.max(s.abs()));
        assert!(peak > 0.07 && peak < 0.14, "peak {peak}");
    }

    #[test]
    fn live_gain_change_applies_without_restart() {
        let mut pipeline = Pipeline::new(48_000, 48_000, 48_000, live(0.0)).unwrap();
        pipeline.push_capture(&sine(0.01, 24_000, 48_000));
        let quiet = pipeline.fill_render(24_000);
        let quiet_peak = quiet[12_000..].iter().fold(0.0f32, |p, s| p.max(s.abs()));
        pipeline.set_live(live(20.0)).unwrap();
        pipeline.push_capture(&sine(0.01, 48_000, 48_000));
        let loud = pipeline.fill_render(24_000);
        let loud_peak = loud[12_000..].iter().fold(0.0f32, |p, s| p.max(s.abs()));
        assert!(
            loud_peak > quiet_peak * 5.0,
            "quiet {quiet_peak} loud {loud_peak}"
        );
        assert!(pipeline.set_live(live(41.0)).is_err());
    }

    #[test]
    fn different_endpoint_rates_are_converted() {
        let mut pipeline = Pipeline::new(44_100, 48_000, 48_000, live(0.0)).unwrap();
        pipeline.push_capture(&sine(0.3, 44_100, 44_100));
        assert!(
            pipeline.buffered_frames() > 23_000 && pipeline.buffered_frames() <= 24_000,
            "buffered {}",
            pipeline.buffered_frames()
        );
        let out = pipeline.fill_render(24_000);
        let peak = out[12_000..].iter().fold(0.0f32, |p, s| p.max(s.abs()));
        assert!(peak > 0.2 && peak < 0.35, "peak {peak}");
    }

    #[test]
    fn underrun_renders_silence() {
        let mut pipeline = Pipeline::new(48_000, 48_000, 48_000, live(0.0)).unwrap();
        let out = pipeline.fill_render(480);
        assert_eq!(out.len(), 480);
        assert!(out.iter().all(|s| *s == 0.0));
    }

    #[test]
    fn ring_is_capped_at_half_a_second() {
        let mut pipeline = Pipeline::new(48_000, 48_000, 48_000, live(0.0)).unwrap();
        pipeline.push_capture(&sine(0.3, 96_000, 48_000));
        assert!(pipeline.buffered_frames() <= 24_000);
        assert!(pipeline.buffered_frames() > 23_000);
    }

    #[test]
    fn peaks_report_and_reset() {
        let mut pipeline = Pipeline::new(48_000, 48_000, 48_000, live(0.0)).unwrap();
        let (input_db, output_db) = pipeline.take_peaks_db();
        assert_eq!(input_db, -120.0);
        assert_eq!(output_db, -120.0);

        pipeline.push_capture(&sine(0.5, 48_000, 48_000));
        let (input_db, output_db) = pipeline.take_peaks_db();
        assert!(input_db > -7.0 && input_db < -5.0, "input {input_db}");
        assert!(output_db > -8.0 && output_db < -4.0, "output {output_db}");
        let (input_db, _) = pipeline.take_peaks_db();
        assert_eq!(input_db, -120.0);
    }

    #[test]
    fn levels_report_reference_and_suppressor() {
        let mut settings = live(40.0);
        settings.remove_speaker_audio = true;
        let mut pipeline = Pipeline::new(48_000, 48_000, 48_000, settings).unwrap();
        // Speakers playing, author silent: reference peak shows,
        // suppressor ducks, and the watchdog can tell this apart
        // from a vanished voice.
        for _ in 0..50 {
            pipeline.push_reference(&vec![0.3; 480]);
            pipeline.push_capture(&vec![0.03; 480]);
        }
        let (input_db, _, reference_db, suppressor_gain) = pipeline.take_levels();
        assert!(input_db > -32.0 && input_db < -28.0, "input {input_db}");
        assert!(
            reference_db > -12.0 && reference_db < -8.0,
            "reference {reference_db}"
        );
        assert!(suppressor_gain < 0.2, "suppressor {suppressor_gain}");
        let (_, _, reference_db, _) = pipeline.take_levels();
        assert_eq!(reference_db, -120.0);
    }

    #[test]
    fn invalid_settings_are_rejected() {
        assert!(Pipeline::new(48_000, 48_000, 48_000, live(41.0)).is_err());
        let mut bad_tone = live(0.0);
        bad_tone.bass_db = 13.0;
        assert!(Pipeline::new(48_000, 48_000, 48_000, bad_tone).is_err());
        assert!(Pipeline::new(0, 48_000, 48_000, live(0.0)).is_err());
        assert!(Pipeline::new(48_000, 0, 48_000, live(0.0)).is_err());
        assert!(Pipeline::new(48_000, 48_000, 0, live(0.0)).is_err());
    }

    #[test]
    fn noise_removal_reduces_steady_noise() {
        // Steady white noise with no voice: RNNoise at full strength
        // must pull the level down compared to the dry path.
        let mut seed = 99u32;
        let noise: Vec<f32> = (0..48_000 * 2)
            .map(|_| {
                seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                0.2 * (((seed >> 9) as f32 / (1 << 23) as f32) - 1.0)
            })
            .collect();
        let rms = |samples: &[f32]| {
            (samples.iter().map(|s| s * s).sum::<f32>() / samples.len() as f32).sqrt()
        };
        let mut dry = Pipeline::new(48_000, 48_000, 48_000, live(0.0)).unwrap();
        dry.push_capture(&noise);
        let dry_out = dry.fill_render(24_000);
        let mut wet_settings = live(0.0);
        wet_settings.noise_enabled = true;
        wet_settings.noise_strength = 1.0;
        let mut wet = Pipeline::new(48_000, 48_000, 48_000, wet_settings).unwrap();
        // Warm the denoiser up so the comparison is steady-state.
        wet.push_capture(&noise);
        let _ = wet.fill_render(24_000);
        wet.push_capture(&noise);
        let wet_out = wet.fill_render(24_000);
        assert!(
            rms(&wet_out[12_000..]) < rms(&dry_out[12_000..]) * 0.8,
            "dry {} wet {}",
            rms(&dry_out[12_000..]),
            rms(&wet_out[12_000..])
        );
    }

    #[test]
    fn echo_stage_uses_reference() {
        // Microphone hears only delayed reference; with echo on the
        // output must end up quieter than with echo off.
        let total = 48_000 * 2;
        let mut seed = 5u32;
        let reference: Vec<f32> = (0..total)
            .map(|_| {
                seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                0.4 * (((seed >> 9) as f32 / (1 << 23) as f32) - 1.0)
            })
            .collect();
        let microphone: Vec<f32> = (0..total)
            .map(|i| {
                if i >= 150 {
                    0.5 * reference[i - 150]
                } else {
                    0.0
                }
            })
            .collect();
        let rms = |samples: &[f32]| {
            (samples.iter().map(|s| s * s).sum::<f32>() / samples.len() as f32).sqrt()
        };
        let run = |echo: bool| {
            let mut settings = live(0.0);
            settings.echo_enabled = echo;
            let mut pipeline = Pipeline::new(48_000, 48_000, 48_000, settings).unwrap();
            let mut out = Vec::new();
            for frame in 0..total / 480 {
                let start = frame * 480;
                pipeline.push_reference(&reference[start..start + 480]);
                pipeline.push_capture(&microphone[start..start + 480]);
                out.extend(pipeline.fill_render(480));
            }
            rms(&out[total - 24_000..])
        };
        assert!(run(true) < run(false) * 0.6);
    }

    #[test]
    fn voice_over_loud_speakers_captures_voice_over_music() {
        // Music loud in the speakers for a second, then the
        // author talks over it at the Loud preset gain. With the
        // function on, his voice must come through far stronger
        // than with it off, where the ducking buries it.
        let total = 48_000 * 2;
        let mut seed = 29u32;
        let reference: Vec<f32> = (0..total)
            .map(|_| {
                seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                0.5 * (((seed >> 9) as f32 / (1 << 23) as f32) - 1.0)
            })
            .collect();
        let microphone: Vec<f32> = (0..total)
            .map(|i| {
                let echo = if i >= 150 {
                    0.35 * reference[i - 150]
                } else {
                    0.0
                };
                let voice = if i >= 48_000 {
                    0.18 * (2.0 * std::f32::consts::PI * 180.0 * i as f32 / 48_000.0).sin()
                } else {
                    0.0
                };
                echo + voice
            })
            .collect();
        let rms = |samples: &[f32]| {
            (samples.iter().map(|s| s * s).sum::<f32>() / samples.len() as f32).sqrt()
        };
        let run = |voice_over: bool| {
            let mut settings = live(40.0);
            settings.echo_enabled = true;
            settings.remove_speaker_audio = true;
            settings.voice_over_speakers = voice_over;
            let mut pipeline = Pipeline::new(48_000, 48_000, 48_000, settings).unwrap();
            let mut out = Vec::new();
            for frame in 0..total / 480 {
                let start = frame * 480;
                pipeline.push_reference(&reference[start..start + 480]);
                pipeline.push_capture(&microphone[start..start + 480]);
                out.extend(pipeline.fill_render(480));
            }
            rms(&out[total - 24_000..])
        };
        let off = run(false);
        let on = run(true);
        assert!(on > off * 1.8, "voice over off {off} on {on}");
        assert!(on > 0.15, "voice over output {on}");
    }

    #[test]
    fn remove_speaker_audio_switch_ducks_echo_after_gain() {
        // Author silent, speakers playing into the microphone, at
        // the Loud preset gain: with the switch on the friend must
        // hear far less speaker audio than with it off, proving
        // the suppression sits after the +40 dB gain.
        let total = 48_000 * 2;
        let mut seed = 17u32;
        let reference: Vec<f32> = (0..total)
            .map(|_| {
                seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                0.35 * (((seed >> 9) as f32 / (1 << 23) as f32) - 1.0)
            })
            .collect();
        let microphone: Vec<f32> = (0..total)
            .map(|i| {
                if i >= 150 {
                    0.08 * reference[i - 150]
                } else {
                    0.0
                }
            })
            .collect();
        let rms = |samples: &[f32]| {
            (samples.iter().map(|s| s * s).sum::<f32>() / samples.len() as f32).sqrt()
        };
        let run = |remove: bool| {
            let mut settings = live(40.0);
            // Echo cancellation off isolates the switch: this test
            // proves the ducking itself, after the +40 dB gain.
            settings.echo_enabled = false;
            settings.remove_speaker_audio = remove;
            let mut pipeline = Pipeline::new(48_000, 48_000, 48_000, settings).unwrap();
            let mut out = Vec::new();
            for frame in 0..total / 480 {
                let start = frame * 480;
                pipeline.push_reference(&reference[start..start + 480]);
                pipeline.push_capture(&microphone[start..start + 480]);
                out.extend(pipeline.fill_render(480));
            }
            rms(&out[total - 24_000..])
        };
        let off = run(false);
        let on = run(true);
        assert!(on < off * 0.25, "switch off {off} on {on}");
    }
}
