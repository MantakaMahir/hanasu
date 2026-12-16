use super::{APP_ID, APP_NAME};
use std::io;
use tao::event_loop::EventLoopBuilder;
use tao::platform::unix::EventLoopBuilderExtUnix;

pub(super) struct Session;

pub(super) fn prepare() -> Result<(), &'static str> {
    gtk::init().map_err(|_| "Hanasu needs an X11 or Wayland desktop session.")
}

pub(super) fn configure<T>(builder: &mut EventLoopBuilder<T>) {
    builder.with_app_id(APP_ID);
}

pub(super) fn started() -> Session {
    Session
}

/// Why global shortcuts don't work in this session, if they don't.
pub(super) fn shortcut_limit() -> Option<&'static str> {
    if !can_float() {
        Some(
            "On Wayland, use Try dictation on Home and paste the result yourself. Use an X11 session for hold-to-talk and auto-paste.",
        )
    } else if !crate::delivery::x11_available() {
        Some(
            "Hanasu couldn't connect to X11 for the global shortcut. You can still record from Home.",
        )
    } else {
        None
    }
}

/// Only X11 lets an app place the pill and paste for you.
pub(super) fn can_float() -> bool {
    use gtk::prelude::ObjectExt;
    let display = gtk::gdk::Display::default();
    display.is_some_and(|display| display.type_().name() == "GdkX11Display")
        && !std::env::var("XDG_SESSION_TYPE").is_ok_and(|kind| kind.eq_ignore_ascii_case("wayland"))
        && std::env::var_os("WAYLAND_DISPLAY").is_none_or(|value| value.is_empty())
}

pub(super) fn set_autostart(enabled: bool) -> Result<(), &'static str> {
    use std::io::Write;

    let error = "Couldn't change the desktop startup setting.";
    let directory = dirs::config_dir().ok_or(error)?.join("autostart");
    let path = directory.join(format!("{APP_ID}.desktop"));
    if !enabled {
        return match std::fs::remove_file(path) {
            Ok(()) => Ok(()),
            Err(failure) if failure.kind() == io::ErrorKind::NotFound => Ok(()),
            Err(_) => Err(error),
        };
    }
    let exe = std::env::current_exe().map_err(|_| error)?;
    let exe = exe
        .to_str()
        .filter(|path| !path.chars().any(char::is_control))
        .ok_or(error)?;
    let mut exec = String::from("\"");
    // The desktop entry layer unescapes backslashes before parsing the Exec field.
    for character in exe.chars() {
        match character {
            '\\' => exec.push_str("\\\\\\\\"),
            '"' | '$' | '`' => {
                exec.push_str("\\\\");
                exec.push(character);
            }
            '%' => exec.push_str("%%"),
            _ => exec.push(character),
        }
    }
    exec.push('"');
    std::fs::create_dir_all(&directory).map_err(|_| error)?;
    let mut file = tempfile::NamedTempFile::new_in(directory).map_err(|_| error)?;
    writeln!(
        file,
        "[Desktop Entry]\nType=Application\nName=Hanasu\nExec={exec}\nTerminal=false"
    )
    .map_err(|_| error)?;
    file.persist(path).map_err(|_| error)?;
    Ok(())
}

pub(super) fn reopen_existing() -> Result<(), &'static str> {
    use gtk::{gio, prelude::ApplicationExt};
    let app = gio::Application::new(Some(APP_ID), gio::ApplicationFlags::empty());
    if app.register(gio::Cancellable::NONE).is_ok() && app.is_remote() {
        app.activate();
        return Ok(());
    }
    Err("Dictation is already running. Reopen it from the system tray.")
}

pub fn message_box(text: &str) {
    use gtk::prelude::{DialogExt, GtkWindowExt};
    if gtk::is_initialized_main_thread() {
        let dialog = gtk::MessageDialog::new(
            None::<&gtk::Window>,
            gtk::DialogFlags::MODAL,
            gtk::MessageType::Warning,
            gtk::ButtonsType::Close,
            text,
        );
        dialog.set_title(APP_NAME);
        dialog.run();
    }
}
