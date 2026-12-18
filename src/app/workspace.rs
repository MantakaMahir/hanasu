//! File transcription, run from the app's one event loop.

use super::{App, Event, JobDestination, Phase, Transcript};
use crate::library::Style;
use crate::media::{self, FileJob, FileTranscript, Update};
use crate::workspace::{self, Command, Format};
use serde::Serialize;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;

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
    entry: Option<u64>,
    #[serde(skip)]
    cancel: Arc<AtomicBool>,
}

impl FileItem {
    fn active(&self) -> bool {
        matches!(self.state, FileState::Queued | FileState::Working)
    }
}

#[derive(Default)]
pub(super) struct Workspace {
    files: Vec<FileItem>,
    next_file: u64,
    jobs: Option<Sender<FileJob>>,
}

impl App {
    pub(super) fn workspace_command(&mut self, command: Command) -> Result<(), &'static str> {
        match command {
            Command::ExportEntry { id, format } => {
                let entry = self
                    .library
                    .history
                    .iter()
                    .find(|entry| entry.id == id)
                    .ok_or("That dictation is no longer in History.")?;
                let day = entry.created_at.get(..10).unwrap_or_default();
                let name = workspace::file_name(&format!("Transcript {day}"), "Transcript", format);
                let text = workspace::export(&entry.text, entry.audio_ms, format);
                self.export(&name, format, &text)?;
            }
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
            Command::DropFiles(paths) => self.queue_files(paths)?,
        }
        Ok(())
    }

    /// Sends the file queue, when the dashboard loads.
    pub(super) fn refresh_workspace(&mut self) {
        self.send_files(false);
    }

    fn send_files(&self, added: bool) {
        self.dashboard.event(
            "files",
            serde_json::json!({
                "items": self.workspace.files,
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
        let saved = self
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
            .map(|()| self.library.history.first().map(|entry| entry.id));
        let Some(item) = self.file(id) else {
            return;
        };
        match saved {
            Ok(entry) => {
                item.state = FileState::Done;
                item.done_ms = transcript.audio_ms;
                item.entry = entry;
                self.notice(&format!("{name} is transcribed and saved to History."), false);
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
    fn dashboard_commands_fall_back_to_files() {
        let parse = |json: &str| serde_json::from_str::<Command>(json).unwrap();
        assert!(matches!(parse(r#"{"type":"ready"}"#), Command::Ready));
        assert!(matches!(
            parse(r#"{"type":"copy","id":4}"#),
            Command::Copy { id: 4 }
        ));
        assert!(matches!(
            parse(r#"{"type":"export_entry","id":2,"format":"srt"}"#),
            Command::Workspace(crate::workspace::Command::ExportEntry {
                id: 2,
                format: crate::workspace::Format::Srt
            })
        ));
        assert!(serde_json::from_str::<Command>(r#"{"type":"drop_files"}"#).is_err());
        assert!(serde_json::from_str::<Command>(r#"{"type":"unknown"}"#).is_err());
    }
}
