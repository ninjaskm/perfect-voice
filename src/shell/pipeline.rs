//! The routing pipeline between the two endpoints: capture samples
//! in, processed render samples out. Pure logic over the DSP core,
//! so frame handling, the latency cap and peak metering are tested
//! without hardware.

use super::convert::{ConvertError, Resampler};
use crate::dsp::{ChainSettings, DspError, VoiceChain};
use std::collections::VecDeque;
use std::fmt;

/// Contract rate between shell and core (CONTEXTO.md §5).
pub const CONTRACT_RATE: u32 = 48_000;
/// Contract frame: 10 ms at 48 kHz.
pub const FRAME_SAMPLES: usize = 480;
/// The render ring never holds more than half a second, so a stall
/// can never turn into growing latency; oldest audio drops first.
pub const MAX_RING_SECONDS: f32 = 0.5;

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
    output_resampler: Resampler,
    chain: VoiceChain,
    /// Contract-rate samples waiting for a full 10 ms frame.
    pending: Vec<f32>,
    /// Processed mono samples at the render rate, ready to encode.
    ring: VecDeque<f32>,
    max_ring: usize,
    input_peak: f32,
    output_peak: f32,
}

impl Pipeline {
    pub fn new(
        capture_rate: u32,
        render_rate: u32,
        gain_db: f32,
        bass_db: f32,
        treble_db: f32,
    ) -> Result<Self, PipelineError> {
        let settings = ChainSettings {
            sample_rate: CONTRACT_RATE as f32,
            gain_db,
            bass_db,
            treble_db,
            ..ChainSettings::default()
        };
        Ok(Self {
            input_resampler: Resampler::new(capture_rate, CONTRACT_RATE)?,
            output_resampler: Resampler::new(CONTRACT_RATE, render_rate)?,
            chain: VoiceChain::new(settings)?,
            pending: Vec::with_capacity(FRAME_SAMPLES * 2),
            ring: VecDeque::new(),
            max_ring: (render_rate as f32 * MAX_RING_SECONDS) as usize,
            input_peak: 0.0,
            output_peak: 0.0,
        })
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
            self.chain.process(&mut frame);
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
        let peaks = (peak_db(self.input_peak), peak_db(self.output_peak));
        self.input_peak = 0.0;
        self.output_peak = 0.0;
        peaks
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
mod tests {
    use super::*;

    fn sine(amplitude: f32, samples: usize, rate: u32) -> Vec<f32> {
        (0..samples)
            .map(|i| {
                amplitude * (2.0 * std::f32::consts::PI * 440.0 * i as f32 / rate as f32).sin()
            })
            .collect()
    }

    #[test]
    fn voice_flows_from_capture_to_render() {
        let mut pipeline = Pipeline::new(48_000, 48_000, 0.0, 0.0, 0.0).unwrap();
        pipeline.push_capture(&sine(0.3, 48_000, 48_000));
        // The ring caps at half a second; render what survived.
        let out = pipeline.fill_render(24_000);
        let peak = out[12_000..].iter().fold(0.0f32, |p, s| p.max(s.abs()));
        assert!(peak > 0.2 && peak < 0.35, "peak {peak}");
    }

    #[test]
    fn gain_makes_quiet_voice_louder() {
        let mut pipeline = Pipeline::new(48_000, 48_000, 20.0, 0.0, 0.0).unwrap();
        pipeline.push_capture(&sine(0.01, 48_000, 48_000));
        let out = pipeline.fill_render(24_000);
        let peak = out[12_000..].iter().fold(0.0f32, |p, s| p.max(s.abs()));
        // 0.01 at +20 dB is about 0.1.
        assert!(peak > 0.07 && peak < 0.14, "peak {peak}");
    }

    #[test]
    fn different_endpoint_rates_are_converted() {
        // 44.1 kHz microphone into a 48 kHz cable: one second in,
        // about one second out, same pitch content (peak preserved).
        let mut pipeline = Pipeline::new(44_100, 48_000, 0.0, 0.0, 0.0).unwrap();
        pipeline.push_capture(&sine(0.3, 44_100, 44_100));
        // One second in becomes about one second out, capped by the
        // half-second ring.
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
        let mut pipeline = Pipeline::new(48_000, 48_000, 0.0, 0.0, 0.0).unwrap();
        let out = pipeline.fill_render(480);
        assert_eq!(out.len(), 480);
        assert!(out.iter().all(|s| *s == 0.0));
    }

    #[test]
    fn ring_is_capped_at_half_a_second() {
        let mut pipeline = Pipeline::new(48_000, 48_000, 0.0, 0.0, 0.0).unwrap();
        // Two seconds captured without rendering: only 0.5 s stays.
        pipeline.push_capture(&sine(0.3, 96_000, 48_000));
        assert!(pipeline.buffered_frames() <= 24_000);
        assert!(pipeline.buffered_frames() > 23_000);
    }

    #[test]
    fn peaks_report_and_reset() {
        let mut pipeline = Pipeline::new(48_000, 48_000, 0.0, 0.0, 0.0).unwrap();
        let (input_db, output_db) = pipeline.take_peaks_db();
        assert_eq!(input_db, -120.0);
        assert_eq!(output_db, -120.0);

        pipeline.push_capture(&sine(0.5, 48_000, 48_000));
        let (input_db, output_db) = pipeline.take_peaks_db();
        // 0.5 amplitude is about -6 dBFS.
        assert!(input_db > -7.0 && input_db < -5.0, "input {input_db}");
        assert!(output_db > -8.0 && output_db < -4.0, "output {output_db}");
        let (input_db, _) = pipeline.take_peaks_db();
        assert_eq!(input_db, -120.0);
    }

    #[test]
    fn invalid_settings_are_rejected() {
        assert!(Pipeline::new(48_000, 48_000, 41.0, 0.0, 0.0).is_err());
        assert!(Pipeline::new(48_000, 48_000, 0.0, 13.0, 0.0).is_err());
        assert!(Pipeline::new(0, 48_000, 0.0, 0.0, 0.0).is_err());
        assert!(Pipeline::new(48_000, 0, 0.0, 0.0, 0.0).is_err());
    }
}
