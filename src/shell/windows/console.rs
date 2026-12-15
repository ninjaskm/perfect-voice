use super::*;

static CONSOLE_RUNNING: AtomicBool = AtomicBool::new(true);

pub(super) unsafe extern "system" fn ctrl_handler(_event: u32) -> BOOL {
    CONSOLE_RUNNING.store(false, Ordering::SeqCst);
    BOOL(1)
}

/// Keeps COM usable for the scope and releases it on drop.
///
/// The GUI toolkit initializes COM as STA on the panel thread before
/// our code runs, so asking that thread for MTA fails with
/// RPC_E_CHANGED_MODE (seen on the author's screen, 2026-12-13).
/// That mode is still usable; it just must not be balanced with
/// Console routing (SPEC-002 behavior) on top of the same engine.
pub fn route(options: &Options) -> Result<(), String> {
    let settings = AppSettings {
        gain_db: options.gain_db,
        bass_db: options.bass_db,
        treble_db: options.treble_db,
        echo_enabled: options.echo_enabled,
        remove_speaker_audio: options.remove_speaker_audio,
        noise_enabled: options.noise_enabled,
        ..AppSettings::default()
    };
    let shared = Arc::new(SharedState::new(&settings));
    let engine = start_engine(
        EngineConfig {
            mic: options.mic.clone(),
            reference: options.reference.clone(),
            output: options.output.clone(),
        },
        Arc::clone(&shared),
    )?;
    println!("{} {}", crate::NAME, crate::VERSION);
    println!("Microphone: {}", engine.mic_name);
    println!("Reference: {}", engine.reference_name);
    println!(
        "Output: {} (pick CABLE Output as the microphone in Discord or your game)",
        engine.output_name
    );
    println!(
        "Gain {:+.1} dB | Bass {:+.1} dB | Treble {:+.1} dB | Echo {} | Noise {}",
        options.gain_db,
        options.bass_db,
        options.treble_db,
        if options.echo_enabled { "on" } else { "off" },
        if options.noise_enabled { "on" } else { "off" },
    );
    CONSOLE_RUNNING.store(true, Ordering::SeqCst);
    // SAFETY: installing the Ctrl+C handler for this process.
    unsafe { SetConsoleCtrlHandler(Some(ctrl_handler), true) }
        .map_err(|err| format!("could not install the Ctrl+C handler: {err}"))?;
    println!("Routing... press Ctrl+C to stop.");
    let mut last_meter = Instant::now();
    while CONSOLE_RUNNING.load(Ordering::SeqCst) && engine.is_alive() {
        if last_meter.elapsed() >= Duration::from_secs(1) {
            let (input_db, output_db) = shared.peaks();
            println!("input peak {input_db:6.1} dBFS | output peak {output_db:6.1} dBFS");
            last_meter = Instant::now();
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    if engine.is_alive() {
        engine.stop()?;
    } else {
        engine.finish()?;
    }
    println!("Stopped.");
    Ok(())
}

/// Settings file location: %APPDATA%\PerfectVoice\settings.txt.
pub fn settings_path() -> Result<PathBuf, String> {
    let appdata = std::env::var_os("APPDATA")
        .ok_or_else(|| "APPDATA is not set; cannot locate the settings folder".to_string())?;
    Ok(PathBuf::from(appdata)
        .join("PerfectVoice")
        .join("settings.txt"))
}

/// Loads saved settings. Missing file means first run (defaults);
/// a corrupt file is an error the panel shows, never silent.
pub fn load_settings() -> Result<AppSettings, String> {
    let path = settings_path()?;
    match std::fs::read_to_string(&path) {
        Ok(text) => AppSettings::from_text(&text)
            .map_err(|err| format!("saved settings are invalid ({err}); using defaults")),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(AppSettings::default()),
        Err(err) => Err(format!("could not read saved settings: {err}")),
    }
}

pub fn save_settings(settings: &AppSettings) -> Result<(), String> {
    settings
        .validate()
        .map_err(|err| format!("refusing to save invalid settings: {err}"))?;
    let path = settings_path()?;
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder)
            .map_err(|err| format!("could not create the settings folder: {err}"))?;
    }
    std::fs::write(&path, settings.to_text())
        .map_err(|err| format!("could not save settings: {err}"))
}

/// Enables or disables start-with-Windows through the per-user Run
/// registry key. The boot launch passes --tray: no window, only
/// the tray icon, routing already running. Off by default
/// (PENDENCIAS.md P5.1.a open).
pub fn set_start_with_windows(enabled: bool) -> Result<(), String> {
    let exe = std::env::current_exe()
        .map_err(|err| format!("could not locate the Perfect Voice executable: {err}"))?;
    let key = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";
    let mut command = std::process::Command::new("reg");
    if enabled {
        command.args([
            "add",
            key,
            "/v",
            "PerfectVoice",
            "/t",
            "REG_SZ",
            "/d",
            &format!("\"{}\" --tray", exe.display()),
            "/f",
        ]);
    } else {
        command.args(["delete", key, "/v", "PerfectVoice", "/f"]);
    }
    let output = command
        .output()
        .map_err(|err| format!("could not update start-with-Windows: {err}"))?;
    // Deleting a value that does not exist is already the goal state.
    if output.status.success() || !enabled {
        Ok(())
    } else {
        Err(format!(
            "could not update start-with-Windows: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        ))
    }
}
