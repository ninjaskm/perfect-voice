use std::fmt;

/// Why a DSP block refused its settings. Callers must fix the input;
/// invalid settings never silently become a default.
#[derive(Debug, Clone, PartialEq)]
pub enum DspError {
    OutOfRange {
        name: &'static str,
        value: f32,
        min: f32,
        max: f32,
    },
}

impl fmt::Display for DspError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            DspError::OutOfRange {
                name,
                value,
                min,
                max,
            } => write!(f, "{name} must be between {min} and {max}, got {value}"),
        }
    }
}

impl std::error::Error for DspError {}
