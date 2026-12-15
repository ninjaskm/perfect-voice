//! WASAPI capture/render engine (Windows only).
//!
//! Thin COM layer: enumerate endpoints, open the chosen microphone,
//! the speaker/headphone reference in loopback mode and the CABLE
//! Input render device in shared mode with their own mix formats,
//! and move samples through the pure `Pipeline` on a dedicated
//! audio thread. Live controls and meters cross through
//! `SharedState` atomics, so the panel and the console share the
//! same engine. See SPEC-002 and SPEC-003.

use super::cli::Options;
use super::convert::{decode_to_mono, encode_from_mono, PcmFormat, Resampler, SampleKind};
use super::device::{com_init_action, select_device, vb_cable_missing, ComInitAction, DeviceInfo};
use super::pipeline::{Pipeline, CONTRACT_RATE, VOICE_TEST_SECONDS};
use super::settings::AppSettings;
use super::shared::{LiveSettings, SharedState, VoiceTestPhase};
use super::watchdog::{Levels, Recovery, RefreshReason, Supervisor};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc};
use std::time::{Duration, Instant};
use windows::core::{BSTR, PWSTR};
use windows::Win32::Devices::FunctionDiscovery::PKEY_Device_FriendlyName;
use windows::Win32::Foundation::BOOL;
use windows::Win32::Media::Audio::{
    eCapture, eConsole, eRender, EDataFlow, IAudioCaptureClient, IAudioClient, IAudioRenderClient,
    IMMDevice, IMMDeviceEnumerator, MMDeviceEnumerator, AUDCLNT_SHAREMODE_SHARED,
    DEVICE_STATE_ACTIVE, WAVEFORMATEX, WAVEFORMATEXTENSIBLE,
};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_ALL,
    COINIT_MULTITHREADED, STGM_READ,
};
use windows::Win32::System::Console::SetConsoleCtrlHandler;

/// AUDCLNT_BUFFERFLAGS_SILENT: the packet/buffer is silence.
const BUFFER_SILENT: u32 = 0x2;
/// AUDCLNT_STREAMFLAGS_LOOPBACK: capture what a render endpoint plays.
const STREAM_LOOPBACK: u32 = 0x0002_0000;
/// AUDCLNT_E_DEVICE_INVALIDATED: endpoint unplugged or disabled.
const DEVICE_INVALIDATED: i32 = 0x8889_0004u32 as i32;

mod console;
mod engine;
mod enumerate;
mod routing;
mod stream;
mod voice_test;

pub use console::{load_settings, route, save_settings, set_start_with_windows, settings_path};
pub use engine::{start_engine, EngineConfig, EngineHandle};
pub use enumerate::{device_lists, list_devices};

use engine::{EngineStreams, LoopOutcome};
use enumerate::{enumerate, infos, Endpoint};
use routing::routing_loop;
use stream::{open_stream, stream_error, Stream};
use voice_test::{start_voice_test_playback, stop_voice_test_playback, VoiceTest};

/// CoUninitialize, because the initialization is not ours.
struct ComGuard {
    borrowed: bool,
}

impl ComGuard {
    fn new() -> Result<Self, String> {
        // SAFETY: standard COM initialization for this thread.
        let hresult = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        match com_init_action(hresult.0) {
            ComInitAction::Balanced => Ok(Self { borrowed: false }),
            ComInitAction::Borrowed => Ok(Self { borrowed: true }),
            ComInitAction::Failed => Err(format!(
                "could not initialize Windows audio (COM): error 0x{:08X}",
                hresult.0 as u32
            )),
        }
    }
}

impl Drop for ComGuard {
    fn drop(&mut self) {
        if !self.borrowed {
            // SAFETY: balances our own CoInitializeEx in ComGuard::new.
            unsafe { CoUninitialize() };
        }
    }
}
