#![cfg_attr(windows, windows_subsystem = "windows")]

use std::{env, process::ExitCode};
use winter_magic_desktop::launch::{self, Launch};

#[cfg(windows)]
mod audio;
#[cfg(windows)]
mod graphics;
#[cfg(windows)]
mod host;
#[cfg(windows)]
mod win32;

const HELP: &str = "Winter Magic Desktop
  --check           Check the connected displays
  --check-graphics  Test rendering in a hidden window
  --check-audio     Check the output buffer without starting playback
  --version         Print the build version
  --help            Show this help
  /c[:HWND]         Open settings (default)
  /s                Screen saver (Esc to exit, M to toggle sound)
  /p HWND           Embedded preview
  --startup         Start in the tray at sign-in
  --desktop         Desktop overlay (Ctrl+Alt+Shift+W to exit)";

fn main() -> ExitCode {
    let args: Vec<_> = env::args_os().skip(1).collect();
    let text: Vec<_> = args.iter().map(|arg| arg.to_str().unwrap_or("")).collect();
    let command = match launch::parse(&text) {
        Ok(command) => command,
        Err(message) => {
            eprintln!("{message}. See --help.");
            return ExitCode::from(2);
        }
    };

    match command {
        Launch::Help => println!("{HELP}"),
        Launch::Version => println!("Winter Magic Desktop {}", env!("CARGO_PKG_VERSION")),
        #[cfg(windows)]
        Launch::Check => match win32::display_layout() {
            Ok(layout) => {
                let (width, height) = layout.bounds().size();
                println!(
                    "Displays: {}; desktop: {width}x{height} px",
                    layout.monitors().len()
                );
            }
            Err(message) => {
                eprintln!("{message}");
                return ExitCode::FAILURE;
            }
        },
        #[cfg(windows)]
        Launch::CheckAudio => match audio::check() {
            Ok(()) => println!("Shared stereo output buffer OK (no playback)"),
            Err(error) => {
                eprintln!("Audio check failed: {error}");
                return ExitCode::FAILURE;
            }
        },
        #[cfg(windows)]
        Launch::CheckGraphics => {
            if let Err(error) = graphics::check() {
                eprintln!("Graphics check failed: {error}");
                return ExitCode::FAILURE;
            }
        }
        #[cfg(not(windows))]
        Launch::Check | Launch::CheckGraphics | Launch::CheckAudio => {
            eprintln!("Device diagnostics require Windows.");
            return ExitCode::FAILURE;
        }
        #[cfg(windows)]
        command => {
            if let Err(error) = host::run(command) {
                eprintln!("Winter Magic Desktop: {error}");
                return ExitCode::from(host::failure_exit(command, &error));
            }
        }
        #[cfg(not(windows))]
        _ => {
            eprintln!("Graphical modes require Windows.");
            return ExitCode::FAILURE;
        }
    }
    ExitCode::SUCCESS
}
