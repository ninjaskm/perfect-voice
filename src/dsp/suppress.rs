//! Residual speaker-audio suppression: the switch the author asked
//! for after a friend heard his speakers through the microphone
//! (2026-12-13). The NLMS canceller subtracts its echo estimate,
//! but whatever residue survives is then amplified by up to
//! +40 dB of gain, so this stage watches the speaker reference
//! and ducks the processed output while the speakers are playing.
//!
//! It runs after the gain/limiter chain, so the residue can never
//! be re-amplified. Double-talk protection: the stage learns how
//! loud the echo residue normally is compared to the reference;
//! when the microphone is far louder than that, the author is
//! talking over the speakers and the ducking stays light so his
//! voice remains clear.

use super::sanitize;

/// Reference level (RMS) below which the speakers count as silent.
const REFERENCE_ACTIVE_RMS: f32 = 0.002;
/// Deepest ducking, linear: about -30 dB on echo-only frames.
const FLOOR_GAIN: f32 = 0.03;
/// Lightest ducking while the author talks over the speakers:
/// about -6 dB, enough to push the echo behind his voice.
const DOUBLE_TALK_GAIN: f32 = 0.5;
/// Microphone-to-expected-echo ratio where ducking starts easing.
const EASE_START_RATIO: f32 = 1.2;
/// Ratio where the microphone clearly carries the author's voice.
const VOICE_RATIO: f32 = 3.0;
/// Reference envelope release per 10 ms frame. The envelope holds
/// the recent speaker level, so a reference/mic timing offset of
/// a few tens of milliseconds cannot open the gate on echo.
const REFERENCE_RELEASE: f32 = 0.90;
/// Ducking attack/release per 10 ms frame: fast enough to catch
/// the friend's first syllable, smooth enough not to pump.
const ATTACK: f32 = 0.55;
const RELEASE: f32 = 0.12;
/// "Voice over loud speakers" tuning: with music loud, the
/// author's voice rarely reaches 3x the expected echo, so the
/// classic curve kept him ducked near the floor. This curve
/// eases almost as soon as the microphone exceeds the expected
/// echo and lets his voice through nearly untouched, while
/// music alone still ducks to the same floor. The trade-off is
/// more music leaking behind his voice while he talks.
const VOICE_OVER_EASE_START_RATIO: f32 = 1.05;
const VOICE_OVER_VOICE_RATIO: f32 = 1.4;
const VOICE_OVER_DOUBLE_TALK_GAIN: f32 = 0.9;
const VOICE_OVER_RELEASE: f32 = 0.25;

#[derive(Debug, Clone, PartialEq)]
pub struct SpeakerSuppressor {
    /// Current attenuation, linear, smoothed across frames.
    gain: f32,
    /// Recent speaker reference level (RMS envelope).
    reference_envelope: f32,
    /// Learned echo-residue level as a fraction of the reference.
    echo_ratio: f32,
    /// Capture the author's voice over loud speakers/music.
    voice_over_speakers: bool,
}

impl Default for SpeakerSuppressor {
    fn default() -> Self {
        Self::new()
    }
}

impl SpeakerSuppressor {
    pub fn new() -> Self {
        Self {
            gain: 1.0,
            reference_envelope: 0.0,
            // Starting guess for speaker-to-microphone coupling;
            // adapts to the real room within a second of speech.
            echo_ratio: 0.35,
            voice_over_speakers: false,
        }
    }

    pub fn set_voice_over_speakers(&mut self, enabled: bool) {
        self.voice_over_speakers = enabled;
    }

    /// Back to a clean state, used when the switch is turned off
    /// so turning it back on never starts mid-duck.
    pub fn reset(&mut self) {
        let voice_over_speakers = self.voice_over_speakers;
        *self = Self::new();
        self.voice_over_speakers = voice_over_speakers;
    }

    /// Current attenuation, linear (1.0 = untouched).
    pub fn gain(&self) -> f32 {
        self.gain
    }

    /// Ducks one processed frame. `microphone_rms` is the level
    /// before the gain chain (echo residue plus voice, at natural
    /// scale); `reference` is the matching speaker frame. The
    /// attenuation ramps across the frame to avoid clicks.
    pub fn process(&mut self, frame: &mut [f32], microphone_rms: f32, reference: &[f32]) {
        let target = self.target_gain(microphone_rms, reference);
        let release = if self.voice_over_speakers {
            VOICE_OVER_RELEASE
        } else {
            RELEASE
        };
        let step = if target < self.gain { ATTACK } else { release };
        let start = self.gain;
        self.gain += step * (target - self.gain);
        if frame.is_empty() {
            return;
        }
        let count = frame.len() as f32;
        for (index, sample) in frame.iter_mut().enumerate() {
            let ramp = start + (self.gain - start) * ((index as f32 + 1.0) / count);
            *sample = sanitize(*sample) * ramp;
        }
    }

    fn target_gain(&mut self, microphone_rms: f32, reference: &[f32]) -> f32 {
        let reference_rms = rms(reference);
        self.reference_envelope = reference_rms.max(self.reference_envelope * REFERENCE_RELEASE);
        if self.reference_envelope < REFERENCE_ACTIVE_RMS {
            // Speakers silent: forget the room coupling slowly, so
            // a ratio learned in a loud moment cannot stay trapped
            // high and duck the author's voice in the next one
            // (a suspect in his voice going quiet mid-call).
            self.echo_ratio += 0.002 * (0.35 - self.echo_ratio);
            return 1.0;
        }
        let microphone_rms = if microphone_rms.is_finite() {
            microphone_rms.max(0.0)
        } else {
            0.0
        };
        // Learn the residue coupling from frames the reference can
        // explain; voice frames must not teach a louder "echo".
        let expected_echo = self.echo_ratio * self.reference_envelope;
        if microphone_rms <= expected_echo * EASE_START_RATIO {
            // Cap the learned coupling: above this the model would
            // expect more echo than the speakers can explain and
            // start treating the author's own voice as echo.
            // In voice-over mode cap the learned coupling lower:
            // a ratio learned from loud music must not make the
            // model expect so much echo that the author's voice
            // counts as echo too (his report, 2026-12-15).
            let cap = if self.voice_over_speakers { 0.4 } else { 0.8 };
            let observed = (microphone_rms / self.reference_envelope).clamp(0.02, cap);
            let rate = if observed < self.echo_ratio {
                0.05
            } else {
                0.005
            };
            self.echo_ratio += rate * (observed - self.echo_ratio);
        }
        let excess = microphone_rms / expected_echo.max(1e-4);
        let (ease_start, voice_ratio, double_talk_gain) = if self.voice_over_speakers {
            (
                VOICE_OVER_EASE_START_RATIO,
                VOICE_OVER_VOICE_RATIO,
                VOICE_OVER_DOUBLE_TALK_GAIN,
            )
        } else {
            (EASE_START_RATIO, VOICE_RATIO, DOUBLE_TALK_GAIN)
        };
        if excess <= ease_start {
            FLOOR_GAIN
        } else if excess >= voice_ratio {
            double_talk_gain
        } else {
            // Smooth ease between full ducking and double-talk.
            let t = (excess.ln() - ease_start.ln()) / (voice_ratio.ln() - ease_start.ln());
            FLOOR_GAIN + (double_talk_gain - FLOOR_GAIN) * t
        }
    }
}

fn rms(samples: &[f32]) -> f32 {
    if samples.is_empty() {
        return 0.0;
    }
    let sum: f32 = samples
        .iter()
        .map(|sample| {
            let sample = sanitize(*sample);
            sample * sample
        })
        .sum();
    (sum / samples.len() as f32).sqrt()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn noise(seed: &mut u32) -> f32 {
        *seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        ((*seed >> 9) as f32 / (1 << 23) as f32) - 1.0
    }

    fn frame_rms(frame: &[f32]) -> f32 {
        rms(frame)
    }

    #[test]
    fn echo_alone_is_strongly_attenuated() {
        // Speakers playing, author silent: the microphone carries
        // only echo residue at a tenth of the reference level.
        // After the attack settles the output must be far below
        // the residue that went in.
        let mut suppressor = SpeakerSuppressor::new();
        let mut seed = 11u32;
        let mut in_rms = 0.0;
        let mut out_rms = 0.0;
        for frame_index in 0..100 {
            let reference: Vec<f32> = (0..480).map(|_| 0.35 * noise(&mut seed)).collect();
            let mut frame: Vec<f32> = reference.iter().map(|s| 0.1 * s).collect();
            let mic_rms = frame_rms(&frame);
            suppressor.process(&mut frame, mic_rms, &reference);
            if frame_index >= 50 {
                in_rms += mic_rms;
                out_rms += frame_rms(&frame);
            }
        }
        assert!(out_rms < in_rms * 0.08, "residue in {in_rms} out {out_rms}");
    }

    #[test]
    fn voice_without_speaker_audio_passes_untouched() {
        let mut suppressor = SpeakerSuppressor::new();
        let mut frame: Vec<f32> = (0..480)
            .map(|i| 0.3 * (2.0 * std::f32::consts::PI * 220.0 * i as f32 / 48_000.0).sin())
            .collect();
        let original = frame.clone();
        let reference = vec![0.0; 480];
        for _ in 0..20 {
            suppressor.process(&mut frame, frame_rms(&original), &reference);
        }
        assert_eq!(frame, original);
        assert_eq!(suppressor.gain(), 1.0);
    }

    #[test]
    fn voice_over_speakers_stays_audible() {
        // Author talking over the speakers: microphone far louder
        // than the learned echo residue, so ducking stays light
        // and most of his voice survives.
        let mut suppressor = SpeakerSuppressor::new();
        let mut seed = 23u32;
        // First let it learn the residue with echo only.
        for _ in 0..50 {
            let reference: Vec<f32> = (0..480).map(|_| 0.35 * noise(&mut seed)).collect();
            let mut frame: Vec<f32> = reference.iter().map(|s| 0.1 * s).collect();
            let mic_rms = frame_rms(&frame);
            suppressor.process(&mut frame, mic_rms, &reference);
        }
        let mut in_rms = 0.0;
        let mut out_rms = 0.0;
        for frame_index in 0..100 {
            let reference: Vec<f32> = (0..480).map(|_| 0.35 * noise(&mut seed)).collect();
            let mut frame: Vec<f32> = (0..480)
                .map(|i| {
                    0.25 * (2.0 * std::f32::consts::PI * 180.0 * i as f32 / 48_000.0).sin()
                        + 0.1 * reference[i]
                })
                .collect();
            let mic_rms = frame_rms(&frame);
            suppressor.process(&mut frame, mic_rms, &reference);
            if frame_index >= 50 {
                in_rms += mic_rms;
                out_rms += frame_rms(&frame);
            }
        }
        assert!(out_rms > in_rms * 0.35, "voice in {in_rms} out {out_rms}");
    }

    #[test]
    fn voice_over_loud_music_is_captured_not_ducked() {
        // Music loud in the speakers: echo residue is strong, so
        // the author's voice only reaches about 1.6x the expected
        // echo. The classic curve ducks that hard; voice-over
        // mode must let most of it through, while music alone
        // still ducks to the floor.
        let run = |voice_over: bool, talking: bool| {
            let mut suppressor = SpeakerSuppressor::new();
            suppressor.set_voice_over_speakers(voice_over);
            let mut seed = 41u32;
            let mut in_rms = 0.0;
            let mut out_rms = 0.0;
            for frame_index in 0..150 {
                let reference: Vec<f32> = (0..480).map(|_| 0.5 * noise(&mut seed)).collect();
                let mut frame: Vec<f32> = (0..480)
                    .map(|i| {
                        let echo = 0.35 * reference[i];
                        if talking && frame_index >= 50 {
                            echo + 0.18
                                * (2.0 * std::f32::consts::PI * 180.0 * i as f32 / 48_000.0).sin()
                        } else {
                            echo
                        }
                    })
                    .collect();
                let mic_rms = frame_rms(&frame);
                suppressor.process(&mut frame, mic_rms, &reference);
                if frame_index >= 100 {
                    in_rms += mic_rms;
                    out_rms += frame_rms(&frame);
                }
            }
            out_rms / in_rms
        };
        let classic = run(false, true);
        let voice_over = run(true, true);
        assert!(
            voice_over > 0.6,
            "voice over music kept {voice_over} (classic {classic})"
        );
        assert!(voice_over > classic * 2.0, "classic {classic}");
        let music_alone = run(true, false);
        assert!(music_alone < 0.08, "music alone kept {music_alone}");
    }

    #[test]
    fn ducking_releases_when_speakers_stop() {
        let mut suppressor = SpeakerSuppressor::new();
        let mut seed = 31u32;
        for _ in 0..50 {
            let reference: Vec<f32> = (0..480).map(|_| 0.35 * noise(&mut seed)).collect();
            let mut frame: Vec<f32> = reference.iter().map(|s| 0.1 * s).collect();
            let mic_rms = frame_rms(&frame);
            suppressor.process(&mut frame, mic_rms, &reference);
        }
        assert!(suppressor.gain() < 0.1);
        let silence = vec![0.0; 480];
        for _ in 0..100 {
            let mut frame = vec![0.2; 480];
            suppressor.process(&mut frame, 0.2, &silence);
        }
        assert!(suppressor.gain() > 0.95, "gain {}", suppressor.gain());
    }

    #[test]
    fn non_finite_and_empty_inputs_are_safe() {
        let mut suppressor = SpeakerSuppressor::new();
        let mut frame = vec![f32::NAN, f32::INFINITY, 0.5];
        suppressor.process(&mut frame, f32::NAN, &[f32::NAN, f32::INFINITY]);
        assert!(frame.iter().all(|s| s.is_finite()));
        let mut empty: Vec<f32> = Vec::new();
        suppressor.process(&mut empty, 0.0, &[]);
        suppressor.reset();
        assert_eq!(suppressor.gain(), 1.0);
    }
}
