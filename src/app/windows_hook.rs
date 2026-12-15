//! Win-key shortcuts that Windows keeps for itself, such as Ctrl+Win+Space.
//!
//! `RegisterHotKey` refuses those, so a low-level keyboard hook sees the keys first.
//! The hook runs on its own thread, and only while a shortcut or the shortcut field
//! in Settings needs it. Keys are compared and passed on, never stored.

use super::{Event, Waker};
use global_hotkey::hotkey::{HotKey, Modifiers};
use std::ptr::null_mut;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Mutex, MutexGuard, OnceLock, mpsc};
use std::time::Instant;
use windows_sys::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Threading::GetCurrentThreadId;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

struct Shortcut {
    id: u32,
    modifiers: Modifiers,
    key: u32,
}

static SHORTCUTS: Mutex<Vec<Shortcut>> = Mutex::new(Vec::new());
static WAKER: OnceLock<Waker> = OnceLock::new();
static CAPTURING: AtomicBool = AtomicBool::new(false);
/// The thread running the hook, or 0.
static THREAD: AtomicU32 = AtomicU32::new(0);
/// The held key whose press was taken, or 0, and the shortcut it belongs to.
static HELD_KEY: AtomicU32 = AtomicU32::new(0);
static HELD_ID: AtomicU32 = AtomicU32::new(0);

fn shortcuts() -> MutexGuard<'static, Vec<Shortcut>> {
    SHORTCUTS
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

pub(super) fn init(waker: Waker) {
    let _ = WAKER.set(waker);
}

/// Returns whether the hook now handles `hotkey`.
pub(super) fn register(hotkey: HotKey) -> bool {
    if !hotkey.mods.contains(Modifiers::SUPER) {
        return false;
    }
    let name = hotkey.key.to_string();
    let Some(key) = (1..255).find(|&key| key_name(key).as_deref() == Some(name.as_str())) else {
        return false;
    };
    shortcuts().push(Shortcut {
        id: hotkey.id(),
        modifiers: hotkey.mods,
        key,
    });
    if update() {
        return true;
    }
    unregister(hotkey);
    false
}

pub(super) fn unregister(hotkey: HotKey) {
    shortcuts().retain(|shortcut| shortcut.id != hotkey.id());
    update();
}

/// While active, Win-key combinations go to the shortcut field instead of Windows.
pub(super) fn capture(active: bool) {
    CAPTURING.store(active, Ordering::Relaxed);
    update();
}

/// Starts or stops the hook as needed. Returns false when it couldn't start.
fn update() -> bool {
    let needed = CAPTURING.load(Ordering::Relaxed) || !shortcuts().is_empty();
    let thread = THREAD.load(Ordering::Relaxed);
    if needed && thread == 0 {
        let (send, started) = mpsc::channel();
        let spawned = std::thread::Builder::new()
            .name("shortcut-hook".into())
            .spawn(move || unsafe {
                let hook = SetWindowsHookExW(
                    WH_KEYBOARD_LL,
                    Some(keyboard),
                    GetModuleHandleW(std::ptr::null()),
                    0,
                );
                let mut message = MSG::default();
                // Creates this thread's message queue before anyone posts to it.
                PeekMessageW(&mut message, null_mut(), 0, 0, PM_NOREMOVE);
                let _ = send.send((!hook.is_null()).then(|| GetCurrentThreadId()));
                if hook.is_null() {
                    return;
                }
                while GetMessageW(&mut message, null_mut(), 0, 0) > 0 {}
                UnhookWindowsHookEx(hook);
            });
        let Some(thread) = spawned
            .ok()
            .and_then(|_| started.recv().ok())
            .flatten()
        else {
            return false;
        };
        HELD_KEY.store(0, Ordering::Relaxed);
        THREAD.store(thread, Ordering::Relaxed);
    } else if !needed && thread != 0 && HELD_KEY.load(Ordering::Relaxed) == 0 {
        unsafe { PostThreadMessageW(thread, WM_QUIT, 0, 0) };
        THREAD.store(0, Ordering::Relaxed);
    }
    true
}

unsafe extern "system" fn keyboard(code: i32, message: WPARAM, data: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 && data != 0 {
        let key = unsafe { (*(data as *const KBDLLHOOKSTRUCT)).vkCode };
        let taken = match message as u32 {
            WM_KEYDOWN | WM_SYSKEYDOWN => pressed(key),
            WM_KEYUP | WM_SYSKEYUP => released(key),
            _ => false,
        };
        if taken {
            return 1;
        }
    }
    unsafe { CallNextHookEx(null_mut(), code, message, data) }
}

fn pressed(key: u32) -> bool {
    if HELD_KEY.load(Ordering::Relaxed) == key {
        return true;
    }
    let modifiers = held_modifiers();
    if !modifiers.contains(Modifiers::SUPER) {
        return false;
    }
    let Some(waker) = WAKER.get() else {
        return false;
    };
    let id = if CAPTURING.load(Ordering::Relaxed) {
        let Some(name) = key_name(key) else {
            return false;
        };
        waker.post(Event::ShortcutCaptured {
            shift: modifiers.contains(Modifiers::SHIFT),
            ctrl: modifiers.contains(Modifiers::CONTROL),
            alt: modifiers.contains(Modifiers::ALT),
            key: name,
        });
        0
    } else {
        let found = shortcuts()
            .iter()
            .find(|shortcut| shortcut.key == key && shortcut.modifiers == modifiers)
            .map(|shortcut| shortcut.id);
        let Some(id) = found else {
            return false;
        };
        waker.post(Event::HotkeyPressed { id });
        id
    };
    HELD_ID.store(id, Ordering::Relaxed);
    HELD_KEY.store(key, Ordering::Relaxed);
    keep_start_menu_closed();
    true
}

fn released(key: u32) -> bool {
    if HELD_KEY.load(Ordering::Relaxed) != key {
        return false;
    }
    HELD_KEY.store(0, Ordering::Relaxed);
    let id = HELD_ID.swap(0, Ordering::Relaxed);
    if id != 0
        && let Some(waker) = WAKER.get()
    {
        waker.post(Event::HotkeyReleased {
            id,
            at: Instant::now(),
        });
    }
    true
}

fn held_modifiers() -> Modifiers {
    let down = |key: u16| unsafe { GetAsyncKeyState(i32::from(key)) } < 0;
    let mut modifiers = Modifiers::empty();
    modifiers.set(Modifiers::CONTROL, down(VK_CONTROL));
    modifiers.set(Modifiers::ALT, down(VK_MENU));
    modifiers.set(Modifiers::SHIFT, down(VK_SHIFT));
    modifiers.set(Modifiers::SUPER, down(VK_LWIN) || down(VK_RWIN));
    modifiers
}

/// Windows opens Start when the Win key goes up with no other key seen in between,
/// and the taken key was hidden from it. 0xE8 is a key code with no meaning.
fn keep_start_menu_closed() {
    let key = |flags| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: 0xE8,
                wScan: 0,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    };
    let keys = [key(0), key(KEYEVENTF_KEYUP)];
    unsafe { SendInput(2, keys.as_ptr(), size_of::<INPUT>() as i32) };
}

/// The browser's name for a key, which is also what `HotKey` parses and prints.
fn key_name(key: u32) -> Option<String> {
    let letter = || char::from_u32(key);
    match key {
        0x20 => Some("Space".into()),
        0x30..=0x39 => letter().map(|digit| format!("Digit{digit}")),
        0x41..=0x5A => letter().map(|letter| format!("Key{letter}")),
        0x70..=0x87 => Some(format!("F{}", key - 0x6F)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_names_match_parsed_shortcuts() {
        for (shortcut, key) in [
            ("Ctrl+Super+Space", 0x20),
            ("Ctrl+Super+D", 0x44),
            ("Super+Shift+7", 0x37),
            ("Super+F9", 0x78),
        ] {
            let hotkey: HotKey = shortcut.parse().unwrap();
            assert!(hotkey.mods.contains(Modifiers::SUPER));
            assert_eq!(key_name(key), Some(hotkey.key.to_string()));
        }
    }
}
