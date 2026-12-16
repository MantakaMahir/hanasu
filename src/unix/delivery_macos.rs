use crate::settings::PasteShortcut;
use objc2::runtime::AnyObject;
use objc2_app_kit::{
    NSApplicationActivationPolicy, NSPasteboard, NSPasteboardTypeHTML, NSPasteboardTypeString,
    NSRunningApplication, NSWorkspace,
};
use objc2_core_graphics::{
    CGEvent, CGEventFlags, CGEventSource, CGEventSourceStateID, CGEventTapLocation,
};
use objc2_foundation::{NSDictionary, NSNumber, NSString};
use std::collections::BTreeSet;

/// The V key on every keyboard layout that keeps the ANSI positions.
const KEY_V: u16 = 9;

#[link(name = "ApplicationServices", kind = "framework")]
unsafe extern "C" {
    fn AXIsProcessTrustedWithOptions(options: *const NSDictionary<NSString, AnyObject>) -> u8;
}

#[link(name = "Carbon", kind = "framework")]
unsafe extern "C" {
    fn IsSecureEventInputEnabled() -> u8;
}

fn may_paste(ask: bool) -> bool {
    let key = NSString::from_str("AXTrustedCheckOptionPrompt");
    let value = NSNumber::new_bool(ask);
    let options: objc2::rc::Retained<NSDictionary<NSString, AnyObject>> =
        NSDictionary::from_slices(&[&*key], &[value.as_ref()]);
    unsafe { AXIsProcessTrustedWithOptions(&*options) != 0 }
}

/// Shows the macOS prompt that lets Hanasu press Cmd+V, unless it was already allowed.
pub(crate) fn request_paste_access() {
    may_paste(true);
}

fn frontmost() -> Option<objc2::rc::Retained<NSRunningApplication>> {
    NSWorkspace::sharedWorkspace()
        .frontmostApplication()
        .filter(|app| app.processIdentifier() != std::process::id() as i32)
}

/// The name of the app that has focus, such as `Slack`.
pub(crate) fn focused_app() -> Option<String> {
    Some(frontmost()?.localizedName()?.to_string())
}

/// Apps that are open in the Dock, sorted and without duplicates.
pub(crate) fn open_apps() -> Vec<String> {
    let apps: BTreeSet<_> = NSWorkspace::sharedWorkspace()
        .runningApplications()
        .iter()
        .filter(|app| {
            app.activationPolicy() == NSApplicationActivationPolicy::Regular
                && app.processIdentifier() != std::process::id() as i32
        })
        .filter_map(|app| Some(app.localizedName()?.to_string()))
        .collect();
    apps.into_iter().collect()
}

fn is_terminal(bundle: &str) -> bool {
    let bundle = bundle.to_ascii_lowercase();
    [
        "com.apple.terminal",
        "com.googlecode.iterm2",
        "net.kovidgoyal.kitty",
        "dev.warp.",
        "com.github.wez.wezterm",
        "org.alacritty",
        "com.mitchellh.ghostty",
        "org.tabby",
        "co.zeit.hyper",
    ]
    .iter()
    .any(|terminal| bundle.starts_with(terminal))
}

#[derive(PartialEq, Eq)]
pub(crate) struct Target(i32);

impl Target {
    pub(crate) fn snapshot() -> Option<Self> {
        let app = frontmost()?;
        // Password fields turn on secure input.
        if !may_paste(false) || unsafe { IsSecureEventInputEnabled() } != 0 {
            return None;
        }
        let terminal = app
            .bundleIdentifier()
            .is_some_and(|bundle| is_terminal(&bundle.to_string()));
        (!terminal).then(|| Self(app.processIdentifier()))
    }

    pub(crate) fn is_current(&self) -> bool {
        frontmost().is_some_and(|app| app.processIdentifier() == self.0)
    }

    pub(crate) fn keys_released(&self) -> bool {
        // A held modifier would turn Cmd+V into another shortcut.
        let held = CGEventSource::flags_state(CGEventSourceStateID::CombinedSessionState);
        !held.intersects(
            CGEventFlags::MaskCommand
                | CGEventFlags::MaskShift
                | CGEventFlags::MaskControl
                | CGEventFlags::MaskAlternate,
        )
    }

    pub(crate) fn paste(&self, shortcut: PasteShortcut) -> bool {
        let mut flags = CGEventFlags::MaskCommand;
        if shortcut == PasteShortcut::CtrlShiftV {
            flags |= CGEventFlags::MaskShift;
        }
        let source = CGEventSource::new(CGEventSourceStateID::HIDSystemState);
        let key = |down| {
            let event = CGEvent::new_keyboard_event(source.as_deref(), KEY_V, down)?;
            CGEvent::set_flags(Some(&event), flags);
            Some(event)
        };
        let (Some(down), Some(up)) = (key(true), key(false)) else {
            return false;
        };
        CGEvent::post(CGEventTapLocation::HIDEventTap, Some(&down));
        CGEvent::post(CGEventTapLocation::HIDEventTap, Some(&up));
        true
    }
}

pub(super) struct Clipboard {
    change: isize,
}

impl Clipboard {
    pub(super) fn write(text: &str, html: Option<&str>, _: bool) -> Result<Self, &'static str> {
        let board = NSPasteboard::generalPasteboard();
        board.clearContents();
        if !board.setString_forType(&NSString::from_str(text), unsafe { NSPasteboardTypeString }) {
            return Err("Couldn't copy the transcript to the clipboard.");
        }
        // Apps that accept formatting read the HTML; the rest read the text.
        if let Some(html) = html {
            let _ =
                board.setString_forType(&NSString::from_str(html), unsafe { NSPasteboardTypeHTML });
        }
        Ok(Self {
            change: board.changeCount(),
        })
    }

    pub(super) fn is_current(&self, _: &str) -> bool {
        NSPasteboard::generalPasteboard().changeCount() == self.change
    }
}

#[cfg(test)]
mod tests {
    use super::is_terminal;

    #[test]
    fn terminals_get_the_clipboard_instead_of_a_paste() {
        assert!(is_terminal("com.apple.Terminal"));
        assert!(is_terminal("dev.warp.Warp-Stable"));
        assert!(!is_terminal("com.apple.TextEdit"));
    }
}
