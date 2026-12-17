//! The Meetings view: recording, live transcription, speakers, summaries, and questions.
//! Background threads report back as `Event::Meeting`, like every other worker.

use super::{App, Event, Phase};
use crate::audio::Playback;
use crate::meetings::store::{self, Meeting, Status};
use crate::meetings::{
    self, Config, Request, assist, capture, chats, export, speakers, transcribe, wav,
};
use crate::settings::Provider;
use crate::transcription::{Source, TextBackend, TranscriptionClient};
use std::collections::{HashMap, HashSet};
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
    Answer {
        id: u64,
        question: String,
        result: Result<String, &'static str>,
    },
    ModelProgress(u64),
    ModelDownloaded(Result<(), &'static str>),
}

struct Recording {
    id: u64,
    shared: Arc<capture::Shared>,
    thread: Option<JoinHandle<()>>,
    /// Whether this recording covers a call, and since when that call has been over.
    on_call: bool,
    call_ended: Option<Instant>,
    last_sound: Instant,
}

pub(super) struct Meetings {
    config: Config,
    list: Vec<Meeting>,
    recording: Option<Recording>,
    /// Cancel flags of running transcriptions and speaker separations.
    transcribing: HashMap<u64, Arc<AtomicBool>>,
    separating: HashMap<u64, Arc<AtomicBool>>,
    /// Meetings deleted while a thread was still reading their files.
    deleted: HashSet<u64>,
    thinking: bool,
    chats: Vec<chats::Chat>,
    /// The chat and question being answered.
    asking: Option<(u64, String)>,
    notes_draft: crate::notes::Draft,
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
            }
            meeting.status = Status::Incomplete;
            let _ = store::save(data_dir, meeting);
        }
        let config = Config::load(data_dir);
        Self {
            watching_calls: Arc::new(AtomicBool::new(config.watch_calls)),
            config,
            list,
            recording: None,
            transcribing: HashMap::new(),
            separating: HashMap::new(),
            deleted: HashSet::new(),
            thinking: false,
            chats: chats::load(data_dir),
            asking: None,
            notes_draft: Default::default(),
            summarizing: None,
            call: None,
            model_download: None,
            open: None,
        }
    }

    pub(super) fn is_recording(&self) -> bool {
        self.recording.is_some()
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
            Request::Start => self.start_meeting()?,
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
            } => {
                let config = Config {
                    record_system_audio,
                    ai_access,
                    separate_speakers,
                    auto_summary,
                    watch_calls,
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
            Request::Delete { id } => self.delete_meeting(id)?,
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
            Request::Transcribe { id } => {
                if self
                    .meetings
                    .recording
                    .as_ref()
                    .is_some_and(|recording| recording.id == id)
                {
                    return Err("This meeting is transcribed as it records.");
                }
                if self.meetings.transcribing.contains_key(&id) {
                    return Err("Hanasu is already transcribing this meeting.");
                }
                let source = self.transcription_source()?;
                self.edit_meeting(id, |meeting| meeting.problem = None)?;
                self.start_transcription(id, source, None)?;
                self.settle(id);
            }
            Request::SeparateSpeakers { id } => self.separate_speakers(id)?,
            Request::DownloadSpeakerModel => self.download_speaker_model()?,
            Request::CancelSpeakerModel => {
                if let Some((_, cancel)) = &self.meetings.model_download {
                    cancel.store(true, Ordering::Relaxed);
                }
            }
            Request::Summarize { id, request } => self.summarize(id, request)?,
            Request::Ask { id, question } => {
                let question: String = question.trim().chars().take(1000).collect();
                if question.is_empty() {
                    return Err("Type a question first.");
                }
                let (size, ask) = self.meeting_model().ok_or(assist::NEEDS_BACKEND)?;
                let transcript = self.meeting(id)?.text_for_reading();
                self.think(move || Update::Answer {
                    id,
                    result: assist::answer(&question, &transcript, size, &*ask),
                    question,
                })?;
            }
            Request::Chat {
                chat,
                question,
                meeting,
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
                    every: meeting.is_some() || from.is_some(),
                };
                let asked = question.clone();
                self.think(move || Update::ChatAnswer {
                    chat,
                    result: assist::answer_across(&chosen, &question, &follow, size, &*ask),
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
                            meeting.system_audio = false;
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
                    if let Some(mut recording) = self.meetings.recording.take()
                        && let Some(thread) = recording.thread.take()
                    {
                        let _ = thread.join();
                    }
                    match result {
                        Ok(outcome) => {
                            if let Some(problem) = outcome.problem {
                                self.notice(problem, true);
                            }
                            let _ = self.edit_meeting(id, |meeting| {
                                meeting.duration_ms = outcome.duration_ms;
                                meeting.system_audio = outcome.system_audio;
                                if let Some(problem) = outcome.problem {
                                    meeting.note = Some(problem.into());
                                }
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
                if self.meetings.deleted.remove(&id) {
                    let _ = store::delete(&self.data_dir, id);
                    return;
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
                    }
                });
                self.settle(id);
                if failed.is_none()
                    && self.meetings.config.separate_speakers
                    && speakers::installed()
                    && self.meeting(id).is_ok_and(|meeting| meeting.system_audio)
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
            Update::Speakers { id, result } => {
                self.meetings.separating.remove(&id);
                if self.meetings.deleted.remove(&id) {
                    let _ = store::delete(&self.data_dir, id);
                    return;
                }
                match result {
                    Ok(turns) => {
                        let mut found = 0;
                        let _ = self.edit_meeting(id, |meeting| {
                            found = speakers::label(&mut meeting.lines, &turns);
                        });
                        self.notice(
                            &if found > 1 {
                                format!("Hanasu told {found} speakers apart. Rename them in the meeting.")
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
                            if let Some(title) = title
                                && meeting.title.trim().is_empty()
                            {
                                meeting.title = title;
                            }
                        }) {
                            self.notice(error, true);
                        }
                    }
                    Err(error) => {
                        self.notice(error, true);
                        self.refresh_meetings();
                    }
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
                    chats::add(&mut self.meetings.chats, chat, turn);
                    if let Err(error) = chats::save(&self.data_dir, &self.meetings.chats) {
                        self.notice(error, true);
                    }
                }
                self.refresh_meetings();
                self.send_chats();
            }
            Update::Answer {
                id,
                question,
                result,
            } => {
                self.meetings.thinking = false;
                let (text, failed) = match result {
                    Ok(text) => (text, false),
                    Err(error) => (error.to_owned(), true),
                };
                self.dashboard.event(
                    "meeting_answer",
                    serde_json::json!({"id": id, "question": question, "text": text, "failed": failed}),
                );
                self.refresh_meetings();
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

    /// Works out a meeting's status from what is still running and what is transcribed.
    fn settle(&mut self, id: u64) {
        let recording = self
            .meetings
            .recording
            .as_ref()
            .is_some_and(|recording| recording.id == id);
        let transcribing = self.meetings.transcribing.contains_key(&id);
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

    fn refresh_meetings(&self) {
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
                "meetings": self.meetings.list.iter().map(Meeting::summary_row).collect::<Vec<_>>(),
                "can_assist": self.settings.can_clean_up(),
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
                "recording": self.meetings.recording.as_ref().is_some_and(|recording| recording.id == id),
                "transcribing": self.meetings.transcribing.contains_key(&id),
                "separating": self.meetings.separating.contains_key(&id),
            }),
        );
    }

    fn start_meeting(&mut self) -> Result<(), &'static str> {
        if self.meetings.recording.is_some() {
            return Err("A meeting is already recording.");
        }
        if !self.meetings.config.consent_acknowledged {
            return Err("Read the reminder about asking everyone first.");
        }
        let source = self.transcription_source();
        let system_audio =
            self.meetings.config.record_system_audio && meetings::system_audio_supported();
        let mut id = time::OffsetDateTime::now_utc().unix_timestamp_nanos() as u64 / 1_000_000;
        while store::folder(&self.data_dir, id).exists() {
            id += 1;
        }
        let mut meeting = Meeting::new(id, system_audio);
        meeting.problem = source.as_ref().err().map(|error| (*error).into());
        store::save(&self.data_dir, &meeting)?;
        self.meetings.list.insert(0, meeting);

        let shared = Arc::new(capture::Shared::default());
        let options = capture::Options {
            tracks: [0, 1].map(|index| store::track(&self.data_dir, id, index)),
            microphone: self.settings.microphone.clone(),
            channel: self.settings.dictation.channel,
            system_audio,
            start_ms: 0,
        };
        let waker = self.waker.clone();
        let recorder = Arc::clone(&shared);
        let thread = std::thread::Builder::new()
            .name("meeting-recorder".into())
            .spawn(move || {
                capture::run(options, &recorder, &|report| {
                    waker.post(Event::Meeting(Update::Recorder { id, report }));
                });
            });
        let Ok(thread) = thread else {
            self.meetings.list.retain(|meeting| meeting.id != id);
            let _ = store::delete(&self.data_dir, id);
            return Err("Couldn't start recording the meeting.");
        };
        self.meetings.recording = Some(Recording {
            id,
            shared: Arc::clone(&shared),
            thread: Some(thread),
            on_call: self.meetings.call.is_some(),
            call_ended: None,
            last_sound: Instant::now(),
        });
        #[cfg(windows)]
        self.desktop.withdraw_call_offer();
        if let Ok(source) = source
            && let Err(error) = self.start_transcription(id, source, Some(shared))
        {
            self.notice(error, true);
        }
        self.meetings.open = Some(id);
        self.refresh_ready_status();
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
            start_ms: meeting.transcribed_ms,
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

    fn delete_meeting(&mut self, id: u64) -> Result<(), &'static str> {
        if self
            .meetings
            .recording
            .as_ref()
            .is_some_and(|recording| recording.id == id)
        {
            return Err("Stop the recording before deleting the meeting.");
        }
        self.stop_playback();
        let running: Vec<_> = [&self.meetings.transcribing, &self.meetings.separating]
            .into_iter()
            .filter_map(|flags| flags.get(&id))
            .collect();
        if running.is_empty() {
            store::delete(&self.data_dir, id)?;
        } else {
            // The running task removes the files when it stops.
            running
                .into_iter()
                .for_each(|cancel| cancel.store(true, Ordering::Relaxed));
            self.meetings.deleted.insert(id);
        }
        self.meetings.list.retain(|meeting| meeting.id != id);
        if self.meetings.open == Some(id) {
            self.meetings.open = None;
        }
        self.notice("Meeting deleted.", false);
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
        let track = store::track(&self.data_dir, id, 1);
        if !self.meeting(id)?.system_audio || !track.is_file() {
            return Err("This meeting has no recording of the call to tell speakers apart.");
        }
        let cancel = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&cancel);
        let waker = self.waker.clone();
        spawn("meeting-speakers", move || {
            let result = speakers::turns(&track, &flag);
            waker.post(Event::Meeting(Update::Speakers { id, result }));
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
            let result = crate::local::download(speakers::model(), &flag, &mut |received| {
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

    fn summarize(&mut self, id: u64, request: String) -> Result<(), &'static str> {
        let meeting = self.meeting(id)?;
        let transcript = meeting.text_for_reading();
        let needs_title = meeting.title.trim().is_empty();
        let guide = assist::Guide {
            notes: meeting.notes.clone(),
            request: request.trim().chars().take(500).collect(),
        };
        let (size, ask) = self.meeting_model().ok_or(assist::NEEDS_BACKEND)?;
        self.meetings.summarizing = Some(id);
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
            || meeting.summary.is_some()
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
        if let Err(error) = self.summarize(id, String::new()) {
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
            && let Err(error) = self.start_meeting()
        {
            self.notice(error, true);
        }
        self.dashboard
            .event("meeting_view", serde_json::json!({"ask_consent": !ready}));
    }

    #[cfg(windows)]
    fn call_changed(&mut self, call: Option<&'static str>) {
        self.meetings.call = call;
        match (&mut self.meetings.recording, call) {
            (Some(recording), Some(_)) => {
                recording.on_call = true;
                recording.call_ended = None;
            }
            (Some(recording), None) => recording.call_ended = Some(Instant::now()),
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
