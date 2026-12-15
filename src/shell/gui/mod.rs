//! Visual panel (egui, English) and tray icon. The panel owns the
//! settings; the audio engine runs on its own thread and hears
//! every slider/toggle change live through `SharedState`.
//! See SPEC-003.

use super::device::{cable_state, CableState, DeviceInfo};
use super::icon::icon_rgba;
use super::settings::{AppSettings, PRESETS};
use super::shared::{should_hide_on_close, SharedState, VoiceTestPhase};
use super::windows::{
    device_lists, load_settings, save_settings, set_start_with_windows, start_engine, EngineConfig,
    EngineHandle,
};
use crate::dsp::EchoMode;
use eframe::egui;
use std::sync::Arc;
use std::time::Duration;
use tray_icon::menu::{Menu, MenuEvent, MenuId, MenuItem};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};
use windows::core::PCWSTR;
use windows::Win32::Foundation::{
    CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, HANDLE, WAIT_OBJECT_0,
};
use windows::Win32::System::Threading::{
    CreateEventW, CreateMutexW, OpenEventW, SetEvent, WaitForSingleObject, EVENT_MODIFY_STATE,
    INFINITE,
};

/// Named Windows objects behind the single-instance rule: the
/// mutex proves one panel is running, the event lets a second
/// launch ask that panel to show itself instead of opening
/// another tray icon and another audio engine.
mod controls;
mod panel;
mod single_instance;
mod tray;

pub use panel::run_gui;

use panel::Panel;
use single_instance::{claim_single_instance, SingleInstance};
use tray::{show_panel, spawn_show_listener, spawn_tray_listener};
