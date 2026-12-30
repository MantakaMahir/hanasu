use super::{APP_ID, APP_NAME};
use crate::app::AT_LOGIN;
use crate::delivery::request_paste_access;
use objc2::MainThreadMarker;
use objc2_app_kit::NSAlert;
use objc2_foundation::NSString;
use std::process::{Command, Stdio};
use tao::event_loop::EventLoopBuilder;
use tray_icon::menu::{Menu, PredefinedMenuItem, Submenu};

/// Keeps the menu bar alive for as long as the app runs.
pub(super) struct Session {
    _menu: Option<Menu>,
}

pub(super) fn prepare() -> Result<(), &'static str> {
    Ok(())
}

pub(super) fn configure<T>(_: &mut EventLoopBuilder<T>) {}

pub(super) fn started() -> Session {
    // Cmd+C, Cmd+V, and Cmd+Q only work in a Mac app that has these menu items.
    let menu = (|| {
        let app = Submenu::with_items(
            APP_NAME,
            true,
            &[
                &PredefinedMenuItem::hide(None),
                &PredefinedMenuItem::hide_others(None),
                &PredefinedMenuItem::separator(),
                &PredefinedMenuItem::quit(None),
            ],
        )?;
        let edit = Submenu::with_items(
            "Edit",
            true,
            &[
                &PredefinedMenuItem::undo(None),
                &PredefinedMenuItem::redo(None),
                &PredefinedMenuItem::separator(),
                &PredefinedMenuItem::cut(None),
                &PredefinedMenuItem::copy(None),
                &PredefinedMenuItem::paste(None),
                &PredefinedMenuItem::select_all(None),
            ],
        )?;
        let window =
            Submenu::with_items("Window", true, &[&PredefinedMenuItem::close_window(None)])?;
        Menu::with_items(&[&app, &edit, &window])
    })()
    .ok();
    if let Some(menu) = &menu {
        menu.init_for_nsapp();
    }
    request_paste_access();
    Session { _menu: menu }
}

/// Why global shortcuts don't work in this session, if they don't.
pub(super) fn shortcut_limit() -> Option<&'static str> {
    None
}

/// macOS listens for the main shortcut itself, so the system never holds one for Hanasu.
pub fn system_shortcut() -> Option<String> {
    None
}

pub fn set_system_action(_: usize, _: &str) -> Result<(), &'static str> {
    Ok(())
}

pub fn set_system_shortcut(_: &str) -> Result<(), &'static str> {
    Err("Choose the shortcut in Settings.")
}

pub fn set_autostart(enabled: bool) -> Result<(), &'static str> {
    let error = "Couldn't change the Mac startup setting.";
    let directory = dirs::home_dir().ok_or(error)?.join("Library/LaunchAgents");
    let path = directory.join(format!("{APP_ID}.plist"));
    if !enabled {
        return match std::fs::remove_file(path) {
            Ok(()) => Ok(()),
            Err(failure) if failure.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(_) => Err(error),
        };
    }
    std::fs::create_dir_all(&directory).map_err(|_| error)?;
    // Opening by identifier keeps working when the app moves to another folder.
    let agent = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>Label</key>
    <string>{APP_ID}</string>
    <key>ProgramArguments</key>
    <array>
        <string>/usr/bin/open</string>
        <string>-g</string>
        <string>-b</string>
        <string>{APP_ID}</string>
        <string>--args</string>
        <string>{AT_LOGIN}</string>
    </array>
    <key>RunAtLoad</key>
    <true/>
</dict>
</plist>
"#
    );
    std::fs::write(path, agent).map_err(|_| error)
}

pub(super) fn reopen_existing() -> Result<(), &'static str> {
    Command::new("/usr/bin/open")
        .args(["-b", APP_ID])
        .stderr(Stdio::null())
        .status()
        .ok()
        .filter(|status| status.success())
        .map(|_| ())
        .ok_or("Hanasu is already running. Open it from the menu bar.")
}

pub fn message_box(text: &str) {
    if let Some(main) = MainThreadMarker::new() {
        let alert = NSAlert::new(main);
        alert.setMessageText(&NSString::from_str(APP_NAME));
        alert.setInformativeText(&NSString::from_str(text));
        alert.runModal();
    }
}
