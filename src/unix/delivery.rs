#[path = "delivery_linux.rs"]
mod native;

use crate::settings::PasteShortcut;
use native::Clipboard;
use std::time::{Duration, Instant};

pub(crate) use native::{Origin, Target, shortcut_origin, x11_available};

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
}

impl PendingDelivery {
    pub fn new(text: String, target: Option<Target>) -> Self {
        Self::with_shortcut(text, target, PasteShortcut::default())
    }

    pub fn with_shortcut(text: String, target: Option<Target>, shortcut: PasteShortcut) -> Self {
        Self {
            text,
            target,
            written: None,
            shortcut,
        }
    }

    pub fn advance(&mut self) -> Option<Delivery> {
        let (clipboard, written) = match &self.written {
            Some(written) => written,
            None => {
                let clipboard = match Clipboard::write(&self.text, self.target.is_some()) {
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
