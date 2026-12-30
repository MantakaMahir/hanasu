//! The Meetings view: recording, live transcription, speakers, summaries, and questions.
//! Background threads report back as `Event::Meeting`, like every other worker.

use super::{App, Event, Phase, platform};
use crate::audio::Playback;
use crate::media::MediaReader;
use crate::meetings::store::{self, Meeting, Status};
use crate::meetings::{
    self, Config, Request, assist, capture, chats, export, folders, speakers, transcribe, wav,
};
use crate::settings::{Provider, optional_shortcut};
use crate::transcription::{Source, TextBackend, TranscriptionClient};
use global_hotkey::hotkey::HotKey;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// Audio played from a transcript line, at most.
const PLAY_WINDOW_MS: u64 = 5 * 60 * 1000;
/// How long a call app must be off the microphone, and everyone quiet, before Hanasu stops.
#[cfg(windows)]
const CALL_POLL: Duration = Duration::from_secs(3);
const CALL_GONE: Duration = Duration::from_secs(4);
const CALL_QUIET: Duration = Duration::from_secs(60);
/// Levels above this, in thousandths, count as someone talking.
const QUIET_LEVEL: u32 = 20;
const NOT_FOUND: &str = "That meeting is no longer on this computer.";

pub(super) enum Update {
    Recorder {
        id: u64,
        report: capture::Report,
    },
    Lines {
        id: u64,
        lines: Vec<store::Line>,
        transcribed_ms: [u64; 2],
    },
    Transcribed {
        id: u64,
        result: Result<(), &'static str>,
    },
    Speakers {
        id: u64,
        /// Whether they share the microphone instead of being on a call.
        room: bool,
        result: Result<Vec<speakers::Turn>, &'static str>,
    },
    Summary {
        id: u64,
        /// The summary and a title for it.
        result: Result<(String, Option<String>), &'static str>,
    },
    /// A call started or ended in another app.
    #[cfg(windows)]
    Call(Option<&'static str>),
    ChatAnswer {
        chat: u64,
        question: String,
        result: Result<String, &'static str>,
    },
    /// A file became a meeting track of this many milliseconds.
    Imported {
        id: u64,
        result: Result<u64, &'static str>,
    },
    /// What a call app showed while a meeting recorded.
    #[cfg(windows)]
    Names {
        id: u64,
        timeline: meetings::callnames::Timeline,
    },
    ModelProgress(u64),
    ModelDownloaded(Result<(), &'static str>),
}

struct Recording {
    id: u64,
    shared: Arc<capture::Shared>,
    thread: Option<JoinHandle<()>>,
    /// Adds to a meeting that was recorded before.
    continued: bool,
    /// Whether this recording covers a call, and since when that call has been over.
    on_call: bool,
    call_ended: Option<Instant>,
    last_sound: Instant,
    /// Stops the thread that reads names from the call app.
    #[cfg(windows)]
    names: Option<Arc<AtomicBool>>,
}

pub(super) struct Meetings {
    config: Config,
    list: Vec<Meeting>,
    trash: Vec<Meeting>,
    folders: Vec<folders::Folder>,
    recording: Option<Recording>,
    /// Cancel flags of running transcriptions and speaker separations.
    transcribing: HashMap<u64, Arc<AtomicBool>>,
    separating: HashMap<u64, Arc<AtomicBool>>,
    /// New transcripts of meetings that keep the old one until these are complete.
    retakes: HashMap<u64, (Vec<store::Line>, [u64; 2])>,
    /// Meetings that grew since their summary was written.
    outdated: HashSet<u64>,
    /// Meetings deleted for good while a thread was still reading their files.
    deleted: HashSet<u64>,
    thinking: bool,
    chats: Vec<chats::Chat>,
    /// The chat and question being answered.
    asking: Option<(u64, String)>,
    notes_draft: Draft,
    summary_draft: Draft,
    hotkey: Option<HotKey>,
    /// The meeting whose summary is being written.
    summarizing: Option<u64>,
    /// The call going on in another app.
    call: Option<&'static str>,
    /// Read by the thread that watches for calls.
    watching_calls: Arc<AtomicBool>,
    model_download: Option<(u64, Arc<AtomicBool>)>,
    open: Option<u64>,
}

impl Meetings {
    /// Loads saved meetings and settles any that Hanasu left unfinished when it closed.
    pub(super) fn load(data_dir: &std::path::Path) -> Self {
        let mut list = store::load_all(data_dir);
        for meeting in &mut list {
            if !matches!(meeting.status, Status::Recording | Status::Transcribing) {
                continue;
            }
            if meeting.status == Status::Recording {
                let mut frames = 0;
                for index in 0..2 {
                    let path = store::track(data_dir, meeting.id, index);
                    if path.is_file() {
                        frames = frames.max(wav::repair(&path).unwrap_or(0));
                    }
                }
                meeting.duration_ms = frames / wav::PER_MS;
                meeting.note = Some("Hanasu closed while this meeting was recording. The audio up to that moment is saved.".into());
            } else if meeting.uploaded && meeting.duration_ms == 0 {
                meeting.problem = Some("Hanasu closed before it finished reading this file. Delete this meeting and upload the file again.".into());
            }
            meeting.status = Status::Incomplete;
            let _ = store::save(data_dir, meeting);
        }
        let config = Config::load(data_dir);
        Self {
            watching_calls: Arc::new(AtomicBool::new(config.watch_calls)),
            config,
            list,
            trash: store::load_trash(data_dir, store::now_ms()),
            folders: folders::load(data_dir),
            recording: None,
            transcribing: HashMap::new(),
            separating: HashMap::new(),
            retakes: HashMap::new(),
            outdated: HashSet::new(),
            deleted: HashSet::new(),
            thinking: false,
            chats: chats::load(data_dir),
            asking: None,
            notes_draft: Default::default(),
            summary_draft: Default::default(),
            hotkey: None,
            summarizing: None,
            call: None,
            model_download: None,
            open: None,
        }
    }

    pub(super) fn is_recording(&self) -> bool {
        self.recording.is_some()
    }

    fn records(&self, id: u64) -> bool {
        self.recording
            .as_ref()
            .is_some_and(|recording| recording.id == id)
    }
}

impl Drop for Meetings {
    /// Finishes the files of a meeting that is still recording when Hanasu quits.
    fn drop(&mut self) {
        for cancel in self.transcribing.values().chain(self.separating.values()) {
            cancel.store(true, Ordering::Relaxed);
        }
        if let Some((_, cancel)) = &self.model_download {
            cancel.store(true, Ordering::Relaxed);
        }
        if let Some(recording) = &mut self.recording {
            recording.shared.stop.store(true, Ordering::Relaxed);
            if let Some(thread) = recording.thread.take() {
                let _ = thread.join();
            }
        }
    }
}

fn spawn(name: &str, work: impl FnOnce() + Send + 'static) -> Result<(), &'static str> {
    std::thread::Builder::new()
        .name(name.into())
        .spawn(work)
        .map(|_| ())
        .map_err(|_| "Hanasu couldn't start a background task. Restart Hanasu and try again.")
}

/// Writes a file's sound as a meeting track and returns its length in milliseconds.
fn import(file: &Path, track: &Path, cancel: &AtomicBool) -> Result<u64, &'static str> {
    const DISK: &str =
        "Hanasu couldn't save this file's sound. Check that your disk has free space.";
    let mut reader = MediaReader::open(file)?;
    let mut writer = wav::Writer::create(track).map_err(|_| DISK)?;
    let mut samples = Vec::new();
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err(transcribe::STOPPED);
        }
        let more = reader.read(&mut samples)?;
        writer.write(&samples).map_err(|_| DISK)?;
        samples.clear();
        if !more {
            break;
        }
    }
    match writer.finish().map_err(|_| DISK)? / wav::PER_MS {
        0 => Err("This file has no sound in it."),
        length => Ok(length),
    }
}

impl App {
    pub(super) fn meeting_request(&mut self, request: Request) -> Result<(), &'static str> {
        match request {
            Request::List => {
                self.refresh_meetings();
                self.send_chats();
            }
            Request::Open { id } => {
                self.meetings.open = Some(id);
                self.send_meeting(id);
            }
            Request::Close => self.meetings.open = None,
            Request::Start { folder } => self.start_meeting(folder)?,
            Request::Continue { id } => self.continue_meeting(id)?,
            Request::Upload { folder } => self.upload_meeting(folder)?,
            Request::Stop => {
                if let Some(recording) = &self.meetings.recording {
                    recording.shared.stop.store(true, Ordering::Relaxed);
                }
            }
            Request::Pause | Request::Resume => {
                if let Some(recording) = &self.meetings.recording {
                    let paused = matches!(request, Request::Pause);
                    recording.shared.paused.store(paused, Ordering::Relaxed);
                }
                self.refresh_meetings();
            }
            Request::AcknowledgeConsent => {
                self.meetings.config.consent_acknowledged = true;
                self.meetings.config.save(&self.data_dir)?;
            }
            Request::SaveOptions {
                record_system_audio,
                ai_access,
                separate_speakers,
                auto_summary,
                watch_calls,
                call_names,
            } => {
                let config = Config {
                    record_system_audio,
                    ai_access,
                    separate_speakers,
                    auto_summary,
                    watch_calls,
                    call_names,
                    ..self.meetings.config.clone()
                };
                config.save(&self.data_dir)?;
                self.meetings.config = config;
                self.meetings
                    .watching_calls
                    .store(watch_calls, Ordering::Relaxed);
                if separate_speakers
                    && !speakers::installed()
                    && self.meetings.model_download.is_none()
                {
                    self.download_speaker_model()?;
                }
                self.refresh_meetings();
            }
            Request::SaveNotes {
                id,
                revision,
                part,
                parts,
                text,
            } => {
                if let Some(text) = self
                    .meetings
                    .notes_draft
                    .add(id, revision, part, parts, text)?
                {
                    self.edit_meeting(id, |meeting| meeting.notes = text)?;
                }
            }
            Request::SaveSummary {
                id,
                revision,
                part,
                parts,
                text,
            } => {
                if let Some(text) = self
                    .meetings
                    .summary_draft
                    .add(id, revision, part, parts, text)?
                {
                    self.edit_meeting(id, |meeting| {
                        meeting.summary = Some(text).filter(|text| !text.trim().is_empty());
                        meeting.summary_edited = meeting.summary.is_some();
                    })?;
                    self.save_meeting_file(id);
                }
            }
            Request::SaveShortcut { shortcut } => self.save_meeting_shortcut(&shortcut)?,
            Request::ChooseSaveFolder => {
                if !self.settings.has_pro() {
                    return Err(export::FOLDER_NEEDS_PRO);
                }
                let Some(folder) = self
                    .dashboard
                    .pick_folder("Choose a folder for your meetings")?
                else {
                    return Ok(());
                };
                let folder = folder
                    .to_str()
                    .ok_or("Hanasu can't use a folder with this name. Choose another folder.")?
                    .to_owned();
                self.save_meetings_folder(Some(folder))?;
                self.notice(
                    "Meetings are saved to this folder when their summary is written.",
                    false,
                );
            }
            Request::StopSaveFolder => {
                self.save_meetings_folder(None)?;
                self.notice("Hanasu stopped saving meetings to the folder.", false);
            }
            Request::SaveTemplate { template, custom } => {
                if !self.settings.has_pro() {
                    return Err(assist::TEMPLATES_NEED_PRO);
                }
                let config = Config {
                    template,
                    custom_template: custom
                        .trim()
                        .chars()
                        .take(assist::MAX_CUSTOM_TEMPLATE)
                        .collect(),
                    ..self.meetings.config.clone()
                };
                config.save(&self.data_dir)?;
                self.meetings.config = config;
                self.refresh_meetings();
            }
            Request::SaveFolder {
                id,
                name,
                color,
                icon,
            } => {
                let saved = folders::put(
                    &self.data_dir,
                    &mut self.meetings.folders,
                    id,
                    &name,
                    &color,
                    &icon,
                )?;
                self.refresh_meetings();
                self.dashboard
                    .event("meeting_folder", serde_json::json!({"id": saved}));
            }
            Request::DeleteFolder { id } => {
                folders::remove(&self.data_dir, &mut self.meetings.folders, id)?;
                let meetings = &mut self.meetings;
                for meeting in meetings.list.iter_mut().chain(&mut meetings.trash) {
                    if meeting.folder == Some(id) {
                        meeting.folder = None;
                        store::save(&self.data_dir, meeting)?;
                    }
                }
                self.refresh_meetings();
            }
            Request::Move { id, folder } => {
                let folder =
                    folder.filter(|id| self.meetings.folders.iter().any(|item| item.id == *id));
                self.edit_meeting(id, |meeting| meeting.folder = folder)?;
            }
            Request::ShowEchoes { id } => self.edit_meeting(id, Meeting::show_echoes)?,
            Request::Rename { id, title } => {
                let title: String = title.trim().chars().take(200).collect();
                self.edit_meeting(id, |meeting| meeting.title = title)?;
            }
            Request::RenameSpeaker { id, speaker, name } => {
                let name: String = name.trim().chars().take(60).collect();
                self.edit_meeting(id, |meeting| {
                    if meeting.speaker_keys().contains(&speaker) {
                        meeting.speakers.insert(speaker, name);
                    }
                })?;
            }
            Request::Delete { id } => self.trash_meeting(id)?,
            Request::Restore { id } => {
                let meetings = &mut self.meetings;
                let index = meetings
                    .trash
                    .iter()
                    .position(|meeting| meeting.id == id)
                    .ok_or(NOT_FOUND)?;
                let mut meeting = meetings.trash[index].clone();
                meeting.deleted_at = None;
                store::save(&self.data_dir, &meeting)?;
                meetings.trash.remove(index);
                meetings.list.push(meeting);
                meetings
                    .list
                    .sort_by_key(|meeting| std::cmp::Reverse(meeting.id));
                self.notice("Meeting restored.", false);
                self.refresh_meetings();
            }
            Request::DeleteForever { id } => {
                self.delete_meeting(id)?;
                self.refresh_meetings();
            }
            Request::EmptyTrash => {
                let ids: Vec<u64> = self
                    .meetings
                    .trash
                    .iter()
                    .map(|meeting| meeting.id)
                    .collect();
                let mut result = Ok(());
                for id in ids {
                    result = self.delete_meeting(id).and(result);
                }
                self.refresh_meetings();
                result?;
            }
            Request::Search { query } => {
                let query: String = query.chars().take(200).collect();
                let hits = store::search(&self.meetings.list, &query, 200);
                self.dashboard.event(
                    "meeting_search",
                    serde_json::json!({"query": query, "hits": hits}),
                );
            }
            Request::Export { id, format } => {
                let meeting = self.meeting(id)?;
                let text = export::render(meeting, format);
                let name = export::file_name(&store::meeting_title(meeting), format);
                let folder =
                    export::downloads_dir().ok_or("Hanasu couldn't find your Downloads folder.")?;
                let path = export::save(&folder, &name, &text)?;
                let saved = path
                    .file_name()
                    .map_or(name, |name| name.to_string_lossy().into_owned());
                self.notice(&format!("Saved “{saved}” in your Downloads folder."), false);
            }
            Request::ShowExports => {
                let folder =
                    export::downloads_dir().ok_or("Hanasu couldn't find your Downloads folder.")?;
                self.dashboard.open_folder(&folder)?;
            }
            Request::Play { id, start_ms } => self.play_meeting(id, start_ms)?,
            Request::StopPlayback => {
                self.stop_playback();
                self.dashboard
                    .event("meeting_playback", serde_json::json!({"playing": false}));
            }
            Request::Transcribe { id } => self.transcribe_meeting(id, false)?,
            Request::TranscribeAgain { id } => self.transcribe_meeting(id, true)?,
            Request::SeparateSpeakers { id } => self.separate_speakers(id)?,
            Request::DownloadSpeakerModel => self.download_speaker_model()?,
            Request::CancelSpeakerModel => {
                if let Some((_, cancel)) = &self.meetings.model_download {
                    cancel.store(true, Ordering::Relaxed);
                }
            }
            Request::Summarize {
                id,
                request,
                template,
            } => self.summarize(id, request, template)?,
            Request::Chat {
                chat,
                question,
                meeting,
                folder,
                from,
                to,
                today,
            } => {
                let question: String = question.trim().chars().take(1000).collect();
                if question.is_empty() {
                    return Err("Type a question first.");
                }
                let (size, ask) = self.meeting_model().ok_or(assist::NEEDS_BACKEND)?;
                // A meeting's ID is the time it started.
                let chosen: Vec<Meeting> = self
                    .meetings
                    .list
                    .iter()
                    .filter(|item| {
                        meeting.is_none_or(|id| item.id == id)
                            && folder.is_none_or(|id| item.folder == Some(id))
                            && from.is_none_or(|from| item.id >= from)
                            && to.is_none_or(|to| item.id < to)
                    })
                    .cloned()
                    .collect();
                let chats = &self.meetings.chats;
                let follow = assist::Follow {
                    earlier: chats::earlier(chats, chat),
                    last_question: chats
                        .iter()
                        .find(|item| item.id == chat)
                        .and_then(|item| item.turns.last())
                        .map(|turn| turn.question.clone())
                        .unwrap_or_default(),
                    today: today.chars().take(60).collect(),
                    every: folder.is_some() || from.is_some(),
                };
                let asked = question.clone();
                self.think(move || Update::ChatAnswer {
                    chat,
                    result: match chosen.as_slice() {
                        [only] if meeting.is_some() => {
                            let text = format!(
                                "{}\n{}",
                                store::meeting_title(only),
                                only.text_for_reading()
                            );
                            assist::answer(&question, &text, &follow, size, &*ask)
                                .map(|answer| assist::link_times(&answer, &chosen))
                        }
                        _ => assist::answer_across(&chosen, &question, &follow, size, &*ask),
                    },
                    question,
                })?;
                self.meetings.asking = Some((chat, asked));
                self.send_chats();
            }
            Request::DeleteChat { chat } => {
                self.meetings.chats.retain(|item| item.id != chat);
                if let Some((id, _)) = &self.meetings.asking
                    && *id == chat
                {
                    self.meetings.asking = None;
                }
                chats::save(&self.data_dir, &self.meetings.chats)?;
                self.send_chats();
            }
        }
        Ok(())
    }

    fn send_chats(&self) {
        let asking = self
            .meetings
            .asking
            .as_ref()
            .map(|(chat, question)| serde_json::json!({"chat": chat, "question": question}));
        self.dashboard.event(
            "meeting_chats",
            serde_json::json!({"chats": self.meetings.chats, "asking": asking}),
        );
    }

    pub(super) fn meeting_update(&mut self, update: Update) {
        match update {
            Update::Recorder { id, report } => match report {
                capture::Report::Started(problem) => {
                    if let Some(problem) = problem {
                        self.notice(problem, false);
                        let _ = self.edit_meeting(id, |meeting| {
                            meeting.system_audio &= meeting
                                .lines
                                .iter()
                                .any(|line| !store::from_microphone(&line.speaker));
                            meeting.note = Some(problem.into());
                        });
                    }
                }
                capture::Report::Progress => {
                    if let Some(recording) = &mut self.meetings.recording {
                        let levels = recording
                            .shared
                            .levels
                            .each_ref()
                            .map(|level| level.swap(0, Ordering::Relaxed));
                        if levels.iter().any(|&level| level > QUIET_LEVEL) {
                            recording.last_sound = Instant::now();
                        }
                        self.dashboard.event(
                            "meeting_progress",
                            serde_json::json!({
                                "id": recording.id,
                                "elapsed_ms": recording.shared.elapsed_ms.load(Ordering::Relaxed),
                                "levels": levels,
                            }),
                        );
                        let over = |since: Instant, limit| since.elapsed() >= limit;
                        if recording.on_call
                            && recording.call_ended.is_some_and(|at| over(at, CALL_GONE))
                            && over(recording.last_sound, CALL_QUIET)
                            && !recording.shared.stop.swap(true, Ordering::Relaxed)
                        {
                            self.notice("The call ended, so Hanasu stopped recording.", false);
                        }
                    }
                }
                capture::Report::Finished(result) => {
                    let mut continued = false;
                    if let Some(mut recording) = self.meetings.recording.take() {
                        continued = recording.continued;
                        #[cfg(windows)]
                        if let Some(stop) = &recording.names {
                            stop.store(true, Ordering::Relaxed);
                        }
                        if let Some(thread) = recording.thread.take() {
                            let _ = thread.join();
                        }
                    }
                    let saved_ms = self.recorded_ms(id);
                    match result {
                        Ok(outcome) => {
                            if let Some(problem) = outcome.problem {
                                self.notice(problem, true);
                            }
                            let _ = self.edit_meeting(id, |meeting| {
                                meeting.duration_ms = outcome.duration_ms;
                                meeting.system_audio |= outcome.system_audio;
                                if let Some(problem) = outcome.problem {
                                    meeting.note = Some(problem.into());
                                }
                            });
                            self.settle(id);
                        }
                        // What was recorded until then is worth keeping.
                        Err(error) if continued || saved_ms >= 500 => {
                            self.notice(error, true);
                            let _ = self.edit_meeting(id, |meeting| {
                                meeting.duration_ms = meeting.duration_ms.max(saved_ms);
                                meeting.note = Some(error.into());
                            });
                            self.settle(id);
                        }
                        Err(error) => {
                            self.notice(error, true);
                            if let Some(cancel) = self.meetings.transcribing.get(&id) {
                                cancel.store(true, Ordering::Relaxed);
                                self.meetings.deleted.insert(id);
                            } else {
                                let _ = store::delete(&self.data_dir, id);
                            }
                            self.meetings.list.retain(|meeting| meeting.id != id);
                        }
                    }
                    self.refresh_ready_status();
                    self.refresh_meetings();
                }
            },
            Update::Lines {
                id,
                lines,
                transcribed_ms,
            } => {
                if let Some((taken, done)) = self.meetings.retakes.get_mut(&id) {
                    taken.extend(lines);
                    *done = transcribed_ms;
                    return;
                }
                let Some(meeting) = self
                    .meetings
                    .list
                    .iter_mut()
                    .find(|meeting| meeting.id == id)
                else {
                    return;
                };
                meeting.add_lines(lines.clone());
                meeting.transcribed_ms = transcribed_ms;
                let names: HashMap<String, String> = meeting
                    .speaker_keys()
                    .into_iter()
                    .map(|key| {
                        let name = meeting.speaker_name(&key);
                        (key, name)
                    })
                    .collect();
                if let Err(error) = store::save(&self.data_dir, meeting) {
                    self.notice(error, true);
                }
                if self.meetings.open == Some(id) && !lines.is_empty() {
                    self.dashboard.event(
                        "meeting_lines",
                        serde_json::json!({"id": id, "lines": lines, "speaker_names": names}),
                    );
                }
            }
            Update::Transcribed { id, result } => {
                self.meetings.transcribing.remove(&id);
                let retake = self.meetings.retakes.remove(&id);
                if self.gone(id) {
                    return;
                }
                if let Some((lines, transcribed_ms)) = retake {
                    let problem = match result {
                        Err(error) => Some(error),
                        Ok(()) if lines.is_empty() => Some(
                            "Hanasu heard nothing this time, so it kept the earlier transcript.",
                        ),
                        Ok(()) => None,
                    };
                    if let Some(problem) = problem {
                        if problem != transcribe::STOPPED {
                            self.notice(problem, true);
                        }
                        self.settle(id);
                        return;
                    }
                    let _ = self.edit_meeting(id, |meeting| {
                        meeting.lines.clear();
                        meeting.echoes.clear();
                        meeting.add_lines(lines);
                        meeting.transcribed_ms = transcribed_ms;
                    });
                    self.notice("The new transcript is ready.", false);
                }
                let failed = result.err().filter(|&error| error != transcribe::STOPPED);
                if let Some(error) = failed {
                    self.notice(error, true);
                }
                let finished = result.is_ok();
                let _ = self.edit_meeting(id, |meeting| {
                    meeting.problem = failed.map(Into::into);
                    if finished {
                        meeting.hide_echoes();
                        meeting.name_callers();
                    }
                });
                self.settle(id);
                if failed.is_none()
                    && self.meetings.config.separate_speakers
                    && speakers::installed()
                    && self
                        .meeting(id)
                        .is_ok_and(|meeting| !meeting.lines.is_empty())
                {
                    // The summary waits for the speakers, so it can tell them apart.
                    match self.separate_speakers(id) {
                        Ok(()) => return,
                        Err(error) => self.notice(error, true),
                    }
                }
                if finished {
                    self.auto_summarize(id);
                }
            }
            Update::Speakers { id, room, result } => {
                self.meetings.separating.remove(&id);
                if self.gone(id) {
                    return;
                }
                match result {
                    Ok(turns) => {
                        let mut found = 0;
                        let _ = self.edit_meeting(id, |meeting| {
                            found = speakers::label(&mut meeting.lines, &turns, room);
                            meeting.name_callers();
                        });
                        self.notice(
                            &if found > 1 {
                                format!("Hanasu told {found} speakers apart. Rename them in the meeting.")
                            } else if room {
                                "Hanasu heard one voice in the room.".into()
                            } else {
                                "Hanasu heard one voice from the call, so those lines stay labeled Others.".into()
                            },
                            false,
                        );
                    }
                    Err(error) if error == transcribe::STOPPED => {}
                    Err(error) => self.notice(error, true),
                }
                self.auto_summarize(id);
                self.refresh_meetings();
            }
            Update::Summary { id, result } => {
                self.meetings.thinking = false;
                self.meetings.summarizing = None;
                match result {
                    Ok((summary, title)) => {
                        if let Err(error) = self.edit_meeting(id, |meeting| {
                            meeting.summary = Some(summary);
                            meeting.summary_edited = false;
                            if let Some(title) = title
                                && meeting.title.trim().is_empty()
                            {
                                meeting.title = title;
                            }
                        }) && error != NOT_FOUND
                        {
                            self.notice(error, true);
                        }
                        self.save_meeting_file(id);
                    }
                    Err(error) => {
                        self.notice(error, true);
                        self.refresh_meetings();
                    }
                }
            }
            #[cfg(windows)]
            Update::Names { id, timeline } => {
                let waiting = self.meetings.transcribing.contains_key(&id);
                if !timeline.is_empty() {
                    let _ = self.edit_meeting(id, |meeting| {
                        meeting.call_names.extend(timeline);
                        // A transcript still being written gets its names when it is done.
                        if !waiting {
                            meeting.name_callers();
                        }
                    });
                }
            }
            #[cfg(windows)]
            Update::Call(call) => self.call_changed(call),
            Update::ChatAnswer {
                chat,
                question,
                result,
            } => {
                self.meetings.thinking = false;
                // Deleting a chat while it is answered drops the answer.
                if self
                    .meetings
                    .asking
                    .take()
                    .is_some_and(|(id, _)| id == chat)
                {
                    let failed = result.is_err();
                    let turn = chats::Turn {
                        question,
                        text: result.unwrap_or_else(Into::into),
                        failed,
                    };
                    let of_meeting = self.meeting(chat).is_ok();
                    chats::add(&mut self.meetings.chats, chat, of_meeting, turn);
                    if let Err(error) = chats::save(&self.data_dir, &self.meetings.chats) {
                        self.notice(error, true);
                    }
                }
                self.refresh_meetings();
                self.send_chats();
            }
            Update::Imported { id, result } => {
                self.meetings.transcribing.remove(&id);
                if self.gone(id) {
                    return;
                }
                let saved = result.and_then(|length| {
                    self.edit_meeting(id, |meeting| meeting.duration_ms = length)
                });
                if let Err(error) = saved {
                    if error != transcribe::STOPPED {
                        self.notice(error, true);
                    }
                    let _ = self.delete_meeting(id);
                    self.refresh_meetings();
                    return;
                }
                let begun = self
                    .transcription_source()
                    .and_then(|source| self.start_transcription(id, source, None));
                if let Err(error) = begun {
                    self.notice(error, true);
                    let _ = self.edit_meeting(id, |meeting| meeting.problem = Some(error.into()));
                }
                self.settle(id);
            }
            Update::ModelProgress(received) => {
                if let Some((progress, _)) = &mut self.meetings.model_download {
                    *progress = received;
                    self.dashboard.event(
                        "meeting_model",
                        serde_json::json!({"received": received, "size": speakers::model().size}),
                    );
                }
            }
            Update::ModelDownloaded(result) => {
                self.meetings.model_download = None;
                match result {
                    Ok(()) => self.notice(
                        "The speaker model is ready. New meetings will tell remote speakers apart.",
                        false,
                    ),
                    Err(error) => self.notice(error, error != "Model download cancelled."),
                }
                self.refresh_meetings();
            }
        }
    }

    fn meeting(&self, id: u64) -> Result<&Meeting, &'static str> {
        self.meetings
            .list
            .iter()
            .find(|meeting| meeting.id == id)
            .ok_or(NOT_FOUND)
    }

    /// Whether a finished background task has no meeting left to report to. Removes the
    /// files of a meeting that was deleted for good while the task still read them.
    fn gone(&mut self, id: u64) -> bool {
        if self.meetings.deleted.remove(&id) {
            let _ = store::delete(&self.data_dir, id);
            return true;
        }
        self.meeting(id).is_err()
    }

    /// How much of a meeting is on disk.
    fn recorded_ms(&self, id: u64) -> u64 {
        (0..2)
            .map(|index| wav::frames(&store::track(&self.data_dir, id, index)) / wav::PER_MS)
            .max()
            .unwrap_or(0)
    }

    /// Transcribes what is missing, or everything once more into a new transcript.
    fn transcribe_meeting(&mut self, id: u64, again: bool) -> Result<(), &'static str> {
        if self.meetings.records(id) {
            return Err("This meeting is transcribed as it records.");
        }
        if self.meetings.transcribing.contains_key(&id) {
            return Err("Hanasu is already transcribing this meeting.");
        }
        if self.meetings.separating.contains_key(&id) {
            return Err("Wait until Hanasu has told the speakers apart.");
        }
        let source = self.transcription_source()?;
        if again {
            if self.recorded_ms(id) == 0 {
                return Err("This meeting's recording isn't on this computer anymore.");
            }
            self.meetings.retakes.insert(id, Default::default());
        } else {
            self.edit_meeting(id, |meeting| meeting.problem = None)?;
        }
        if let Err(error) = self.start_transcription(id, source, None) {
            self.meetings.retakes.remove(&id);
            return Err(error);
        }
        self.settle(id);
        Ok(())
    }

    /// Changes a meeting, saves it, and shows the change.
    fn edit_meeting(
        &mut self,
        id: u64,
        edit: impl FnOnce(&mut Meeting),
    ) -> Result<(), &'static str> {
        let meeting = self
            .meetings
            .list
            .iter_mut()
            .find(|meeting| meeting.id == id)
            .ok_or(NOT_FOUND)?;
        edit(meeting);
        store::save(&self.data_dir, meeting)?;
        self.refresh_meetings();
        Ok(())
    }

    fn save_meetings_folder(&mut self, folder: Option<String>) -> Result<(), &'static str> {
        let config = Config {
            save_folder: folder,
            ..self.meetings.config.clone()
        };
        config.save(&self.data_dir)?;
        self.meetings.config = config;
        self.refresh_meetings();
        Ok(())
    }

    /// Saves a meeting with a summary in the user's meetings folder, if they chose one.
    /// A failure only shows a notice: the meeting itself is already saved.
    fn save_meeting_file(&mut self, id: u64) {
        let pro = self.settings.has_pro();
        let Some(folder) = export::save_folder(self.meetings.config.save_folder.as_deref(), pro)
        else {
            return;
        };
        let Ok(meeting) = self.meeting(id) else {
            return;
        };
        if meeting.summary.is_none() {
            return;
        }
        let known = meeting.saved_file.clone();
        match export::save_to_folder(&folder, meeting) {
            Ok(name) if known.as_deref() != Some(name.as_str()) => {
                let _ = self.edit_meeting(id, |meeting| meeting.saved_file = Some(name));
            }
            Ok(_) => {}
            Err(error) => self.notice(error, true),
        }
    }

    /// Works out a meeting's status from what is still running and what is transcribed.
    fn settle(&mut self, id: u64) {
        let recording = self.meetings.records(id);
        let transcribing = self.meetings.transcribing.contains_key(&id)
            && !self.meetings.retakes.contains_key(&id);
        let data_dir = self.data_dir.clone();
        let _ = self.edit_meeting(id, |meeting| {
            meeting.status = if recording {
                Status::Recording
            } else if transcribing {
                Status::Transcribing
            } else {
                let complete = (0..2).all(|index| {
                    let frames = wav::frames(&store::track(&data_dir, id, index));
                    meeting.transcribed_ms[index] + 1000 >= frames / wav::PER_MS
                });
                if complete && meeting.problem.is_none() {
                    Status::Ready
                } else {
                    Status::Incomplete
                }
            };
        });
    }

    pub(super) fn refresh_meetings(&self) {
        let recording = self.meetings.recording.as_ref().map(|recording| {
            serde_json::json!({
                "id": recording.id,
                "elapsed_ms": recording.shared.elapsed_ms.load(Ordering::Relaxed),
                "paused": recording.shared.paused.load(Ordering::Relaxed),
            })
        });
        let model = speakers::model();
        self.dashboard.event(
            "meetings",
            serde_json::json!({
                "config": self.meetings.config,
                "recording": recording,
                "folders": self.meetings.folders,
                "trash": self.meetings.trash.iter().map(Meeting::summary_row).collect::<Vec<_>>(),
                // GNOME on Wayland holds the shortcut for Hanasu instead.
                "shortcut_limit": self.desktop.shortcut_limit().filter(|_| platform::system_shortcut().is_none()),
                "meetings": self.meetings.list.iter().map(Meeting::summary_row).collect::<Vec<_>>(),
                "can_assist": self.settings.can_clean_up(),
                "pro": self.settings.has_pro(),
                "assist_hint": assist::NEEDS_BACKEND,
                "thinking": self.meetings.thinking,
                "summarizing": self.meetings.summarizing,
                "call": self.meetings.call,
                "can_watch_calls": cfg!(windows),
                "transcribing": self.meetings.transcribing.keys().collect::<Vec<_>>(),
                "separating": self.meetings.separating.keys().collect::<Vec<_>>(),
                "system_audio": {
                    "supported": meetings::system_audio_supported(),
                    "note": meetings::system_audio_note(),
                },
                "speaker_model": {
                    "installed": speakers::installed(),
                    "size": model.size,
                    "license": model.license,
                    "received": self.meetings.model_download.as_ref().map(|(received, _)| received),
                },
                "mcp": {
                    "command": crate::mcp::command(),
                    "config": crate::mcp::client_config(),
                },
            }),
        );
        if let Some(id) = self.meetings.open {
            self.send_meeting(id);
        }
    }

    fn send_meeting(&self, id: u64) {
        let Ok(meeting) = self.meeting(id) else {
            self.dashboard
                .event("meeting", serde_json::json!({"id": id, "missing": true}));
            return;
        };
        let names: HashMap<String, String> = meeting
            .speaker_keys()
            .into_iter()
            .map(|key| {
                let name = meeting.speaker_name(&key);
                (key, name)
            })
            .collect();
        let has_audio = (0..2)
            .map(|index| store::track(&self.data_dir, id, index).is_file())
            .collect::<Vec<_>>();
        self.dashboard.event(
            "meeting",
            serde_json::json!({
                "meeting": meeting,
                "speaker_names": names,
                "has_audio": has_audio,
                "recording": self.meetings.records(id),
                "again": self.meetings.retakes.contains_key(&id),
                "transcribing": self.meetings.transcribing.contains_key(&id),
                "separating": self.meetings.separating.contains_key(&id),
            }),
        );
    }

    fn can_record(&self) -> Result<(), &'static str> {
        if self.meetings.recording.is_some() {
            return Err("A meeting is already recording.");
        }
        if !self.meetings.config.consent_acknowledged {
            return Err("Read the reminder about asking everyone first.");
        }
        Ok(())
    }

    fn records_system_audio(&self) -> bool {
        self.meetings.config.record_system_audio && meetings::system_audio_supported()
    }

    /// Adds an empty meeting in a folder. Its ID is the time it starts.
    fn new_meeting(
        &mut self,
        folder: Option<u64>,
        edit: impl FnOnce(&mut Meeting),
    ) -> Result<u64, &'static str> {
        let mut id = store::now_ms();
        while store::folder(&self.data_dir, id).exists() {
            id += 1;
        }
        let mut meeting = Meeting::new(id, true);
        meeting.folder =
            folder.filter(|id| self.meetings.folders.iter().any(|item| item.id == *id));
        edit(&mut meeting);
        store::save(&self.data_dir, &meeting)?;
        self.meetings.list.insert(0, meeting);
        Ok(id)
    }

    fn start_meeting(&mut self, folder: Option<u64>) -> Result<(), &'static str> {
        self.can_record()?;
        let system_audio = self.records_system_audio();
        let id = self.new_meeting(folder, |meeting| meeting.system_audio = system_audio)?;
        if let Err(error) = self.record(id, None) {
            self.meetings.list.retain(|meeting| meeting.id != id);
            let _ = store::delete(&self.data_dir, id);
            return Err(error);
        }
        Ok(())
    }

    /// Records more of a finished meeting, after what it already has.
    fn continue_meeting(&mut self, id: u64) -> Result<(), &'static str> {
        self.can_record()?;
        if self.meetings.transcribing.contains_key(&id)
            || self.meetings.separating.contains_key(&id)
        {
            return Err("Wait for the transcript to finish first.");
        }
        let system_audio = self.records_system_audio();
        let start_ms = self.meeting(id)?.duration_ms.max(self.recorded_ms(id));
        self.stop_playback();
        self.edit_meeting(id, |meeting| {
            meeting.system_audio |= system_audio;
            meeting.note = None;
        })?;
        self.record(id, Some(start_ms))?;
        if !self.meeting(id)?.summary_edited {
            self.meetings.outdated.insert(id);
        }
        Ok(())
    }

    /// Starts recording into a meeting, after `recorded_ms` when it was recorded before.
    fn record(&mut self, id: u64, recorded_ms: Option<u64>) -> Result<(), &'static str> {
        let source = self.transcription_source();
        let start_ms = recorded_ms.unwrap_or(0);
        let shared = Arc::new(capture::Shared::default());
        shared.elapsed_ms.store(start_ms, Ordering::Relaxed);
        let options = capture::Options {
            tracks: [0, 1].map(|index| store::track(&self.data_dir, id, index)),
            microphone: self.settings.microphone.clone(),
            channel: self.settings.dictation.channel,
            system_audio: self.records_system_audio(),
            start_ms,
        };
        let waker = self.waker.clone();
        let recorder = Arc::clone(&shared);
        let thread = std::thread::Builder::new()
            .name("meeting-recorder".into())
            .spawn(move || {
                capture::run(options, &recorder, &|report| {
                    waker.post(Event::Meeting(Update::Recorder { id, report }));
                });
            })
            .map_err(|_| "Couldn't start recording the meeting.")?;
        self.meetings.recording = Some(Recording {
            id,
            shared: Arc::clone(&shared),
            thread: Some(thread),
            continued: recorded_ms.is_some(),
            on_call: self.meetings.call.is_some(),
            call_ended: None,
            last_sound: Instant::now(),
            #[cfg(windows)]
            names: None,
        });
        #[cfg(windows)]
        self.read_call_names();
        #[cfg(windows)]
        self.desktop.withdraw_call_offer();
        let problem = match source {
            Ok(source) => {
                if let Err(error) = self.start_transcription(id, source, Some(shared)) {
                    self.notice(error, true);
                }
                None
            }
            Err(error) => Some(error.into()),
        };
        let _ = self.edit_meeting(id, |meeting| meeting.problem = problem);
        self.settle(id);
        self.meetings.open = Some(id);
        self.refresh_ready_status();
        self.refresh_meetings();
        Ok(())
    }

    /// Makes a meeting from a file the user picks. Its sound becomes the second track,
    /// so the people in it can be told apart.
    fn upload_meeting(&mut self, folder: Option<u64>) -> Result<(), &'static str> {
        if !matches!(self.phase, Phase::Idle) {
            return Err("Wait for the current dictation to finish before choosing a file.");
        }
        self.transcription_source()?;
        self.phase = Phase::ChoosingFile;
        let paths = self.dashboard.pick_media();
        self.phase = Phase::Idle;
        let file: PathBuf = match <[PathBuf; 1]>::try_from(paths?) {
            Ok([file]) => file,
            Err(files) if files.is_empty() => return Ok(()),
            Err(_) => return Err("Choose one file at a time. Each one becomes its own meeting."),
        };
        let title: String = file
            .file_stem()
            .map(|name| name.to_string_lossy().chars().take(200).collect())
            .unwrap_or_default();
        let id = self.new_meeting(folder, |meeting| {
            meeting.title = title;
            meeting.uploaded = true;
            meeting.status = Status::Transcribing;
        })?;
        let cancel = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&cancel);
        let track = store::track(&self.data_dir, id, 1);
        let waker = self.waker.clone();
        let started = spawn("meeting-import", move || {
            let result = import(&file, &track, &flag);
            waker.post(Event::Meeting(Update::Imported { id, result }));
        });
        if let Err(error) = started {
            let _ = self.delete_meeting(id);
            return Err(error);
        }
        self.meetings.transcribing.insert(id, cancel);
        self.meetings.open = Some(id);
        self.refresh_meetings();
        Ok(())
    }

    fn start_transcription(
        &mut self,
        id: u64,
        source: Source,
        live: Option<Arc<capture::Shared>>,
    ) -> Result<(), &'static str> {
        let meeting = self.meeting(id)?;
        let tracks = [0, 1].map(|index| store::track(&self.data_dir, id, index));
        let present = [
            live.is_some() || tracks[0].is_file(),
            meeting.system_audio || tracks[1].is_file(),
        ];
        let cancel = Arc::new(AtomicBool::new(false));
        let job = transcribe::Job {
            tracks,
            present,
            start_ms: if self.meetings.retakes.contains_key(&id) {
                [0, 0]
            } else {
                meeting.transcribed_ms
            },
            source,
            dictionary: self.library.dictionary.clone(),
            languages: self.settings.dictation.languages.clone(),
            live,
            cancel: Arc::clone(&cancel),
        };
        let waker = self.waker.clone();
        spawn("meeting-transcriber", move || {
            let result = transcribe::run(&job, &|lines, transcribed_ms| {
                waker.post(Event::Meeting(Update::Lines {
                    id,
                    lines,
                    transcribed_ms,
                }));
            });
            waker.post(Event::Meeting(Update::Transcribed { id, result }));
        })?;
        self.meetings.transcribing.insert(id, cancel);
        Ok(())
    }

    /// Tells the tasks that read a meeting's files to stop. Returns whether there were any.
    fn stop_tasks(&self, id: u64) -> bool {
        let mut running = false;
        for flags in [&self.meetings.transcribing, &self.meetings.separating] {
            if let Some(cancel) = flags.get(&id) {
                cancel.store(true, Ordering::Relaxed);
                running = true;
            }
        }
        running
    }

    fn trash_meeting(&mut self, id: u64) -> Result<(), &'static str> {
        if self.meetings.records(id) {
            return Err("Stop the recording before deleting the meeting.");
        }
        let mut meeting = self.meeting(id)?.clone();
        self.stop_playback();
        if meeting.uploaded && meeting.duration_ms == 0 {
            // The file is still being read, so there is nothing to restore later.
            self.delete_meeting(id)?;
        } else {
            meeting.deleted_at = Some(store::now_ms());
            if meeting.status == Status::Transcribing {
                meeting.status = Status::Incomplete;
            }
            store::save(&self.data_dir, &meeting)?;
            self.stop_tasks(id);
            self.meetings.list.retain(|meeting| meeting.id != id);
            self.meetings.trash.insert(0, meeting);
        }
        if self.meetings.open == Some(id) {
            self.meetings.open = None;
        }
        self.notice("Meeting moved to the trash.", false);
        self.refresh_meetings();
        Ok(())
    }

    /// Removes a meeting, its recording, and its chat for good.
    fn delete_meeting(&mut self, id: u64) -> Result<(), &'static str> {
        if self.stop_tasks(id) {
            // The running task removes the files when it stops.
            self.meetings.deleted.insert(id);
        } else {
            store::delete(&self.data_dir, id)?;
        }
        self.meetings.list.retain(|meeting| meeting.id != id);
        self.meetings.trash.retain(|meeting| meeting.id != id);
        if self.meetings.chats.iter().any(|chat| chat.id == id) {
            self.meetings.chats.retain(|chat| chat.id != id);
            chats::save(&self.data_dir, &self.meetings.chats)?;
        }
        Ok(())
    }

    pub(super) fn register_meeting_shortcut(&mut self) {
        if self.desktop.shortcut_limit().is_some() {
            return;
        }
        if let Ok(Some(key)) = optional_shortcut(&self.meetings.config.shortcut, false)
            && self.desktop.register(key).is_ok()
        {
            self.meetings.hotkey = Some(key);
        }
    }

    /// Frees the recording shortcut while a shortcut field records keys.
    pub(super) fn meeting_capture(&mut self, active: bool) {
        let Some(key) = self.meetings.hotkey else {
            return;
        };
        if active {
            self.desktop.unregister(key);
        } else if self.desktop.register(key).is_err() {
            self.meetings.hotkey = None;
        }
    }

    /// Starts or stops a meeting when its shortcut is pressed in any app.
    pub(super) fn meeting_shortcut_pressed(&mut self, id: u32) -> bool {
        if !self.meetings.hotkey.is_some_and(|key| key.id() == id) {
            return false;
        }
        self.toggle_meeting_shortcut();
        true
    }

    /// The meeting shortcut, pressed in any app: starts a meeting, or stops the one recording.
    pub(super) fn toggle_meeting_shortcut(&mut self) {
        let shown = Some(Duration::from_secs(3));
        if let Some(recording) = &self.meetings.recording {
            recording.shared.stop.store(true, Ordering::Relaxed);
            self.play_cue(false);
            if matches!(self.phase, Phase::Idle) {
                self.show_status("Meeting recorded", false, shown);
            }
        } else if !self.meetings.config.consent_acknowledged {
            self.dashboard.show();
            self.dashboard
                .event("meeting_view", serde_json::json!({"ask_consent": true}));
        } else {
            self.play_cue(true);
            match self.start_meeting(None) {
                Ok(()) if matches!(self.phase, Phase::Idle) => {
                    self.show_status("Recording meeting", false, shown);
                }
                Ok(()) => {}
                Err(error) => self.notice(error, true),
            }
        }
    }

    fn save_meeting_shortcut(&mut self, shortcut: &str) -> Result<(), &'static str> {
        if let Some(limit) = self.desktop.shortcut_limit() {
            platform::system_shortcut().ok_or(limit)?;
            optional_shortcut(shortcut, false)?;
            platform::set_system_action(super::MEETING_SLOT, shortcut.trim())?;
            self.meetings.config = Config {
                shortcut: shortcut.trim().into(),
                ..self.meetings.config.clone()
            };
            self.meetings.config.save(&self.data_dir)?;
            self.refresh_meetings();
            return Ok(());
        }
        let key = optional_shortcut(shortcut, false)?;
        if key.is_some() && key == self.meetings.hotkey {
            return Ok(());
        }
        let settings = &self.settings;
        if key.is_some()
            && (settings.hotkeys()?.contains(&key)
                || settings.cancel_hotkey()? == key)
        {
            return Err("Hanasu already uses that shortcut. Choose another one for meetings.");
        }
        if let Some(key) = key {
            self.desktop.register(key)?;
        }
        let config = Config {
            shortcut: shortcut.trim().into(),
            ..self.meetings.config.clone()
        };
        if let Err(error) = config.save(&self.data_dir) {
            if let Some(key) = key {
                self.desktop.unregister(key);
            }
            return Err(error);
        }
        self.meetings.config = config;
        if let Some(previous) = std::mem::replace(&mut self.meetings.hotkey, key) {
            self.desktop.unregister(previous);
        }
        self.refresh_meetings();
        Ok(())
    }

    fn play_meeting(&mut self, id: u64, start_ms: u64) -> Result<(), &'static str> {
        if !matches!(self.phase, Phase::Idle) {
            return Err("Wait for the current dictation before playing a meeting.");
        }
        self.meeting(id)?;
        let start = start_ms * wav::PER_MS;
        let count = PLAY_WINDOW_MS * wav::PER_MS;
        let error = "This meeting's audio isn't available on disk.";
        let mut mixed: Vec<f32> = Vec::new();
        for index in 0..2 {
            let path = store::track(&self.data_dir, id, index);
            if !path.is_file() {
                continue;
            }
            let samples = wav::read(&path, start, count).map_err(|_| error)?;
            if mixed.len() < samples.len() {
                mixed.resize(samples.len(), 0.0);
            }
            for (out, sample) in mixed.iter_mut().zip(samples) {
                *out = (*out + f32::from(sample) / 32_768.0).clamp(-1.0, 1.0);
            }
        }
        if mixed.is_empty() {
            return Err(error);
        }
        let length_ms = mixed.len() as u64 / wav::PER_MS;
        self.stop_playback();
        let playback = Playback::start(
            mixed,
            wav::RATE,
            self.settings.dictation.output_device.as_deref(),
            0,
        )?;
        self.playback = Some((None, playback));
        self.dashboard.event(
            "meeting_playback",
            serde_json::json!({"id": id, "start_ms": start_ms, "length_ms": length_ms, "playing": true}),
        );
        Ok(())
    }

    fn separate_speakers(&mut self, id: u64) -> Result<(), &'static str> {
        if !speakers::installed() {
            return Err(
                "Turn on “Tell the other speakers apart” to download the speaker model first.",
            );
        }
        if self.meetings.separating.contains_key(&id) {
            return Err("Hanasu is already telling the speakers apart in this meeting.");
        }
        if self.meetings.transcribing.contains_key(&id) {
            return Err("Wait for the transcript to finish first.");
        }
        // Without anyone on the other side, everyone is around the microphone.
        let room = self
            .meeting(id)?
            .lines
            .iter()
            .all(|line| store::from_microphone(&line.speaker));
        let track = store::track(&self.data_dir, id, usize::from(!room));
        if !track.is_file() {
            return Err("This meeting's recording isn't on this computer anymore.");
        }
        let cancel = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&cancel);
        let waker = self.waker.clone();
        spawn("meeting-speakers", move || {
            let result = speakers::turns(&track, &flag);
            waker.post(Event::Meeting(Update::Speakers { id, room, result }));
        })?;
        self.meetings.separating.insert(id, cancel);
        self.refresh_meetings();
        Ok(())
    }

    fn download_speaker_model(&mut self) -> Result<(), &'static str> {
        if self.meetings.model_download.is_some() {
            return Ok(());
        }
        let cancel = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&cancel);
        let waker = self.waker.clone();
        spawn("speaker-model", move || {
            let mut reported = 0;
            let result = crate::local::download(speakers::model(), &[], &flag, &mut |received| {
                if received >= reported + 2 * 1024 * 1024 {
                    reported = received;
                    waker.post(Event::Meeting(Update::ModelProgress(received)));
                }
            });
            waker.post(Event::Meeting(Update::ModelDownloaded(result)));
        })?;
        self.meetings.model_download = Some((0, cancel));
        Ok(())
    }

    /// Writes a meeting's summary. Without a `template`, the default from Meeting options.
    fn summarize(
        &mut self,
        id: u64,
        request: String,
        template: Option<assist::Template>,
    ) -> Result<(), &'static str> {
        let pro = self.settings.has_pro();
        let template = match template {
            Some(template) => template.allowed(pro)?,
            // A default chosen while Pro was active falls back once it isn't.
            None => self
                .meetings
                .config
                .template
                .allowed(pro)
                .unwrap_or_default(),
        };
        let meeting = self.meeting(id)?;
        let transcript = meeting.text_for_reading();
        let needs_title = meeting.title.trim().is_empty();
        let guide = assist::Guide {
            notes: meeting.notes.clone(),
            request: request.trim().chars().take(500).collect(),
            template,
            custom: self.meetings.config.custom_template.clone(),
        };
        let (size, ask) = self.meeting_model().ok_or(assist::NEEDS_BACKEND)?;
        self.meetings.summarizing = Some(id);
        self.meetings.outdated.remove(&id);
        let started = self.think(move || Update::Summary {
            id,
            result: assist::summarize(&transcript, &guide, size, &*ask).map(|summary| {
                let title = needs_title
                    .then(|| assist::title(&summary, &*ask))
                    .flatten();
                (summary, title)
            }),
        });
        if started.is_err() && !self.meetings.thinking {
            self.meetings.summarizing = None;
        }
        started
    }

    /// Writes the summary when a meeting ends, if the user wants that and a model is ready.
    fn auto_summarize(&mut self, id: u64) {
        let Ok(meeting) = self.meeting(id) else {
            return;
        };
        if !self.meetings.config.auto_summary
            || self.meetings.thinking
            || (meeting.summary.is_some() && !self.meetings.outdated.contains(&id))
            || meeting.lines.is_empty()
        {
            return;
        }
        let Some(backend) = self.settings.text_backend() else {
            return;
        };
        // Someone who transcribes on this computer decides for themselves when text leaves it.
        if self.settings.provider == Provider::Local && !matches!(backend, TextBackend::OnDevice(_))
        {
            return;
        }
        if let Err(error) = self.summarize(id, String::new(), None) {
            self.notice(error, true);
        }
    }

    /// Starts the thread that notices calls in other apps.
    #[cfg(windows)]
    pub(super) fn watch_calls(&self) {
        let waker = self.waker.clone();
        let watching = Arc::clone(&self.meetings.watching_calls);
        let started = spawn("call-watcher", move || {
            let mut watcher = meetings::calls::Watcher::default();
            let mut last = None;
            loop {
                let call = if watching.load(Ordering::Relaxed) {
                    watcher.poll()
                } else {
                    watcher = meetings::calls::Watcher::default();
                    None
                };
                if call != last {
                    last = call;
                    waker.post(Event::Meeting(Update::Call(call)));
                }
                std::thread::sleep(CALL_POLL);
            }
        });
        if let Err(error) = started {
            self.log(error);
        }
    }

    /// The user chose the notification about a call.
    #[cfg(windows)]
    pub(super) fn record_call(&mut self) {
        self.dashboard.show();
        let ready = self.meetings.config.consent_acknowledged;
        if ready
            && self.meetings.recording.is_none()
            && let Err(error) = self.start_meeting(None)
        {
            self.notice(error, true);
        }
        self.dashboard
            .event("meeting_view", serde_json::json!({"ask_consent": !ready}));
    }

    /// Starts reading who is talking from the call app, for the meeting being recorded.
    #[cfg(windows)]
    fn read_call_names(&mut self) {
        let (Some(call), Some(recording)) = (self.meetings.call, &mut self.meetings.recording)
        else {
            return;
        };
        if !self.meetings.config.call_names {
            return;
        }
        let stop = Arc::new(AtomicBool::new(false));
        // Another call app may have taken over from the last one.
        if let Some(last) = recording.names.replace(Arc::clone(&stop)) {
            last.store(true, Ordering::Relaxed);
        }
        let id = recording.id;
        let shared = Arc::clone(&recording.shared);
        let waker = self.waker.clone();
        let started = spawn("meeting-names", move || {
            let elapsed = move || {
                let running =
                    !shared.paused.load(Ordering::Relaxed) && !shared.done.load(Ordering::Relaxed);
                running.then(|| shared.elapsed_ms.load(Ordering::Relaxed))
            };
            if let Ok(timeline) = meetings::callnames::watch(call, elapsed, stop).join() {
                waker.post(Event::Meeting(Update::Names { id, timeline }));
            }
        });
        if let Err(error) = started {
            self.log(error);
        }
    }

    #[cfg(windows)]
    fn call_changed(&mut self, call: Option<&'static str>) {
        self.meetings.call = call;
        match (&mut self.meetings.recording, call) {
            (Some(recording), Some(_)) => {
                recording.on_call = true;
                recording.call_ended = None;
                self.read_call_names();
            }
            (Some(recording), None) => {
                recording.call_ended = Some(Instant::now());
                if let Some(stop) = recording.names.take() {
                    stop.store(true, Ordering::Relaxed);
                }
            }
            (None, Some(name)) => self.desktop.offer_call(name),
            (None, None) => self.desktop.withdraw_call_offer(),
        }
        self.refresh_meetings();
    }

    /// Runs one summary or answer at a time on a background thread.
    fn think(
        &mut self,
        work: impl FnOnce() -> Update + Send + 'static,
    ) -> Result<(), &'static str> {
        if self.meetings.thinking {
            return Err("Hanasu is still writing the last answer. Try again when it's done.");
        }
        let waker = self.waker.clone();
        spawn("meeting-assistant", move || {
            waker.post(Event::Meeting(work()))
        })?;
        self.meetings.thinking = true;
        self.refresh_meetings();
        Ok(())
    }

    /// The model that writes summaries and answers, as one `(instructions, text) -> text`
    /// function. It is the cleanup backend chosen in Styles.
    fn meeting_model(&self) -> Option<(usize, assist::Model)> {
        let backend = self.settings.text_backend()?;
        let size = assist::part_size(&backend);
        let model = move |instructions: &str, text: &str| {
            assist::complete(&TranscriptionClient::new()?, &backend, instructions, text)
        };
        Some((size, Box::new(model)))
    }
}

/// Meeting notes and summaries arrive from the dashboard in parts of up to 16 KB.
const MAX_NOTE_BYTES: usize = 4 * 1024 * 1024;
const MAX_PARTS: u32 = 2_000;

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
