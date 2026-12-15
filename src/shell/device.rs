//! Device selection by name part. Pure logic over the enumerated
//! endpoint list, so matching rules are unit-tested without hardware.

use std::fmt;

/// One audio endpoint as the shell sees it.
#[derive(Debug, Clone, PartialEq)]
pub struct DeviceInfo {
    pub id: String,
    pub name: String,
    pub is_default: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub enum SelectError {
    /// No endpoints of this kind exist at all.
    NoneAvailable,
    /// A name part was given but nothing contains it.
    NotFound {
        needle: String,
        available: Vec<String>,
    },
    /// A name part matches several endpoints and none exactly.
    Ambiguous {
        needle: String,
        matches: Vec<String>,
    },
    /// No name part given and no endpoint is marked default.
    NoDefault { available: Vec<String> },
}

impl fmt::Display for SelectError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SelectError::NoneAvailable => write!(f, "no audio devices of this kind are available"),
            SelectError::NotFound { needle, available } => write!(
                f,
                "no device name contains '{needle}'. Available: {}",
                available.join(", ")
            ),
            SelectError::Ambiguous { needle, matches } => write!(
                f,
                "'{needle}' matches several devices: {}. Use a longer name part.",
                matches.join(", ")
            ),
            SelectError::NoDefault { available } => write!(
                f,
                "Windows reports no default device. Available: {}",
                available.join(", ")
            ),
        }
    }
}

impl std::error::Error for SelectError {}

fn names(devices: &[DeviceInfo]) -> Vec<String> {
    devices.iter().map(|d| d.name.clone()).collect()
}

/// Picks the index of the chosen device.
///
/// `None` picks the Windows default. `Some(needle)` matches by
/// case-insensitive substring; an exact full-name match wins, and a
/// substring matching several devices is an error, never a guess.
pub fn select_device(devices: &[DeviceInfo], needle: Option<&str>) -> Result<usize, SelectError> {
    if devices.is_empty() {
        return Err(SelectError::NoneAvailable);
    }
    match needle {
        None => devices
            .iter()
            .position(|d| d.is_default)
            .ok_or_else(|| SelectError::NoDefault {
                available: names(devices),
            }),
        Some(needle) => {
            let needle_lower = needle.to_lowercase();
            if let Some(index) = devices
                .iter()
                .position(|d| d.name.to_lowercase() == needle_lower)
            {
                return Ok(index);
            }
            let matches: Vec<usize> = devices
                .iter()
                .enumerate()
                .filter(|(_, d)| d.name.to_lowercase().contains(&needle_lower))
                .map(|(index, _)| index)
                .collect();
            match matches.len() {
                0 => Err(SelectError::NotFound {
                    needle: needle.to_string(),
                    available: names(devices),
                }),
                1 => Ok(matches[0]),
                _ => Err(SelectError::Ambiguous {
                    needle: needle.to_string(),
                    matches: matches.iter().map(|&i| devices[i].name.clone()).collect(),
                }),
            }
        }
    }
}

/// True when no render endpoint looks like VB-CABLE, so the caller can
/// show the install instructions instead of a generic not-found.
/// Only meaningful after a successful enumeration; see `cable_state`.
pub fn vb_cable_missing(render_devices: &[DeviceInfo]) -> bool {
    !render_devices
        .iter()
        .any(|d| d.name.to_lowercase().contains("cable input"))
}

/// What the panel may claim about VB-CABLE. A failed enumeration is
/// `Unknown`, never `Missing`: the 2026-12-13 panel told the author
/// to install a driver that was already installed because listing
/// the devices had failed and the empty list looked like absence.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CableState {
    Present,
    Missing,
    Unknown,
}

pub fn cable_state(render_devices: &[DeviceInfo], enumerated: bool, routing: bool) -> CableState {
    // Routing into CABLE Input is proof the cable exists, whatever
    // an earlier enumeration said: the 2026-12-13 panel showed
    // "not installed" above a green routing line. While routing,
    // Missing is forbidden.
    if routing {
        CableState::Present
    } else if !enumerated {
        CableState::Unknown
    } else if vb_cable_missing(render_devices) {
        CableState::Missing
    } else {
        CableState::Present
    }
}

/// How a `CoInitializeEx` result may be used on this thread.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ComInitAction {
    /// S_OK or S_FALSE: COM is ready and this call must be balanced
    /// by one `CoUninitialize`.
    Balanced,
    /// RPC_E_CHANGED_MODE: another library (the GUI toolkit) already
    /// initialized COM on this thread in a different apartment mode.
    /// COM is usable as-is, but this call must NOT be balanced.
    Borrowed,
    /// A real failure: do not touch COM on this thread.
    Failed,
}

const RPC_E_CHANGED_MODE: i32 = 0x8001_0106u32 as i32;

pub fn com_init_action(hresult: i32) -> ComInitAction {
    match hresult {
        0 | 1 => ComInitAction::Balanced, // S_OK, S_FALSE
        RPC_E_CHANGED_MODE => ComInitAction::Borrowed,
        _ => ComInitAction::Failed,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn device(name: &str, is_default: bool) -> DeviceInfo {
        DeviceInfo {
            id: format!("id-{name}"),
            name: name.to_string(),
            is_default,
        }
    }

    fn render() -> Vec<DeviceInfo> {
        vec![
            device("Speakers (Realtek Audio)", true),
            device("CABLE Input (VB-Audio Virtual Cable)", false),
            device("Headphones (USB Audio)", false),
        ]
    }

    #[test]
    fn none_picks_the_default() {
        assert_eq!(select_device(&render(), None).unwrap(), 0);
    }

    #[test]
    fn substring_match_is_case_insensitive() {
        assert_eq!(select_device(&render(), Some("cable input")).unwrap(), 1);
        assert_eq!(select_device(&render(), Some("HEADPHONES")).unwrap(), 2);
    }

    #[test]
    fn exact_match_wins_over_substring_matches() {
        let devices = vec![
            device("Microphone", false),
            device("Microphone (USB Audio)", true),
        ];
        assert_eq!(select_device(&devices, Some("microphone")).unwrap(), 0);
    }

    #[test]
    fn ambiguous_substring_is_an_error() {
        let devices = vec![
            device("Microphone (USB Audio)", true),
            device("Microphone (Realtek Audio)", false),
        ];
        let err = select_device(&devices, Some("microphone")).unwrap_err();
        assert!(matches!(err, SelectError::Ambiguous { .. }));
    }

    #[test]
    fn unknown_name_lists_available_devices() {
        let err = select_device(&render(), Some("bluetooth")).unwrap_err();
        let message = err.to_string();
        assert!(message.contains("bluetooth"));
        assert!(message.contains("CABLE Input"));
    }

    #[test]
    fn empty_list_and_missing_default_are_errors() {
        assert_eq!(
            select_device(&[], None).unwrap_err(),
            SelectError::NoneAvailable
        );
        let devices = vec![device("Speakers", false)];
        assert!(matches!(
            select_device(&devices, None).unwrap_err(),
            SelectError::NoDefault { .. }
        ));
    }

    #[test]
    fn failed_enumeration_is_unknown_never_missing() {
        // Regression: empty list + failed enumeration showed
        // "VB-CABLE is not installed" on a machine with it installed.
        assert_eq!(cable_state(&[], false, false), CableState::Unknown);
        assert_eq!(cable_state(&render(), false, false), CableState::Unknown);
        assert_eq!(cable_state(&render(), true, false), CableState::Present);
        assert_eq!(cable_state(&[], true, false), CableState::Missing);
        // Regression: routing into CABLE Input while the panel
        // still claimed VB-CABLE was not installed.
        assert_eq!(cable_state(&[], true, true), CableState::Present);
        assert_eq!(cable_state(&[], false, true), CableState::Present);
    }

    #[test]
    fn com_init_results_are_classified() {
        assert_eq!(com_init_action(0), ComInitAction::Balanced);
        assert_eq!(com_init_action(1), ComInitAction::Balanced);
        assert_eq!(
            com_init_action(0x8001_0106u32 as i32),
            ComInitAction::Borrowed
        );
        assert_eq!(
            com_init_action(0x8000_4005u32 as i32),
            ComInitAction::Failed
        );
    }

    #[test]
    fn vb_cable_detection() {
        assert!(!vb_cable_missing(&render()));
        let without = vec![device("Speakers (Realtek Audio)", true)];
        assert!(vb_cable_missing(&without));
        assert!(vb_cable_missing(&[]));
    }
}
