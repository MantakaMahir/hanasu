//! The shortcuts of the person's own modes, driven by `App`.

use super::{App, ShortcutPress, Trigger};
use crate::modes::{self, VoiceMode};
use crate::settings::Settings;

impl App {
    /// Takes the shortcut of every mode, or frees them all when Pro has ended.
    pub(super) fn register_modes(&mut self) {
        self.free_mode_shortcuts();
        if self.desktop.shortcut_limit().is_some() || !self.settings.has_pro() {
            return;
        }
        for (id, key) in self.settings.mode_hotkeys().unwrap_or_default() {
            if self.desktop.register(key).is_ok() {
                self.mode_hotkeys.push((id, key));
            }
        }
    }

    pub(super) fn free_mode_shortcuts(&mut self) {
        for (_, key) in std::mem::take(&mut self.mode_hotkeys) {
            self.desktop.unregister(key);
        }
    }

    /// The mode whose shortcut has this id.
    pub(super) fn pressed_mode(&self, id: u32) -> Option<u32> {
        self.mode_hotkeys
            .iter()
            .find(|(_, key)| key.id() == id)
            .map(|(mode, _)| *mode)
    }

    pub(super) fn start_mode(&mut self, press: ShortcutPress, id: u32) -> Result<(), &'static str> {
        if !self.settings.has_pro() {
            // The trial or license ended while Hanasu was running.
            self.register_modes();
            self.key_down = None;
            self.refresh_dashboard();
            return Err(modes::NEED_PRO);
        }
        self.start(Some(press), Trigger::Mode(id))
    }

    pub(super) fn save_mode(&mut self, mode: VoiceMode) -> Result<(), &'static str> {
        if !self.settings.has_pro() {
            return Err(modes::NEED_PRO);
        }
        let before = self.settings.clone();
        let mut settings = before.clone();
        let id = modes::put(&mut settings.modes, mode)?;
        self.update_settings(settings)?;
        self.register_modes();
        if self.desktop.shortcut_limit().is_none()
            && !self.mode_hotkeys.iter().any(|(mode, _)| *mode == id)
        {
            self.update_settings(before)?;
            self.register_modes();
            return Err("Another app uses that shortcut. Choose a different one.");
        }
        self.refresh_dashboard();
        self.notice("Mode saved.", false);
        Ok(())
    }

    pub(super) fn delete_mode(&mut self, id: u32) -> Result<(), &'static str> {
        let mut settings: Settings = self.settings.clone();
        settings.modes.retain(|mode| mode.id != id);
        self.update_settings(settings)?;
        self.register_modes();
        self.refresh_dashboard();
        self.notice("Mode deleted.", false);
        Ok(())
    }
}
