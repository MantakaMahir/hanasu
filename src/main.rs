#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(any(windows, target_os = "linux"))]
mod app;
#[cfg(any(windows, target_os = "linux"))]
mod audio;
#[cfg(any(windows, target_os = "linux"))]
mod chatgpt;
#[cfg(any(windows, target_os = "linux"))]
mod dashboard;
#[cfg(any(windows, target_os = "linux"))]
#[cfg_attr(target_os = "linux", path = "unix/delivery.rs")]
mod delivery;
#[cfg(any(windows, target_os = "linux"))]
mod library;
#[cfg(any(windows, target_os = "linux"))]
mod license;
#[cfg(any(windows, target_os = "linux"))]
mod local;
#[cfg(any(windows, target_os = "linux"))]
mod settings;
#[cfg(any(windows, target_os = "linux"))]
#[cfg_attr(target_os = "linux", path = "unix/status.rs")]
mod status;
#[cfg(any(windows, target_os = "linux"))]
mod transcription;
#[cfg(any(windows, target_os = "linux"))]
mod updater;

#[cfg(windows)]
fn main() {
    if let Err(message) = app::run() {
        app::message_box(message);
    }
}

#[cfg(target_os = "linux")]
fn main() {
    if let Err(message) = app::run() {
        eprintln!("Hanasu: {message}");
        app::message_box(message);
        std::process::exit(1);
    }
}

#[cfg(not(any(windows, target_os = "linux")))]
fn main() {
    eprintln!("Hanasu requires Windows or Linux.");
    std::process::exit(1);
}
