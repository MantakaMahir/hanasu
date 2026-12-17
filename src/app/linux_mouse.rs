//! A mouse button (middle, back, or forward) that works like the dictation shortcut on X11.
//!
//! A passive grab on the root window sends that button's presses to Hanasu instead of the
//! window under the pointer. A thread waits for them on its own X connection, and the grab
//! ends when the `Grab` is dropped.

use super::{Event, Waker};
use crate::app::MOUSE_SHORTCUT;
use crate::settings::MouseButton;
use std::os::fd::AsRawFd;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::time::Instant;
use x11rb::NONE;
use x11rb::connection::Connection;
use x11rb::protocol::Event as XEvent;
use x11rb::protocol::xproto::{ButtonIndex, ConnectionExt as _, EventMask, GrabMode, ModMask};

const UNAVAILABLE: &str =
    "Hanasu couldn't watch the mouse button. Use the keyboard shortcut instead.";
const IN_USE: &str = "Another app already uses that mouse button. Choose another one.";

pub(super) struct Grab {
    stop: Arc<AtomicBool>,
}

impl Grab {
    pub(super) fn start(button: MouseButton, waker: Waker) -> Result<Self, &'static str> {
        let stop = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&stop);
        let (ready, started) = mpsc::channel();
        std::thread::Builder::new()
            .name("mouse-shortcut".into())
            .spawn(move || listen(number(button), &waker, &flag, &ready))
            .map_err(|_| UNAVAILABLE)?;
        started.recv().unwrap_or(Err(UNAVAILABLE))?;
        Ok(Self { stop })
    }
}

impl Drop for Grab {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

/// X11 numbers the middle button 2, and back and forward 8 and 9.
fn number(button: MouseButton) -> u8 {
    match button {
        MouseButton::Middle => 2,
        MouseButton::Back => 8,
        MouseButton::Forward => 9,
    }
}

fn listen(
    button: u8,
    waker: &Waker,
    stop: &AtomicBool,
    ready: &mpsc::Sender<Result<(), &'static str>>,
) {
    let grabbed = (|| {
        let (conn, screen) = x11rb::connect(None).map_err(|_| UNAVAILABLE)?;
        let root = conn.setup().roots.get(screen).ok_or(UNAVAILABLE)?.root;
        conn.grab_button(
            false,
            root,
            EventMask::BUTTON_PRESS | EventMask::BUTTON_RELEASE,
            GrabMode::ASYNC,
            GrabMode::ASYNC,
            NONE,
            NONE,
            ButtonIndex::from(button),
            ModMask::ANY,
        )
        .map_err(|_| UNAVAILABLE)?
        .check()
        .map_err(|_| IN_USE)?;
        Ok((conn, root))
    })();
    let (conn, root) = match grabbed {
        Ok(grabbed) => {
            let _ = ready.send(Ok(()));
            grabbed
        }
        Err(error) => {
            let _ = ready.send(Err(error));
            return;
        }
    };
    let fd = conn.stream().as_raw_fd();
    while !stop.load(Ordering::Relaxed) {
        loop {
            match conn.poll_for_event() {
                Ok(Some(XEvent::ButtonPress(event))) if event.detail == button => {
                    waker.post(Event::HotkeyPressed { id: MOUSE_SHORTCUT });
                }
                Ok(Some(XEvent::ButtonRelease(event))) if event.detail == button => {
                    waker.post(Event::HotkeyReleased {
                        id: MOUSE_SHORTCUT,
                        at: Instant::now(),
                    });
                }
                Ok(Some(_)) => {}
                Ok(None) => break,
                // The X server went away.
                Err(_) => return,
            }
        }
        let mut waiting = libc::pollfd {
            fd,
            events: libc::POLLIN,
            revents: 0,
        };
        // Wakes at least five times a second to notice `stop`.
        unsafe { libc::poll(&mut waiting, 1, 200) };
    }
    let _ = conn.ungrab_button(ButtonIndex::from(button), root, ModMask::ANY);
    let _ = conn.flush();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn buttons_use_their_x11_numbers() {
        assert_eq!(number(MouseButton::Middle), 2);
        assert_eq!(number(MouseButton::Back), 8);
        assert_eq!(number(MouseButton::Forward), 9);
    }
}
