//! Command-line parsing for the console shell. Pure logic: arguments
//! in, validated options or a clear English error out. Nothing here
//! touches devices; invalid values fail before any hardware opens.

use crate::dsp::gain::{MAX_GAIN_DB, MIN_GAIN_DB};
use crate::dsp::tone::MAX_TONE_DB;
use std::fmt;

/// Default render endpoint name part: the VB-CABLE input. Apps listen
/// on CABLE Output; Perfect Voice writes into CABLE Input.
pub const DEFAULT_OUTPUT_NAME: &str = "CABLE Input";

#[derive(Debug, Clone, PartialEq)]
pub enum Action {
    Help,
    Version,
    ListDevices,
    Run,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Options {
    pub action: Action,
    /// Name part of the microphone; `None` means the Windows default.
    pub mic: Option<String>,
    /// Name part of the render endpoint.
    pub output: String,
    pub gain_db: f32,
    pub bass_db: f32,
    pub treble_db: f32,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            action: Action::Run,
            mic: None,
            output: DEFAULT_OUTPUT_NAME.to_string(),
            gain_db: 0.0,
            bass_db: 0.0,
            treble_db: 0.0,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum CliError {
    UnknownArgument(String),
    MissingValue(&'static str),
    EmptyValue(&'static str),
    NotANumber {
        flag: &'static str,
        value: String,
    },
    OutOfRange {
        name: &'static str,
        value: f32,
        min: f32,
        max: f32,
    },
}

impl fmt::Display for CliError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            CliError::UnknownArgument(arg) => {
                write!(
                    f,
                    "unknown argument '{arg}'. Run with --help to see the options."
                )
            }
            CliError::MissingValue(flag) => write!(f, "{flag} needs a value after it."),
            CliError::EmptyValue(flag) => write!(f, "{flag} value must not be empty."),
            CliError::NotANumber { flag, value } => {
                write!(f, "{flag} needs a number, got '{value}'.")
            }
            CliError::OutOfRange {
                name,
                value,
                min,
                max,
            } => write!(f, "{name} must be between {min} and {max}, got {value}"),
        }
    }
}

impl std::error::Error for CliError {}

fn check_db(name: &'static str, value: f32, min: f32, max: f32) -> Result<f32, CliError> {
    if !value.is_finite() || value < min || value > max {
        return Err(CliError::OutOfRange {
            name,
            value,
            min,
            max,
        });
    }
    Ok(value)
}

fn parse_db(
    flag: &'static str,
    name: &'static str,
    raw: &str,
    min: f32,
    max: f32,
) -> Result<f32, CliError> {
    let value: f32 = raw.parse().map_err(|_| CliError::NotANumber {
        flag,
        value: raw.to_string(),
    })?;
    check_db(name, value, min, max)
}

/// Parses arguments without the program name.
pub fn parse(args: &[String]) -> Result<Options, CliError> {
    let mut options = Options::default();
    let mut i = 0;
    while i < args.len() {
        let arg = args[i].as_str();
        // Supports both "--gain-db 12" and "--gain-db=12".
        let (flag, inline_value) = match arg.split_once('=') {
            Some((flag, value)) => (flag, Some(value.to_string())),
            None => (arg, None),
        };
        let mut take_value = |flag: &'static str| -> Result<String, CliError> {
            if let Some(value) = &inline_value {
                return Ok(value.clone());
            }
            i += 1;
            args.get(i).cloned().ok_or(CliError::MissingValue(flag))
        };
        match flag {
            "--help" | "-h" => options.action = Action::Help,
            "--version" | "-V" => options.action = Action::Version,
            "--list-devices" => options.action = Action::ListDevices,
            "--mic" => {
                let value = take_value("--mic")?;
                if value.trim().is_empty() {
                    return Err(CliError::EmptyValue("--mic"));
                }
                options.mic = Some(value);
            }
            "--output" => {
                let value = take_value("--output")?;
                if value.trim().is_empty() {
                    return Err(CliError::EmptyValue("--output"));
                }
                options.output = value;
            }
            "--gain-db" => {
                let raw = take_value("--gain-db")?;
                options.gain_db = parse_db("--gain-db", "gain_db", &raw, MIN_GAIN_DB, MAX_GAIN_DB)?;
            }
            "--bass-db" => {
                let raw = take_value("--bass-db")?;
                options.bass_db =
                    parse_db("--bass-db", "bass_db", &raw, -MAX_TONE_DB, MAX_TONE_DB)?;
            }
            "--treble-db" => {
                let raw = take_value("--treble-db")?;
                options.treble_db =
                    parse_db("--treble-db", "treble_db", &raw, -MAX_TONE_DB, MAX_TONE_DB)?;
            }
            other => return Err(CliError::UnknownArgument(other.to_string())),
        }
        i += 1;
    }
    Ok(options)
}

pub fn help_text() -> String {
    format!(
        "Perfect Voice {version} - virtual microphone for Discord and games\n\
         \n\
         Usage: perfect-voice [options]\n\
         \n\
         With no options, routes the default microphone to CABLE Input\n\
         (VB-CABLE) at 0 dB gain until Ctrl+C. Pick CABLE Output as the\n\
         microphone in Discord or your game.\n\
         \n\
         Options:\n\
         \x20 --list-devices        List capture and render devices and exit\n\
         \x20 --mic \"<name part>\"    Microphone to capture (default: Windows default)\n\
         \x20 --output \"<name part>\" Render device to feed (default: \"{DEFAULT_OUTPUT_NAME}\")\n\
         \x20 --gain-db <dB>        Controllable gain, {MIN_GAIN_DB} to {MAX_GAIN_DB} (default: 0)\n\
         \x20 --bass-db <dB>        Bass tone, -{MAX_TONE_DB} to {MAX_TONE_DB} (default: 0)\n\
         \x20 --treble-db <dB>      Treble tone, -{MAX_TONE_DB} to {MAX_TONE_DB} (default: 0)\n\
         \x20 --version             Print the version and exit\n\
         \x20 --help                Print this help and exit\n\
         \n\
         Example: perfect-voice --gain-db 12 --treble-db 3",
        version = crate::VERSION,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn no_arguments_routes_default_mic_to_cable_input() {
        let options = parse(&[]).unwrap();
        assert_eq!(options.action, Action::Run);
        assert_eq!(options.mic, None);
        assert_eq!(options.output, "CABLE Input");
        assert_eq!(options.gain_db, 0.0);
    }

    #[test]
    fn full_option_set_parses() {
        let options = parse(&args(&[
            "--mic",
            "USB Mic",
            "--output=CABLE Input",
            "--gain-db",
            "12.5",
            "--bass-db=-3",
            "--treble-db",
            "3",
        ]))
        .unwrap();
        assert_eq!(options.mic.as_deref(), Some("USB Mic"));
        assert_eq!(options.output, "CABLE Input");
        assert_eq!(options.gain_db, 12.5);
        assert_eq!(options.bass_db, -3.0);
        assert_eq!(options.treble_db, 3.0);
    }

    #[test]
    fn flags_parse() {
        assert_eq!(parse(&args(&["--help"])).unwrap().action, Action::Help);
        assert_eq!(
            parse(&args(&["--version"])).unwrap().action,
            Action::Version
        );
        assert_eq!(
            parse(&args(&["--list-devices"])).unwrap().action,
            Action::ListDevices
        );
    }

    #[test]
    fn range_edges_are_accepted() {
        let options = parse(&args(&[
            "--gain-db",
            "40",
            "--bass-db",
            "-12",
            "--treble-db",
            "12",
        ]))
        .unwrap();
        assert_eq!(options.gain_db, 40.0);
        let options = parse(&args(&["--gain-db", "-12"])).unwrap();
        assert_eq!(options.gain_db, -12.0);
    }

    #[test]
    fn out_of_range_and_non_finite_are_rejected() {
        assert!(parse(&args(&["--gain-db", "40.1"])).is_err());
        assert!(parse(&args(&["--gain-db", "-12.1"])).is_err());
        assert!(parse(&args(&["--bass-db", "13"])).is_err());
        assert!(parse(&args(&["--treble-db", "-13"])).is_err());
        assert!(parse(&args(&["--gain-db", "nan"])).is_err());
        assert!(parse(&args(&["--gain-db", "inf"])).is_err());
    }

    #[test]
    fn malformed_arguments_are_rejected() {
        assert!(parse(&args(&["--gain-db"])).is_err());
        assert!(parse(&args(&["--gain-db", "loud"])).is_err());
        assert!(parse(&args(&["--mic"])).is_err());
        assert!(parse(&args(&["--mic", "  "])).is_err());
        assert!(parse(&args(&["--output="])).is_err());
        assert!(parse(&args(&["--turbo"])).is_err());
        assert!(parse(&args(&["positional"])).is_err());
    }

    #[test]
    fn error_messages_name_the_field_and_range() {
        let err = parse(&args(&["--gain-db", "41"])).unwrap_err();
        assert_eq!(
            err.to_string(),
            "gain_db must be between -12 and 40, got 41"
        );
    }
}
