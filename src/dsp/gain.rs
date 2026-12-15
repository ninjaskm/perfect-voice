use super::{check_range, sanitize, DspError};

/// Lowest gain the user can pick, in decibels.
pub const MIN_GAIN_DB: f32 = -12.0;
/// Highest gain the user can pick, in decibels. +40 dB is 100x amplitude;
/// the limiter after this block is what keeps that from clipping.
pub const MAX_GAIN_DB: f32 = 40.0;

/// Controllable output gain. The whole point of Perfect Voice is that
/// this can go very high, so the range is wide but always validated.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Gain {
    db: f32,
    linear: f32,
}

impl Gain {
    pub fn new(db: f32) -> Result<Self, DspError> {
        let db = check_range("gain_db", db, MIN_GAIN_DB, MAX_GAIN_DB)?;
        Ok(Self {
            db,
            linear: 10f32.powf(db / 20.0),
        })
    }

    /// Changes the gain live, validated the same way as construction.
    pub fn set_db(&mut self, db: f32) -> Result<(), DspError> {
        let db = check_range("gain_db", db, MIN_GAIN_DB, MAX_GAIN_DB)?;
        self.db = db;
        self.linear = 10f32.powf(db / 20.0);
        Ok(())
    }

    pub fn db(&self) -> f32 {
        self.db
    }

    pub fn linear(&self) -> f32 {
        self.linear
    }

    pub fn process_sample(&self, sample: f32) -> f32 {
        sanitize(sample) * self.linear
    }

    pub fn process(&self, samples: &mut [f32]) {
        for sample in samples.iter_mut() {
            *sample = self.process_sample(*sample);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zero_db_is_identity() {
        let gain = Gain::new(0.0).unwrap();
        assert_eq!(gain.linear(), 1.0);
        assert_eq!(gain.process_sample(0.25), 0.25);
        assert_eq!(gain.process_sample(-0.5), -0.5);
    }

    #[test]
    fn plus_twenty_db_is_ten_times() {
        let gain = Gain::new(20.0).unwrap();
        assert!((gain.linear() - 10.0).abs() < 1e-5);
        assert!((gain.process_sample(0.01) - 0.1).abs() < 1e-6);
    }

    #[test]
    fn max_gain_is_one_hundred_times() {
        let gain = Gain::new(MAX_GAIN_DB).unwrap();
        assert!((gain.linear() - 100.0).abs() < 1e-3);
    }

    #[test]
    fn min_gain_reduces_level() {
        let gain = Gain::new(MIN_GAIN_DB).unwrap();
        assert!(gain.linear() > 0.24 && gain.linear() < 0.26);
    }

    #[test]
    fn buffer_is_processed_in_place() {
        let gain = Gain::new(20.0).unwrap();
        let mut samples = [0.1, -0.1, 0.0];
        gain.process(&mut samples);
        assert!((samples[0] - 1.0).abs() < 1e-6);
        assert!((samples[1] + 1.0).abs() < 1e-6);
        assert_eq!(samples[2], 0.0);
    }

    #[test]
    fn non_finite_samples_become_silence() {
        let gain = Gain::new(40.0).unwrap();
        assert_eq!(gain.process_sample(f32::NAN), 0.0);
        assert_eq!(gain.process_sample(f32::INFINITY), 0.0);
        assert_eq!(gain.process_sample(f32::NEG_INFINITY), 0.0);
    }

    #[test]
    fn out_of_range_and_non_finite_settings_are_rejected() {
        assert!(Gain::new(MAX_GAIN_DB + 0.1).is_err());
        assert!(Gain::new(MIN_GAIN_DB - 0.1).is_err());
        assert!(Gain::new(f32::NAN).is_err());
        assert!(Gain::new(f32::INFINITY).is_err());
    }
}
