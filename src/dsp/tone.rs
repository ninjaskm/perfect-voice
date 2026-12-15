use super::biquad::Biquad;
use super::{check_range, DspError};

/// Bass corner: below this the voice gets body (or mud).
pub const BASS_FREQUENCY_HZ: f32 = 200.0;
/// Treble corner: above this the voice gets clarity and presence.
pub const TREBLE_FREQUENCY_HZ: f32 = 4_000.0;
/// Each tone slider moves between -12 and +12 dB.
pub const MAX_TONE_DB: f32 = 12.0;

/// The two tone sliders the user sees: Bass and Treble.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ToneEq {
    sample_rate: f32,
    bass: Biquad,
    treble: Biquad,
    bass_db: f32,
    treble_db: f32,
}

impl ToneEq {
    pub fn new(sample_rate: f32, bass_db: f32, treble_db: f32) -> Result<Self, DspError> {
        check_range("bass_db", bass_db, -MAX_TONE_DB, MAX_TONE_DB)?;
        check_range("treble_db", treble_db, -MAX_TONE_DB, MAX_TONE_DB)?;
        Ok(Self {
            sample_rate,
            bass: Biquad::low_shelf(sample_rate, BASS_FREQUENCY_HZ, bass_db, 0.707)?,
            treble: Biquad::high_shelf(sample_rate, TREBLE_FREQUENCY_HZ, treble_db, 0.707)?,
            bass_db,
            treble_db,
        })
    }

    /// Changes both tone sliders live, keeping filter state.
    pub fn set_db(&mut self, bass_db: f32, treble_db: f32) -> Result<(), DspError> {
        let bass = Biquad::low_shelf(self.sample_rate, BASS_FREQUENCY_HZ, bass_db, 0.707)?;
        let treble = Biquad::high_shelf(self.sample_rate, TREBLE_FREQUENCY_HZ, treble_db, 0.707)?;
        check_range("bass_db", bass_db, -MAX_TONE_DB, MAX_TONE_DB)?;
        check_range("treble_db", treble_db, -MAX_TONE_DB, MAX_TONE_DB)?;
        self.bass.retune(&bass);
        self.treble.retune(&treble);
        self.bass_db = bass_db;
        self.treble_db = treble_db;
        Ok(())
    }

    pub fn bass_db(&self) -> f32 {
        self.bass_db
    }

    pub fn treble_db(&self) -> f32 {
        self.treble_db
    }

    pub fn process(&mut self, samples: &mut [f32]) {
        self.bass.process(samples);
        self.treble.process(samples);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flat_tone_keeps_level() {
        let mut tone = ToneEq::new(48_000.0, 0.0, 0.0).unwrap();
        let mut samples = vec![0.25; 48_000];
        tone.process(&mut samples);
        assert!((samples[47_999] - 0.25).abs() < 0.001);
    }

    #[test]
    fn bass_boost_raises_low_content() {
        let mut tone = ToneEq::new(48_000.0, 6.0, 0.0).unwrap();
        let mut samples = vec![0.25; 48_000];
        tone.process(&mut samples);
        assert!(samples[47_999] > 0.45, "got {}", samples[47_999]);
    }

    #[test]
    fn settings_are_remembered() {
        let tone = ToneEq::new(48_000.0, 3.0, -2.0).unwrap();
        assert_eq!(tone.bass_db(), 3.0);
        assert_eq!(tone.treble_db(), -2.0);
    }

    #[test]
    fn invalid_tone_is_rejected() {
        assert!(ToneEq::new(48_000.0, 12.1, 0.0).is_err());
        assert!(ToneEq::new(48_000.0, 0.0, -12.1).is_err());
        assert!(ToneEq::new(48_000.0, f32::NAN, 0.0).is_err());
        assert!(ToneEq::new(0.0, 0.0, 0.0).is_err());
    }
}
