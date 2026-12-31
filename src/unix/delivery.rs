#[cfg_attr(target_os = "linux", path = "delivery_linux.rs")]
#[cfg_attr(target_os = "macos", path = "delivery_macos.rs")]
mod native;

use crate::settings::PasteShortcut;
use native::Clipboard;
use std::time::{Duration, Instant};

#[cfg(target_os = "macos")]
pub(crate) use native::request_paste_access;
pub(crate) use native::{Grab, Target, focused_app, focused_title, open_apps};
#[cfg(target_os = "linux")]
pub(crate) use native::{x11_available, x11_display};

pub enum Delivery {
    Pasted,
    Copied,
    Failed(&'static str),
}

pub struct PendingDelivery {
    text: String,
    target: Option<Target>,
    written: Option<(Clipboard, Instant)>,
    shortcut: PasteShortcut,
    /// Formatted text for apps that accept it, from a rich snippet.
    html: Option<String>,
}

impl PendingDelivery {
    pub fn new(text: String, target: Option<Target>) -> Self {
        Self::with_shortcut(text, target, PasteShortcut::default())
    }

    pub fn with_shortcut(
        mut text: String,
        target: Option<Target>,
        shortcut: PasteShortcut,
    ) -> Self {
        if target.as_ref().is_some_and(Target::is_terminal) {
            text = crate::words::terminal_line(&text);
        }
        Self {
            text,
            target,
            written: None,
            shortcut,
            html: None,
        }
    }

    /// Also offers the text as HTML, for a rich snippet. Plain text stays the fallback.
    pub fn with_html(mut self, html: Option<String>) -> Self {
        self.html = html;
        self
    }

    pub fn advance(&mut self) -> Option<Delivery> {
        let (clipboard, written) = match &self.written {
            Some(written) => written,
            None => {
                let clipboard =
                    match Clipboard::write(&self.text, self.html.as_deref(), self.target.is_some())
                    {
                        Ok(clipboard) => clipboard,
                        Err(error) => return Some(Delivery::Failed(error)),
                    };
                self.written.insert((clipboard, Instant::now()))
            }
        };
        let Some(target) = self.target.as_ref().filter(|target| target.is_current()) else {
            return Some(Delivery::Copied);
        };
        let age = written.elapsed();
        if age < Duration::from_millis(30) {
            return None;
        }
        if !clipboard.is_current(&self.text) {
            return Some(Delivery::Failed(
                "The clipboard changed. You can copy the transcript from History when saved.",
            ));
        }
        if !target.keys_released() {
            return (age >= Duration::from_millis(600)).then_some(Delivery::Copied);
        }
        Some(if target.is_current() && target.paste(self.shortcut) {
            Delivery::Pasted
        } else {
            Delivery::Copied
        })
    }
}
