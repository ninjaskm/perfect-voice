use super::biquad::Biquad;
use super::{Compressor, DspError, Gain, Limiter, NoiseGate, ToneEq};

/// Everything the user can set on the voice chain. Validated as a whole
/// when the chain is built: one bad value rejects the whole settings.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ChainSettings {
    pub sample_rate: f32,
    /// High-pass corner that removes rumble. 80 Hz is a sane voice default.
    pub high_pass_hz: f32,
    /// `None` disables the gate.
    pub gate_threshold_db: Option<f32>,
    pub bass_db: f32,
    pub treble_db: f32,
    /// Controllable gain, -12 to +40 dB. Applied after cleaning/tone so
    /// it does not amplify noise that earlier blocks could have removed.
    pub gain_db: f32,
    /// Loudness compression amount, 0 (off) to 1 (strong).
    pub compression: f32,
    pub limiter_ceiling_db: f32,
}

impl Default for ChainSettings {
    fn default() -> Self {
        Self {
            sample_rate: 48_000.0,
            high_pass_hz: 80.0,
            // -50 dB, not -45: RNNoise runs before this chain and a
            // quiet voice peaks lower after it; a gate that closes
            // on soft speech is heard as the voice vanishing.
            gate_threshold_db: Some(-50.0),
            bass_db: 0.0,
            treble_db: 0.0,
            gain_db: 0.0,
            compression: 0.0,
            limiter_ceiling_db: -1.0,
        }
    }
}

/// The voice pipeline after cleanup: high-pass -> gate -> tone EQ ->
/// gain -> limiter. Echo cancellation and RNNoise sit before this
/// chain in the shell pipeline (SPEC-003).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct VoiceChain {
    high_pass: Biquad,
    gate: Option<NoiseGate>,
    tone: ToneEq,
    gain: Gain,
    compressor: Compressor,
    limiter: Limiter,
}

impl VoiceChain {
    pub fn new(settings: ChainSettings) -> Result<Self, DspError> {
        Ok(Self {
            high_pass: Biquad::high_pass(settings.sample_rate, settings.high_pass_hz, 0.707)?,
            gate: match settings.gate_threshold_db {
                Some(threshold) => Some(NoiseGate::new(settings.sample_rate, threshold)?),
                None => None,
            },
            tone: ToneEq::new(settings.sample_rate, settings.bass_db, settings.treble_db)?,
            gain: Gain::new(settings.gain_db)?,
            compressor: Compressor::new(settings.sample_rate, settings.compression)?,
            limiter: Limiter::new(settings.limiter_ceiling_db)?,
        })
    }

    /// Live gain change from the panel sliders, validated.
    pub fn set_gain_db(&mut self, gain_db: f32) -> Result<(), DspError> {
        self.gain.set_db(gain_db)
    }

    /// Live tone change from the panel sliders, validated.
    pub fn set_tone_db(&mut self, bass_db: f32, treble_db: f32) -> Result<(), DspError> {
        self.tone.set_db(bass_db, treble_db)
    }

    /// Live noise-gate threshold change, validated.
    pub fn set_gate_threshold_db(&mut self, threshold_db: f32) -> Result<(), DspError> {
        match self.gate.as_mut() {
            Some(gate) => gate.set_threshold_db(threshold_db),
            None => Ok(()),
        }
    }

    /// Live compression change from the panel slider, validated.
    pub fn set_compression(&mut self, amount: f32) -> Result<(), DspError> {
        self.compressor.set_amount(amount)
    }

    pub fn process(&mut self, samples: &mut [f32]) {
        self.high_pass.process(samples);
        if let Some(gate) = self.gate.as_mut() {
            gate.process(samples);
        }
        self.tone.process(samples);
        self.gain.process(samples);
        // Compressor after the gain, limiter last: peaks are
        // tamed and the average raised before the ceiling.
        self.compressor.process(samples);
        self.limiter.process(samples);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sine(amplitude: f32, samples: usize) -> Vec<f32> {
        (0..samples)
            .map(|i| amplitude * (2.0 * std::f32::consts::PI * 440.0 * i as f32 / 48_000.0).sin())
            .collect()
    }

    #[test]
    fn default_chain_passes_voice() {
        let mut chain = VoiceChain::new(ChainSettings::default()).unwrap();
        let mut samples = sine(0.3, 48_000);
        chain.process(&mut samples);
        let peak = samples[24_000..]
            .iter()
            .fold(0.0f32, |peak, s| peak.max(s.abs()));
        assert!(peak > 0.2 && peak < 0.35, "peak {peak}");
    }

    #[test]
    fn extreme_gain_never_exceeds_the_ceiling() {
        let settings = ChainSettings {
            gain_db: 40.0,
            gate_threshold_db: None,
            ..ChainSettings::default()
        };
        let mut chain = VoiceChain::new(settings).unwrap();
        let mut samples = sine(0.5, 48_000);
        chain.process(&mut samples);
        let ceiling = 10f32.powf(-1.0 / 20.0);
        assert!(samples.iter().all(|s| s.abs() <= ceiling + 1e-6));
        // And it really did get loud, not muted.
        let peak = samples.iter().fold(0.0f32, |peak, s| peak.max(s.abs()));
        assert!(peak > 0.8, "peak {peak}");
    }

    #[test]
    fn quiet_voice_gets_much_louder_with_gain() {
        let settings = ChainSettings {
            gain_db: 30.0,
            gate_threshold_db: None,
            ..ChainSettings::default()
        };
        let mut chain = VoiceChain::new(settings).unwrap();
        let mut samples = sine(0.005, 48_000);
        chain.process(&mut samples);
        let peak = samples[24_000..]
            .iter()
            .fold(0.0f32, |peak, s| peak.max(s.abs()));
        // 0.005 at +30 dB is about 0.158.
        assert!(peak > 0.1 && peak < 0.25, "peak {peak}");
    }

    #[test]
    fn silence_stays_silence_at_max_gain() {
        let settings = ChainSettings {
            gain_db: 40.0,
            ..ChainSettings::default()
        };
        let mut chain = VoiceChain::new(settings).unwrap();
        let mut samples = vec![0.0; 4_800];
        chain.process(&mut samples);
        assert!(samples.iter().all(|s| *s == 0.0));
    }

    #[test]
    fn one_bad_setting_rejects_the_whole_chain() {
        let bad_gain = ChainSettings {
            gain_db: 41.0,
            ..ChainSettings::default()
        };
        assert!(VoiceChain::new(bad_gain).is_err());

        let bad_tone = ChainSettings {
            treble_db: f32::NAN,
            ..ChainSettings::default()
        };
        assert!(VoiceChain::new(bad_tone).is_err());

        let bad_rate = ChainSettings {
            sample_rate: 0.0,
            ..ChainSettings::default()
        };
        assert!(VoiceChain::new(bad_rate).is_err());
    }
}
