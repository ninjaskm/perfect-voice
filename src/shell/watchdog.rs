//! Auto-refresh scheduling and the voice watchdog: pure decision
//! logic with an injected clock, so every rule is unit-tested
//! without hardware or real waiting.
//!
//! The author asked for the software to refresh itself every
//! 5 minutes because his friend reported the voice sometimes
//! vanishing or going quiet mid-call (2026-12-13). The scheduled
//! refresh is the visible switch; the watchdog is the safety net
//! underneath it, because waiting up to 5 minutes without voice
//! is too long: if the microphone clearly carries voice while the
//! output stays mute or far below what the gain should produce
//! for a few seconds, the engine restarts immediately.

/// Scheduled refresh period: 5 minutes, as the author asked.
pub const REFRESH_INTERVAL_SECS: f64 = 300.0;
/// Input peak (dBFS) above which the microphone carries voice.
/// The author's normal speech peaks around -24 dBFS and quiet
/// speech around -34 dBFS, so -38 keeps room noise out.
const VOICE_INPUT_DB: f32 = -38.0;
/// Output peak (dBFS) at or below which the friend hears
/// effectively nothing.
const MUTE_OUTPUT_DB: f32 = -40.0;
/// How far below the expected output (input + gain, capped by
/// the limiter) the real output must fall to count as broken.
/// Generous, so tone EQ and noise removal never trip it.
const OUTPUT_DEFICIT_DB: f32 = 28.0;
/// Seconds of sustained voice-in/mute-out before recovering.
/// Speech has pauses, so the counter decays instead of resetting
/// during silence, but one healthy voice frame clears it.
const BAD_VOICE_TRIGGER_SECS: f64 = 3.0;
/// Reference peak (dBFS) above which the speakers are playing.
const REFERENCE_ACTIVE_DB: f32 = -42.0;
/// Suppressor attenuation at or below which ducking is the
/// legitimate "Remove speaker audio" behaviour, not a failure.
const LEGIT_DUCK_GAIN: f32 = 0.2;
/// Recovery attempts allowed inside the window before giving up
/// with a clear error instead of looping forever.
const MAX_RECOVERY_ATTEMPTS: usize = 5;
const RECOVERY_WINDOW_SECS: f64 = 600.0;
/// Backoff before each recovery attempt, seconds.
const RECOVERY_BACKOFF_SECS: [f64; MAX_RECOVERY_ATTEMPTS] = [1.0, 2.0, 5.0, 10.0, 30.0];
/// A run at least this long counts as healthy and clears the
/// recovery attempt history.
const HEALTHY_RUN_SECS: f64 = 60.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RefreshReason {
    Scheduled,
    Watchdog,
    Manual,
    EngineDied,
}

impl RefreshReason {
    pub fn label(self) -> &'static str {
        match self {
            RefreshReason::Scheduled => "scheduled refresh",
            RefreshReason::Watchdog => "watchdog recovery (voice was disappearing)",
            RefreshReason::Manual => "manual refresh",
            RefreshReason::EngineDied => "recovery after an audio error",
        }
    }

    /// Stable code for crossing through SharedState atomics.
    pub fn code(self) -> u32 {
        match self {
            RefreshReason::Scheduled => 1,
            RefreshReason::Watchdog => 2,
            RefreshReason::Manual => 3,
            RefreshReason::EngineDied => 4,
        }
    }

    pub fn from_code(code: u32) -> Option<Self> {
        match code {
            1 => Some(RefreshReason::Scheduled),
            2 => Some(RefreshReason::Watchdog),
            3 => Some(RefreshReason::Manual),
            4 => Some(RefreshReason::EngineDied),
            _ => None,
        }
    }
}

/// One meter sample for the watchdog decision.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Levels {
    pub input_db: f32,
    pub output_db: f32,
    pub reference_db: f32,
    /// Current speaker-suppressor attenuation, linear.
    pub suppressor_gain: f32,
    pub gain_db: f32,
    pub remove_speaker_audio: bool,
}

impl Levels {
    fn voice_in_mute_out(&self) -> bool {
        if self.input_db < VOICE_INPUT_DB {
            return false;
        }
        // The suppressor legitimately ducks echo while the
        // speakers play and the author is silent; the input then
        // carries the friend's voice, not his. That is the switch
        // working, never a reason to restart.
        let legit_duck = self.remove_speaker_audio
            && self.reference_db >= REFERENCE_ACTIVE_DB
            && self.suppressor_gain <= LEGIT_DUCK_GAIN;
        if legit_duck {
            return false;
        }
        let expected_db = (self.input_db + self.gain_db).min(-1.0);
        self.output_db <= MUTE_OUTPUT_DB && self.output_db <= expected_db - OUTPUT_DEFICIT_DB
    }

    fn healthy_voice(&self) -> bool {
        self.input_db >= VOICE_INPUT_DB && !self.voice_in_mute_out()
    }
}

/// What to do after the engine died or failed to reopen.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Recovery {
    RetryAfter(f64),
    GiveUp,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Supervisor {
    last_refresh_secs: f64,
    last_tick_secs: Option<f64>,
    bad_voice_secs: f64,
    run_started_secs: f64,
    recovery_attempts: Vec<f64>,
}

impl Supervisor {
    pub fn new(now_secs: f64) -> Self {
        Self {
            last_refresh_secs: now_secs,
            last_tick_secs: None,
            bad_voice_secs: 0.0,
            run_started_secs: now_secs,
            recovery_attempts: Vec::new(),
        }
    }

    /// Seconds until the scheduled refresh, when it is armed.
    pub fn seconds_until_refresh(
        &self,
        now_secs: f64,
        running: bool,
        auto_refresh: bool,
    ) -> Option<f64> {
        if !running || !auto_refresh {
            return None;
        }
        Some((REFRESH_INTERVAL_SECS - (now_secs - self.last_refresh_secs)).max(0.0))
    }

    pub fn seconds_since_refresh(&self, now_secs: f64) -> f64 {
        (now_secs - self.last_refresh_secs).max(0.0)
    }

    /// One decision tick. `now_secs` is any monotonic clock in
    /// seconds; the engine ticks about every 100 ms.
    pub fn tick(
        &mut self,
        now_secs: f64,
        running: bool,
        auto_refresh: bool,
        levels: Levels,
    ) -> Option<RefreshReason> {
        let dt = match self.last_tick_secs {
            Some(previous) => (now_secs - previous).clamp(0.0, 1.0),
            None => 0.0,
        };
        self.last_tick_secs = Some(now_secs);
        if !running {
            self.bad_voice_secs = 0.0;
            return None;
        }
        if now_secs - self.run_started_secs >= HEALTHY_RUN_SECS {
            self.recovery_attempts.clear();
        }
        // Watchdog first: a vanished voice should not wait for
        // the schedule, and it works even with the scheduled
        // refresh switch off.
        if levels.voice_in_mute_out() {
            self.bad_voice_secs += dt;
        } else if levels.healthy_voice() {
            self.bad_voice_secs = 0.0;
        } else {
            // Silence: decay, so pauses inside a broken stretch
            // do not erase the evidence, but old evidence fades.
            self.bad_voice_secs = (self.bad_voice_secs - dt * 0.5).max(0.0);
        }
        if self.bad_voice_secs >= BAD_VOICE_TRIGGER_SECS {
            self.note_refresh(now_secs);
            return Some(RefreshReason::Watchdog);
        }
        if auto_refresh && now_secs - self.last_refresh_secs >= REFRESH_INTERVAL_SECS {
            self.note_refresh(now_secs);
            return Some(RefreshReason::Scheduled);
        }
        None
    }

    /// Records a refresh that is about to happen (any reason), so
    /// the schedule and the watchdog restart from a clean slate.
    pub fn note_refresh(&mut self, now_secs: f64) {
        self.last_refresh_secs = now_secs;
        self.bad_voice_secs = 0.0;
        self.run_started_secs = now_secs;
    }

    /// The engine died or failed to reopen: retry with backoff,
    /// but never loop forever on a permanent error.
    pub fn engine_died(&mut self, now_secs: f64) -> Recovery {
        self.recovery_attempts
            .retain(|attempt| now_secs - attempt < RECOVERY_WINDOW_SECS);
        if self.recovery_attempts.len() >= MAX_RECOVERY_ATTEMPTS {
            return Recovery::GiveUp;
        }
        let delay = RECOVERY_BACKOFF_SECS[self.recovery_attempts.len()];
        self.recovery_attempts.push(now_secs);
        Recovery::RetryAfter(delay)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn quiet() -> Levels {
        Levels {
            input_db: -80.0,
            output_db: -90.0,
            reference_db: -90.0,
            suppressor_gain: 1.0,
            gain_db: 40.0,
            remove_speaker_audio: true,
        }
    }

    fn healthy() -> Levels {
        Levels {
            input_db: -24.0,
            output_db: -6.0,
            ..quiet()
        }
    }

    fn broken() -> Levels {
        // Voice at -24 dBFS with +40 dB of gain must come out
        // near the limiter; -70 dBFS out is a vanished voice.
        Levels {
            input_db: -24.0,
            output_db: -70.0,
            ..quiet()
        }
    }

    /// Ticks every 100 ms from `from` to `to`, returning the
    /// first refresh reason and when it fired.
    fn run(
        supervisor: &mut Supervisor,
        from: f64,
        to: f64,
        running: bool,
        auto: bool,
        levels: Levels,
    ) -> Option<(f64, RefreshReason)> {
        let mut now = from;
        while now <= to {
            if let Some(reason) = supervisor.tick(now, running, auto, levels) {
                return Some((now, reason));
            }
            now += 0.1;
        }
        None
    }

    #[test]
    fn scheduled_refresh_fires_at_five_minutes() {
        let mut supervisor = Supervisor::new(0.0);
        let fired = run(&mut supervisor, 0.0, 400.0, true, true, healthy());
        let (at, reason) = fired.expect("scheduled refresh must fire");
        assert_eq!(reason, RefreshReason::Scheduled);
        assert!((at - 300.0).abs() < 0.2, "fired at {at}");
        // And the countdown restarts from the refresh.
        let remaining = supervisor.seconds_until_refresh(at, true, true).unwrap();
        assert!((remaining - 300.0).abs() < 0.2, "remaining {remaining}");
    }

    #[test]
    fn no_scheduled_refresh_when_off_or_stopped() {
        let mut supervisor = Supervisor::new(0.0);
        assert!(run(&mut supervisor, 0.0, 900.0, true, false, healthy()).is_none());
        assert!(run(&mut supervisor, 900.0, 1800.0, false, true, healthy()).is_none());
        assert_eq!(supervisor.seconds_until_refresh(1800.0, true, false), None);
        assert_eq!(supervisor.seconds_until_refresh(1800.0, false, true), None);
    }

    #[test]
    fn watchdog_recovers_a_vanished_voice_in_seconds() {
        let mut supervisor = Supervisor::new(0.0);
        // Even with the scheduled switch off, the watchdog acts.
        let fired = run(&mut supervisor, 0.0, 30.0, true, false, broken());
        let (at, reason) = fired.expect("watchdog must fire");
        assert_eq!(reason, RefreshReason::Watchdog);
        assert!((3.0..4.0).contains(&at), "fired at {at}");
    }

    #[test]
    fn watchdog_ignores_silence_and_healthy_voice() {
        let mut supervisor = Supervisor::new(0.0);
        assert!(run(&mut supervisor, 0.0, 120.0, true, false, quiet()).is_none());
        assert!(run(&mut supervisor, 120.0, 240.0, true, false, healthy()).is_none());
    }

    #[test]
    fn watchdog_ignores_legitimate_speaker_ducking() {
        // Friend talking through the speakers, author silent:
        // input carries echo, output is ducked on purpose.
        let ducked = Levels {
            input_db: -28.0,
            output_db: -65.0,
            reference_db: -18.0,
            suppressor_gain: 0.03,
            ..quiet()
        };
        let mut supervisor = Supervisor::new(0.0);
        assert!(run(&mut supervisor, 0.0, 120.0, true, false, ducked).is_none());
    }

    #[test]
    fn one_healthy_frame_clears_the_evidence() {
        let mut supervisor = Supervisor::new(0.0);
        assert!(run(&mut supervisor, 0.0, 2.0, true, false, broken()).is_none());
        assert!(supervisor.tick(2.1, true, false, healthy()).is_none());
        // Another 2 broken seconds after the healthy frame is
        // still below the trigger.
        assert!(run(&mut supervisor, 2.2, 4.2, true, false, broken()).is_none());
    }

    #[test]
    fn low_gain_output_is_not_a_failure() {
        // With -12 dB of gain, quiet output is what was asked for.
        let low = Levels {
            input_db: -24.0,
            output_db: -42.0,
            gain_db: -12.0,
            ..quiet()
        };
        let mut supervisor = Supervisor::new(0.0);
        assert!(run(&mut supervisor, 0.0, 60.0, true, false, low).is_none());
    }

    #[test]
    fn recovery_backs_off_and_eventually_gives_up() {
        let mut supervisor = Supervisor::new(0.0);
        assert_eq!(supervisor.engine_died(0.0), Recovery::RetryAfter(1.0));
        assert_eq!(supervisor.engine_died(2.0), Recovery::RetryAfter(2.0));
        assert_eq!(supervisor.engine_died(5.0), Recovery::RetryAfter(5.0));
        assert_eq!(supervisor.engine_died(11.0), Recovery::RetryAfter(10.0));
        assert_eq!(supervisor.engine_died(22.0), Recovery::RetryAfter(30.0));
        assert_eq!(supervisor.engine_died(53.0), Recovery::GiveUp);
    }

    #[test]
    fn healthy_run_clears_recovery_history() {
        let mut supervisor = Supervisor::new(0.0);
        assert_eq!(supervisor.engine_died(0.0), Recovery::RetryAfter(1.0));
        // A minute of healthy running forgives the old failure.
        let _ = run(&mut supervisor, 1.0, 70.0, true, false, healthy());
        assert_eq!(supervisor.engine_died(70.0), Recovery::RetryAfter(1.0));
    }
}
