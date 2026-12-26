//! The app: opens its window without a console beside it.
#![cfg_attr(windows, windows_subsystem = "windows")]

fn main() -> std::process::ExitCode {
    gpx_eval::start(true)
}
