//! A mouse button (middle, back, or forward) that works like the dictation shortcut.
//!
//! A low-level mouse hook runs on its own thread only while a button is chosen. It takes
//! that button's clicks, so the app under the pointer doesn't also go back or forward.
//! Clicks are compared and passed on, never stored.

use super::{Event, Waker};
use crate::app::MOUSE_SHORTCUT;
use crate::settings::MouseButton;
use std::ptr::null_mut;
use std::sync::atomic::{AtomicU8, AtomicU32, Ordering};
use std::sync::{Mutex, PoisonError, mpsc};
use std::time::Instant;
use windows_sys::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Threading::GetCurrentThreadId;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

/// The chosen button: 0 for none, then `code()`.
static BUTTON: AtomicU8 = AtomicU8::new(0);
/// The thread running the hook, or 0.
static THREAD: AtomicU32 = AtomicU32::new(0);
static WAKER: Mutex<Option<Waker>> = Mutex::new(None);

fn code(button: Option<MouseButton>) -> u8 {
    match button {
        None => 0,
        Some(MouseButton::Middle) => 1,
        Some(MouseButton::Back) => 2,
        Some(MouseButton::Forward) => 3,
    }
}

pub(super) fn set(button: Option<MouseButton>, waker: &Waker) -> Result<(), &'static str> {
    *WAKER.lock().unwrap_or_else(PoisonError::into_inner) = Some(waker.clone());
    let thread = THREAD.load(Ordering::Relaxed);
    if button.is_some() && thread == 0 {
        let (send, started) = mpsc::channel();
        let spawned = std::thread::Builder::new()
            .name("mouse-shortcut".into())
            .spawn(move || unsafe {
                let hook = SetWindowsHookExW(
                    WH_MOUSE_LL,
                    Some(mouse),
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
        let Some(thread) = spawned.ok().and_then(|_| started.recv().ok()).flatten() else {
            BUTTON.store(0, Ordering::Relaxed);
            return Err(
                "Windows couldn't watch the mouse button. Use the keyboard shortcut instead.",
            );
        };
        THREAD.store(thread, Ordering::Relaxed);
    } else if button.is_none() && thread != 0 {
        unsafe { PostThreadMessageW(thread, WM_QUIT, 0, 0) };
        THREAD.store(0, Ordering::Relaxed);
    }
    BUTTON.store(code(button), Ordering::Relaxed);
    Ok(())
}

unsafe extern "system" fn mouse(code: i32, message: WPARAM, data: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 && data != 0 {
        let info = unsafe { &*(data as *const MSLLHOOKSTRUCT) };
        let message = message as u32;
        let button = match message {
            WM_MBUTTONDOWN | WM_MBUTTONUP => 1,
            WM_XBUTTONDOWN | WM_XBUTTONUP => match (info.mouseData >> 16) as u16 {
                XBUTTON1 => 2,
                XBUTTON2 => 3,
                _ => 0,
            },
            _ => 0,
        };
        // Clicks that other apps inject, such as remote desktop tools, pass through.
        if button != 0
            && button == BUTTON.load(Ordering::Relaxed)
            && info.flags & LLMHF_INJECTED == 0
        {
            if let Some(waker) = WAKER
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .as_ref()
            {
                waker.post(match message {
                    WM_MBUTTONDOWN | WM_XBUTTONDOWN => Event::HotkeyPressed { id: MOUSE_SHORTCUT },
                    _ => Event::HotkeyReleased {
                        id: MOUSE_SHORTCUT,
                        at: Instant::now(),
                    },
                });
            }
            return 1;
        }
    }
    unsafe { CallNextHookEx(null_mut(), code, message, data) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_button_has_its_own_code() {
        let codes = [
            None,
            Some(MouseButton::Middle),
            Some(MouseButton::Back),
            Some(MouseButton::Forward),
        ]
        .map(code);
        assert_eq!(codes, [0, 1, 2, 3]);
    }
}
