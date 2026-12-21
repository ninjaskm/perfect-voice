use super::*;

/// Presets, live sliders, cleanup toggles, auto-refresh and the
/// start-with-Windows switch: everything the author tunes while
/// routing runs. Split from panel.rs so the window code and the
/// controls evolve separately.
impl Panel {
    pub(super) fn controls(&mut self, ui: &mut egui::Ui) {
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

        // Controls grouped by symptom, not by DSP name, so
        // each problem maps to one section (author, 2026-12-15):
        // volume, noise/hiss, clarity/muffled, distortion/echo.
        let mut changed = false;

        ui.separator();
        ui.strong("Volume — too quiet or too loud");
        changed |= ui
            .add(
                egui::Slider::new(&mut self.settings.gain_db, -12.0..=40.0)
                    .text("Gain")
                    .suffix(" dB"),
            )
            .changed();
        changed |= ui
            .add(egui::Slider::new(&mut self.settings.compression, 0.0..=1.0).text("Compression"))
            .changed();
        ui.label("Low voice: raise Gain. Voice loud but uneven: raise Compression instead.");

        ui.separator();
        ui.strong("Noise and hiss — background sound");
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
        ui.label(
            "Noise or hiss with your voice: raise it. Voice sounding eaten or dull: lower it.",
        );
        changed |= ui
            .add(
                egui::Slider::new(&mut self.settings.gate_threshold_db, -60.0..=-20.0)
                    .text("Noise gate")
                    .suffix(" dB"),
            )
            .changed();
        ui.label("Noise between words: raise the gate. Words cutting off: lower it.");

        ui.separator();
        ui.strong("Clarity — muffled or harsh voice");
        changed |= ui
            .add(
                egui::Slider::new(&mut self.settings.treble_db, -12.0..=12.0)
                    .text("Treble (clarity)")
                    .suffix(" dB"),
            )
            .changed();
        ui.label("Muffled voice: raise Treble. Harsh or hissy voice: lower it.");
        changed |= ui
            .add(
                egui::Slider::new(&mut self.settings.bass_db, -12.0..=12.0)
                    .text("Bass (body)")
                    .suffix(" dB"),
            )
            .changed();
        ui.label("Thin voice: raise Bass. Boomy voice or music residue: lower it.");

        ui.separator();
        ui.strong("Distortion and echo — speakers leaking back");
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
        ui.label(
            "Ducks the microphone while your speakers play, so friends do not hear them back.",
        );
        changed |= ui
            .checkbox(
                &mut self.settings.voice_over_speakers,
                "Voice over loud speakers",
            )
            .changed();
        ui.label("Keeps capturing your voice with music loud in the speakers. Some music may leak behind your voice while you talk.");
        ui.label("Distorted voice at high volume: lower Gain, raise Compression.");

        ui.separator();
        ui.strong("Stability — voice disappearing");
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
                    ui.label(format!("Last: {} {:.0}s ago", reason.label(), since));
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
    }
}
