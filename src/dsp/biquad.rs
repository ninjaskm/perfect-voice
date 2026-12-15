use super::{check_range, sanitize, DspError};

// One RBJ biquad section. Tone EQ and the high-pass are built from this.

#[derive(Debug, Clone, Copy, PartialEq)]
struct Coefficients {
    b0: f32,
    b1: f32,
    b2: f32,
    a1: f32,
    a2: f32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Biquad {
    coefficients: Coefficients,
    x1: f32,
    x2: f32,
    y1: f32,
    y2: f32,
}

fn check_common(sample_rate: f32, frequency: f32, q: f32) -> Result<(), DspError> {
    check_range("sample_rate", sample_rate, 8_000.0, 192_000.0)?;
    // Keep the corner safely below Nyquist.
    check_range("frequency", frequency, 20.0, sample_rate * 0.45)?;
    check_range("q", q, 0.1, 10.0)?;
    Ok(())
}

impl Biquad {
    fn from_coefficients(coefficients: Coefficients) -> Self {
        Self {
            coefficients,
            x1: 0.0,
            x2: 0.0,
            y1: 0.0,
            y2: 0.0,
        }
    }

    /// Cuts rumble below `frequency` (desk bumps, hum, handling noise).
    pub fn high_pass(sample_rate: f32, frequency: f32, q: f32) -> Result<Self, DspError> {
        check_common(sample_rate, frequency, q)?;
        let w = 2.0 * std::f32::consts::PI * frequency / sample_rate;
        let alpha = w.sin() / (2.0 * q);
        let cos = w.cos();
        let a0 = 1.0 + alpha;
        Ok(Self::from_coefficients(Coefficients {
            b0: ((1.0 + cos) / 2.0) / a0,
            b1: (-(1.0 + cos)) / a0,
            b2: ((1.0 + cos) / 2.0) / a0,
            a1: (-2.0 * cos) / a0,
            a2: (1.0 - alpha) / a0,
        }))
    }

    /// Bass control: boosts or cuts everything below `frequency`.
    pub fn low_shelf(
        sample_rate: f32,
        frequency: f32,
        gain_db: f32,
        q: f32,
    ) -> Result<Self, DspError> {
        check_common(sample_rate, frequency, q)?;
        check_range("shelf_gain_db", gain_db, -15.0, 15.0)?;
        let a = 10f32.powf(gain_db / 40.0);
        let w = 2.0 * std::f32::consts::PI * frequency / sample_rate;
        let alpha = w.sin() / (2.0 * q);
        let cos = w.cos();
        let sqrt_a_alpha = 2.0 * a.sqrt() * alpha;
        let a0 = (a + 1.0) + (a - 1.0) * cos + sqrt_a_alpha;
        Ok(Self::from_coefficients(Coefficients {
            b0: a * ((a + 1.0) - (a - 1.0) * cos + sqrt_a_alpha) / a0,
            b1: 2.0 * a * ((a - 1.0) - (a + 1.0) * cos) / a0,
            b2: a * ((a + 1.0) - (a - 1.0) * cos - sqrt_a_alpha) / a0,
            a1: -2.0 * ((a - 1.0) + (a + 1.0) * cos) / a0,
            a2: ((a + 1.0) + (a - 1.0) * cos - sqrt_a_alpha) / a0,
        }))
    }

    /// Treble/presence control: boosts or cuts above `frequency`.
    pub fn high_shelf(
        sample_rate: f32,
        frequency: f32,
        gain_db: f32,
        q: f32,
    ) -> Result<Self, DspError> {
        check_common(sample_rate, frequency, q)?;
        check_range("shelf_gain_db", gain_db, -15.0, 15.0)?;
        let a = 10f32.powf(gain_db / 40.0);
        let w = 2.0 * std::f32::consts::PI * frequency / sample_rate;
        let alpha = w.sin() / (2.0 * q);
        let cos = w.cos();
        let sqrt_a_alpha = 2.0 * a.sqrt() * alpha;
        let a0 = (a + 1.0) - (a - 1.0) * cos + sqrt_a_alpha;
        Ok(Self::from_coefficients(Coefficients {
            b0: a * ((a + 1.0) + (a - 1.0) * cos + sqrt_a_alpha) / a0,
            b1: -2.0 * a * ((a - 1.0) + (a + 1.0) * cos) / a0,
            b2: a * ((a + 1.0) + (a - 1.0) * cos - sqrt_a_alpha) / a0,
            a1: 2.0 * ((a - 1.0) - (a + 1.0) * cos) / a0,
            a2: ((a + 1.0) - (a - 1.0) * cos - sqrt_a_alpha) / a0,
        }))
    }

    /// Adopts another section's coefficients, keeping the filter
    /// state so live tone changes do not click.
    pub fn retune(&mut self, other: &Biquad) {
        self.coefficients = other.coefficients;
    }

    pub fn process_sample(&mut self, sample: f32) -> f32 {
        let x = sanitize(sample);
        let c = self.coefficients;
        let y = c.b0 * x + c.b1 * self.x1 + c.b2 * self.x2 - c.a1 * self.y1 - c.a2 * self.y2;
        self.x2 = self.x1;
        self.x1 = x;
        self.y2 = self.y1;
        self.y1 = sanitize(y);
        self.y1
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

    const SR: f32 = 48_000.0;

    fn steady_state(filter: &mut Biquad, value: f32) -> f32 {
        // Feed a constant (DC) signal until the filter settles.
        let mut out = 0.0;
        for _ in 0..48_000 {
            out = filter.process_sample(value);
        }
        out
    }

    #[test]
    fn high_pass_removes_dc() {
        let mut filter = Biquad::high_pass(SR, 80.0, 0.707).unwrap();
        assert!(steady_state(&mut filter, 0.5).abs() < 0.001);
    }

    #[test]
    fn zero_db_shelves_pass_dc_unchanged() {
        let mut low = Biquad::low_shelf(SR, 200.0, 0.0, 0.707).unwrap();
        assert!((steady_state(&mut low, 0.5) - 0.5).abs() < 0.001);
    }

    #[test]
    fn low_shelf_boost_raises_dc() {
        // +6 dB at DC is about 2x for a low shelf.
        let mut low = Biquad::low_shelf(SR, 200.0, 6.0, 0.707).unwrap();
        let out = steady_state(&mut low, 0.25);
        assert!(out > 0.45 && out < 0.55, "got {out}");
    }

    #[test]
    fn low_shelf_cut_lowers_dc() {
        let mut low = Biquad::low_shelf(SR, 200.0, -6.0, 0.707).unwrap();
        let out = steady_state(&mut low, 0.5);
        assert!(out > 0.20 && out < 0.30, "got {out}");
    }

    #[test]
    fn high_shelf_leaves_dc_alone() {
        let mut high = Biquad::high_shelf(SR, 4_000.0, 6.0, 0.707).unwrap();
        assert!((steady_state(&mut high, 0.5) - 0.5).abs() < 0.001);
    }

    #[test]
    fn silence_stays_silence() {
        let mut filter = Biquad::high_pass(SR, 80.0, 0.707).unwrap();
        let mut samples = [0.0; 16];
        filter.process(&mut samples);
        assert!(samples.iter().all(|s| *s == 0.0));
    }

    #[test]
    fn invalid_settings_are_rejected() {
        assert!(Biquad::high_pass(0.0, 80.0, 0.707).is_err());
        assert!(Biquad::high_pass(SR, 5.0, 0.707).is_err());
        assert!(Biquad::high_pass(SR, 30_000.0, 0.707).is_err());
        assert!(Biquad::high_pass(SR, 80.0, 0.0).is_err());
        assert!(Biquad::low_shelf(SR, 200.0, 20.0, 0.707).is_err());
        assert!(Biquad::high_shelf(SR, 4_000.0, f32::NAN, 0.707).is_err());
    }
}
