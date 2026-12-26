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
use crate::dsp::{ChainSettings, DspError, SpeakerSuppressor, VoiceChain};
use sonora::config::EchoCanceller as Aec3Config;
use sonora::{AudioProcessing, Config as ApmConfig, StreamConfig};
use std::collections::VecDeque;
use std::fmt;

/// Contract rate between shell and core (CONTEXTO.md §5).
pub const CONTRACT_RATE: u32 = 48_000;
/// Contract frame: 10 ms at 48 kHz.
pub const FRAME_SAMPLES: usize = 480;
/// The render ring never holds more than half a second, so a stall
/// can never turn into growing latency; oldest audio drops first.
pub const MAX_RING_SECONDS: f32 = 0.5;
/// Reference audio kept for alignment. Capped at 100 ms so the
/// reference paired with a microphone frame is never far from
/// what the speakers just played; AEC3 estimates the exact
/// delay itself. Oldest reference drops first.
const MAX_REFERENCE_SAMPLES: usize = 4_800;

/// Embedded personal music model weights (87 KB), staged by
/// build.rs into OUT_DIR. The model file itself is gitignored and
/// never published; without it the staged bytes are empty, the
/// model below is None and voice-over mode falls back to the
/// stock RNNoise model, so public clones and CI still compile.
static MUSIC_MODEL_BYTES: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/weights-music.rnn"));

fn music_denoise_state() -> Option<Box<nnnoiseless::DenoiseState<'static>>> {
    static MODEL: std::sync::OnceLock<Option<nnnoiseless::RnnModel>> = std::sync::OnceLock::new();
    let model = MODEL.get_or_init(|| nnnoiseless::RnnModel::from_static_bytes(MUSIC_MODEL_BYTES));
    model
        .as_ref()
        .map(|model| nnnoiseless::DenoiseState::with_model(model))
}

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
    /// WebRTC AEC3 (sonora): delay estimation, partitioned
    /// frequency-domain adaptive filter and residual echo
    /// suppression, replacing the hand-rolled NLMS canceller.
    apm: AudioProcessing,
    suppressor: SpeakerSuppressor,
    denoise: Option<Box<nnnoiseless::DenoiseState<'static>>>,
    /// Personal RNNoise model trained on the author's music
    /// (2026-12-15): removes 7-9 dB more speaker music in
    /// pauses than the stock model on his songs. Personal
    /// build only; not for distribution.
    denoise_music: Option<Box<nnnoiseless::DenoiseState<'static>>>,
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
        let stream_config = StreamConfig::new(CONTRACT_RATE, 1);
        let apm = AudioProcessing::builder()
            .config(ApmConfig {
                echo_canceller: Some(Aec3Config::default()),
                ..Default::default()
            })
            .capture_config(stream_config)
            .render_config(stream_config)
            .build();
        let mut suppressor = SpeakerSuppressor::new();
        suppressor.set_voice_over_speakers(live.voice_over_speakers);
        Ok(Self {
            input_resampler: Resampler::new(capture_rate, CONTRACT_RATE)?,
            reference_resampler: Resampler::new(reference_rate, CONTRACT_RATE)?,
            output_resampler: Resampler::new(CONTRACT_RATE, render_rate)?,
            apm,
            suppressor,
            denoise: if live.noise_enabled {
                Some(nnnoiseless::DenoiseState::new())
            } else {
                None
            },
            denoise_music: if live.noise_enabled {
                music_denoise_state()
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
        self.suppressor
            .set_voice_over_speakers(live.voice_over_speakers);
        if live.noise_enabled && self.denoise.is_none() {
            self.denoise = Some(nnnoiseless::DenoiseState::new());
        }
        if live.noise_enabled && self.denoise_music.is_none() {
            self.denoise_music = music_denoise_state();
        }
        if !live.noise_enabled {
            self.denoise = None;
            self.denoise_music = None;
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
            // AEC3: render first (what the speakers play), then
            // capture (microphone with the echo removed). A
            // processing error must never mute the voice: on
            // error the raw frame passes through.
            let mut render_out = [0.0f32; FRAME_SAMPLES];
            let mut capture_out = [0.0f32; FRAME_SAMPLES];
            let render_ok = self
                .apm
                .process_render_f32(&[&reference[..]], &mut [&mut render_out[..]])
                .is_ok();
            if render_ok
                && self
                    .apm
                    .process_capture_f32(&[&frame[..]], &mut [&mut capture_out[..]])
                    .is_ok()
            {
                frame.copy_from_slice(&capture_out);
            }
        }
        if self.live.noise_enabled {
            // Voice over loud speakers uses the personal
            // music-trained model; everything else keeps the
            // stock RNNoise model.
            let use_music_model = self.live.voice_over_speakers && self.denoise_music.is_some();
            let denoise_state = if use_music_model {
                self.denoise_music.as_mut()
            } else {
                self.denoise.as_mut()
            };
            if let Some(denoise) = denoise_state {
                // RNNoise works in i16 scale at 48 kHz, 480 samples.
                // DeepFilterNet3 was tried here on 2026-12-15 and
                // muted the author: after AEC3 his voice level is
                // too low for it and it treats voice as noise.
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
                // Simple wet/dry blend, as in the first
                // versions where the author's voice was clean.
                // Adaptive easing, voice floor and band split
                // were removed 2026-12-15: each layer added its
                // own artifact and the stack became the noise.
                let strength = self.live.noise_strength.clamp(0.0, 1.0);
                for (sample, wet) in frame.iter_mut().zip(cleaned.iter()) {
                    let wet = (wet / 32_767.0).clamp(-1.0, 1.0);
                    *sample = *sample * (1.0 - strength) + wet * strength;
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
        // In voice-over mode the suppressor stays out: it was a
        // patch for the old NLMS canceller, and against AEC3's
        // own residual suppression it only pumps and distorts
        // the voice when the speakers are at maximum (author,
        // 2026-12-15). AEC3 handles the residue itself.
        if self.live.remove_speaker_audio && !self.live.voice_over_speakers {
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

fn peak_db(peak: f32) -> f32 {
    if peak <= 0.0 {
        -120.0
    } else {
        (20.0 * peak.log10()).max(-120.0)
    }
}

#[cfg(test)]
mod tests;
