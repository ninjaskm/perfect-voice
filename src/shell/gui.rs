//! Visual panel (egui, English) and tray icon. The panel owns the
//! settings; the audio engine runs on its own thread and hears
//! every slider/toggle change live through `SharedState`.
//! See SPEC-003.

use super::device::{cable_state, CableState, DeviceInfo};
use super::icon::icon_rgba;
use super::settings::{AppSettings, PRESETS};
use super::shared::{should_hide_on_close, SharedState};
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
const SINGLE_INSTANCE_MUTEX: &str = r"Local\PerfectVoice.SingleInstance.v1";
const SHOW_PANEL_EVENT: &str = r"Local\PerfectVoice.ShowPanel.v1";

fn wide_null(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Keeps the named mutex and show-panel event alive for exactly
/// as long as this process is the one running instance.
struct SingleInstance {
    mutex: usize,
    show_event: usize,
}

impl Drop for SingleInstance {
    fn drop(&mut self) {
        // SAFETY: both handles came from CreateMutexW/CreateEventW
        // in claim_single_instance and are closed only here.
        unsafe {
            let _ = CloseHandle(HANDLE(self.show_event as *mut core::ffi::c_void));
            let _ = CloseHandle(HANDLE(self.mutex as *mut core::ffi::c_void));
        }
    }
}

/// Claims the single GUI instance. `Ok(None)` means another
/// instance already owns the tray and this launch only asked it
/// to show its panel, so this process must exit quietly.
fn claim_single_instance() -> Result<Option<SingleInstance>, String> {
    let mutex_name = wide_null(SINGLE_INSTANCE_MUTEX);
    // SAFETY: mutex_name is null-terminated and lives for the call.
    let mutex = unsafe { CreateMutexW(None, false, PCWSTR(mutex_name.as_ptr())) }
        .map_err(|err| format!("could not claim the single Perfect Voice instance: {err}"))?;
    // SAFETY: reading this thread's last-error right after the call.
    if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
        // SAFETY: mutex is a valid handle from CreateMutexW.
        unsafe {
            let _ = CloseHandle(mutex);
        }
        signal_existing_instance();
        return Ok(None);
    }
    let event_name = wide_null(SHOW_PANEL_EVENT);
    // SAFETY: event_name is null-terminated and lives for the call.
    // Auto-reset, initially unsignaled: one signal, one showing.
    let show_event = match unsafe { CreateEventW(None, false, false, PCWSTR(event_name.as_ptr())) }
    {
        Ok(event) => event,
        Err(err) => {
            // SAFETY: mutex is a valid handle from CreateMutexW.
            unsafe {
                let _ = CloseHandle(mutex);
            }
            return Err(format!(
                "could not create the Perfect Voice show-panel signal: {err}"
            ));
        }
    };
    Ok(Some(SingleInstance {
        mutex: mutex.0 as usize,
        show_event: show_event.0 as usize,
    }))
}

/// Second launch: wake the running panel instead of opening a
/// duplicate. Retries briefly because the first instance may
/// have claimed the mutex a moment before creating the event.
fn signal_existing_instance() {
    let event_name = wide_null(SHOW_PANEL_EVENT);
    for _ in 0..20 {
        // SAFETY: event_name is null-terminated and lives for the call.
        if let Ok(event) =
            unsafe { OpenEventW(EVENT_MODIFY_STATE, false, PCWSTR(event_name.as_ptr())) }
        {
            // SAFETY: event is a valid handle from OpenEventW.
            unsafe {
                let _ = SetEvent(event);
                let _ = CloseHandle(event);
            }
            return;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

fn show_panel(ctx: &egui::Context) {
    ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
    ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
    ctx.request_repaint();
}

/// Tray events are handled on their own thread, never in the
/// panel update loop: a window hidden in the tray may not run
/// that loop, which is exactly when Open and Exit are used.
fn spawn_tray_listener(
    ctx: egui::Context,
    open_id: MenuId,
    exit_id: MenuId,
    shared: Arc<SharedState>,
) {
    std::thread::spawn(move || loop {
        match MenuEvent::receiver().recv_timeout(Duration::from_millis(100)) {
            Ok(event) if event.id == open_id => show_panel(&ctx),
            Ok(event) if event.id == exit_id => {
                shared.request_quit();
                // Show first so the close is processed even from
                // the hidden state, then close for real: the
                // quit flag stops hide-to-tray from cancelling it.
                ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                ctx.request_repaint();
                // Failsafe: Exit must always exit. Settings are
                // saved on every change, so if the panel loop is
                // stuck the process still ends and frees the mic.
                std::thread::sleep(Duration::from_secs(2));
                std::process::exit(0);
            }
            Ok(_) => {}
            Err(err) if err.is_disconnected() => return,
            Err(_) => {}
        }
        while let Ok(event) = TrayIconEvent::receiver().try_recv() {
            let left_click = matches!(
                event,
                TrayIconEvent::Click {
                    button: MouseButton::Left,
                    button_state: MouseButtonState::Up,
                    ..
                } | TrayIconEvent::DoubleClick {
                    button: MouseButton::Left,
                    ..
                }
            );
            if left_click {
                show_panel(&ctx);
            }
        }
    });
}

/// A second launch signals this event; showing the existing
/// panel is the whole answer to opening Perfect Voice again.
fn spawn_show_listener(ctx: egui::Context, show_event: usize) {
    std::thread::spawn(move || loop {
        // SAFETY: show_event is the CreateEventW handle owned by
        // SingleInstance, kept alive in the Panel for the process.
        let wait =
            unsafe { WaitForSingleObject(HANDLE(show_event as *mut core::ffi::c_void), INFINITE) };
        if wait != WAIT_OBJECT_0 {
            return;
        }
        show_panel(&ctx);
    });
}

/// `start_hidden` is the boot launch: no window, only the tray
/// icon, with routing already running. A normal launch shows
/// the panel; opening the app again while hidden shows it too.
pub fn run_gui(start_hidden: bool) -> Result<(), String> {
    // Double-clicking should not leave a console window behind the
    // panel. CLI modes keep their console; only the GUI detaches.
    // SAFETY: detaching this process from its console, if any.
    unsafe {
        let _ = windows::Win32::System::Console::FreeConsole();
    }
    // One panel, one tray icon, one audio engine. A second
    // launch only shows the running panel and exits.
    let Some(instance) = claim_single_instance()? else {
        return Ok(());
    };
    let (settings, load_error) = match load_settings() {
        Ok(settings) => (settings, None),
        Err(message) => (AppSettings::default(), Some(message)),
    };
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Perfect Voice")
            .with_inner_size([440.0, 800.0])
            .with_resizable(false)
            .with_visible(!start_hidden)
            .with_icon(egui::IconData {
                rgba: icon_rgba(64),
                width: 64,
                height: 64,
            }),
        ..Default::default()
    };
    eframe::run_native(
        "Perfect Voice",
        options,
        Box::new(move |context| {
            Ok(Box::new(Panel::new(
                settings,
                load_error,
                context.egui_ctx.clone(),
                instance,
                start_hidden,
            )))
        }),
    )
    .map_err(|err| format!("could not open the Perfect Voice panel: {err}"))
}

struct Panel {
    settings: AppSettings,
    shared: Arc<SharedState>,
    engine: Option<EngineHandle>,
    capture_devices: Vec<DeviceInfo>,
    render_devices: Vec<DeviceInfo>,
    /// False until one device enumeration has succeeded; while
    /// false the panel must not claim VB-CABLE is missing.
    devices_enumerated: bool,
    status: String,
    status_is_error: bool,
    tray: Option<TrayIcon>,
    /// Held, never read: dropping it would release the
    /// single-instance mutex while this panel still runs.
    _instance: SingleInstance,
}

impl Panel {
    fn new(
        settings: AppSettings,
        load_error: Option<String>,
        ctx: egui::Context,
        instance: SingleInstance,
        start_hidden: bool,
    ) -> Self {
        let shared = Arc::new(SharedState::new(&settings));
        let mut panel = Self {
            settings,
            shared,
            engine: None,
            capture_devices: Vec::new(),
            render_devices: Vec::new(),
            devices_enumerated: false,
            status: String::new(),
            status_is_error: false,
            tray: None,
            _instance: instance,
        };
        panel.refresh_devices();
        panel.setup_tray(&ctx);
        // Hidden with no tray icon would leave no way back in:
        // show the panel instead of starting invisible.
        if start_hidden && panel.tray.is_none() {
            show_panel(&ctx);
        }
        spawn_show_listener(ctx.clone(), panel._instance.show_event);
        // Re-applying keeps the boot entry pointing at this exe
        // with --tray, migrating entries written before it existed.
        if panel.settings.start_with_windows {
            if let Err(message) = set_start_with_windows(true) {
                panel.set_status(message, true);
            }
        }
        if let Some(message) = load_error {
            panel.set_status(message, true);
        }
        // The microphone should just work on open; Stop is one click.
        panel.start_routing();
        panel
    }

    fn set_status(&mut self, message: String, is_error: bool) {
        self.status = message;
        self.status_is_error = is_error;
    }

    fn refresh_devices(&mut self) {
        match device_lists() {
            Ok((capture, render)) => {
                self.capture_devices = capture;
                self.render_devices = render;
                self.devices_enumerated = true;
            }
            Err(message) => {
                self.devices_enumerated = false;
                self.set_status(message, true);
            }
        }
    }

    fn setup_tray(&mut self, ctx: &egui::Context) {
        let menu = Menu::new();
        let open_item = MenuItem::new("Open Perfect Voice", true, None);
        let exit_item = MenuItem::new("Exit", true, None);
        let open_id = open_item.id().clone();
        let exit_id = exit_item.id().clone();
        if menu.append(&open_item).is_err() || menu.append(&exit_item).is_err() {
            self.set_status("tray menu could not be created".to_string(), true);
            return;
        }
        let icon = match Icon::from_rgba(icon_rgba(32), 32, 32) {
            Ok(icon) => icon,
            Err(err) => {
                self.set_status(format!("tray icon could not be created: {err}"), true);
                return;
            }
        };
        match TrayIconBuilder::new()
            .with_menu(Box::new(menu))
            .with_tooltip("Perfect Voice")
            .with_icon(icon)
            .build()
        {
            Ok(tray) => {
                self.tray = Some(tray);
                spawn_tray_listener(ctx.clone(), open_id, exit_id, Arc::clone(&self.shared));
            }
            Err(err) => {
                self.set_status(
                    format!("tray icon unavailable ({err}); closing the window exits"),
                    true,
                );
            }
        }
    }

    fn cable_state(&self) -> CableState {
        cable_state(
            &self.render_devices,
            self.devices_enumerated,
            self.engine.is_some(),
        )
    }

    fn start_routing(&mut self) {
        if self.engine.is_some() {
            return;
        }
        self.shared.apply_settings(&self.settings);
        let config = EngineConfig {
            mic: self.settings.mic.clone(),
            reference: self.settings.reference.clone(),
            output: "CABLE Input".to_string(),
        };
        match start_engine(config, Arc::clone(&self.shared)) {
            Ok(engine) => {
                self.set_status(
                    format!(
                        "Routing: {} -> CABLE Input. Pick CABLE Output in Discord.",
                        engine.mic_name
                    ),
                    false,
                );
                self.engine = Some(engine);
            }
            Err(message) => self.set_status(message, true),
        }
    }

    fn stop_routing(&mut self) {
        if let Some(engine) = self.engine.take() {
            match engine.stop() {
                Ok(()) => self.set_status("Stopped.".to_string(), false),
                Err(message) => self.set_status(message, true),
            }
        }
    }

    /// Saves settings and publishes them to the audio thread.
    fn settings_changed(&mut self) {
        self.shared.apply_settings(&self.settings);
        if let Err(message) = save_settings(&self.settings) {
            self.set_status(message, true);
        }
    }

    fn check_engine(&mut self) {
        let ended = self
            .engine
            .as_ref()
            .is_some_and(|engine| !engine.is_alive());
        if ended {
            if let Some(engine) = self.engine.take() {
                match engine.finish() {
                    Ok(()) => self.set_status("Routing stopped.".to_string(), false),
                    Err(message) => self.set_status(message, true),
                }
            }
        }
    }
}

fn meter(ui: &mut egui::Ui, label: &str, db: f32) {
    let fraction = ((db + 60.0) / 60.0).clamp(0.0, 1.0);
    ui.horizontal(|ui| {
        ui.label(label);
        ui.add(
            egui::ProgressBar::new(fraction)
                .desired_width(250.0)
                .text(format!("{db:.0} dB")),
        );
    });
}

impl eframe::App for Panel {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.check_engine();

        // Closing hides to the tray; Exit from the tray exits.
        if ctx.input(|input| input.viewport().close_requested())
            && should_hide_on_close(self.tray.is_some(), self.shared.quit_requested())
        {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
        }

        egui::CentralPanel::default().show(ctx, |ui| {
            ui.heading(format!("Perfect Voice {}", crate::VERSION));
            ui.label("Virtual microphone for Discord and games");
            ui.separator();

            // Device selectors.
            let mut devices_changed = false;
            ui.label("Microphone");
            let mic_label = self
                .settings
                .mic
                .clone()
                .unwrap_or_else(|| "Windows default".to_string());
            egui::ComboBox::from_id_salt("microphone")
                .selected_text(mic_label)
                .width(390.0)
                .show_ui(ui, |ui| {
                    if ui
                        .selectable_label(self.settings.mic.is_none(), "Windows default")
                        .clicked()
                    {
                        self.settings.mic = None;
                        devices_changed = true;
                    }
                    for device in &self.capture_devices {
                        let selected = self.settings.mic.as_deref() == Some(&device.name);
                        if ui.selectable_label(selected, &device.name).clicked() {
                            self.settings.mic = Some(device.name.clone());
                            devices_changed = true;
                        }
                    }
                });
            ui.label("Speakers / headphones (echo reference)");
            let reference_label = self
                .settings
                .reference
                .clone()
                .unwrap_or_else(|| "Windows default".to_string());
            egui::ComboBox::from_id_salt("reference")
                .selected_text(reference_label)
                .width(390.0)
                .show_ui(ui, |ui| {
                    if ui
                        .selectable_label(self.settings.reference.is_none(), "Windows default")
                        .clicked()
                    {
                        self.settings.reference = None;
                        devices_changed = true;
                    }
                    for device in self
                        .render_devices
                        .iter()
                        .filter(|d| !d.name.to_lowercase().contains("cable"))
                    {
                        let selected =
                            self.settings.reference.as_deref() == Some(&device.name);
                        if ui.selectable_label(selected, &device.name).clicked() {
                            self.settings.reference = Some(device.name.clone());
                            devices_changed = true;
                        }
                    }
                });
            if ui.button("Refresh devices").clicked() {
                self.refresh_devices();
            }
            if devices_changed {
                self.settings_changed();
                if self.engine.is_some() {
                    self.stop_routing();
                    self.start_routing();
                }
            }

            ui.separator();
            match self.cable_state() {
                CableState::Present => {
                    ui.label("Output: CABLE Input (pick CABLE Output in Discord)");
                }
                CableState::Missing => {
                    ui.colored_label(
                        egui::Color32::RED,
                        "VB-CABLE is not installed. Install it from https://vb-audio.com/Cable/ and restart Windows.",
                    );
                }
                CableState::Unknown => {
                    ui.colored_label(
                        egui::Color32::RED,
                        "Could not read the audio device list, so VB-CABLE was not checked. Press Refresh devices.",
                    );
                }
            }

            // Start / Stop and status.
            ui.horizontal(|ui| {
                if self.engine.is_some() {
                    if ui.button("Stop").clicked() {
                        self.stop_routing();
                    }
                } else if ui.button("Start").clicked() {
                    self.refresh_devices();
                    self.start_routing();
                }
                let color = if self.status_is_error {
                    egui::Color32::RED
                } else {
                    egui::Color32::GREEN
                };
                ui.colored_label(color, &self.status);
            });

            // Live meters.
            let (input_db, output_db) = self.shared.peaks();
            meter(ui, "Input ", input_db);
            meter(ui, "Output", output_db);

            ui.separator();
            // Presets.
            ui.horizontal(|ui| {
                ui.label("Presets:");
                for preset in PRESETS {
                    if ui.button(preset.name).clicked() {
                        self.settings.apply_preset(&preset);
                        self.settings_changed();
                    }
                }
            });

            // Live sliders.
            let mut changed = false;
            changed |= ui
                .add(
                    egui::Slider::new(&mut self.settings.gain_db, -12.0..=40.0)
                        .text("Gain")
                        .suffix(" dB"),
                )
                .changed();
            changed |= ui
                .add(
                    egui::Slider::new(&mut self.settings.bass_db, -12.0..=12.0)
                        .text("Bass")
                        .suffix(" dB"),
                )
                .changed();
            changed |= ui
                .add(
                    egui::Slider::new(&mut self.settings.treble_db, -12.0..=12.0)
                        .text("Treble")
                        .suffix(" dB"),
                )
                .changed();

            ui.separator();
            // Cleanup toggles.
            changed |= ui
                .checkbox(&mut self.settings.echo_enabled, "Echo cancellation")
                .changed();
            ui.horizontal(|ui| {
                ui.label("Echo mode:");
                let mut speakers = self.settings.echo_mode == EchoMode::Speakers;
                if ui.radio(speakers, "Speakers").clicked() {
                    speakers = true;
                    self.settings.echo_mode = EchoMode::Speakers;
                    changed = true;
                }
                if ui.radio(!speakers, "Headphones").clicked() {
                    self.settings.echo_mode = EchoMode::Headphones;
                    changed = true;
                }
            });
            changed |= ui
                .checkbox(
                    &mut self.settings.remove_speaker_audio,
                    "Remove speaker audio",
                )
                .changed();
            ui.label("Ducks the microphone while your speakers play, so friends do not hear them back.");
            changed |= ui
                .checkbox(
                    &mut self.settings.voice_over_speakers,
                    "Voice over loud speakers",
                )
                .changed();
            ui.label("Keeps capturing your voice with music loud in the speakers. Some music may leak behind your voice while you talk.");
            changed |= ui
                .checkbox(&mut self.settings.noise_enabled, "Noise removal (RNNoise)")
                .changed();
            ui.add_enabled_ui(self.settings.noise_enabled, |ui| {
                changed |= ui
                    .add(
                        egui::Slider::new(&mut self.settings.noise_strength, 0.0..=1.0)
                            .text("Noise strength"),
                    )
                    .changed();
            });

            ui.separator();
            // Auto-refresh: clean engine restart every 5 minutes,
            // plus the watchdog underneath it.
            changed |= ui
                .checkbox(
                    &mut self.settings.auto_refresh,
                    "Auto-refresh every 5 minutes",
                )
                .changed();
            ui.label("Restarts the audio cleanly on a timer. A watchdog also recovers at once if your voice disappears.");
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(self.engine.is_some(), egui::Button::new("Refresh now"))
                    .clicked()
                {
                    self.shared.request_refresh();
                }
                let (next, since, count, reason) = self.shared.refresh_status();
                let text = if self.engine.is_none() {
                    "Refresh: routing is stopped.".to_string()
                } else if let Some(next) = next {
                    format!(
                        "Next refresh in {}:{:02} ({} so far)",
                        (next / 60.0) as u32,
                        (next % 60.0) as u32,
                        count
                    )
                } else {
                    format!("Auto-refresh off ({} refreshes so far)", count)
                };
                ui.label(text);
                if count > 0 {
                    if let Some(reason) = reason {
                        ui.label(format!(
                            "Last: {} {:.0}s ago",
                            reason.label(),
                            since
                        ));
                    }
                }
            });

            ui.separator();
            let mut start_with_windows = self.settings.start_with_windows;
            if ui
                .checkbox(
                    &mut start_with_windows,
                    "Start with Windows (hidden in the tray)",
                )
                .changed()
            {
                match set_start_with_windows(start_with_windows) {
                    Ok(()) => {
                        self.settings.start_with_windows = start_with_windows;
                        changed = true;
                    }
                    Err(message) => self.set_status(message, true),
                }
            }
            ui.label("Closing this window keeps Perfect Voice in the tray. Exit from the tray icon stops it.");

            if changed {
                self.settings_changed();
            }
        });

        // Meters and tray events need regular repaints.
        ctx.request_repaint_after(Duration::from_millis(100));
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.stop_routing();
    }
}
