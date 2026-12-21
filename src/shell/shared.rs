//! Live state shared between the panel and the audio thread.
//! Sliders and toggles write atomics; the audio thread reads them
//! once per 10 ms frame, so changes are heard live and neither
//! side ever blocks the other. Meters flow back the same way.

use super::settings::AppSettings;
use super::watchdog::RefreshReason;
use crate::dsp::EchoMode;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

/// Snapshot of the live controls, read by the audio thread.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LiveSettings {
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

impl Default for LiveSettings {
    /// Placeholder values before the panel publishes real ones.
    fn default() -> Self {
        Self::from(&AppSettings::default())
    }
}

impl From<&AppSettings> for LiveSettings {
    fn from(settings: &AppSettings) -> Self {
        Self {
            gain_db: settings.gain_db,
            compression: settings.compression,
            gate_threshold_db: settings.gate_threshold_db,
            bass_db: settings.bass_db,
            treble_db: settings.treble_db,
            echo_enabled: settings.echo_enabled,
            echo_mode: settings.echo_mode,
            remove_speaker_audio: settings.remove_speaker_audio,
            voice_over_speakers: settings.voice_over_speakers,
            noise_enabled: settings.noise_enabled,
            noise_strength: settings.noise_strength,
            hiss_strength: settings.hiss_strength,
        }
    }
}

/// Voice test phases, shared panel <-> audio thread. The test
/// records the processed voice and plays it back through the
/// speakers with the microphone muted inside the app, so the
/// author hears exactly what his friend hears, with no acoustic
/// feedback loop (the Discord mic test's failure mode).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VoiceTestPhase {
    Idle,
    Recording,
    Playing,
}

impl VoiceTestPhase {
    fn code(self) -> u32 {
        match self {
            VoiceTestPhase::Idle => 0,
            VoiceTestPhase::Recording => 1,
            VoiceTestPhase::Playing => 2,
        }
    }

    fn from_code(code: u32) -> Self {
        match code {
            1 => VoiceTestPhase::Recording,
            2 => VoiceTestPhase::Playing,
            _ => VoiceTestPhase::Idle,
        }
    }
}

fn store_f32(slot: &AtomicU32, value: f32) {
    slot.store(value.to_bits(), Ordering::Relaxed);
}

fn load_f32(slot: &AtomicU32) -> f32 {
    f32::from_bits(slot.load(Ordering::Relaxed))
}

pub struct SharedState {
    gain_db: AtomicU32,
    compression: AtomicU32,
    gate_threshold_db: AtomicU32,
    bass_db: AtomicU32,
    treble_db: AtomicU32,
    noise_strength: AtomicU32,
    hiss_strength: AtomicU32,
    echo_enabled: AtomicBool,
    headphones_mode: AtomicBool,
    remove_speaker_audio: AtomicBool,
    voice_over_speakers: AtomicBool,
    noise_enabled: AtomicBool,
    input_peak_db: AtomicU32,
    output_peak_db: AtomicU32,
    reference_peak_db: AtomicU32,
    suppressor_gain: AtomicU32,
    running: AtomicBool,
    quit_requested: AtomicBool,
    auto_refresh: AtomicBool,
    refresh_requested: AtomicBool,
    /// Seconds until the scheduled refresh; negative when disarmed.
    next_refresh_secs: AtomicU32,
    seconds_since_refresh: AtomicU32,
    refresh_count: AtomicU32,
    last_refresh_reason: AtomicU32,
    voice_test_requested: AtomicBool,
    voice_test_cancel_requested: AtomicBool,
    voice_test_phase: AtomicU32,
    voice_test_seconds_left: AtomicU32,
}

impl SharedState {
    pub fn new(settings: &AppSettings) -> Self {
        let shared = Self {
            gain_db: AtomicU32::new(0),
            compression: AtomicU32::new(0),
            gate_threshold_db: AtomicU32::new((-50.0f32).to_bits()),
            bass_db: AtomicU32::new(0),
            treble_db: AtomicU32::new(0),
            noise_strength: AtomicU32::new(0),
            hiss_strength: AtomicU32::new(0),
            echo_enabled: AtomicBool::new(false),
            headphones_mode: AtomicBool::new(false),
            remove_speaker_audio: AtomicBool::new(false),
            voice_over_speakers: AtomicBool::new(false),
            noise_enabled: AtomicBool::new(false),
            input_peak_db: AtomicU32::new((-120.0f32).to_bits()),
            output_peak_db: AtomicU32::new((-120.0f32).to_bits()),
            reference_peak_db: AtomicU32::new((-120.0f32).to_bits()),
            suppressor_gain: AtomicU32::new(1.0f32.to_bits()),
            running: AtomicBool::new(false),
            quit_requested: AtomicBool::new(false),
            auto_refresh: AtomicBool::new(true),
            refresh_requested: AtomicBool::new(false),
            next_refresh_secs: AtomicU32::new((-1.0f32).to_bits()),
            seconds_since_refresh: AtomicU32::new(0),
            refresh_count: AtomicU32::new(0),
            last_refresh_reason: AtomicU32::new(0),
            voice_test_requested: AtomicBool::new(false),
            voice_test_cancel_requested: AtomicBool::new(false),
            voice_test_phase: AtomicU32::new(0),
            voice_test_seconds_left: AtomicU32::new(0),
        };
        shared.apply_settings(settings);
        shared
    }

    /// Panel side: publish the current controls.
    pub fn apply_settings(&self, settings: &AppSettings) {
        self.apply_live(&LiveSettings::from(settings));
        self.auto_refresh
            .store(settings.auto_refresh, Ordering::Relaxed);
    }

    /// Audio side: is the 5-minute scheduled refresh armed?
    pub fn auto_refresh(&self) -> bool {
        self.auto_refresh.load(Ordering::Relaxed)
    }

    /// Panel side: ask the engine to refresh right now.
    pub fn request_refresh(&self) {
        self.refresh_requested.store(true, Ordering::Relaxed);
    }

    /// Panel side: start the voice test.
    pub fn request_voice_test(&self) {
        self.voice_test_requested.store(true, Ordering::Relaxed);
    }

    /// Panel side: cancel the voice test.
    pub fn cancel_voice_test(&self) {
        self.voice_test_cancel_requested
            .store(true, Ordering::Relaxed);
    }

    /// Audio side: consume a pending voice-test start.
    pub fn take_voice_test_request(&self) -> bool {
        self.voice_test_requested.swap(false, Ordering::Relaxed)
    }

    /// Audio side: consume a pending voice-test cancel.
    pub fn take_voice_test_cancel(&self) -> bool {
        self.voice_test_cancel_requested
            .swap(false, Ordering::Relaxed)
    }

    /// Audio side: publish the voice-test phase and countdown.
    pub fn publish_voice_test(&self, phase: VoiceTestPhase, seconds_left: f32) {
        self.voice_test_phase.store(phase.code(), Ordering::Relaxed);
        store_f32(&self.voice_test_seconds_left, seconds_left.max(0.0));
    }

    /// Panel side: current voice-test phase and countdown.
    pub fn voice_test(&self) -> (VoiceTestPhase, f32) {
        (
            VoiceTestPhase::from_code(self.voice_test_phase.load(Ordering::Relaxed)),
            load_f32(&self.voice_test_seconds_left),
        )
    }

    /// Audio side: consume a pending manual refresh request.
    pub fn take_refresh_request(&self) -> bool {
        self.refresh_requested.swap(false, Ordering::Relaxed)
    }

    /// Audio side: publish the refresh schedule for the panel.
    pub fn publish_refresh_status(
        &self,
        next_refresh_secs: Option<f64>,
        seconds_since_refresh: f64,
    ) {
        store_f32(
            &self.next_refresh_secs,
            next_refresh_secs.map(|secs| secs as f32).unwrap_or(-1.0),
        );
        store_f32(&self.seconds_since_refresh, seconds_since_refresh as f32);
    }

    /// Audio side: a refresh just happened, for this reason.
    pub fn note_refresh(&self, reason: RefreshReason) {
        self.refresh_count.fetch_add(1, Ordering::Relaxed);
        self.last_refresh_reason
            .store(reason.code(), Ordering::Relaxed);
        store_f32(&self.seconds_since_refresh, 0.0);
    }

    /// Panel side: (seconds until refresh if armed, seconds
    /// since the last one, total refreshes, last reason).
    pub fn refresh_status(&self) -> (Option<f32>, f32, u32, Option<RefreshReason>) {
        let next = load_f32(&self.next_refresh_secs);
        (
            if next >= 0.0 { Some(next) } else { None },
            load_f32(&self.seconds_since_refresh),
            self.refresh_count.load(Ordering::Relaxed),
            RefreshReason::from_code(self.last_refresh_reason.load(Ordering::Relaxed)),
        )
    }

    pub fn apply_live(&self, live: &LiveSettings) {
        store_f32(&self.gain_db, live.gain_db);
        store_f32(&self.compression, live.compression);
        store_f32(&self.gate_threshold_db, live.gate_threshold_db);
        store_f32(&self.bass_db, live.bass_db);
        store_f32(&self.treble_db, live.treble_db);
        store_f32(&self.noise_strength, live.noise_strength);
        store_f32(&self.hiss_strength, live.hiss_strength);
        self.echo_enabled
            .store(live.echo_enabled, Ordering::Relaxed);
        self.headphones_mode
            .store(live.echo_mode == EchoMode::Headphones, Ordering::Relaxed);
        self.remove_speaker_audio
            .store(live.remove_speaker_audio, Ordering::Relaxed);
        self.voice_over_speakers
            .store(live.voice_over_speakers, Ordering::Relaxed);
        self.noise_enabled
            .store(live.noise_enabled, Ordering::Relaxed);
    }

    /// Audio side: read the controls for the next frame.
    pub fn live(&self) -> LiveSettings {
        LiveSettings {
            gain_db: load_f32(&self.gain_db),
            compression: load_f32(&self.compression),
            gate_threshold_db: load_f32(&self.gate_threshold_db),
            bass_db: load_f32(&self.bass_db),
            treble_db: load_f32(&self.treble_db),
            echo_enabled: self.echo_enabled.load(Ordering::Relaxed),
            echo_mode: if self.headphones_mode.load(Ordering::Relaxed) {
                EchoMode::Headphones
            } else {
                EchoMode::Speakers
            },
            remove_speaker_audio: self.remove_speaker_audio.load(Ordering::Relaxed),
            voice_over_speakers: self.voice_over_speakers.load(Ordering::Relaxed),
            noise_enabled: self.noise_enabled.load(Ordering::Relaxed),
            noise_strength: load_f32(&self.noise_strength),
            hiss_strength: load_f32(&self.hiss_strength),
        }
    }

    /// Audio side: publish the latest peaks for the meters.
    pub fn publish_peaks(&self, input_db: f32, output_db: f32) {
        store_f32(&self.input_peak_db, input_db);
        store_f32(&self.output_peak_db, output_db);
    }

    /// Audio side: peaks plus the reference level and suppressor
    /// attenuation the panel status can show.
    pub fn publish_levels(
        &self,
        input_db: f32,
        output_db: f32,
        reference_db: f32,
        suppressor_gain: f32,
    ) {
        self.publish_peaks(input_db, output_db);
        store_f32(&self.reference_peak_db, reference_db);
        store_f32(&self.suppressor_gain, suppressor_gain);
    }

    /// Panel side: latest peaks in dBFS.
    pub fn peaks(&self) -> (f32, f32) {
        (
            load_f32(&self.input_peak_db),
            load_f32(&self.output_peak_db),
        )
    }

    pub fn set_running(&self, running: bool) {
        self.running.store(running, Ordering::Relaxed);
        if !running {
            self.publish_levels(-120.0, -120.0, -120.0, 1.0);
            store_f32(&self.next_refresh_secs, -1.0);
        }
    }

    pub fn is_running(&self) -> bool {
        self.running.load(Ordering::Relaxed)
    }

    /// Tray thread: Exit was chosen, even while the panel is
    /// hidden and its update loop is not running.
    pub fn request_quit(&self) {
        self.quit_requested.store(true, Ordering::SeqCst);
    }

    /// Panel side: a real Exit must not be turned into hide-to-tray.
    pub fn quit_requested(&self) -> bool {
        self.quit_requested.load(Ordering::SeqCst)
    }
}

/// Closing the window hides to the tray only when a tray icon
/// exists and the user did not choose Exit from that tray.
pub fn should_hide_on_close(tray_present: bool, quit_requested: bool) -> bool {
    tray_present && !quit_requested
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn live_settings_round_trip_through_atomics() {
        let settings = AppSettings {
            gain_db: 21.5,
            bass_db: -3.0,
            treble_db: 4.0,
            echo_enabled: false,
            echo_mode: EchoMode::Headphones,
            remove_speaker_audio: false,
            noise_enabled: true,
            noise_strength: 0.35,
            hiss_strength: 0.35,
            ..AppSettings::default()
        };
        let shared = SharedState::new(&settings);
        assert_eq!(shared.live(), LiveSettings::from(&settings));
    }

    #[test]
    fn refresh_request_and_status_cross_the_atomics() {
        let shared = SharedState::new(&AppSettings::default());
        assert!(shared.auto_refresh());
        assert!(!shared.take_refresh_request());
        shared.request_refresh();
        assert!(shared.take_refresh_request());
        assert!(!shared.take_refresh_request());
        shared.publish_refresh_status(Some(272.0), 28.0);
        let (next, since, count, reason) = shared.refresh_status();
        assert_eq!(next, Some(272.0));
        assert_eq!(since, 28.0);
        assert_eq!(count, 0);
        assert_eq!(reason, None);
        shared.note_refresh(RefreshReason::Watchdog);
        let (_, since, count, reason) = shared.refresh_status();
        assert_eq!(since, 0.0);
        assert_eq!(count, 1);
        assert_eq!(reason, Some(RefreshReason::Watchdog));
    }

    #[test]
    fn quit_request_crosses_from_tray_thread_to_panel() {
        let shared = SharedState::new(&AppSettings::default());
        assert!(!shared.quit_requested());
        shared.request_quit();
        assert!(shared.quit_requested());
    }

    #[test]
    fn close_hides_only_with_tray_and_without_exit() {
        assert!(should_hide_on_close(true, false));
        assert!(!should_hide_on_close(true, true));
        assert!(!should_hide_on_close(false, false));
        assert!(!should_hide_on_close(false, true));
    }

    #[test]
    fn meters_publish_and_reset_on_stop() {
        let shared = SharedState::new(&AppSettings::default());
        shared.publish_peaks(-24.0, -12.0);
        assert_eq!(shared.peaks(), (-24.0, -12.0));
        shared.set_running(true);
        assert!(shared.is_running());
        shared.set_running(false);
        assert!(!shared.is_running());
        assert_eq!(shared.peaks(), (-120.0, -120.0));
    }
}
