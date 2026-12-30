use super::{APP_ID, APP_NAME};
use crate::app::AT_LOGIN;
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
    if !is_x11() {
        Some(
            "On Wayland, Hanasu adds its shortcut to your system settings. Hold-to-talk needs an X11 session.",
        )
    } else if !crate::delivery::x11_available() {
        Some(
            "Hanasu couldn't connect to X11 for the global shortcut. You can still record from Home.",
        )
    } else {
        None
    }
}

/// Only X11 lets an app listen for keys and paste for you.
pub(super) fn is_x11() -> bool {
    use gtk::prelude::ObjectExt;
    let display = gtk::gdk::Display::default();
    display.is_some_and(|display| display.type_().name() == "GdkX11Display")
        && !std::env::var("XDG_SESSION_TYPE").is_ok_and(|kind| kind.eq_ignore_ascii_case("wayland"))
        && std::env::var_os("WAYLAND_DISPLAY").is_none_or(|value| value.is_empty())
}

pub fn set_autostart(enabled: bool) -> Result<(), &'static str> {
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
        "[Desktop Entry]\nType=Application\nName=Hanasu\nExec={exec} {AT_LOGIN}\nTryExec={exe}\nTerminal=false"
    )
    .map_err(|_| error)?;
    file.persist(path).map_err(|_| error)?;
    Ok(())
}

const KEYBINDINGS: &str = "org.gnome.settings-daemon.plugins.media-keys";
const KEYBINDING_PATH: &str =
    "/org/gnome/settings-daemon/plugins/media-keys/custom-keybindings/hanasu/";
pub(super) const TOGGLE: &str = "toggle-recording";

/// Wayland apps can't listen for keys themselves, so GNOME holds the shortcut and calls Hanasu.
/// The settings are the keyboard shortcuts list and Hanasu's own entry in it.
fn keybindings() -> Option<(gtk::gio::Settings, gtk::gio::Settings)> {
    use gtk::gio::{Settings, SettingsSchemaSource};
    let gnome = std::env::var("XDG_CURRENT_DESKTOP")
        .is_ok_and(|names| names.split(':').any(|name| name == "GNOME"));
    if is_x11() || !gnome {
        return None;
    }
    let entry = format!("{KEYBINDINGS}.custom-keybinding");
    let source = SettingsSchemaSource::default()?;
    // Opening a missing schema aborts the process.
    source.lookup(KEYBINDINGS, true)?;
    source.lookup(&entry, true)?;
    Some((
        Settings::new(KEYBINDINGS),
        Settings::with_path(&entry, KEYBINDING_PATH),
    ))
}

/// The shortcut GNOME holds for Hanasu, empty when there is none. `None` means unsupported.
pub fn system_shortcut() -> Option<String> {
    use gtk::prelude::{SettingsExt, SettingsExtManual};
    let (list, entry) = keybindings()?;
    let listed = list
        .strv("custom-keybindings")
        .iter()
        .any(|path| path.as_str() == KEYBINDING_PATH);
    Some(if listed {
        from_accelerator(&entry.string("binding"))
    } else {
        String::new()
    })
}

pub fn set_system_shortcut(shortcut: &str) -> Result<(), &'static str> {
    set_binding(KEYBINDING_PATH, APP_NAME, TOGGLE, shortcut)
}

/// The GNOME actions for Rewrite by voice (slot 2), Ask Hanasu (slot 3), and meetings.
pub(super) const ASSIST_ACTIONS: [(usize, &str, &str); 3] = [
    (2, "rewrite-by-voice", "Hanasu: Rewrite by voice"),
    (3, "ask-hanasu", "Hanasu: Ask"),
    (crate::app::MEETING_SLOT, "record-meeting", "Hanasu: Record meeting"),
];

/// Lets GNOME hold an extra shortcut slot, or removes it when `shortcut` is empty.
pub fn set_system_action(slot: usize, shortcut: &str) -> Result<(), &'static str> {
    let (_, action, name) = ASSIST_ACTIONS
        .iter()
        .find(|(id, ..)| *id == slot)
        .ok_or("That shortcut can't be set here.")?;
    let path = format!("/org/gnome/settings-daemon/plugins/media-keys/custom-keybindings/{action}/");
    set_binding(&path, name, action, shortcut)
}

fn set_binding(
    keybinding_path: &str,
    name: &str,
    action: &str,
    shortcut: &str,
) -> Result<(), &'static str> {
    use gtk::gio::{Settings, SettingsSchemaSource};
    use gtk::prelude::{SettingsExt, SettingsExtManual};
    let error = "Couldn't change your system's keyboard shortcuts.";
    let (list, _) = keybindings().ok_or(error)?;
    let entry_schema = format!("{KEYBINDINGS}.custom-keybinding");
    SettingsSchemaSource::default()
        .and_then(|source| source.lookup(&entry_schema, true))
        .ok_or(error)?;
    let entry = Settings::with_path(&entry_schema, keybinding_path);
    let mut paths: Vec<String> = list
        .strv("custom-keybindings")
        .iter()
        .map(|path| path.to_string())
        .filter(|path| path != keybinding_path)
        .collect();
    if shortcut.is_empty() {
        entry.reset("name");
        entry.reset("command");
        entry.reset("binding");
    } else {
        crate::settings::parse_shortcut(shortcut, false)?;
        let accelerator = to_accelerator(shortcut)
            .ok_or("Your system can't use that key in a shortcut. Choose another one.")?;
        let command = format!("gapplication action {APP_ID} {action}");
        entry.set_string("name", name).map_err(|_| error)?;
        entry.set_string("command", &command).map_err(|_| error)?;
        entry
            .set_string("binding", &accelerator)
            .map_err(|_| error)?;
        paths.push(keybinding_path.into());
    }
    list.set_strv("custom-keybindings", paths)
        .map_err(|_| error)?;
    Settings::sync();
    Ok(())
}

const MODIFIERS: [(&str, &str); 4] = [
    ("Ctrl", "<Control>"),
    ("Alt", "<Alt>"),
    ("Shift", "<Shift>"),
    ("Super", "<Super>"),
];
/// Keys whose GNOME name differs from the name in Hanasu. Letters are lowercase in GNOME.
const KEYS: [(&str, &str); 23] = [
    ("Escape", "Escape"),
    ("Pause", "Pause"),
    ("PrintScreen", "Print"),
    ("Space", "space"),
    ("Enter", "Return"),
    ("Backspace", "BackSpace"),
    ("PageUp", "Page_Up"),
    ("PageDown", "Page_Down"),
    ("ArrowUp", "Up"),
    ("ArrowDown", "Down"),
    ("ArrowLeft", "Left"),
    ("ArrowRight", "Right"),
    ("Backquote", "grave"),
    ("Minus", "minus"),
    ("Equal", "equal"),
    ("BracketLeft", "bracketleft"),
    ("BracketRight", "bracketright"),
    ("Backslash", "backslash"),
    ("Semicolon", "semicolon"),
    ("Quote", "apostrophe"),
    ("Comma", "comma"),
    ("Period", "period"),
    ("Slash", "slash"),
];

fn to_accelerator(shortcut: &str) -> Option<String> {
    let mut parts: Vec<&str> = shortcut.split('+').collect();
    let key = parts.pop()?;
    let mut accelerator = String::new();
    for part in parts {
        accelerator.push_str(MODIFIERS.iter().find(|(name, _)| *name == part)?.1);
    }
    let function_key = key
        .strip_prefix('F')
        .is_some_and(|number| number.parse::<u8>().is_ok());
    if let Some((_, name)) = KEYS.iter().find(|(name, _)| *name == key) {
        accelerator.push_str(name);
    } else if key.len() == 1 && key.chars().all(|c| c.is_ascii_alphanumeric()) {
        accelerator.push_str(&key.to_ascii_lowercase());
    } else if function_key || ["Tab", "Delete", "Insert", "Home", "End"].contains(&key) {
        accelerator.push_str(key);
    } else {
        return None;
    }
    Some(accelerator)
}

fn from_accelerator(accelerator: &str) -> String {
    let mut key = accelerator.replace("<Primary>", "<Control>");
    let mut parts = Vec::new();
    for (name, tag) in MODIFIERS {
        if key.contains(tag) {
            key = key.replace(tag, "");
            parts.push(name.to_owned());
        }
    }
    parts.push(match KEYS.iter().find(|(_, name)| *name == key) {
        Some((name, _)) => (*name).into(),
        None if key.len() == 1 => key.to_ascii_uppercase(),
        None => key,
    });
    parts.join("+")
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shortcuts_convert_to_gnome_and_back() {
        for (shortcut, accelerator) in [
            ("Ctrl+Alt+D", "<Control><Alt>d"),
            ("Ctrl+Shift+F9", "<Control><Shift>F9"),
            ("Super+Space", "<Super>space"),
            ("Alt+1", "<Alt>1"),
            ("Ctrl+PageUp", "<Control>Page_Up"),
        ] {
            assert_eq!(to_accelerator(shortcut).as_deref(), Some(accelerator));
            assert_eq!(from_accelerator(accelerator), shortcut);
        }
        assert_eq!(from_accelerator("<Shift><Primary>F9"), "Ctrl+Shift+F9");
        assert_eq!(to_accelerator("Ctrl+NumpadHash"), None);
    }
}
