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
    /// Voice test: processed frames being recorded for playback.
    test_recording: bool,
    test_buffer: Vec<f32>,
}

/// Voice-test recording length, seconds of processed audio.
pub const VOICE_TEST_SECONDS: f32 = 5.0;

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
            compression: live.compression,
            gate_threshold_db: Some(live.gate_threshold_db),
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
            test_recording: false,
            test_buffer: Vec::new(),
        })
    }

    /// Applies live panel controls. Invalid values are rejected and
    /// the previous settings keep running.
    pub fn set_live(&mut self, live: LiveSettings) -> Result<(), PipelineError> {
        self.chain.set_gain_db(live.gain_db)?;
        self.chain.set_compression(live.compression)?;
        self.chain.set_gate_threshold_db(live.gate_threshold_db)?;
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
                // With music loud in the speakers, RNNoise
                // cannot tell the author's voice from the music
                // and erases both. In voice-over mode, ease the
                // strength down while the reference is loud so
                // the voice survives; the echo canceller and
                // suppressor handle the music itself.
                let reference_rms = frame_rms(&reference);
                let strength = if self.live.voice_over_speakers && reference_rms > 0.05 {
                    self.live.noise_strength * 0.4
                } else {
                    self.live.noise_strength
                };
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
        // Voice test tap: exactly what the friend hears, after
        // every processing stage, at the contract rate.
        if self.test_recording {
            let cap = (CONTRACT_RATE as f32 * VOICE_TEST_SECONDS) as usize;
            let room = cap.saturating_sub(self.test_buffer.len());
            let take = room.min(frame.len());
            self.test_buffer.extend_from_slice(&frame[..take]);
        }
    }

    /// Starts recording processed audio for the voice test.
    pub fn start_voice_test_recording(&mut self) {
        self.test_buffer.clear();
        self.test_recording = true;
    }

    /// Discards an in-progress voice-test recording.
    pub fn cancel_voice_test_recording(&mut self) {
        self.test_recording = false;
        self.test_buffer.clear();
    }

    /// Seconds of processed audio recorded so far.
    pub fn voice_test_recorded_seconds(&self) -> f32 {
        self.test_buffer.len() as f32 / CONTRACT_RATE as f32
    }

    /// True once the full voice-test length is recorded.
    pub fn voice_test_recording_full(&self) -> bool {
        self.test_buffer.len() >= (CONTRACT_RATE as f32 * VOICE_TEST_SECONDS) as usize
    }

    /// Ends the recording and returns the processed samples at
    /// the contract rate (48 kHz mono).
    pub fn take_voice_test_recording(&mut self) -> Vec<f32> {
        self.test_recording = false;
        std::mem::take(&mut self.test_buffer)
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
mod tests;
