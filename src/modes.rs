//! Modes: shortcuts that each dictate with their own instructions and output language.
//! Part of Hanasu Pro.

use crate::assist;
use serde::{Deserialize, Serialize};

pub const NEED_PRO: &str = "Your modes need Hanasu Pro. Open Hanasu Pro in the sidebar.";
pub const NEED_BACKEND: &str = "Modes need a cleanup model. Set one up in Styles.";
const LIMIT: usize = 10;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct VoiceMode {
    /// Chosen by `put`. The dashboard leaves it out for a new mode.
    #[serde(default)]
    pub id: u32,
    pub name: String,
    pub shortcut: String,
    /// What to do with the words, such as "Write it as a short email."
    #[serde(default)]
    pub instructions: String,
    /// Write in this language, a `LANGUAGES` code. `None` keeps the language spoken.
    #[serde(default)]
    pub language: Option<String>,
}

impl VoiceMode {
    fn normalized(mut self) -> Result<Self, &'static str> {
        for text in [&mut self.name, &mut self.shortcut, &mut self.instructions] {
            *text = text.trim().into();
        }
        if self.name.is_empty()
            || self.name.chars().count() > 40
            || self.name.chars().any(char::is_control)
        {
            return Err("Enter a name of up to 40 characters.");
        }
        if self.shortcut.is_empty() {
            return Err("Choose a shortcut for this mode.");
        }
        if self.instructions.len() > 10_000 || self.instructions.contains('\0') {
            return Err("Enter instructions of up to 10,000 bytes.");
        }
        if self
            .language
            .as_deref()
            .is_some_and(|code| assist::language_name(code).is_none())
        {
            return Err("Choose one of the listed languages to write in.");
        }
        if self.instructions.is_empty() && self.language.is_none() {
            return Err("Say what this mode should do, or choose an output language.");
        }
        Ok(self)
    }
}

/// Replaces the mode with the same id, or adds a new one when the id is 0. Returns its id.
pub fn put(modes: &mut Vec<VoiceMode>, mode: VoiceMode) -> Result<u32, &'static str> {
    let mut mode = mode.normalized()?;
    if mode.id != 0 {
        let saved = modes
            .iter_mut()
            .find(|saved| saved.id == mode.id)
            .ok_or("That mode was deleted.")?;
        *saved = mode;
        return Ok(saved.id);
    }
    if modes.len() >= LIMIT {
        return Err("You can save up to 10 modes.");
    }
    mode.id = modes.iter().map(|mode| mode.id).max().unwrap_or(0) + 1;
    let id = mode.id;
    modes.push(mode);
    Ok(id)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mode(name: &str) -> VoiceMode {
        VoiceMode {
            id: 0,
            name: name.into(),
            shortcut: "Ctrl+Alt+E".into(),
            instructions: " Write it as an email. ".into(),
            language: None,
        }
    }

    #[test]
    fn modes_are_added_changed_and_limited() {
        let mut modes = Vec::new();
        assert_eq!(put(&mut modes, mode(" Email ")), Ok(1));
        assert_eq!(put(&mut modes, mode("Chat")), Ok(2));
        assert_eq!(modes[0].name, "Email");
        assert_eq!(modes[0].instructions, "Write it as an email.");

        let changed = VoiceMode {
            id: 1,
            ..mode("Letter")
        };
        assert_eq!(put(&mut modes, changed), Ok(1));
        assert_eq!((modes.len(), modes[0].name.as_str()), (2, "Letter"));
        let deleted = VoiceMode {
            id: 9,
            ..mode("Gone")
        };
        assert!(put(&mut modes, deleted).is_err());

        while modes.len() < LIMIT {
            put(&mut modes, mode("More")).unwrap();
        }
        assert!(put(&mut modes, mode("One too many")).is_err());
    }

    #[test]
    fn a_mode_needs_a_name_a_shortcut_and_something_to_do() {
        let add = |mode| put(&mut Vec::new(), mode);
        assert!(add(mode("")).is_err());
        assert!(add(mode(&"x".repeat(41))).is_err());
        let blank = |mode: VoiceMode| VoiceMode {
            instructions: String::new(),
            ..mode
        };
        assert!(add(blank(mode("Nothing"))).is_err());
        let translate = VoiceMode {
            language: Some("en".into()),
            ..blank(mode("English"))
        };
        assert!(add(translate.clone()).is_ok());
        assert!(
            add(VoiceMode {
                language: Some("xx".into()),
                ..translate.clone()
            })
            .is_err()
        );
        assert!(
            add(VoiceMode {
                shortcut: " ".into(),
                ..translate
            })
            .is_err()
        );
    }
}
