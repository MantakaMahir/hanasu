use crate::settings::PasteShortcut;
use gtk::gdk;
use std::cell::OnceCell;
use std::collections::BTreeSet;
use std::time::{Duration, Instant};
use x11rb::connection::Connection;
use x11rb::protocol::xkb::ConnectionExt as _;
use x11rb::protocol::xproto::{self, AtomEnum, ConnectionExt as _};
use x11rb::protocol::xtest::ConnectionExt as _;
use x11rb::rust_connection::RustConnection;
use x11rb::{CURRENT_TIME, NONE};

const CONTROL_LEFT: u32 = 0xffe3;
const SHIFT_LEFT: u32 = 0xffe1;
const INSERT: u32 = 0xff63;
const LETTER_V: u32 = b'v' as u32;
const LETTER_C: u32 = b'c' as u32;

struct X11 {
    conn: RustConnection,
    root: u32,
    active: u32,
    pid: u32,
    clipboard: u32,
    clients: u32,
}

impl X11 {
    fn connect() -> Option<Self> {
        let (conn, screen) = x11rb::connect(None).ok()?;
        let root = conn.setup().roots.get(screen)?.root;
        let intern = |name: &[u8]| Some(conn.intern_atom(false, name).ok()?.reply().ok()?.atom);
        let active = intern(b"_NET_ACTIVE_WINDOW")?;
        let pid = intern(b"_NET_WM_PID")?;
        let clipboard = intern(b"CLIPBOARD")?;
        let clients = intern(b"_NET_CLIENT_LIST")?;
        Some(Self {
            conn,
            root,
            active,
            pid,
            clipboard,
            clients,
        })
    }

    /// The window's lowercase WM_CLASS class, such as `slack`, unless it is ours.
    fn app(&self, window: u32) -> Option<String> {
        let pid = self
            .conn
            .get_property(false, window, self.pid, AtomEnum::CARDINAL, 0, 1)
            .ok()?;
        let class = self
            .conn
            .get_property(false, window, AtomEnum::WM_CLASS, AtomEnum::STRING, 0, 256)
            .ok()?;
        let pid = pid.reply().ok().and_then(|pid| pid.value32()?.next());
        if pid == Some(std::process::id()) {
            return None;
        }
        // The property holds "instance\0class\0".
        let class = class.reply().ok()?.value;
        let name = class.split(|&byte| byte == 0).nth(1)?;
        (!name.is_empty()).then(|| String::from_utf8_lossy(name).to_lowercase())
    }

    fn open_apps(&self) -> Option<Vec<String>> {
        let windows = self
            .conn
            .get_property(false, self.root, self.clients, AtomEnum::WINDOW, 0, 1024)
            .ok()?
            .reply()
            .ok()?;
        let apps: BTreeSet<_> = windows
            .value32()?
            .filter_map(|window| self.app(window))
            .collect();
        Some(apps.into_iter().collect())
    }

    fn focus(&self) -> Option<Focus> {
        let active = self
            .conn
            .get_property(false, self.root, self.active, AtomEnum::WINDOW, 0, 1)
            .ok()?;
        let focused = self.conn.get_input_focus().ok()?;
        let window = active.reply().ok()?.value32()?.next()?;
        let focused = focused.reply().ok()?.focus;
        if window == NONE || focused <= 1 {
            return None;
        }
        // An EWMH window can briefly disagree with the server's actual input focus.
        let mut ancestor = focused;
        for _ in 0..32 {
            if ancestor == window {
                return Some(Focus { window, focused });
            }
            if ancestor == self.root || ancestor == NONE {
                break;
            }
            ancestor = self.conn.query_tree(ancestor).ok()?.reply().ok()?.parent;
        }
        None
    }

    fn permits_paste(&self, window: u32) -> Option<bool> {
        let pid = self
            .conn
            .get_property(false, window, self.pid, AtomEnum::CARDINAL, 0, 1)
            .ok()?;
        let class = self
            .conn
            .get_property(false, window, AtomEnum::WM_CLASS, AtomEnum::STRING, 0, 256)
            .ok()?;
        let pid = pid.reply().ok()?.value32()?.next()?;
        let class = class.reply().ok()?;
        if pid == 0 || pid == std::process::id() || class.value.is_empty() || class.bytes_after != 0
        {
            return Some(false);
        }
        let class = String::from_utf8_lossy(&class.value).to_ascii_lowercase();
        Some(!class.split('\0').any(|name| {
            [
                "terminal",
                "xterm",
                "konsole",
                "kitty",
                "alacritty",
                "wezterm",
                "terminator",
                "tilix",
                "guake",
                "foot",
                "yakuake",
                "ghostty",
                "rxvt",
                "st-256color",
            ]
            .iter()
            .any(|blocked| name.contains(blocked))
        }))
    }

    fn clipboard_owner(&self) -> Option<u32> {
        let owner = self
            .conn
            .get_selection_owner(self.clipboard)
            .ok()?
            .reply()
            .ok()?
            .owner;
        (owner != NONE).then_some(owner)
    }

    fn keys_released(&self) -> Option<bool> {
        Some(self.conn.query_keymap().ok()?.reply().ok()?.keys == [0; 32])
    }

    fn paste(&self, target: Focus, shortcut: PasteShortcut) -> Option<()> {
        let symbols: &[u32] = match shortcut {
            PasteShortcut::CtrlV => &[CONTROL_LEFT, LETTER_V],
            PasteShortcut::CtrlShiftV => &[CONTROL_LEFT, SHIFT_LEFT, LETTER_V],
            PasteShortcut::ShiftInsert => &[SHIFT_LEFT, INSERT],
        };
        self.press(target, symbols)
    }

    /// Presses and releases keys in `target`, given as keysyms.
    fn press(&self, target: Focus, symbols: &[u32]) -> Option<()> {
        let xkb = self.conn.xkb_use_extension(1, 0).ok()?.reply().ok()?;
        if !xkb.supported || self.conn.xkb_get_state(0x0100).ok()?.reply().ok()?.group != 0.into() {
            return None;
        }
        let setup = self.conn.setup();
        let first = setup.min_keycode;
        let count = setup.max_keycode.checked_sub(first)?.checked_add(1)?;
        let mapping = self
            .conn
            .get_keyboard_mapping(first, count)
            .ok()?
            .reply()
            .ok()?;
        let width = usize::from(mapping.keysyms_per_keycode);
        if width == 0 {
            return None;
        }
        let keycode = |keysym| {
            let index = mapping
                .keysyms
                .chunks_exact(width)
                .position(|row| row[0] == keysym)?;
            first.checked_add(u8::try_from(index).ok()?)
        };
        let keys = symbols
            .iter()
            .map(|&symbol| keycode(symbol))
            .collect::<Option<Vec<_>>>()?;
        if self.focus() != Some(target) || self.keys_released() != Some(true) {
            return None;
        }
        let press = xproto::KEY_PRESS_EVENT;
        let release = xproto::KEY_RELEASE_EVENT;
        for (event, &code) in keys
            .iter()
            .map(|code| (press, code))
            .chain(keys.iter().rev().map(|code| (release, code)))
        {
            let sent = self
                .conn
                .xtest_fake_input(event, code, CURRENT_TIME, self.root, 0, 0, 0)
                .is_ok_and(|cookie| cookie.check().is_ok());
            if !sent {
                // Release a synthetic modifier if a later event failed.
                for &code in keys.iter().rev() {
                    if let Ok(cookie) =
                        self.conn
                            .xtest_fake_input(release, code, CURRENT_TIME, self.root, 0, 0, 0)
                    {
                        cookie.ignore_error();
                    }
                }
                let _ = self.conn.flush();
                return None;
            }
        }
        Some(())
    }
}

thread_local! {
    static X11_CONNECTION: OnceCell<Option<X11>> = const { OnceCell::new() };
}

fn with_x11<T>(use_connection: impl FnOnce(&X11) -> Option<T>) -> Option<T> {
    X11_CONNECTION.with(|connection| {
        connection
            .get_or_init(X11::connect)
            .as_ref()
            .and_then(use_connection)
    })
}

/// The name of the app that has focus, such as `slack`. Only X11 tells us.
pub(crate) fn focused_app() -> Option<String> {
    with_x11(|x11| x11.app(x11.focus()?.window))
}

/// Apps with a window open now, sorted and without duplicates.
pub(crate) fn open_apps() -> Vec<String> {
    with_x11(X11::open_apps).unwrap_or_default()
}

pub(crate) fn x11_available() -> bool {
    with_x11(|_| Some(())).is_some()
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Focus {
    window: u32,
    focused: u32,
}

pub(crate) struct Target(Focus);

impl Target {
    pub(crate) fn snapshot() -> Option<Self> {
        with_x11(|x11| {
            let focus = x11.focus()?;
            x11.permits_paste(focus.window)?.then_some(Self(focus))
        })
    }

    pub(crate) fn is_current(&self) -> bool {
        with_x11(X11::focus) == Some(self.0)
    }

    pub(crate) fn keys_released(&self) -> bool {
        with_x11(X11::keys_released) == Some(true)
    }

    pub(crate) fn paste(&self, shortcut: PasteShortcut) -> bool {
        with_x11(|x11| x11.paste(self.0, shortcut)).is_some()
    }
}

/// The X11 display, which is XWayland in a Wayland session. Wayland lets only the focused app
/// set the clipboard and no app place its own window; XWayland allows both.
pub(crate) fn x11_display() -> Option<gdk::Display> {
    use gtk::glib::object::ObjectExt;
    thread_local! {
        static XWAYLAND: Option<gdk::Display> = std::env::var("DISPLAY")
            .ok()
            .and_then(|name| gdk::Display::open(&name))
            .filter(|display| display.type_().name() == "GdkX11Display");
    }
    let display = gdk::Display::default()?;
    if display.type_().name() == "GdkX11Display" {
        return Some(display);
    }
    XWAYLAND.with(Clone::clone)
}

pub(super) struct Clipboard {
    clipboard: gtk::Clipboard,
    owner: Option<u32>,
}

impl Clipboard {
    pub(super) fn write(text: &str, html: Option<&str>, track: bool) -> Result<Self, &'static str> {
        let display = x11_display()
            .or_else(gdk::Display::default)
            .ok_or("Couldn't access the desktop clipboard.")?;
        let clipboard = gtk::Clipboard::for_display(&display, &gdk::SELECTION_CLIPBOARD);
        match html {
            Some(html) => offer_html(&clipboard, text, html)?,
            None => clipboard.set_text(text),
        }
        let owner = if track {
            display.sync();
            gdk::selection_owner_get_for_display(&display, &gdk::SELECTION_CLIPBOARD).and_then(
                |window| {
                    use gtk::glib::translate::ToGlibPtr;
                    // GTK returns a local GDK window only if Hanasu owns the X11 selection.
                    let xid = unsafe { gdk_x11_window_get_xid(window.to_glib_none().0) };
                    u32::try_from(xid).ok()
                },
            )
        } else {
            display.flush();
            None
        };
        Ok(Self { clipboard, owner })
    }

    pub(super) fn is_current(&self, expected: &str) -> bool {
        let owner = with_x11(X11::clipboard_owner);
        owner.is_some()
            && (self.owner == owner
                || (self
                    .clipboard
                    .wait_for_text()
                    .is_some_and(|text| text.as_str() == expected)
                    && with_x11(X11::clipboard_owner) == owner))
    }
}

impl X11 {
    fn title(&self, window: u32) -> Option<String> {
        let intern =
            |name: &[u8]| Some(self.conn.intern_atom(false, name).ok()?.reply().ok()?.atom);
        let utf8 = intern(b"UTF8_STRING")?;
        let name = intern(b"_NET_WM_NAME")?;
        let mut value = self
            .conn
            .get_property(false, window, name, utf8, 0, 256)
            .ok()?
            .reply()
            .ok()?
            .value;
        if value.is_empty() {
            value = self
                .conn
                .get_property(false, window, AtomEnum::WM_NAME, AtomEnum::STRING, 0, 256)
                .ok()?
                .reply()
                .ok()?
                .value;
        }
        let title = String::from_utf8_lossy(&value).into_owned();
        (!title.is_empty()).then_some(title)
    }
}

/// The title of the focused window, unless it is Hanasu's.
pub(crate) fn focused_title() -> Option<String> {
    with_x11(|x11| {
        let window = x11.focus()?.window;
        x11.app(window)?;
        x11.title(window)
    })
}

/// Reads the selection in the focused app with Ctrl+C, then puts the clipboard back.
pub(crate) struct Grab {
    target: Target,
    started: Instant,
    copied: Option<(Option<String>, Instant)>,
    clipboard: Option<gtk::Clipboard>,
}

impl Grab {
    pub(crate) fn new(target: Target) -> Self {
        Self {
            target,
            started: Instant::now(),
            copied: None,
            clipboard: None,
        }
    }

    /// `None` while waiting. Then the selected text, or `Some(None)` when nothing was
    /// selected or it couldn't be read.
    pub(crate) fn advance(&mut self) -> Option<Option<String>> {
        let Some((saved, at)) = &self.copied else {
            // Ctrl+C would mix with shortcut keys that are still held.
            if !self.target.keys_released() {
                return (self.started.elapsed() >= Duration::from_secs(1)).then_some(None);
            }
            if !self.target.is_current() {
                return Some(None);
            }
            let Some(display) = gdk::Display::default() else {
                return Some(None);
            };
            let clipboard = gtk::Clipboard::for_display(&display, &gdk::SELECTION_CLIPBOARD);
            let saved = clipboard.wait_for_text().map(|text| text.to_string());
            // An empty clipboard tells a copied selection apart from text copied earlier.
            clipboard.set_text("");
            display.sync();
            let focus = self.target.0;
            if with_x11(|x11| x11.press(focus, &[CONTROL_LEFT, LETTER_C])).is_none() {
                if let Some(saved) = &saved {
                    clipboard.set_text(saved);
                }
                return Some(None);
            }
            self.copied = Some((saved, Instant::now()));
            self.clipboard = Some(clipboard);
            return None;
        };
        let waited = at.elapsed();
        let Some(clipboard) = &self.clipboard else {
            return Some(None);
        };
        if waited < Duration::from_millis(50) {
            return None;
        }
        let text = clipboard
            .wait_for_text()
            .map(|text| text.to_string())
            .filter(|text| !text.is_empty());
        if text.is_none() && waited < Duration::from_millis(400) {
            return None;
        }
        if let Some(saved) = saved {
            clipboard.set_text(saved);
        }
        Some(text)
    }
}

/// Offers HTML to apps that accept formatting and the text to everything else.
fn offer_html(clipboard: &gtk::Clipboard, text: &str, html: &str) -> Result<(), &'static str> {
    use gtk::{TargetEntry, TargetFlags};
    const HTML: u32 = 1;
    let mut targets = vec![TargetEntry::new("text/html", TargetFlags::empty(), HTML)];
    targets.extend(
        [
            "UTF8_STRING",
            "text/plain;charset=utf-8",
            "text/plain",
            "STRING",
            "TEXT",
        ]
        .map(|target| TargetEntry::new(target, TargetFlags::empty(), 0)),
    );
    let (text, html) = (text.to_owned(), html.to_owned());
    let offered = clipboard.set_with_data(&targets, move |_, data, info| {
        if info == HTML {
            data.set(&data.target(), 8, html.as_bytes());
        } else {
            let _ = data.set_text(&text);
        }
    });
    if offered {
        Ok(())
    } else {
        Err("Couldn't access the desktop clipboard.")
    }
}

#[link(name = "gdk-3")]
unsafe extern "C" {
    fn gdk_x11_window_get_xid(window: *mut gdk::ffi::GdkWindow) -> libc::c_ulong;
}
