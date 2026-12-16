//! Notes kept on this computer, in `notes.json` beside the dictation library.

use serde::{Deserialize, Serialize};
use std::fs;
use std::path::Path;
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

/// About 30 hours of transcript; keeps one note from filling the disk or the window.
pub const MAX_NOTE_BYTES: usize = 4 * 1024 * 1024;
const MAX_PARTS: u32 = 2_000;
const MAX_NOTES: usize = 5_000;
const SAVE_ERROR: &str = "Hanasu couldn't save your notes. Check that there is free disk space.";

#[derive(Clone, Serialize, Deserialize)]
pub struct Note {
    pub id: u64,
    pub text: String,
    #[serde(default)]
    pub pinned: bool,
    pub created_at: String,
    pub updated_at: String,
    /// Length of the transcribed file, for subtitle timing. Zero for typed notes.
    #[serde(default)]
    pub audio_ms: u64,
}

impl Note {
    /// The first line, without Markdown heading marks.
    pub fn title(&self) -> String {
        title(&self.text)
    }
}

/// Where a transcribed file is saved.
#[derive(Clone, Copy, Default, Deserialize, Serialize, PartialEq, Eq, Debug)]
#[serde(rename_all = "snake_case")]
pub enum FileDestination {
    #[default]
    Notes,
    History,
}

#[derive(Default, Deserialize, Serialize)]
#[serde(default)]
pub struct Notes {
    notes: Vec<Note>,
    next_id: u64,
    pub file_destination: FileDestination,
}

#[derive(Serialize)]
pub struct NoteRow<'a> {
    id: u64,
    title: String,
    preview: String,
    pinned: bool,
    updated_at: &'a str,
    words: usize,
}

/// Whole seconds, so the saved times sort as text.
fn now() -> String {
    let now = OffsetDateTime::now_utc();
    now.replace_nanosecond(0)
        .unwrap_or(now)
        .format(&Rfc3339)
        .unwrap_or_default()
}

pub fn title(text: &str) -> String {
    text.lines()
        .map(|line| line.trim().trim_start_matches('#').trim())
        .find(|line| !line.is_empty())
        .unwrap_or_default()
        .chars()
        .take(120)
        .collect()
}

impl Notes {
    pub fn load(root: &Path) -> Result<Self, &'static str> {
        match fs::read(root.join("notes.json")) {
            Ok(data) => {
                serde_json::from_slice(&data).map_err(|_| "Hanasu couldn't read its notes file.")
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(_) => Err("Hanasu couldn't open its notes file."),
        }
    }

    pub fn save(&self, root: &Path) -> Result<(), &'static str> {
        fs::create_dir_all(root).map_err(|_| SAVE_ERROR)?;
        let mut file = tempfile::NamedTempFile::new_in(root).map_err(|_| SAVE_ERROR)?;
        serde_json::to_writer(&mut file, self).map_err(|_| SAVE_ERROR)?;
        file.as_file().sync_all().map_err(|_| SAVE_ERROR)?;
        file.persist(root.join("notes.json"))
            .map_err(|_| SAVE_ERROR)?;
        Ok(())
    }

    pub fn create(&mut self, text: String, audio_ms: u64) -> Result<u64, &'static str> {
        if self.notes.len() >= MAX_NOTES {
            return Err("You can keep up to 5,000 notes. Delete some to make room.");
        }
        check_text(&text)?;
        self.next_id += 1;
        let created_at = now();
        self.notes.push(Note {
            id: self.next_id,
            text,
            pinned: false,
            updated_at: created_at.clone(),
            created_at,
            audio_ms,
        });
        Ok(self.next_id)
    }

    pub fn get(&self, id: u64) -> Option<&Note> {
        self.notes.iter().find(|note| note.id == id)
    }

    fn get_mut(&mut self, id: u64) -> Result<&mut Note, &'static str> {
        self.notes
            .iter_mut()
            .find(|note| note.id == id)
            .ok_or("That note no longer exists.")
    }

    /// Replaces the text. Returns `false` when nothing changed.
    pub fn update(&mut self, id: u64, text: String) -> Result<bool, &'static str> {
        check_text(&text)?;
        let note = self.get_mut(id)?;
        if note.text == text {
            return Ok(false);
        }
        note.text = text;
        note.updated_at = now();
        Ok(true)
    }

    pub fn toggle_pin(&mut self, id: u64) -> Result<(), &'static str> {
        let note = self.get_mut(id)?;
        note.pinned = !note.pinned;
        Ok(())
    }

    pub fn delete(&mut self, id: u64) {
        self.notes.retain(|note| note.id != id);
    }

    /// Pinned notes first, then the most recently changed, filtered by a search.
    pub fn rows(&self, query: &str) -> Vec<NoteRow<'_>> {
        let query = query.trim().to_lowercase();
        let mut notes: Vec<&Note> = self
            .notes
            .iter()
            .filter(|note| query.is_empty() || note.text.to_lowercase().contains(&query))
            .collect();
        notes.sort_by(|a, b| {
            b.pinned
                .cmp(&a.pinned)
                .then_with(|| b.updated_at.cmp(&a.updated_at))
                .then_with(|| b.id.cmp(&a.id))
        });
        notes
            .into_iter()
            .map(|note| {
                let title = note.title();
                let preview = note
                    .text
                    .lines()
                    .map(str::trim)
                    .filter(|line| !line.is_empty())
                    .skip(usize::from(!title.is_empty()))
                    .collect::<Vec<_>>()
                    .join(" ")
                    .chars()
                    .take(160)
                    .collect();
                NoteRow {
                    id: note.id,
                    title,
                    preview,
                    pinned: note.pinned,
                    updated_at: &note.updated_at,
                    words: note.text.split_whitespace().count(),
                }
            })
            .collect()
    }

    /// The note changed most recently, which the notes shortcut opens.
    pub fn latest(&self) -> Option<u64> {
        self.notes
            .iter()
            .max_by(|a, b| a.updated_at.cmp(&b.updated_at).then(a.id.cmp(&b.id)))
            .map(|note| note.id)
    }
}

fn check_text(text: &str) -> Result<(), &'static str> {
    if text.len() > MAX_NOTE_BYTES {
        return Err("This note is too long to save. Split it into smaller notes.");
    }
    if text.contains('\0') {
        return Err("This note contains characters Hanasu can't save.");
    }
    Ok(())
}

/// Puts a note back together from the parts the dashboard sends.
#[derive(Default)]
pub struct Draft {
    id: u64,
    revision: u64,
    parts: u32,
    text: String,
    received: u32,
}

impl Draft {
    /// Adds one part and returns the whole text once every part has arrived.
    pub fn add(
        &mut self,
        id: u64,
        revision: u64,
        part: u32,
        parts: u32,
        text: String,
    ) -> Result<Option<String>, &'static str> {
        if parts == 0 || parts > MAX_PARTS || part >= parts {
            return Err("This note is too long to save. Split it into smaller notes.");
        }
        if part == 0 {
            *self = Self {
                id,
                revision,
                parts,
                text: String::new(),
                received: 0,
            };
        } else if self.id != id
            || self.revision != revision
            || self.parts != parts
            || self.received != part
        {
            // A part of an older save; the newer save resends everything.
            return Ok(None);
        }
        if self.text.len() + text.len() > MAX_NOTE_BYTES {
            *self = Self::default();
            return Err("This note is too long to save. Split it into smaller notes.");
        }
        self.text.push_str(&text);
        self.received += 1;
        if self.received < self.parts {
            return Ok(None);
        }
        let text = std::mem::take(&mut self.text);
        *self = Self::default();
        Ok(Some(text))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saves_notes_and_lists_pinned_then_recent() {
        let dir = tempfile::tempdir().unwrap();
        let mut notes = Notes::default();
        let first = notes.create("# Groceries\nরসুন and milk".into(), 0).unwrap();
        let second = notes.create("Call Nabila".into(), 0).unwrap();
        notes.save(dir.path()).unwrap();
        let mut notes = Notes::load(dir.path()).unwrap();
        let rows = notes.rows("");
        assert_eq!(rows[0].id, second);
        notes.toggle_pin(first).unwrap();
        let rows = notes.rows("");
        assert_eq!(rows[0].title, "Groceries");
        assert_eq!(rows[0].preview, "রসুন and milk");
        assert!(rows[0].pinned);
        assert_eq!(notes.rows("NABILA").len(), 1);
        assert_eq!(notes.rows("missing").len(), 0);
        assert!(!notes.update(second, "Call Nabila".into()).unwrap());
        assert!(notes.update(second, "Call Nabila today".into()).unwrap());
        notes.delete(first);
        assert!(notes.get(first).is_none());
        assert_eq!(notes.latest(), Some(second));
    }

    #[test]
    fn missing_file_is_an_empty_list() {
        let dir = tempfile::tempdir().unwrap();
        let notes = Notes::load(dir.path()).unwrap();
        assert!(notes.rows("").is_empty());
        assert_eq!(notes.file_destination, FileDestination::Notes);
    }

    #[test]
    fn drafts_join_parts_in_order_and_drop_stale_saves() {
        let mut draft = Draft::default();
        assert_eq!(draft.add(1, 1, 0, 2, "Hello ".into()), Ok(None));
        assert_eq!(
            draft.add(1, 1, 1, 2, "world".into()),
            Ok(Some("Hello world".into()))
        );
        assert_eq!(draft.add(1, 2, 0, 3, "a".into()), Ok(None));
        // A newer save starts over; the older one's late part is ignored.
        assert_eq!(
            draft.add(1, 3, 0, 1, "fresh".into()),
            Ok(Some("fresh".into()))
        );
        assert_eq!(draft.add(1, 2, 1, 3, "b".into()), Ok(None));
        assert!(draft.add(1, 4, 2, 2, "x".into()).is_err());
    }

    #[test]
    fn titles_skip_blank_lines_and_heading_marks() {
        assert_eq!(title("\n\n## Plan  \nbody"), "Plan");
        assert_eq!(title(""), "");
    }
}
