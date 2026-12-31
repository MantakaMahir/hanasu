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

    fn kind(&self, window: u32) -> Option<Kind> {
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
            return Some(Kind::Blocked);
        }
        Some(window_kind(&String::from_utf8_lossy(&class.value)))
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
        self.press(target, paste_keys(shortcut))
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

/// What a paste into a window would do.
#[derive(Debug, PartialEq, Eq)]
enum Kind {
    Text,
    /// A terminal that pastes the clipboard with Ctrl+Shift+V.
    Terminal,
    /// Hanasu's own window, one that can't be identified, or a terminal whose paste keys
    /// don't read the clipboard.
    Blocked,
}

/// `class` is a WM_CLASS value: "instance\0class\0".
fn window_kind(class: &str) -> Kind {
    let class = class.to_ascii_lowercase();
    let is = |names: &[&str]| {
        class
            .split('\0')
            .any(|class| names.iter().any(|name| class.contains(name)))
    };
    if is(&["xterm", "rxvt", "st-256color"]) {
        Kind::Blocked
    } else if is(&[
        "terminal",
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
    ]) {
        Kind::Terminal
    } else {
        Kind::Text
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Focus {
    window: u32,
    focused: u32,
}

/// The X11 window to paste into, or `None` for whatever has focus under Wayland, where
/// Hanasu presses the keys through the desktop's remote desktop portal.
pub(crate) struct Target {
    focus: Option<Focus>,
    terminal: bool,
}

impl Target {
    pub(crate) fn snapshot() -> Option<Self> {
        with_x11(|x11| {
            let focus = x11.focus()?;
            let kind = x11.kind(focus.window)?;
            (kind != Kind::Blocked).then_some(Self {
                focus: Some(focus),
                terminal: kind == Kind::Terminal,
            })
        })
    }

    /// Wayland doesn't say which app has focus, so the paste goes wherever the keys land.
    pub(crate) fn wayland() -> Option<Self> {
        Some(Self {
            focus: None,
            terminal: false,
        })
    }

    pub(crate) fn is_terminal(&self) -> bool {
        self.terminal
    }

    pub(crate) fn is_current(&self) -> bool {
        self.focus
            .is_none_or(|focus| with_x11(X11::focus) == Some(focus))
    }

    pub(crate) fn keys_released(&self) -> bool {
        self.focus.is_none() || with_x11(X11::keys_released) == Some(true)
    }

    pub(crate) fn paste(&self, shortcut: PasteShortcut) -> bool {
        let shortcut = if self.terminal {
            PasteShortcut::CtrlShiftV
        } else {
            shortcut
        };
        match self.focus {
            Some(focus) => with_x11(|x11| x11.paste(focus, shortcut)).is_some(),
            None => portal::press(paste_keys(shortcut)),
        }
    }
}

fn paste_keys(shortcut: PasteShortcut) -> &'static [u32] {
    match shortcut {
        PasteShortcut::CtrlV => &[CONTROL_LEFT, LETTER_V],
        PasteShortcut::CtrlShiftV => &[CONTROL_LEFT, SHIFT_LEFT, LETTER_V],
        PasteShortcut::ShiftInsert => &[SHIFT_LEFT, INSERT],
    }
}

/// Key presses through the RemoteDesktop portal (GNOME, KDE). The desktop asks once; the
/// restore token it returns lets later sessions start without asking again.
mod portal {
    use dbus::arg::{PropMap, RefArg, Variant};
    use dbus::blocking::Connection;
    use dbus::message::MatchRule;
    use dbus::{Error, Path};
    use std::collections::HashMap;
    use std::sync::mpsc::{self, Sender};
    use std::sync::{Arc, Mutex, OnceLock};
    use std::time::{Duration, Instant};

    const DESKTOP: &str = "org.freedesktop.portal.Desktop";
    const PATH: &str = "/org/freedesktop/portal/desktop";
    const REMOTE_DESKTOP: &str = "org.freedesktop.portal.RemoteDesktop";
    const KEYBOARD: u32 = 1;
    const UNTIL_REVOKED: u32 = 2;
    const CALL: Duration = Duration::from_secs(5);
    /// Long enough to read and answer the desktop's prompt.
    const ANSWER: Duration = Duration::from_secs(120);

    /// Queues the keys. A thread presses them, since the first time waits for the person
    /// to answer the desktop's prompt.
    pub(super) fn press(keys: &'static [u32]) -> bool {
        static KEYS: OnceLock<Option<Sender<&'static [u32]>>> = OnceLock::new();
        let sender = KEYS.get_or_init(|| {
            let (sender, receiver) = mpsc::channel::<&'static [u32]>();
            std::thread::Builder::new()
                .name("paste".into())
                .spawn(move || {
                    for keys in receiver {
                        if let Err(error) = session_press(keys) {
                            eprintln!("Couldn't paste through the remote desktop portal: {error}");
                        }
                    }
                })
                .ok()
                .map(|_| sender)
        });
        sender.as_ref().is_some_and(|sender| sender.send(keys).is_ok())
    }

    fn token_file() -> Option<std::path::PathBuf> {
        crate::library::data_dir().ok().map(|dir| dir.join("paste-permission"))
    }

    fn option(value: impl RefArg + 'static) -> Variant<Box<dyn RefArg>> {
        Variant(Box::new(value))
    }

    fn session_press(keys: &[u32]) -> Result<(), Error> {
        let conn = Connection::new_session()?;
        let results = request(&conn, |token, mut options| {
            options.insert("session_handle_token".into(), option(token));
            conn.with_proxy(DESKTOP, PATH, CALL)
                .method_call(REMOTE_DESKTOP, "CreateSession", (options,))
        })?;
        let session = results
            .get("session_handle")
            .and_then(|path| Path::new(path.clone()).ok())
            .ok_or_else(|| Error::new_failed("The portal returned no session."))?;
        let pressed = (|| {
            let saved = token_file().and_then(|file| std::fs::read_to_string(file).ok());
            request(&conn, |_, mut options| {
                options.insert("types".into(), option(KEYBOARD));
                options.insert("persist_mode".into(), option(UNTIL_REVOKED));
                if let Some(saved) = &saved {
                    options.insert("restore_token".into(), option(saved.trim().to_owned()));
                }
                conn.with_proxy(DESKTOP, PATH, CALL)
                    .method_call(REMOTE_DESKTOP, "SelectDevices", (session.clone(), options))
            })?;
            let started = request(&conn, |_, options| {
                conn.with_proxy(DESKTOP, PATH, CALL)
                    .method_call(REMOTE_DESKTOP, "Start", (session.clone(), "", options))
            })?;
            if let (Some(file), Some(restore)) =
                (token_file(), started.get("restore_token"))
            {
                let _ = std::fs::write(file, restore);
            }
            let portal = conn.with_proxy(DESKTOP, PATH, CALL);
            let presses = keys.iter().map(|key| (*key, 1u32));
            for (key, state) in presses.chain(keys.iter().rev().map(|key| (*key, 0))) {
                portal.method_call::<(), _, _, _>(
                    REMOTE_DESKTOP,
                    "NotifyKeyboardKeysym",
                    (session.clone(), PropMap::new(), key as i32, state),
                )?;
            }
            Ok(())
        })();
        // Closing removes the desktop's "being controlled" indicator until the next paste. Wait
        // first: closing before the desktop handles the key releases can leave Ctrl held down.
        std::thread::sleep(Duration::from_millis(250));
        let _ = conn
            .with_proxy(DESKTOP, &session, CALL)
            .method_call::<(), _, _, _>("org.freedesktop.portal.Session", "Close", ());
        pressed
    }

    /// The response code, and the results that are text.
    type Answer = (u32, HashMap<String, String>);

    /// Calls a portal method that answers through a Request object, and waits for the answer.
    fn request(
        conn: &Connection,
        call: impl FnOnce(String, PropMap) -> Result<(Path<'static>,), Error>,
    ) -> Result<HashMap<String, String>, Error> {
        static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let token = format!("hanasu{}", NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed));
        let sender = conn.unique_name().trim_start_matches(':').replace('.', "_");
        let path = Path::new(format!("{PATH}/request/{sender}/{token}")).map_err(|error| Error::new_failed(&error))?;
        // Listen before calling, so a quick answer isn't missed.
        // Only the text results are needed: session handle and restore token.
        let answer: Arc<Mutex<Option<Answer>>> = Arc::default();
        let store = answer.clone();
        let rule = MatchRule::new_signal("org.freedesktop.portal.Request", "Response").with_path(path);
        let id = conn.add_match(rule, move |response: (u32, PropMap), _, _| {
            let text = response.1.iter().filter_map(|(key, value)| Some((key.clone(), value.0.as_str()?.to_owned())));
            *store.lock().unwrap() = Some((response.0, text.collect()));
            false
        })?;
        let mut options = PropMap::new();
        options.insert("handle_token".into(), option(token.clone()));
        let called = call(token, options);
        let started = Instant::now();
        while called.is_ok() && answer.lock().unwrap().is_none() && started.elapsed() < ANSWER {
            conn.process(Duration::from_millis(200))?;
        }
        let _ = conn.remove_match(id);
        called?;
        let answer = answer.lock().unwrap().take();
        match answer {
            Some((0, results)) => Ok(results),
            Some(_) => Err(Error::new_failed("The desktop didn't allow Hanasu to paste.")),
            None => Err(Error::new_failed("The desktop didn't answer.")),
        }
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
            // Under Wayland the selection can't be read back from the clipboard.
            // Ctrl+C would stop the command running in a terminal.
            let Some(focus) = self
                .target
                .focus
                .filter(|_| !self.target.terminal && self.target.is_current())
            else {
                return Some(None);
            };
            let Some(display) = gdk::Display::default() else {
                return Some(None);
            };
            let clipboard = gtk::Clipboard::for_display(&display, &gdk::SELECTION_CLIPBOARD);
            let saved = clipboard.wait_for_text().map(|text| text.to_string());
            // An empty clipboard tells a copied selection apart from text copied earlier.
            clipboard.set_text("");
            display.sync();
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_are_recognized_by_their_class() {
        for class in [
            "gnome-terminal-server\0Gnome-terminal\0",
            "xfce4-terminal\0Xfce4-terminal\0",
            "konsole\0konsole\0",
            "kitty\0kitty\0",
        ] {
            assert_eq!(window_kind(class), Kind::Terminal, "{class}");
        }
        assert_eq!(window_kind("xterm\0XTerm\0"), Kind::Blocked);
        assert_eq!(window_kind("urxvt\0URxvt\0"), Kind::Blocked);
        assert_eq!(window_kind("code\0Code\0"), Kind::Text);
    }

    /// `scripts/test-terminals.sh` opens a terminal that saves the first line typed into it
    /// to the file `HANASU_TYPED`.
    #[test]
    #[ignore = "types into a terminal window"]
    fn pastes_one_line_into_a_real_terminal() {
        use super::super::{Delivery, PendingDelivery};
        gtk::init().unwrap();
        let typed = std::path::PathBuf::from(std::env::var("HANASU_TYPED").unwrap());
        // The terminal reads the clipboard from this process, so it has to keep answering.
        let wait = |seconds: u64, done: &mut dyn FnMut() -> bool| {
            let started = Instant::now();
            while !done() {
                assert!(
                    started.elapsed() < Duration::from_secs(seconds),
                    "timed out"
                );
                while gtk::events_pending() {
                    gtk::main_iteration_do(false);
                }
                std::thread::sleep(Duration::from_millis(20));
            }
        };
        let pause = || {
            let started = Instant::now();
            wait(10, &mut || started.elapsed() > Duration::from_secs(2));
        };
        let mut found = None;
        wait(30, &mut || {
            found = Target::snapshot().filter(Target::is_terminal);
            found.is_some()
        });
        pause();
        let focus = found.as_ref().unwrap().focus.unwrap();
        let mut pending = PendingDelivery::new("first line\nsecond line\n".into(), found);
        let mut delivered = None;
        wait(5, &mut || {
            delivered = pending.advance();
            delivered.is_some()
        });
        assert!(matches!(delivered, Some(Delivery::Pasted)));
        pause();
        assert!(!typed.exists(), "the text must wait for Enter");
        const RETURN: u32 = 0xff0d;
        with_x11(|x11| x11.press(focus, &[RETURN])).unwrap();
        wait(10, &mut || {
            std::fs::read_to_string(&typed).is_ok_and(|text| !text.trim().is_empty())
        });
        let text = std::fs::read_to_string(&typed).unwrap();
        assert_eq!(text.trim(), "first line second line");
    }
}

#[link(name = "gdk-3")]
unsafe extern "C" {
    fn gdk_x11_window_get_xid(window: *mut gdk::ffi::GdkWindow) -> libc::c_ulong;
}
