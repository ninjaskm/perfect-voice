// Entry point: no arguments opens the visual panel, --tray opens
// it hidden in the tray already routing (start-with-Windows);
// routing options keep the console behavior (route until Ctrl+C),
// and --help/--version/--list-devices print and exit. SPEC-003.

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
        Action::Gui => gui(options.start_hidden),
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

#[cfg(windows)]
fn gui(start_hidden: bool) -> Result<(), String> {
    perfect_voice::shell::gui::run_gui(start_hidden)
}

#[cfg(not(windows))]
fn gui(_start_hidden: bool) -> Result<(), String> {
    Err("the visual panel needs Windows; this build is not running on Windows".to_string())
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
