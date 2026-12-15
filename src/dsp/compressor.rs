use super::{check_range, sanitize, DspError};

/// Loudness compressor between the gain and the limiter.
///
/// The author found his voice perfect at Gain +25 dB and wants
/// that same sound at +40 dB (2026-12-15). Pure gain cannot do
/// it: the peaks hit the limiter ceiling and squash. The
/// compressor lowers only the loud moments, then makeup gain
/// raises the whole voice, so the average level climbs toward
/// the ceiling without the peaks distorting. One "amount"
/// control (0..=1) drives threshold, ratio and makeup together,
/// the way a single loudness knob should feel.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Compressor {
    amount: f32,
    attack: f32,
    release: f32,
    /// Smoothed peak envelope of the input, linear.
    envelope: f32,
    /// Smoothed gain currently applied, linear.
    gain: f32,
}

impl Compressor {
    pub fn new(sample_rate: f32, amount: f32) -> Result<Self, DspError> {
        check_range("sample_rate", sample_rate, 8_000.0, 192_000.0)?;
        let amount = check_range("compression", amount, 0.0, 1.0)?;
        Ok(Self {
            amount,
            // 2 ms attack catches syllable onsets before the
            // limiter has to, 100 ms release
            // follows speech without audible pumping.
            attack: (-1.0 / (0.002 * sample_rate)).exp(),
            release: (-1.0 / (0.100 * sample_rate)).exp(),
            envelope: 0.0,
            gain: 1.0,
        })
    }

    pub fn set_amount(&mut self, amount: f32) -> Result<(), DspError> {
        self.amount = check_range("compression", amount, 0.0, 1.0)?;
        Ok(())
    }

    pub fn amount(&self) -> f32 {
        self.amount
    }

    /// Threshold in dBFS: more amount, lower threshold.
    fn threshold_db(&self) -> f32 {
        -6.0 - self.amount * 18.0
    }

    /// Ratio: 1:1 (transparent) up to 8:1 (strong).
    fn ratio(&self) -> f32 {
        1.0 + self.amount * 7.0
    }

    /// Makeup gain in dB, raising the compressed voice back up.
    fn makeup_db(&self) -> f32 {
        self.amount * 12.0
    }

    pub fn process_sample(&mut self, sample: f32) -> f32 {
        let x = sanitize(sample);
        if self.amount <= 0.0 {
            return x;
        }
        let level = x.abs();
        let coefficient = if level > self.envelope {
            self.attack
        } else {
            self.release
        };
        self.envelope = coefficient * self.envelope + (1.0 - coefficient) * level;
        // Gain reduction from how far the envelope sits above
        // the threshold, in dB.
        let envelope_db = 20.0 * self.envelope.max(1e-6).log10();
        let excess_db = (envelope_db - self.threshold_db()).max(0.0);
        let reduction_db = excess_db * (1.0 - 1.0 / self.ratio());
        let target_gain = 10f32.powf((self.makeup_db() - reduction_db) / 20.0);
        // Smooth the gain with the same ballistics so level
        // changes never click or pump.
        let coefficient = if target_gain < self.gain {
            self.attack
        } else {
            self.release
        };
        self.gain = coefficient * self.gain + (1.0 - coefficient) * target_gain;
        // Onset guard: makeup gain from a quiet passage must not
        // let the first samples of a loud syllable overshoot
        // before the attack reacts. The limiter behind would
        // catch them by clipping; this catches them by gain.
        if level * self.gain > 0.95 {
            self.gain = 0.95 / level;
        }
        x * self.gain
    }

    pub fn process(&mut self, samples: &mut [f32]) {
        for sample in samples.iter_mut() {
            *sample = self.process_sample(*sample);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sine(amplitude: f32, samples: usize) -> Vec<f32> {
        (0..samples)
            .map(|i| amplitude * (2.0 * std::f32::consts::PI * 180.0 * i as f32 / 48_000.0).sin())
            .collect()
    }

    fn rms(samples: &[f32]) -> f32 {
        (samples.iter().map(|s| s * s).sum::<f32>() / samples.len() as f32).sqrt()
    }

    #[test]
    fn zero_amount_is_transparent() {
        let mut compressor = Compressor::new(48_000.0, 0.0).unwrap();
        let mut samples = sine(0.5, 4_800);
        let original = samples.clone();
        compressor.process(&mut samples);
        assert_eq!(samples, original);
    }

    #[test]
    fn loud_peaks_are_reduced_and_quiet_voice_is_raised() {
        // Loud passage: peaks must come down.
        let mut loud = Compressor::new(48_000.0, 1.0).unwrap();
        let mut samples = sine(0.9, 48_000);
        loud.process(&mut samples);
        let peak = samples[24_000..]
            .iter()
            .fold(0.0f32, |peak, s| peak.max(s.abs()));
        assert!(peak < 0.6, "compressed peak {peak}");
        // Quiet passage: makeup gain must raise it clearly.
        let mut quiet = Compressor::new(48_000.0, 1.0).unwrap();
        let mut samples = sine(0.02, 48_000);
        let before = rms(&samples[24_000..]);
        quiet.process(&mut samples);
        let after = rms(&samples[24_000..]);
        assert!(after > before * 2.0, "quiet {before} -> {after}");
    }

    #[test]
    fn dynamic_voice_gets_louder_on_average_without_peak_growth() {
        // Alternating quiet and loud syllables, like speech at
        // Gain +40: average level must rise while peaks stay
        // controlled, which is the whole point of the block.
        let mut samples = Vec::new();
        for block in 0..8 {
            let amplitude = if block % 2 == 0 { 0.05 } else { 0.9 };
            samples.extend(sine(amplitude, 24_000));
        }
        // Quiet passage RMS before compression (first block).
        let quiet_before = rms(&samples[..24_000]);
        let mut compressor = Compressor::new(48_000.0, 0.9).unwrap();
        compressor.process(&mut samples);
        // A later quiet block must be much louder than it was,
        // while loud peaks stay controlled: the voice's average
        // level rises toward the ceiling, which is what the
        // friend perceives as louder.
        let quiet_after = rms(&samples[60_000..72_000]);
        let peak = samples[24_000..]
            .iter()
            .fold(0.0f32, |peak, s| peak.max(s.abs()));
        assert!(
            quiet_after > quiet_before * 2.0,
            "quiet rms {quiet_before} -> {quiet_after}"
        );
        assert!(peak < 1.2, "peak {peak}");
    }

    #[test]
    fn invalid_amounts_are_rejected() {
        assert!(Compressor::new(48_000.0, -0.1).is_err());
        assert!(Compressor::new(48_000.0, 1.1).is_err());
        assert!(Compressor::new(48_000.0, f32::NAN).is_err());
        let mut compressor = Compressor::new(48_000.0, 0.5).unwrap();
        assert!(compressor.set_amount(2.0).is_err());
        assert_eq!(compressor.amount(), 0.5);
    }
}
