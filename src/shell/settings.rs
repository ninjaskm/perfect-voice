//! Saved app settings and one-click presets. Pure logic: text in,
//! validated settings out. The Windows layer only chooses where the
//! file lives (%APPDATA%\PerfectVoice\settings.txt).

use crate::dsp::gain::{MAX_GAIN_DB, MIN_GAIN_DB};
use crate::dsp::tone::MAX_TONE_DB;
use crate::dsp::EchoMode;
use std::fmt;

#[derive(Debug, Clone, PartialEq)]
pub struct AppSettings {
    /// Full microphone endpoint name; `None` means Windows default.
    pub mic: Option<String>,
    /// Full speaker/headphone endpoint name used as echo reference;
    /// `None` means Windows default output.
    pub reference: Option<String>,
    pub gain_db: f32,
    /// Loudness compression amount, 0 (off) to 1 (strong).
    pub compression: f32,
    /// Noise-gate threshold in dBFS; higher mutes more
    /// background noise between words.
    pub gate_threshold_db: f32,
    pub bass_db: f32,
    pub treble_db: f32,
    pub echo_enabled: bool,
    pub echo_mode: EchoMode,
    /// Residual speaker-audio suppression switch ("Remove
    /// speaker audio" in the panel).
    pub remove_speaker_audio: bool,
    /// Capture the author's voice even with speakers/music loud
    /// ("Voice over loud speakers" in the panel).
    pub voice_over_speakers: bool,
    pub noise_enabled: bool,
    /// RNNoise wet/dry blend for low/mid band (background
    /// noise), 0 (dry) to 1 (full removal).
    pub noise_strength: f32,
    /// RNNoise wet/dry blend for the high band (hiss), split
    /// from noise so each can be tuned alone (author,
    /// 2026-12-15).
    pub hiss_strength: f32,
    /// Restart the audio engine cleanly every 5 minutes (the
    /// author's request after his voice vanished mid-call).
    pub auto_refresh: bool,
    pub start_with_windows: bool,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            mic: None,
            reference: None,
            gain_db: 12.0,
            compression: 0.0,
            gate_threshold_db: -50.0,
            bass_db: 0.0,
            treble_db: 0.0,
            echo_enabled: true,
            echo_mode: EchoMode::Speakers,
            remove_speaker_audio: true,
            voice_over_speakers: true,
            noise_enabled: true,
            noise_strength: 0.8,
            hiss_strength: 0.8,
            auto_refresh: true,
            start_with_windows: false,
        }
    }
}

/// One-click preset values. A starting point for the author's ear,
/// not a decided final (PENDENCIAS.md P5.1.c stays open).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Preset {
    pub name: &'static str,
    pub gain_db: f32,
    pub compression: f32,
    pub gate_threshold_db: f32,
    pub bass_db: f32,
    pub treble_db: f32,
    pub echo_enabled: bool,
    pub echo_mode: EchoMode,
    pub remove_speaker_audio: bool,
    pub voice_over_speakers: bool,
    pub noise_enabled: bool,
    pub noise_strength: f32,
    pub hiss_strength: f32,
}

pub const PRESETS: [Preset; 3] = [
    Preset {
        name: "Natural",
        gain_db: 0.0,
        compression: 0.0,
        gate_threshold_db: -50.0,
        bass_db: 0.0,
        treble_db: 0.0,
        echo_enabled: true,
        echo_mode: EchoMode::Speakers,
        remove_speaker_audio: true,
        voice_over_speakers: true,
        noise_enabled: true,
        noise_strength: 0.7,
        hiss_strength: 0.7,
    },
    // The author's ideal, found testing with a friend on
    // 2026-12-13: maximum gain stays clear with the limiter.
    Preset {
        name: "Loud",
        gain_db: 40.0,
        compression: 0.85,
        gate_threshold_db: -42.0,
        bass_db: 12.0,
        treble_db: 4.0,
        echo_enabled: true,
        echo_mode: EchoMode::Speakers,
        remove_speaker_audio: true,
        voice_over_speakers: true,
        noise_enabled: true,
        noise_strength: 0.3,
        hiss_strength: 0.3,
    },
    Preset {
        name: "Clear",
        gain_db: 12.0,
        compression: 0.4,
        gate_threshold_db: -45.0,
        bass_db: -2.0,
        treble_db: 5.0,
        echo_enabled: true,
        echo_mode: EchoMode::Speakers,
        remove_speaker_audio: true,
        voice_over_speakers: true,
        noise_enabled: true,
        noise_strength: 0.9,
        hiss_strength: 0.9,
    },
];

impl AppSettings {
    pub fn apply_preset(&mut self, preset: &Preset) {
        self.gain_db = preset.gain_db;
        self.compression = preset.compression;
        self.gate_threshold_db = preset.gate_threshold_db;
        self.bass_db = preset.bass_db;
        self.treble_db = preset.treble_db;
        self.echo_enabled = preset.echo_enabled;
        self.echo_mode = preset.echo_mode;
        self.remove_speaker_audio = preset.remove_speaker_audio;
        self.voice_over_speakers = preset.voice_over_speakers;
        self.noise_enabled = preset.noise_enabled;
        self.noise_strength = preset.noise_strength;
        self.hiss_strength = preset.hiss_strength;
    }

    /// Fail-fast validation of every field, same ranges as the DSP
    /// core and the CLI.
    pub fn validate(&self) -> Result<(), SettingsError> {
        check("gain_db", self.gain_db, MIN_GAIN_DB, MAX_GAIN_DB)?;
        check("compression", self.compression, 0.0, 1.0)?;
        check("gate_threshold_db", self.gate_threshold_db, -60.0, -20.0)?;
        check("bass_db", self.bass_db, -MAX_TONE_DB, MAX_TONE_DB)?;
        check("treble_db", self.treble_db, -MAX_TONE_DB, MAX_TONE_DB)?;
        check("noise_strength", self.noise_strength, 0.0, 1.0)?;
        check("hiss_strength", self.hiss_strength, 0.0, 1.0)?;
        Ok(())
    }

    pub fn to_text(&self) -> String {
        let echo_mode = match self.echo_mode {
            EchoMode::Speakers => "speakers",
            EchoMode::Headphones => "headphones",
        };
        format!(
            "# Perfect Voice settings. Edited by the app; values are validated on load.\n\
             mic={}\n\
             reference={}\n\
             gain_db={}\n\
             compression={}\n\
             gate_threshold_db={}\n\
             bass_db={}\n\
             treble_db={}\n\
             echo={}\n\
             echo_mode={}\n\
             remove_speaker_audio={}\n\
             voice_over_speakers={}\n\
             noise={}\n\
             noise_strength={}\n\
             hiss_strength={}\n\
             auto_refresh={}\n\
             start_with_windows={}\n",
            self.mic.as_deref().unwrap_or(""),
            self.reference.as_deref().unwrap_or(""),
            self.gain_db,
            self.compression,
            self.gate_threshold_db,
            self.bass_db,
            self.treble_db,
            self.echo_enabled,
            echo_mode,
            self.remove_speaker_audio,
            self.voice_over_speakers,
            self.noise_enabled,
            self.noise_strength,
            self.hiss_strength,
            self.auto_refresh,
            self.start_with_windows,
        )
    }

    /// Parses the settings text. Unknown keys, malformed lines and
    /// out-of-range values are errors, never silent defaults.
    pub fn from_text(text: &str) -> Result<Self, SettingsError> {
        let mut settings = AppSettings::default();
        for (index, raw_line) in text.lines().enumerate() {
            let line = raw_line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let (key, value) = line
                .split_once('=')
                .ok_or_else(|| SettingsError::MalformedLine(index + 1))?;
            let key = key.trim();
            let value = value.trim();
            match key {
                "mic" => settings.mic = empty_to_none(value),
                "reference" => settings.reference = empty_to_none(value),
                "gain_db" => settings.gain_db = parse_number(key, value)?,
                "compression" => settings.compression = parse_number(key, value)?,
                "gate_threshold_db" => settings.gate_threshold_db = parse_number(key, value)?,
                "bass_db" => settings.bass_db = parse_number(key, value)?,
                "treble_db" => settings.treble_db = parse_number(key, value)?,
                "noise_strength" => settings.noise_strength = parse_number(key, value)?,
                "hiss_strength" => settings.hiss_strength = parse_number(key, value)?,
                "echo" => settings.echo_enabled = parse_bool(key, value)?,
                "remove_speaker_audio" => settings.remove_speaker_audio = parse_bool(key, value)?,
                "voice_over_speakers" => settings.voice_over_speakers = parse_bool(key, value)?,
                "noise" => settings.noise_enabled = parse_bool(key, value)?,
                "auto_refresh" => settings.auto_refresh = parse_bool(key, value)?,
                "start_with_windows" => settings.start_with_windows = parse_bool(key, value)?,
                "echo_mode" => {
                    settings.echo_mode = match value {
                        "speakers" => EchoMode::Speakers,
                        "headphones" => EchoMode::Headphones,
                        other => {
                            return Err(SettingsError::BadValue {
                                key: key.to_string(),
                                value: other.to_string(),
                            })
                        }
                    }
                }
                other => return Err(SettingsError::UnknownKey(other.to_string())),
            }
        }
        settings.validate()?;
        Ok(settings)
    }
}

fn empty_to_none(value: &str) -> Option<String> {
    if value.is_empty() {
        None
    } else {
        Some(value.to_string())
    }
}

fn parse_number(key: &str, value: &str) -> Result<f32, SettingsError> {
    value.parse().map_err(|_| SettingsError::BadValue {
        key: key.to_string(),
        value: value.to_string(),
    })
}

fn parse_bool(key: &str, value: &str) -> Result<bool, SettingsError> {
    match value {
        "true" => Ok(true),
        "false" => Ok(false),
        other => Err(SettingsError::BadValue {
            key: key.to_string(),
            value: other.to_string(),
        }),
    }
}

fn check(name: &'static str, value: f32, min: f32, max: f32) -> Result<(), SettingsError> {
    if !value.is_finite() || value < min || value > max {
        return Err(SettingsError::OutOfRange {
            name,
            value,
            min,
            max,
        });
    }
    Ok(())
}

#[derive(Debug, Clone, PartialEq)]
pub enum SettingsError {
    MalformedLine(usize),
    UnknownKey(String),
    BadValue {
        key: String,
        value: String,
    },
    OutOfRange {
        name: &'static str,
        value: f32,
        min: f32,
        max: f32,
    },
}

impl fmt::Display for SettingsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SettingsError::MalformedLine(line) => {
                write!(f, "settings line {line} is not key=value")
            }
            SettingsError::UnknownKey(key) => write!(f, "unknown settings key '{key}'"),
            SettingsError::BadValue { key, value } => {
                write!(f, "settings key '{key}' has invalid value '{value}'")
            }
            SettingsError::OutOfRange {
                name,
                value,
                min,
                max,
            } => write!(f, "{name} must be between {min} and {max}, got {value}"),
        }
    }
}

impl std::error::Error for SettingsError {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_round_trip() {
        let settings = AppSettings {
            mic: Some("Microphone (Realtek(R) Audio)".to_string()),
            reference: Some("Speakers (Realtek(R) Audio)".to_string()),
            gain_db: 18.5,
            compression: 0.7,
            gate_threshold_db: -38.0,
            bass_db: -2.0,
            treble_db: 5.0,
            echo_enabled: false,
            echo_mode: EchoMode::Headphones,
            remove_speaker_audio: false,
            voice_over_speakers: false,
            noise_enabled: true,
            noise_strength: 0.65,
            hiss_strength: 0.65,
            auto_refresh: false,
            start_with_windows: true,
        };
        let parsed = AppSettings::from_text(&settings.to_text()).unwrap();
        assert_eq!(parsed, settings);
    }

    #[test]
    fn empty_text_gives_defaults() {
        assert_eq!(AppSettings::from_text("").unwrap(), AppSettings::default());
        assert_eq!(
            AppSettings::from_text("# only a comment\n").unwrap(),
            AppSettings::default()
        );
    }

    #[test]
    fn invalid_settings_are_rejected() {
        assert!(AppSettings::from_text("gain_db=41\n").is_err());
        assert!(AppSettings::from_text("gain_db=nan\n").is_err());
        assert!(AppSettings::from_text("noise_strength=1.5\n").is_err());
        assert!(AppSettings::from_text("echo=maybe\n").is_err());
        assert!(AppSettings::from_text("remove_speaker_audio=maybe\n").is_err());
        assert!(AppSettings::from_text("auto_refresh=maybe\n").is_err());
        assert!(AppSettings::from_text("echo_mode=room\n").is_err());
        assert!(AppSettings::from_text("turbo=true\n").is_err());
        assert!(AppSettings::from_text("not a setting\n").is_err());
    }

    #[test]
    fn presets_apply_in_one_click_and_stay_valid() {
        for preset in PRESETS {
            let mut settings = AppSettings::default();
            settings.apply_preset(&preset);
            assert_eq!(settings.gain_db, preset.gain_db);
            assert!(settings.validate().is_ok(), "preset {}", preset.name);
        }
        // Loud is the author's tested ideal (2026-12-13); changing
        // it needs his ear, not a guess.
        let loud = PRESETS.iter().find(|p| p.name == "Loud").unwrap();
        assert_eq!(loud.gain_db, 40.0);
        assert_eq!(loud.compression, 0.85);
        assert_eq!(loud.bass_db, 12.0);
        assert_eq!(loud.treble_db, 4.0);
        assert!(loud.echo_enabled);
        assert_eq!(loud.echo_mode, EchoMode::Speakers);
        assert!(loud.remove_speaker_audio);
        assert!(loud.voice_over_speakers);
        assert!(loud.noise_enabled);
        assert_eq!(loud.noise_strength, 0.3);
    }

    #[test]
    fn defaults_are_safe() {
        let settings = AppSettings::default();
        assert!(!settings.start_with_windows);
        assert!(settings.auto_refresh);
        assert!(settings.remove_speaker_audio);
        assert!(settings.voice_over_speakers);
        assert!(settings.validate().is_ok());
    }
}
