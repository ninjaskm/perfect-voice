use super::{check_range, sanitize, DspError};

/// Safety ceiling at the end of the chain. With gain up to +40 dB this
/// is the block that guarantees the output never clips past the ceiling.
/// v0.001 uses a hard limiter; a smoother compressor is pending work.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Limiter {
    ceiling: f32,
}

impl Limiter {
    /// Ceiling in dBFS: 0 is full scale, -1 leaves a little headroom.
    pub fn new(ceiling_db: f32) -> Result<Self, DspError> {
        let ceiling_db = check_range("limiter_ceiling_db", ceiling_db, -12.0, 0.0)?;
        Ok(Self {
            ceiling: 10f32.powf(ceiling_db / 20.0),
        })
    }

    pub fn ceiling(&self) -> f32 {
        self.ceiling
    }

    pub fn process_sample(&self, sample: f32) -> f32 {
        sanitize(sample).clamp(-self.ceiling, self.ceiling)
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
    fn samples_below_ceiling_pass_unchanged() {
        let limiter = Limiter::new(-1.0).unwrap();
        assert_eq!(limiter.process_sample(0.5), 0.5);
        assert_eq!(limiter.process_sample(-0.5), -0.5);
        assert_eq!(limiter.process_sample(0.0), 0.0);
    }

    #[test]
    fn samples_above_ceiling_are_clamped() {
        let limiter = Limiter::new(-1.0).unwrap();
        let ceiling = limiter.ceiling();
        assert!(ceiling > 0.88 && ceiling < 0.90);
        assert_eq!(limiter.process_sample(10.0), ceiling);
        assert_eq!(limiter.process_sample(-10.0), -ceiling);
    }

    #[test]
    fn zero_db_ceiling_is_full_scale() {
        let limiter = Limiter::new(0.0).unwrap();
        assert_eq!(limiter.ceiling(), 1.0);
        assert_eq!(limiter.process_sample(2.0), 1.0);
    }

    #[test]
    fn non_finite_samples_become_silence() {
        let limiter = Limiter::new(-1.0).unwrap();
        assert_eq!(limiter.process_sample(f32::NAN), 0.0);
        assert_eq!(limiter.process_sample(f32::INFINITY), 0.0);
    }

    #[test]
    fn invalid_ceilings_are_rejected() {
        assert!(Limiter::new(0.1).is_err());
        assert!(Limiter::new(-12.1).is_err());
        assert!(Limiter::new(f32::NAN).is_err());
    }
}
