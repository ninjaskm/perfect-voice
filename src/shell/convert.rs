//! Sample-format conversion between WASAPI endpoints and the DSP
//! contract (48 kHz mono `f32`). Pure logic: bytes and samples in,
//! samples and bytes out, no operating-system types.

use std::fmt;

/// How one sample is stored in an endpoint buffer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SampleKind {
    Float32,
    Int16,
    Int24,
    Int32,
}

impl SampleKind {
    pub fn bytes_per_sample(self) -> usize {
        match self {
            SampleKind::Float32 | SampleKind::Int32 => 4,
            SampleKind::Int24 => 3,
            SampleKind::Int16 => 2,
        }
    }
}

/// The mix format of one endpoint, reduced to what conversion needs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PcmFormat {
    pub sample_rate: u32,
    pub channels: u16,
    pub kind: SampleKind,
}

#[derive(Debug, Clone, PartialEq)]
pub enum ConvertError {
    UnsupportedRate(u32),
    UnsupportedChannels(u16),
    /// Byte buffer is not a whole number of frames.
    RaggedBuffer {
        bytes: usize,
        frame_bytes: usize,
    },
}

impl fmt::Display for ConvertError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ConvertError::UnsupportedRate(rate) => {
                write!(f, "unsupported sample rate {rate} Hz")
            }
            ConvertError::UnsupportedChannels(channels) => {
                write!(f, "unsupported channel count {channels}")
            }
            ConvertError::RaggedBuffer { bytes, frame_bytes } => write!(
                f,
                "audio buffer of {bytes} bytes is not a whole number of {frame_bytes}-byte frames"
            ),
        }
    }
}

impl std::error::Error for ConvertError {}

impl PcmFormat {
    pub fn new(sample_rate: u32, channels: u16, kind: SampleKind) -> Result<Self, ConvertError> {
        if !(8_000..=192_000).contains(&sample_rate) {
            return Err(ConvertError::UnsupportedRate(sample_rate));
        }
        if channels == 0 || channels > 8 {
            return Err(ConvertError::UnsupportedChannels(channels));
        }
        Ok(Self {
            sample_rate,
            channels,
            kind,
        })
    }

    pub fn frame_bytes(&self) -> usize {
        self.channels as usize * self.kind.bytes_per_sample()
    }
}

fn decode_sample(bytes: &[u8], kind: SampleKind) -> f32 {
    match kind {
        SampleKind::Float32 => f32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]),
        SampleKind::Int16 => i16::from_le_bytes([bytes[0], bytes[1]]) as f32 / 32_768.0,
        SampleKind::Int24 => {
            let value = i32::from_le_bytes([0, bytes[0], bytes[1], bytes[2]]) >> 8;
            value as f32 / 8_388_608.0
        }
        SampleKind::Int32 => {
            i32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]) as f32 / 2_147_483_648.0
        }
    }
}

fn encode_sample(sample: f32, kind: SampleKind, out: &mut [u8]) {
    // The limiter already caps the level; clamp anyway so a stray
    // sample can never wrap an integer format.
    let sample = if sample.is_finite() {
        sample.clamp(-1.0, 1.0)
    } else {
        0.0
    };
    match kind {
        SampleKind::Float32 => out.copy_from_slice(&sample.to_le_bytes()),
        SampleKind::Int16 => {
            let value = (sample * 32_767.0).round() as i16;
            out.copy_from_slice(&value.to_le_bytes());
        }
        SampleKind::Int24 => {
            let value = (sample * 8_388_607.0).round() as i32;
            out.copy_from_slice(&value.to_le_bytes()[..3]);
        }
        SampleKind::Int32 => {
            let value = (sample as f64 * 2_147_483_647.0).round() as i32;
            out.copy_from_slice(&value.to_le_bytes());
        }
    }
}

/// Decodes interleaved endpoint bytes to mono `f32` (channel mean).
pub fn decode_to_mono(bytes: &[u8], format: &PcmFormat) -> Result<Vec<f32>, ConvertError> {
    let frame_bytes = format.frame_bytes();
    #[allow(clippy::manual_is_multiple_of)]
    if bytes.len() % frame_bytes != 0 {
        return Err(ConvertError::RaggedBuffer {
            bytes: bytes.len(),
            frame_bytes,
        });
    }
    let sample_bytes = format.kind.bytes_per_sample();
    let channels = format.channels as usize;
    let frames = bytes.len() / frame_bytes;
    let mut mono = Vec::with_capacity(frames);
    for frame in 0..frames {
        let mut sum = 0.0f32;
        for channel in 0..channels {
            let start = frame * frame_bytes + channel * sample_bytes;
            sum += decode_sample(&bytes[start..start + sample_bytes], format.kind);
        }
        mono.push(sum / channels as f32);
    }
    Ok(mono)
}

/// Encodes mono `f32` into interleaved endpoint bytes, duplicating
/// the sample to every channel. `out` must hold whole frames; extra
/// mono samples beyond `out` capacity are dropped by the caller
/// contract (the caller sizes `out` from the samples it passes).
pub fn encode_from_mono(samples: &[f32], format: &PcmFormat, out: &mut [u8]) {
    let frame_bytes = format.frame_bytes();
    let sample_bytes = format.kind.bytes_per_sample();
    let channels = format.channels as usize;
    let frames = (out.len() / frame_bytes).min(samples.len());
    for (frame, sample) in samples.iter().enumerate().take(frames) {
        for channel in 0..channels {
            let start = frame * frame_bytes + channel * sample_bytes;
            encode_sample(*sample, format.kind, &mut out[start..start + sample_bytes]);
        }
    }
}

/// Streaming linear-interpolation resampler. The fractional position
/// carries across packets, so chunk boundaries do not click.
#[derive(Debug, Clone)]
pub struct Resampler {
    step: f64,
    buffer: Vec<f32>,
    position: f64,
}

impl Resampler {
    pub fn new(from_rate: u32, to_rate: u32) -> Result<Self, ConvertError> {
        if !(8_000..=192_000).contains(&from_rate) {
            return Err(ConvertError::UnsupportedRate(from_rate));
        }
        if !(8_000..=192_000).contains(&to_rate) {
            return Err(ConvertError::UnsupportedRate(to_rate));
        }
        Ok(Self {
            step: from_rate as f64 / to_rate as f64,
            buffer: Vec::new(),
            position: 0.0,
        })
    }

    /// Feeds input samples and appends resampled output to `out`.
    /// One input sample of lookahead stays buffered, which is what
    /// makes interpolation across packets possible.
    pub fn process(&mut self, input: &[f32], out: &mut Vec<f32>) {
        self.buffer.extend_from_slice(input);
        while self.position + 1.0 < self.buffer.len() as f64 {
            let index = self.position.floor() as usize;
            let fraction = (self.position - index as f64) as f32;
            let a = self.buffer[index];
            let b = self.buffer[index + 1];
            out.push(a + (b - a) * fraction);
            self.position += self.step;
        }
        let consumed = (self.position.floor() as usize).min(self.buffer.len());
        self.buffer.drain(..consumed);
        self.position -= consumed as f64;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn format(rate: u32, channels: u16, kind: SampleKind) -> PcmFormat {
        PcmFormat::new(rate, channels, kind).unwrap()
    }

    #[test]
    fn float32_stereo_downmixes_to_mean() {
        let fmt = format(48_000, 2, SampleKind::Float32);
        let mut bytes = Vec::new();
        bytes.extend_from_slice(&0.6f32.to_le_bytes());
        bytes.extend_from_slice(&0.2f32.to_le_bytes());
        let mono = decode_to_mono(&bytes, &fmt).unwrap();
        assert_eq!(mono.len(), 1);
        assert!((mono[0] - 0.4).abs() < 1e-6);
    }

    #[test]
    fn int16_scales_by_full_scale() {
        let fmt = format(44_100, 1, SampleKind::Int16);
        let mut bytes = Vec::new();
        bytes.extend_from_slice(&16_384i16.to_le_bytes());
        bytes.extend_from_slice(&(-32_768i16).to_le_bytes());
        let mono = decode_to_mono(&bytes, &fmt).unwrap();
        assert_eq!(mono, vec![0.5, -1.0]);
    }

    #[test]
    fn int24_and_int32_decode() {
        let fmt24 = format(48_000, 1, SampleKind::Int24);
        // 0x400000 = half of 2^23.
        let mono = decode_to_mono(&[0x00, 0x00, 0x40], &fmt24).unwrap();
        assert!((mono[0] - 0.5).abs() < 1e-6);
        // Negative full scale 0x800000.
        let mono = decode_to_mono(&[0x00, 0x00, 0x80], &fmt24).unwrap();
        assert_eq!(mono[0], -1.0);

        let fmt32 = format(48_000, 1, SampleKind::Int32);
        let mono = decode_to_mono(&1_073_741_824i32.to_le_bytes(), &fmt32).unwrap();
        assert_eq!(mono[0], 0.5);
    }

    #[test]
    fn encode_duplicates_mono_to_all_channels() {
        let fmt = format(48_000, 2, SampleKind::Float32);
        let mut out = vec![0u8; 16];
        encode_from_mono(&[0.25, -0.5], &fmt, &mut out);
        let mono = decode_to_mono(&out, &fmt).unwrap();
        assert_eq!(mono, vec![0.25, -0.5]);
        // Both channels carry the same sample.
        assert_eq!(&out[0..4], &out[4..8]);
    }

    #[test]
    fn encode_clamps_and_sanitizes() {
        let fmt = format(48_000, 1, SampleKind::Int16);
        let mut out = vec![0u8; 6];
        encode_from_mono(&[2.0, f32::NAN, -2.0], &fmt, &mut out);
        let mono = decode_to_mono(&out, &fmt).unwrap();
        assert!(mono[0] > 0.99 && mono[0] <= 1.0);
        assert_eq!(mono[1], 0.0);
        assert!(mono[2] < -0.99);
    }

    #[test]
    fn ragged_buffer_is_rejected() {
        let fmt = format(48_000, 2, SampleKind::Float32);
        assert!(decode_to_mono(&[0u8; 12], &fmt).is_err());
        assert_eq!(decode_to_mono(&[], &fmt).unwrap().len(), 0);
    }

    #[test]
    fn invalid_format_is_rejected() {
        assert!(PcmFormat::new(0, 1, SampleKind::Float32).is_err());
        assert!(PcmFormat::new(384_000, 1, SampleKind::Float32).is_err());
        assert!(PcmFormat::new(48_000, 0, SampleKind::Float32).is_err());
        assert!(PcmFormat::new(48_000, 16, SampleKind::Float32).is_err());
        assert!(Resampler::new(0, 48_000).is_err());
        assert!(Resampler::new(48_000, 0).is_err());
    }

    #[test]
    fn same_rate_resample_is_identity_with_one_sample_delay() {
        let mut resampler = Resampler::new(48_000, 48_000).unwrap();
        let mut out = Vec::new();
        resampler.process(&[0.1, 0.2, 0.3], &mut out);
        assert_eq!(out, vec![0.1, 0.2]);
        resampler.process(&[0.4], &mut out);
        assert_eq!(out, vec![0.1, 0.2, 0.3]);
    }

    #[test]
    fn upsample_interpolates_midpoints() {
        let mut resampler = Resampler::new(24_000, 48_000).unwrap();
        let mut out = Vec::new();
        resampler.process(&[0.0, 1.0, 1.0], &mut out);
        assert_eq!(out, vec![0.0, 0.5, 1.0, 1.0]);
    }

    #[test]
    fn downsample_halves_the_count() {
        let mut resampler = Resampler::new(48_000, 24_000).unwrap();
        let input: Vec<f32> = (0..100).map(|i| i as f32).collect();
        let mut out = Vec::new();
        resampler.process(&input, &mut out);
        assert!(out.len() >= 49 && out.len() <= 50, "got {}", out.len());
        assert_eq!(out[0], 0.0);
        assert_eq!(out[1], 2.0);
    }

    #[test]
    fn resample_across_packets_has_no_gap() {
        let mut resampler = Resampler::new(44_100, 48_000).unwrap();
        let mut out = Vec::new();
        for _ in 0..10 {
            resampler.process(&vec![0.5f32; 441], &mut out);
        }
        // 4410 samples at 44.1 kHz is 0.1 s, so about 4800 at 48 kHz.
        assert!(out.len() > 4_700 && out.len() <= 4_800, "got {}", out.len());
        assert!(out.iter().all(|s| (*s - 0.5).abs() < 1e-6));
    }
}
