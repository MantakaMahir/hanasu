//! Notes and file transcription, run from the app's one event loop.

use super::{App, Event, JobDestination, Phase, Transcript};
use crate::library::Style;
use crate::media::{self, FileJob, FileTranscript, Update};
use crate::notes::{Draft, FileDestination, Notes};
use crate::workspace::{self, Command, Format};
use global_hotkey::hotkey::HotKey;
use serde::Serialize;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;

const MISSING_NOTE: &str = "That note no longer exists.";
/// Finished files stay listed for export until there are this many.
const KEEP_FINISHED: usize = 50;

#[derive(Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
enum FileState {
    Queued,
    Working,
    Done,
    Failed,
    Cancelled,
}

#[derive(Serialize)]
struct FileItem {
    id: u64,
    name: String,
    state: FileState,
    done_ms: u64,
    total_ms: Option<u64>,
    message: &'static str,
    destination: FileDestination,
    note: Option<u64>,
    entry: Option<u64>,
    #[serde(skip)]
    cancel: Arc<AtomicBool>,
}

impl FileItem {
    fn active(&self) -> bool {
        matches!(self.state, FileState::Queued | FileState::Working)
    }
}

pub(super) struct Workspace {
    notes: Notes,
    error: Option<&'static str>,
    draft: Draft,
    query: String,
    editor_focused: bool,
    /// The next dictation goes into the open note, because it started from the note's button.
    pub(super) dictating: bool,
    hotkey: Option<HotKey>,
    files: Vec<FileItem>,
    next_file: u64,
    jobs: Option<Sender<FileJob>>,
}

impl Workspace {
    pub(super) fn load(data_dir: &Path) -> Self {
        let notes = Notes::load(data_dir);
        Self {
            error: notes.as_ref().err().copied(),
            notes: notes.unwrap_or_default(),
            draft: Draft::default(),
            query: String::new(),
            editor_focused: false,
            dictating: false,
            hotkey: None,
            files: Vec::new(),
            next_file: 0,
            jobs: None,
        }
    }
}

impl App {
    pub(super) fn workspace_command(&mut self, command: Command) -> Result<(), &'static str> {
        match command {
            Command::ListNotes { query } => {
                if query.len() > 512 {
                    return Err("The search is too long.");
                }
                self.workspace.query = query;
                self.send_notes();
            }
            Command::OpenNote { id } => {
                let note = self.workspace.notes.get(id).ok_or(MISSING_NOTE)?;
                self.dashboard.event("note", note);
            }
            Command::NewNote => {
                self.notes_ready()?;
                let id = self.workspace.notes.create(String::new(), 0)?;
                self.save_notes()?;
                self.send_notes();
                if let Some(note) = self.workspace.notes.get(id) {
                    self.dashboard.event("note", note);
                }
            }
            Command::SaveNote {
                id,
                revision,
                part,
                parts,
                text,
            } => {
                self.notes_ready()?;
                let Some(text) = self.workspace.draft.add(id, revision, part, parts, text)? else {
                    return Ok(());
                };
                if self.workspace.notes.update(id, text)? {
                    self.save_notes()?;
                    self.send_notes();
                }
                self.dashboard.event(
                    "note_saved",
                    serde_json::json!({"id": id, "revision": revision}),
                );
            }
            Command::PinNote { id } => {
                self.notes_ready()?;
                self.workspace.notes.toggle_pin(id)?;
                self.save_notes()?;
                self.send_notes();
            }
            Command::DeleteNote { id } => {
                self.notes_ready()?;
                self.workspace.notes.delete(id);
                self.save_notes()?;
                self.send_notes();
                self.notice("Note deleted.", false);
            }
            Command::ExportNote { id, format } => {
                let note = self.workspace.notes.get(id).ok_or(MISSING_NOTE)?;
                let name = workspace::file_name(&note.title(), "Note", format);
                let text = workspace::export(&note.text, note.audio_ms, format, true);
                self.export(&name, format, &text)?;
            }
            Command::ExportEntry { id, format } => {
                let entry = self
                    .library
                    .history
                    .iter()
                    .find(|entry| entry.id == id)
                    .ok_or("That dictation is no longer in History.")?;
                let day = entry.created_at.get(..10).unwrap_or_default();
                let name = workspace::file_name(&format!("Transcript {day}"), "Transcript", format);
                let text = workspace::export(&entry.text, entry.audio_ms, format, false);
                self.export(&name, format, &text)?;
            }
            Command::NoteFocus { active } => self.workspace.editor_focused = active,
            Command::DictateNote => {
                let starting = matches!(self.phase, Phase::Idle);
                if starting {
                    self.workspace.dictating = true;
                }
                if let Err(error) = self.toggle_recording() {
                    if starting {
                        self.workspace.dictating = false;
                    }
                    return Err(error);
                }
            }
            Command::SaveNotesShortcut { shortcut } => self.save_notes_shortcut(shortcut)?,
            Command::CancelFile { id } => {
                if let Some(item) = self.workspace.files.iter_mut().find(|item| item.id == id) {
                    item.cancel.store(true, Ordering::Relaxed);
                    if item.state == FileState::Working {
                        item.message = "Cancelling…";
                    }
                }
                self.send_files(false);
            }
            Command::RemoveFile { id } => {
                self.workspace
                    .files
                    .retain(|item| item.id != id || item.active());
                self.send_files(false);
            }
            Command::ClearFiles => {
                self.workspace.files.retain(FileItem::active);
                self.send_files(false);
            }
            Command::SetFileDestination { destination } => {
                self.notes_ready()?;
                self.workspace.notes.file_destination = destination;
                self.save_notes()?;
                self.send_files(false);
            }
            Command::DropFiles(paths) => self.queue_files(paths)?,
        }
        Ok(())
    }

    /// Sends notes and the file queue, when the dashboard loads.
    pub(super) fn refresh_workspace(&mut self) {
        self.send_notes();
        self.send_files(false);
    }

    fn notes_ready(&self) -> Result<(), &'static str> {
        self.workspace.error.map_or(Ok(()), Err)
    }

    fn save_notes(&self) -> Result<(), &'static str> {
        self.workspace.notes.save(&self.data_dir)
    }

    fn send_notes(&self) {
        self.dashboard.event(
            "notes",
            serde_json::json!({
                "query": self.workspace.query,
                "rows": self.workspace.notes.rows(&self.workspace.query),
                "error": self.workspace.error,
                "shortcut_ready": self.workspace.hotkey.is_some(),
            }),
        );
    }

    fn send_files(&self, added: bool) {
        self.dashboard.event(
            "files",
            serde_json::json!({
                "items": self.workspace.files,
                "destination": self.workspace.notes.file_destination,
                "added": added,
            }),
        );
    }

    fn export(&mut self, name: &str, format: Format, text: &str) -> Result<(), &'static str> {
        if !matches!(self.phase, Phase::Idle) {
            return Err("Wait for the current dictation to finish before exporting.");
        }
        let Some(path) = self
            .dashboard
            .pick_save(name, format.label(), format.extension())?
        else {
            return Ok(());
        };
        std::fs::write(&path, text)
            .map_err(|_| "Couldn't save the export. Choose another folder.")?;
        let saved = path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        self.notice(&format!("Exported {saved}."), false);
        Ok(())
    }

    /// Hands a finished dictation to the open note, if the note asked for it.
    pub(super) fn insert_into_note(&mut self, text: &str) -> bool {
        let wanted = std::mem::take(&mut self.workspace.dictating)
            || (self.workspace.editor_focused
                && self.dashboard_ready
                && self.dashboard.is_active());
        if wanted {
            self.dashboard.event("note_insert", text);
        }
        wanted
    }

    pub(super) fn register_notes_shortcut(&mut self) {
        if self.desktop.shortcut_limit().is_some() {
            return;
        }
        if let Ok(Some(key)) = self.settings.notes_hotkey()
            && !self.registered.contains(&Some(key))
            && self.desktop.register(key).is_ok()
        {
            self.workspace.hotkey = Some(key);
        }
    }

    /// Opens Notes when its shortcut is pressed.
    pub(super) fn notes_shortcut_pressed(&mut self, id: u32) -> bool {
        if !self.workspace.hotkey.is_some_and(|key| key.id() == id) {
            return false;
        }
        self.dashboard.show();
        self.dashboard
            .event("open_notes", self.workspace.notes.latest());
        true
    }

    /// Frees the notes shortcut while a shortcut field records keys.
    pub(super) fn notes_capture(&mut self, active: bool) {
        let Some(key) = self.workspace.hotkey else {
            return;
        };
        if active {
            self.desktop.unregister(key);
        } else if self.desktop.register(key).is_err() {
            self.workspace.hotkey = None;
            self.send_notes();
        }
    }

    fn save_notes_shortcut(&mut self, shortcut: String) -> Result<(), &'static str> {
        if let Some(limit) = self.desktop.shortcut_limit() {
            return Err(limit);
        }
        let mut settings = self.settings.clone();
        settings.notes_shortcut = shortcut.trim().into();
        let key = settings.notes_hotkey()?;
        let taken = settings.hotkeys()?.contains(&key) || settings.cancel_hotkey()? == key;
        if key.is_some() && taken {
            return Err("Dictation already uses that shortcut. Choose another one for Notes.");
        }
        let previous = self.workspace.hotkey.take();
        if let Some(previous) = previous {
            self.desktop.unregister(previous);
        }
        let restore = |app: &mut Self| {
            if let Some(previous) = previous
                && app.desktop.register(previous).is_ok()
            {
                app.workspace.hotkey = Some(previous);
            }
        };
        if let Some(key) = key
            && let Err(error) = self.desktop.register(key)
        {
            restore(self);
            return Err(error);
        }
        if let Err(error) = settings.save() {
            if let Some(key) = key {
                self.desktop.unregister(key);
            }
            restore(self);
            return Err(error);
        }
        self.settings = settings;
        self.workspace.hotkey = key;
        self.refresh_dashboard();
        self.send_notes();
        self.notice(
            if key.is_some() {
                "Notes shortcut saved."
            } else {
                "Notes shortcut removed."
            },
            false,
        );
        Ok(())
    }

    /// The file picker behind History's transcribe button.
    pub(super) fn pick_files(&mut self) -> Result<(), &'static str> {
        if !matches!(self.phase, Phase::Idle) {
            return Err("Wait for the current dictation to finish before choosing files.");
        }
        self.transcription_source()?;
        self.phase = Phase::ChoosingFile;
        let paths = self.dashboard.pick_media();
        self.phase = Phase::Idle;
        self.queue_files(paths?)
    }

    fn queue_files(&mut self, paths: Vec<PathBuf>) -> Result<(), &'static str> {
        let paths: Vec<PathBuf> = paths.into_iter().filter(|path| path.is_file()).collect();
        if paths.is_empty() {
            return Ok(());
        }
        if paths.len() > 100 {
            return Err("Add up to 100 files at a time.");
        }
        let jobs = match &self.workspace.jobs {
            Some(jobs) => jobs.clone(),
            None => {
                let waker = self.waker.clone();
                let jobs = media::spawn(move |update| waker.post(Event::Workspace(update)))?;
                self.workspace.jobs = Some(jobs.clone());
                jobs
            }
        };
        let destination = self.workspace.notes.file_destination;
        for path in paths {
            let source = self.transcription_source()?;
            self.workspace.next_file += 1;
            let id = self.workspace.next_file;
            let cancel = Arc::new(AtomicBool::new(false));
            let name = path
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_else(|| "Audio file".into());
            jobs.send(FileJob {
                id,
                path,
                source,
                dictionary: self.library.dictionary.clone(),
                languages: self.settings.dictation.languages.clone(),
                cancel: Arc::clone(&cancel),
            })
            .map_err(|_| "File transcription stopped. Restart Hanasu.")?;
            self.workspace.files.push(FileItem {
                id,
                name,
                state: FileState::Queued,
                done_ms: 0,
                total_ms: None,
                message: "",
                destination,
                note: None,
                entry: None,
                cancel,
            });
        }
        let mut finished = self
            .workspace
            .files
            .iter()
            .filter(|item| !item.active())
            .count();
        self.workspace.files.retain(|item| {
            let drop = finished > KEEP_FINISHED && !item.active();
            finished -= usize::from(drop);
            !drop
        });
        self.send_files(true);
        Ok(())
    }

    pub(super) fn workspace_event(&mut self, update: Update) {
        match update {
            Update::Started { id, total_ms } => {
                if let Some(item) = self.file(id) {
                    item.state = FileState::Working;
                    item.total_ms = total_ms;
                }
            }
            Update::Progress { id, done_ms } => {
                if let Some(item) = self.file(id) {
                    item.done_ms = done_ms;
                }
            }
            Update::Finished { id, result } => self.finish_file(id, result),
        }
        self.send_files(false);
    }

    fn file(&mut self, id: u64) -> Option<&mut FileItem> {
        self.workspace.files.iter_mut().find(|item| item.id == id)
    }

    fn finish_file(&mut self, id: u64, result: Result<FileTranscript, &'static str>) {
        let Some(item) = self.file(id) else {
            return;
        };
        let name = item.name.clone();
        let destination = item.destination;
        let transcript = match result {
            Err(media::CANCELLED) => {
                item.state = FileState::Cancelled;
                item.message = "Cancelled.";
                return;
            }
            Err(error) => {
                item.state = FileState::Failed;
                item.message = error;
                self.log(error);
                self.notice(&format!("Couldn't transcribe {name}. {error}"), true);
                return;
            }
            Ok(transcript) if transcript.segments.is_empty() => {
                item.state = FileState::Failed;
                item.message = "No speech was found in this file.";
                return;
            }
            Ok(transcript) => transcript,
        };
        let body = workspace::transcript_text(&transcript.segments);
        let saved = match destination {
            FileDestination::Notes => self.notes_ready().and_then(|()| {
                let note = self
                    .workspace
                    .notes
                    .create(format!("# {name}\n\n{body}"), transcript.audio_ms)?;
                self.save_notes()?;
                self.send_notes();
                Ok((Some(note), None))
            }),
            FileDestination::History => self
                .store_transcript(
                    Transcript {
                        text: body,
                        html: None,
                        audio_ms: transcript.audio_ms,
                        style: Style::Verbatim,
                        wav: None,
                    },
                    JobDestination::Import,
                )
                .map(|()| (None, self.library.history.first().map(|entry| entry.id))),
        };
        let Some(item) = self.file(id) else {
            return;
        };
        match saved {
            Ok((note, entry)) => {
                item.state = FileState::Done;
                item.done_ms = transcript.audio_ms;
                item.note = note;
                item.entry = entry;
                let place = if note.is_some() { "Notes" } else { "History" };
                self.notice(
                    &format!("{name} is transcribed and saved to {place}."),
                    false,
                );
            }
            Err(error) => {
                item.state = FileState::Failed;
                item.message = error;
                self.notice(error, true);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::dashboard::Command;

    #[test]
    fn dashboard_commands_fall_back_to_notes_and_files() {
        let parse = |json: &str| serde_json::from_str::<Command>(json).unwrap();
        assert!(matches!(parse(r#"{"type":"ready"}"#), Command::Ready));
        assert!(matches!(
            parse(r#"{"type":"copy","id":4}"#),
            Command::Copy { id: 4 }
        ));
        assert!(matches!(
            parse(r#"{"type":"list_notes","query":"plan"}"#),
            Command::Workspace(crate::workspace::Command::ListNotes { .. })
        ));
        assert!(matches!(
            parse(r#"{"type":"export_note","id":2,"format":"srt"}"#),
            Command::Workspace(crate::workspace::Command::ExportNote {
                id: 2,
                format: crate::workspace::Format::Srt
            })
        ));
        assert!(serde_json::from_str::<Command>(r#"{"type":"drop_files"}"#).is_err());
        assert!(serde_json::from_str::<Command>(r#"{"type":"unknown"}"#).is_err());
    }
}
