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
use std::ffi::c_void;
use std::time::{Duration, Instant};

/// The V and C keys on every keyboard layout that keeps the ANSI positions.
const KEY_V: u16 = 9;
const KEY_C: u16 = 8;

#[link(name = "ApplicationServices", kind = "framework")]
unsafe extern "C" {
    fn AXIsProcessTrustedWithOptions(options: *const NSDictionary<NSString, AnyObject>) -> u8;
    fn AXUIElementCreateApplication(pid: i32) -> *mut c_void;
    fn AXUIElementCopyAttributeValue(
        element: *mut c_void,
        attribute: *const c_void,
        value: *mut *mut c_void,
    ) -> i32;
}

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFRelease(object: *const c_void);
    fn CFGetTypeID(object: *const c_void) -> usize;
    fn CFStringGetTypeID() -> usize;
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
pub(crate) struct Target {
    pid: i32,
    terminal: bool,
}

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
        Some(Self {
            pid: app.processIdentifier(),
            terminal,
        })
    }

    pub(crate) fn is_current(&self) -> bool {
        frontmost().is_some_and(|app| app.processIdentifier() == self.pid)
    }

    pub(crate) fn is_terminal(&self) -> bool {
        self.terminal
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
        if shortcut == PasteShortcut::CtrlShiftV && !self.terminal {
            flags |= CGEventFlags::MaskShift;
        }
        press(KEY_V, flags)
    }
}

fn press(code: u16, flags: CGEventFlags) -> bool {
    let source = CGEventSource::new(CGEventSourceStateID::HIDSystemState);
    let key = |down| {
        let event = CGEvent::new_keyboard_event(source.as_deref(), code, down)?;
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

/// An attribute of an accessibility element, which the caller must release.
fn copy_attribute(element: *mut c_void, name: &str) -> Option<*mut c_void> {
    let name = NSString::from_str(name);
    let mut value = std::ptr::null_mut();
    let status = unsafe {
        AXUIElementCopyAttributeValue(
            element,
            objc2::rc::Retained::as_ptr(&name).cast(),
            &mut value,
        )
    };
    (status == 0 && !value.is_null()).then_some(value)
}

/// The title of the focused window. Needs the Accessibility permission, like pasting.
pub(crate) fn focused_title() -> Option<String> {
    let app = frontmost()?;
    if !may_paste(false) {
        return None;
    }
    unsafe {
        let element = AXUIElementCreateApplication(app.processIdentifier());
        if element.is_null() {
            return None;
        }
        let window = copy_attribute(element, "AXFocusedWindow");
        CFRelease(element);
        let window = window?;
        let title = copy_attribute(window, "AXTitle");
        CFRelease(window);
        let title = title?;
        // A CFString is also an NSString.
        let text = (CFGetTypeID(title) == CFStringGetTypeID())
            .then(|| (*title.cast::<NSString>()).to_string());
        CFRelease(title);
        text.filter(|text| !text.is_empty())
    }
}

/// Reads the selection in the focused app with Cmd+C, then puts the clipboard back.
pub(crate) struct Grab {
    target: Target,
    started: Instant,
    copied: Option<(Option<String>, isize, Instant)>,
}

impl Grab {
    pub(crate) fn new(target: Target) -> Self {
        Self {
            target,
            started: Instant::now(),
            copied: None,
        }
    }

    /// `None` while waiting. Then the selected text, or `Some(None)` when nothing was
    /// selected or it couldn't be read.
    pub(crate) fn advance(&mut self) -> Option<Option<String>> {
        let board = NSPasteboard::generalPasteboard();
        let kind = unsafe { NSPasteboardTypeString };
        let Some((saved, change, at)) = &self.copied else {
            // Cmd+C would mix with shortcut keys that are still held.
            if !self.target.keys_released() {
                return (self.started.elapsed() >= Duration::from_secs(1)).then_some(None);
            }
            // Secure input is on while a password field has focus.
            if self.target.terminal
                || !self.target.is_current()
                || unsafe { IsSecureEventInputEnabled() } != 0
            {
                return Some(None);
            }
            let saved = board.stringForType(kind).map(|text| text.to_string());
            let change = board.changeCount();
            if !press(KEY_C, CGEventFlags::MaskCommand) {
                return Some(None);
            }
            self.copied = Some((saved, change, Instant::now()));
            return None;
        };
        if board.changeCount() == *change {
            // Apps leave the clipboard alone when nothing is selected.
            return (at.elapsed() >= Duration::from_millis(400)).then_some(None);
        }
        let text = board.stringForType(kind).map(|text| text.to_string());
        if let Some(saved) = saved {
            board.clearContents();
            board.setString_forType(&NSString::from_str(saved), kind);
        }
        Some(text)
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
    fn terminals_are_recognized_by_their_bundle() {
        assert!(is_terminal("com.apple.Terminal"));
        assert!(is_terminal("dev.warp.Warp-Stable"));
        assert!(!is_terminal("com.apple.TextEdit"));
    }
}
