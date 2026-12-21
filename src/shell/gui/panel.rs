use super::*;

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
            .with_active(!start_hidden)
            .with_icon(egui::IconData {
                rgba: icon_rgba(64),
                width: 64,
                height: 64,
            }),
        // eframe persists window settings by default and
        // restores them over with_visible, so a boot launch
        // reappeared on screen after restart (author,
        // 2026-12-16). The panel size is fixed; nothing to
        // persist.
        persist_window: false,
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

pub(super) struct Panel {
    pub(super) settings: AppSettings,
    pub(super) shared: Arc<SharedState>,
    pub(super) engine: Option<EngineHandle>,
    pub(super) capture_devices: Vec<DeviceInfo>,
    pub(super) render_devices: Vec<DeviceInfo>,
    /// False until one device enumeration has succeeded; while
    /// false the panel must not claim VB-CABLE is missing.
    pub(super) devices_enumerated: bool,
    pub(super) status: String,
    pub(super) status_is_error: bool,
    pub(super) tray: Option<TrayIcon>,
    /// Held, never read: dropping it would release the
    /// single-instance mutex while this panel still runs.
    pub(super) _instance: SingleInstance,
}

impl Panel {
    pub(super) fn new(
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
        if start_hidden && panel.tray.is_some() {
            // Belt and braces: even if the window was created
            // visible, the boot launch ends hidden in the tray.
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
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

    pub(super) fn set_status(&mut self, message: String, is_error: bool) {
        self.status = message;
        self.status_is_error = is_error;
    }

    pub(super) fn refresh_devices(&mut self) {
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

    pub(super) fn setup_tray(&mut self, ctx: &egui::Context) {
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
            // Left click opens the panel; the menu is right-click
            // only. The tray-icon default shows the menu on left
            // click too, swallowing the open the author expects.
            .with_menu_on_left_click(false)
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

    pub(super) fn cable_state(&self) -> CableState {
        cable_state(
            &self.render_devices,
            self.devices_enumerated,
            self.engine.is_some(),
        )
    }

    pub(super) fn start_routing(&mut self) {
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

    pub(super) fn stop_routing(&mut self) {
        self.shared.publish_voice_test(VoiceTestPhase::Idle, 0.0);
        if let Some(engine) = self.engine.take() {
            match engine.stop() {
                Ok(()) => self.set_status("Stopped.".to_string(), false),
                Err(message) => self.set_status(message, true),
            }
        }
    }

    /// Saves settings and publishes them to the audio thread.
    pub(super) fn settings_changed(&mut self) {
        self.shared.apply_settings(&self.settings);
        if let Err(message) = save_settings(&self.settings) {
            self.set_status(message, true);
        }
    }

    pub(super) fn check_engine(&mut self) {
        let ended = self
            .engine
            .as_ref()
            .is_some_and(|engine| !engine.is_alive());
        if ended {
            self.shared.publish_voice_test(VoiceTestPhase::Idle, 0.0);
            if let Some(engine) = self.engine.take() {
                match engine.finish() {
                    Ok(()) => self.set_status("Routing stopped.".to_string(), false),
                    Err(message) => self.set_status(message, true),
                }
            }
        }
    }
}

pub(super) fn meter(ui: &mut egui::Ui, label: &str, db: f32) {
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

            // Voice test: record 5 s of processed voice, play it
            // back with the microphone muted inside the app, so
            // the author hears what his friend hears with no
            // feedback loop (unlike the Discord mic test).
            let (test_phase, test_left) = self.shared.voice_test();
            ui.horizontal(|ui| {
                match test_phase {
                    VoiceTestPhase::Idle => {
                        if ui
                            .add_enabled(
                                self.engine.is_some(),
                                egui::Button::new("Test my voice"),
                            )
                            .clicked()
                        {
                            self.shared.request_voice_test();
                        }
                        ui.label("Records 5 s as your friend hears it, then plays it back.");
                    }
                    VoiceTestPhase::Recording => {
                        ui.label(format!("Recording... speak now ({test_left:.0} s)"));
                        if ui.button("Cancel").clicked() {
                            self.shared.cancel_voice_test();
                        }
                    }
                    VoiceTestPhase::Playing => {
                        ui.label(format!(
                            "Playing back... microphone muted ({test_left:.0} s)"
                        ));
                        if ui.button("Stop").clicked() {
                            self.shared.cancel_voice_test();
                        }
                    }
                }
            });

            self.controls(ui);
        });

        // Meters and tray events need regular repaints.
        ctx.request_repaint_after(Duration::from_millis(100));
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.stop_routing();
    }
}
