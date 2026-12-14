// Console entry point: parses the CLI, then lists devices or routes
// the microphone through the voice chain into CABLE Input until
// Ctrl+C. The tray UI is pending work (PENDENCIAS.md P4.1).

use perfect_voice::shell::cli::{self, Action, Options};
use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let options = match cli::parse(&args) {
        Ok(options) => options,
        Err(err) => {
            eprintln!("error: {err}");
            return ExitCode::from(2);
        }
    };
    match run(&options) {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("error: {message}");
            ExitCode::FAILURE
        }
    }
}

fn run(options: &Options) -> Result<(), String> {
    match options.action {
        Action::Help => {
            println!("{}", cli::help_text());
            Ok(())
        }
        Action::Version => {
            println!("{} {}", perfect_voice::NAME, perfect_voice::VERSION);
            Ok(())
        }
        Action::ListDevices => list_devices(),
        Action::Run => route(options),
    }
}

#[cfg(windows)]
fn list_devices() -> Result<(), String> {
    perfect_voice::shell::windows::list_devices()
}

#[cfg(windows)]
fn route(options: &Options) -> Result<(), String> {
    perfect_voice::shell::windows::route(options)
}

#[cfg(not(windows))]
fn list_devices() -> Result<(), String> {
    Err("device listing needs Windows WASAPI; this build is not running on Windows".to_string())
}

#[cfg(not(windows))]
fn route(_options: &Options) -> Result<(), String> {
    Err(
        "audio routing needs Windows WASAPI and VB-CABLE; this build is not running on Windows"
            .to_string(),
    )
}
