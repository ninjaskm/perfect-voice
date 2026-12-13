use super::{check_range, sanitize, DspError};

/// Simple noise gate: below the threshold the mic fades to silence, so
/// room noise does not get amplified by a very high gain setting.
/// This is not noise removal (RNNoise is pending); it only mutes quiet
/// moments between words.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct NoiseGate {
    threshold: f32,
    attack: f32,
    release: f32,
    envelope: f32,
    gain: f32,
}

impl NoiseGate {
    pub fn new(sample_rate: f32, threshold_db: f32) -> Result<Self, DspError> {
        check_range("sample_rate", sample_rate, 8_000.0, 192_000.0)?;
        check_range("gate_threshold_db", threshold_db, -60.0, 0.0)?;
        // Fast open (2 ms), slower close (120 ms) so word endings survive.
        let attack = (-1.0 / (0.002 * sample_rate)).exp();
        let release = (-1.0 / (0.120 * sample_rate)).exp();
        Ok(Self {
            threshold: 10f32.powf(threshold_db / 20.0),
            attack,
            release,
            envelope: 0.0,
            gain: 0.0,
        })
    }

    pub fn process_sample(&mut self, sample: f32) -> f32 {
        let x = sanitize(sample);
        let level = x.abs();
        // Envelope follows the level, quickly up and slowly down.
        let coefficient = if level > self.envelope {
            self.attack
        } else {
            self.release
        };
        self.envelope = coefficient * self.envelope + (1.0 - coefficient) * level;

        let target = if self.envelope >= self.threshold {
            1.0
        } else {
            0.0
        };
        // Smooth the gain with the same speed so the gate never clicks.
        let coefficient = if target > self.gain {
            self.attack
        } else {
            self.release
        };
        self.gain = coefficient * self.gain + (1.0 - coefficient) * target;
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

    #[test]
    fn silence_stays_silent() {
        let mut gate = NoiseGate::new(48_000.0, -40.0).unwrap();
        let mut samples = [0.0; 480];
        gate.process(&mut samples);
        assert!(samples.iter().all(|s| *s == 0.0));
    }

    #[test]
    fn quiet_noise_is_muted() {
        // -60 dB noise under a -40 dB threshold never opens the gate.
        let mut gate = NoiseGate::new(48_000.0, -40.0).unwrap();
        let mut samples = vec![0.001; 4_800];
        gate.process(&mut samples);
        assert!(samples.iter().all(|s| s.abs() < 0.000_1));
    }

    #[test]
    fn loud_voice_opens_the_gate() {
        let mut gate = NoiseGate::new(48_000.0, -40.0).unwrap();
        let mut samples = vec![0.5; 4_800];
        gate.process(&mut samples);
        // After the short attack the voice passes almost unchanged.
        assert!(samples[4_799] > 0.49, "got {}", samples[4_799]);
    }

    #[test]
    fn invalid_settings_are_rejected() {
        assert!(NoiseGate::new(0.0, -40.0).is_err());
        assert!(NoiseGate::new(48_000.0, 1.0).is_err());
        assert!(NoiseGate::new(48_000.0, -61.0).is_err());
        assert!(NoiseGate::new(48_000.0, f32::NAN).is_err());
    }
}
