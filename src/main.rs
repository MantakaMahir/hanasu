#![cfg_attr(windows, windows_subsystem = "windows")]
// The dashboard state is one large `json!` object.
#![recursion_limit = "256"]

#[cfg(any(windows, target_os = "linux", target_os = "macos"))]
mod app;
#[cfg(any(windows, target_os = "linux", target_os = "macos"))]
mod assist;
#[cfg(any(windows, target_os = "linux", target_os = "macos"))]
mod audio;
#[cfg(any(windows, target_os = "linux", target_os = "macos"))]
mod chatgpt;
#[cfg(any(windows, target_os = "linux", target_os = "macos"))]
mod cleanup;
#[cfg(any(windows, target_os = "linux", target_os = "macos"))]
mod clip;
#[cfg(any(windows, target_os = "linux", target_os = "macos"))]
mod dashboard;
#[cfg(any(windows, target_os = "linux", target_os = "macos"))]
#[cfg_attr(not(windows), path = "unix/delivery.rs")]
mod delivery;
#[cfg(any(windows, target_os = "linux", target_os = "macos"))]
mod file_dialogs;
#[cfg(any(windows, target_os = "linux", target_os = "macos"))]
mod library;
#[cfg(any(windows, target_os = "linux", target_os = "macos"))]
mod license;
#[cfg(any(windows, target_os = "linux", target_os = "macos"))]
mod live;
#[cfg(any(windows, target_os = "linux", target_os = "macos"))]
mod local;
#[cfg(any(windows, target_os = "linux", target_os = "macos"))]
mod mcp;
#[cfg(any(windows, target_os = "linux", target_os = "macos"))]
mod media;
#[cfg(any(windows, target_os = "linux", target_os = "macos"))]
mod meetings;
#[cfg(any(windows, target_os = "linux", target_os = "macos"))]
mod modes;
#[cfg(any(windows, target_os = "linux", target_os = "macos"))]
mod recovery;
#[cfg(any(windows, target_os = "linux", target_os = "macos"))]
mod settings;
#[cfg(any(windows, target_os = "linux", target_os = "macos"))]
mod stats;
#[cfg(any(windows, target_os = "linux", target_os = "macos"))]
#[cfg_attr(not(windows), path = "unix/status.rs")]
mod status;
#[cfg(any(windows, target_os = "linux", target_os = "macos"))]
mod sync;
#[cfg(any(windows, target_os = "linux", target_os = "macos"))]
mod textmodel;
#[cfg(any(windows, target_os = "linux", target_os = "macos"))]
mod tiny;
#[cfg(any(windows, target_os = "linux", target_os = "macos"))]
mod transcription;
#[cfg(any(windows, target_os = "linux", target_os = "macos"))]
mod transfer;
#[cfg(any(windows, target_os = "linux", target_os = "macos"))]
mod updater;
#[cfg(any(windows, target_os = "linux", target_os = "macos"))]
mod words;
#[cfg(any(windows, target_os = "linux", target_os = "macos"))]
mod workspace;

/// `hanasu-dictation mcp` serves meeting notes to AI assistants over stdio.
#[cfg(any(windows, target_os = "linux", target_os = "macos"))]
fn serve_mcp() {
    if std::env::args().nth(1).as_deref() == Some("mcp") {
        std::process::exit(mcp::run());
    }
}

#[cfg(windows)]
fn main() {
    serve_mcp();
    if let Err(message) = app::run() {
        app::message_box(message);
    }
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn main() {
    serve_mcp();
    if let Err(message) = app::run() {
        eprintln!("Hanasu: {message}");
        app::message_box(message);
        std::process::exit(1);
    }
}

#[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
fn main() {
    eprintln!("Hanasu requires Windows, macOS, or Linux.");
    std::process::exit(1);
}
