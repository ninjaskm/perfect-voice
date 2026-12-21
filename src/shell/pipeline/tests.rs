use super::*;
use crate::dsp::EchoMode;

fn live(gain_db: f32) -> LiveSettings {
    LiveSettings {
        gain_db,
        compression: 0.0,
        gate_threshold_db: -50.0,
        bass_db: 0.0,
        treble_db: 0.0,
        echo_enabled: false,
        echo_mode: EchoMode::Speakers,
        remove_speaker_audio: false,
        voice_over_speakers: false,
        noise_enabled: false,
        noise_strength: 0.8,
        hiss_strength: 0.8,
    }
}

fn sine(amplitude: f32, samples: usize, rate: u32) -> Vec<f32> {
    (0..samples)
        .map(|i| amplitude * (2.0 * std::f32::consts::PI * 440.0 * i as f32 / rate as f32).sin())
        .collect()
}

#[test]
fn voice_flows_from_capture_to_render() {
    let mut pipeline = Pipeline::new(48_000, 48_000, 48_000, live(0.0)).unwrap();
    pipeline.push_capture(&sine(0.3, 48_000, 48_000));
    let out = pipeline.fill_render(24_000);
    let peak = out[12_000..].iter().fold(0.0f32, |p, s| p.max(s.abs()));
    assert!(peak > 0.2 && peak < 0.35, "peak {peak}");
}

#[test]
fn gain_makes_quiet_voice_louder() {
    let mut pipeline = Pipeline::new(48_000, 48_000, 48_000, live(20.0)).unwrap();
    pipeline.push_capture(&sine(0.01, 48_000, 48_000));
    let out = pipeline.fill_render(24_000);
    let peak = out[12_000..].iter().fold(0.0f32, |p, s| p.max(s.abs()));
    assert!(peak > 0.07 && peak < 0.14, "peak {peak}");
}

#[test]
fn live_gain_change_applies_without_restart() {
    let mut pipeline = Pipeline::new(48_000, 48_000, 48_000, live(0.0)).unwrap();
    pipeline.push_capture(&sine(0.01, 24_000, 48_000));
    let quiet = pipeline.fill_render(24_000);
    let quiet_peak = quiet[12_000..].iter().fold(0.0f32, |p, s| p.max(s.abs()));
    pipeline.set_live(live(20.0)).unwrap();
    pipeline.push_capture(&sine(0.01, 48_000, 48_000));
    let loud = pipeline.fill_render(24_000);
    let loud_peak = loud[12_000..].iter().fold(0.0f32, |p, s| p.max(s.abs()));
    assert!(
        loud_peak > quiet_peak * 5.0,
        "quiet {quiet_peak} loud {loud_peak}"
    );
    assert!(pipeline.set_live(live(41.0)).is_err());
}

#[test]
fn different_endpoint_rates_are_converted() {
    let mut pipeline = Pipeline::new(44_100, 48_000, 48_000, live(0.0)).unwrap();
    pipeline.push_capture(&sine(0.3, 44_100, 44_100));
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
    let mut pipeline = Pipeline::new(48_000, 48_000, 48_000, live(0.0)).unwrap();
    let out = pipeline.fill_render(480);
    assert_eq!(out.len(), 480);
    assert!(out.iter().all(|s| *s == 0.0));
}

#[test]
fn ring_is_capped_at_half_a_second() {
    let mut pipeline = Pipeline::new(48_000, 48_000, 48_000, live(0.0)).unwrap();
    pipeline.push_capture(&sine(0.3, 96_000, 48_000));
    assert!(pipeline.buffered_frames() <= 24_000);
    assert!(pipeline.buffered_frames() > 23_000);
}

#[test]
fn peaks_report_and_reset() {
    let mut pipeline = Pipeline::new(48_000, 48_000, 48_000, live(0.0)).unwrap();
    let (input_db, output_db) = pipeline.take_peaks_db();
    assert_eq!(input_db, -120.0);
    assert_eq!(output_db, -120.0);

    pipeline.push_capture(&sine(0.5, 48_000, 48_000));
    let (input_db, output_db) = pipeline.take_peaks_db();
    assert!(input_db > -7.0 && input_db < -5.0, "input {input_db}");
    assert!(output_db > -8.0 && output_db < -4.0, "output {output_db}");
    let (input_db, _) = pipeline.take_peaks_db();
    assert_eq!(input_db, -120.0);
}

#[test]
fn levels_report_reference_and_suppressor() {
    let mut settings = live(40.0);
    settings.remove_speaker_audio = true;
    let mut pipeline = Pipeline::new(48_000, 48_000, 48_000, settings).unwrap();
    // Speakers playing, author silent: reference peak shows,
    // suppressor ducks, and the watchdog can tell this apart
    // from a vanished voice.
    for _ in 0..50 {
        pipeline.push_reference(&vec![0.3; 480]);
        pipeline.push_capture(&vec![0.03; 480]);
    }
    let (input_db, _, reference_db, suppressor_gain) = pipeline.take_levels();
    assert!(input_db > -32.0 && input_db < -28.0, "input {input_db}");
    assert!(
        reference_db > -12.0 && reference_db < -8.0,
        "reference {reference_db}"
    );
    assert!(suppressor_gain < 0.2, "suppressor {suppressor_gain}");
    let (_, _, reference_db, _) = pipeline.take_levels();
    assert_eq!(reference_db, -120.0);
}

#[test]
fn invalid_settings_are_rejected() {
    assert!(Pipeline::new(48_000, 48_000, 48_000, live(41.0)).is_err());
    let mut bad_tone = live(0.0);
    bad_tone.bass_db = 13.0;
    assert!(Pipeline::new(48_000, 48_000, 48_000, bad_tone).is_err());
    assert!(Pipeline::new(0, 48_000, 48_000, live(0.0)).is_err());
    assert!(Pipeline::new(48_000, 0, 48_000, live(0.0)).is_err());
    assert!(Pipeline::new(48_000, 48_000, 0, live(0.0)).is_err());
}

#[test]
fn noise_removal_reduces_steady_noise() {
    // Steady white noise with no voice: RNNoise at full strength
    // must pull the level down compared to the dry path.
    let mut seed = 99u32;
    let noise: Vec<f32> = (0..48_000 * 2)
        .map(|_| {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            0.2 * (((seed >> 9) as f32 / (1 << 23) as f32) - 1.0)
        })
        .collect();
    let rms = |samples: &[f32]| {
        (samples.iter().map(|s| s * s).sum::<f32>() / samples.len() as f32).sqrt()
    };
    let mut dry = Pipeline::new(48_000, 48_000, 48_000, live(0.0)).unwrap();
    dry.push_capture(&noise);
    let dry_out = dry.fill_render(24_000);
    let mut wet_settings = live(0.0);
    wet_settings.noise_enabled = true;
    wet_settings.noise_strength = 1.0;
    let mut wet = Pipeline::new(48_000, 48_000, 48_000, wet_settings).unwrap();
    // Warm the denoiser up so the comparison is steady-state.
    wet.push_capture(&noise);
    let _ = wet.fill_render(24_000);
    wet.push_capture(&noise);
    let wet_out = wet.fill_render(24_000);
    assert!(
        rms(&wet_out[12_000..]) < rms(&dry_out[12_000..]) * 0.8,
        "dry {} wet {}",
        rms(&dry_out[12_000..]),
        rms(&wet_out[12_000..])
    );
}

#[test]
fn echo_stage_uses_reference() {
    // Microphone hears only delayed reference; with echo on the
    // output must end up quieter than with echo off.
    let total = 48_000 * 2;
    let mut seed = 5u32;
    let reference: Vec<f32> = (0..total)
        .map(|_| {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            0.4 * (((seed >> 9) as f32 / (1 << 23) as f32) - 1.0)
        })
        .collect();
    let microphone: Vec<f32> = (0..total)
        .map(|i| {
            if i >= 150 {
                0.5 * reference[i - 150]
            } else {
                0.0
            }
        })
        .collect();
    let rms = |samples: &[f32]| {
        (samples.iter().map(|s| s * s).sum::<f32>() / samples.len() as f32).sqrt()
    };
    let run = |echo: bool| {
        let mut settings = live(0.0);
        settings.echo_enabled = echo;
        let mut pipeline = Pipeline::new(48_000, 48_000, 48_000, settings).unwrap();
        let mut out = Vec::new();
        for frame in 0..total / 480 {
            let start = frame * 480;
            pipeline.push_reference(&reference[start..start + 480]);
            pipeline.push_capture(&microphone[start..start + 480]);
            out.extend(pipeline.fill_render(480));
        }
        rms(&out[total - 24_000..])
    };
    assert!(run(true) < run(false) * 0.6);
}

#[test]
fn voice_over_loud_speakers_captures_voice_over_music() {
    // Music loud in the speakers for a second, then the
    // author talks over it at the Loud preset gain. With the
    // function on, his voice must come through far stronger
    // than with it off, where the ducking buries it.
    let total = 48_000 * 2;
    let mut seed = 29u32;
    let reference: Vec<f32> = (0..total)
        .map(|_| {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            0.5 * (((seed >> 9) as f32 / (1 << 23) as f32) - 1.0)
        })
        .collect();
    let microphone: Vec<f32> = (0..total)
        .map(|i| {
            let echo = if i >= 150 {
                0.35 * reference[i - 150]
            } else {
                0.0
            };
            let voice = if i >= 48_000 {
                0.18 * (2.0 * std::f32::consts::PI * 180.0 * i as f32 / 48_000.0).sin()
            } else {
                0.0
            };
            echo + voice
        })
        .collect();
    let rms = |samples: &[f32]| {
        (samples.iter().map(|s| s * s).sum::<f32>() / samples.len() as f32).sqrt()
    };
    let run = |voice_over: bool| {
        let mut settings = live(40.0);
        settings.echo_enabled = true;
        settings.remove_speaker_audio = true;
        settings.voice_over_speakers = voice_over;
        let mut pipeline = Pipeline::new(48_000, 48_000, 48_000, settings).unwrap();
        let mut out = Vec::new();
        for frame in 0..total / 480 {
            let start = frame * 480;
            pipeline.push_reference(&reference[start..start + 480]);
            pipeline.push_capture(&microphone[start..start + 480]);
            out.extend(pipeline.fill_render(480));
        }
        rms(&out[total - 24_000..])
    };
    let off = run(false);
    let on = run(true);
    assert!(on > off * 1.8, "voice over off {off} on {on}");
    assert!(on > 0.15, "voice over output {on}");
}

#[test]
fn voice_test_records_processed_audio_and_caps_at_five_seconds() {
    let mut pipeline = Pipeline::new(48_000, 48_000, 48_000, live(20.0)).unwrap();
    pipeline.start_voice_test_recording();
    // Six seconds of quiet voice in; only five are kept, and
    // the +20 dB gain must already be applied (what the
    // friend hears), not the raw microphone level.
    for _ in 0..600 {
        let frame: Vec<f32> = (0..480)
            .map(|i| 0.02 * (2.0 * std::f32::consts::PI * 180.0 * i as f32 / 48_000.0).sin())
            .collect();
        pipeline.push_capture(&frame);
    }
    assert!(pipeline.voice_test_recording_full());
    assert!((pipeline.voice_test_recorded_seconds() - 5.0).abs() < 0.01);
    let recorded = pipeline.take_voice_test_recording();
    assert_eq!(recorded.len(), 240_000);
    let peak = recorded[48_000..]
        .iter()
        .fold(0.0f32, |peak, s| peak.max(s.abs()));
    assert!(peak > 0.1, "processed peak {peak}");
    // Cancel discards everything.
    pipeline.start_voice_test_recording();
    pipeline.push_capture(&vec![0.02; 480]);
    pipeline.cancel_voice_test_recording();
    assert!(pipeline.take_voice_test_recording().is_empty());
}

#[test]
fn remove_speaker_audio_switch_ducks_echo_after_gain() {
    // Author silent, speakers playing into the microphone, at
    // the Loud preset gain: with the switch on the friend must
    // hear far less speaker audio than with it off, proving
    // the suppression sits after the +40 dB gain.
    let total = 48_000 * 2;
    let mut seed = 17u32;
    let reference: Vec<f32> = (0..total)
        .map(|_| {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            0.35 * (((seed >> 9) as f32 / (1 << 23) as f32) - 1.0)
        })
        .collect();
    let microphone: Vec<f32> = (0..total)
        .map(|i| {
            if i >= 150 {
                0.08 * reference[i - 150]
            } else {
                0.0
            }
        })
        .collect();
    let rms = |samples: &[f32]| {
        (samples.iter().map(|s| s * s).sum::<f32>() / samples.len() as f32).sqrt()
    };
    let run = |remove: bool| {
        let mut settings = live(40.0);
        // Echo cancellation off isolates the switch: this test
        // proves the ducking itself, after the +40 dB gain.
        settings.echo_enabled = false;
        settings.remove_speaker_audio = remove;
        let mut pipeline = Pipeline::new(48_000, 48_000, 48_000, settings).unwrap();
        let mut out = Vec::new();
        for frame in 0..total / 480 {
            let start = frame * 480;
            pipeline.push_reference(&reference[start..start + 480]);
            pipeline.push_capture(&microphone[start..start + 480]);
            out.extend(pipeline.fill_render(480));
        }
        rms(&out[total - 24_000..])
    };
    let off = run(false);
    let on = run(true);
    assert!(on < off * 0.25, "switch off {off} on {on}");
}

#[test]
fn aec3_removes_delayed_speaker_echo_and_keeps_voice() {
    // Music through the speakers reaches the microphone delayed
    // by 30 ms and attenuated; the author's voice (220 Hz) talks
    // over it. AEC3 must remove most of the echo while the voice
    // stays clearly audible (author, 2026-12-15: voice intact
    // with music in the same room).
    let mut settings = live(0.0);
    settings.echo_enabled = true;
    settings.voice_over_speakers = true;
    let mut pipeline = Pipeline::new(48_000, 48_000, 48_000, settings).unwrap();
    let total = 48_000 * 4;
    let delay = 1_440; // 30 ms
                       // Noise-like music: pure tones are periodic and defeat any
                       // delay estimator, real music is not.
    let mut state = 0x1234_5678u32;
    let mut smoothed = 0.0f32;
    let music: Vec<f32> = (0..total)
        .map(|_| {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let white = (state >> 9) as f32 / 8_388_608.0 - 1.0;
            smoothed = smoothed * 0.7 + white * 0.3;
            smoothed * 0.8
        })
        .collect();
    let mic: Vec<f32> = (0..total)
        .map(|i| {
            let echo = if i >= delay {
                music[i - delay] * 0.3
            } else {
                0.0
            };
            let voice = if i >= 48_000 * 2 {
                0.2 * (2.0 * std::f32::consts::PI * 220.0 * i as f32 / 48_000.0).sin()
            } else {
                0.0
            };
            echo + voice
        })
        .collect();
    let mut out = Vec::with_capacity(total);
    for chunk in 0..(total / 480) {
        let range = chunk * 480..(chunk + 1) * 480;
        pipeline.push_reference(&music[range.clone()]);
        pipeline.push_capture(&mic[range]);
        out.extend(pipeline.fill_render(480));
    }
    let rms =
        |slice: &[f32]| (slice.iter().map(|s| s * s).sum::<f32>() / slice.len() as f32).sqrt();
    // Echo alone, after convergence: well below the 0.3-scaled
    // echo that entered the microphone (RMS about 0.095).
    let echo_only = rms(&out[48_000 + 24_000..48_000 * 2]);
    assert!(echo_only < 0.03, "echo residue RMS {echo_only}");
    // Voice over music: voice RMS alone is about 0.14.
    let voice_over = rms(&out[48_000 * 3..]);
    assert!(voice_over > 0.07, "voice over music RMS {voice_over}");
}
