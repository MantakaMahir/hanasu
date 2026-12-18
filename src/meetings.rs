//! Private meeting notes: record a call or a conversation on this computer,
//! transcribe it with the user's own speech service, and keep everything local.

pub mod assist;
pub mod awake;
// Only Windows reads call windows. The names it saved are used everywhere.
#[cfg_attr(not(windows), allow(dead_code))]
pub mod callnames;
#[cfg(windows)]
pub mod calls;
pub mod capture;
pub mod chats;
pub mod chunks;
pub mod echo;
pub mod export;
pub mod folders;
pub mod made_up;
pub mod speakers;
pub mod store;
pub mod transcribe;
pub mod wav;

use serde::{Deserialize, Serialize};
use std::path::Path;

/// Meeting preferences, kept beside the meetings so the `mcp` command can read them.
#[derive(Clone, Deserialize, Serialize)]
#[serde(default)]
pub struct Config {
    /// The user has seen the reminder to ask everyone before recording.
    pub consent_acknowledged: bool,
    pub record_system_audio: bool,
    /// Lets AI assistants read meetings through `hanasu-dictation mcp`.
    pub ai_access: bool,
    /// Tells remote speakers apart with a model on this computer.
    pub separate_speakers: bool,
    /// Writes the summary and a title when a meeting ends.
    pub auto_summary: bool,
    /// Offers to record when a call starts, and stops when it ends.
    pub watch_calls: bool,
    /// Names the other side from what the call app shows.
    pub call_names: bool,
    /// Starts and stops a recording from any app. Empty for none.
    pub shortcut: String,
    /// How summaries are shaped unless the user picks another template. Hanasu Pro.
    pub template: assist::Template,
    /// The user's own summary instructions for `Template::Custom`.
    pub custom_template: String,
    /// Where each meeting is also saved as Markdown once it has a summary. Hanasu Pro.
    pub save_folder: Option<String>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            consent_acknowledged: false,
            record_system_audio: true,
            ai_access: false,
            separate_speakers: false,
            auto_summary: true,
            watch_calls: true,
            call_names: true,
            shortcut: String::new(),
            template: assist::Template::Default,
            custom_template: String::new(),
            save_folder: None,
        }
    }
}

impl Config {
    pub fn load(data_dir: &Path) -> Self {
        store::read_json(data_dir, "settings.json")
    }

    pub fn save(&self, data_dir: &Path) -> Result<(), &'static str> {
        store::write_json(data_dir, "settings.json", self)
            .map_err(|_| "Hanasu couldn't save your meeting settings.")
    }
}

/// What the Meetings view asks for.
#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum Request {
    List,
    Open {
        id: u64,
    },
    /// Back to the list, so the open meeting stops being sent.
    Close,
    Start {
        #[serde(default)]
        folder: Option<u64>,
    },
    /// Records more of a finished meeting.
    Continue {
        id: u64,
    },
    /// Makes a meeting from an audio or video file.
    Upload {
        #[serde(default)]
        folder: Option<u64>,
    },
    Stop,
    Pause,
    Resume,
    AcknowledgeConsent,
    SaveOptions {
        record_system_audio: bool,
        ai_access: bool,
        separate_speakers: bool,
        auto_summary: bool,
        watch_calls: bool,
        call_names: bool,
    },
    /// What the user typed about a meeting, in parts like `workspace::Command::SaveNote`.
    SaveNotes {
        id: u64,
        revision: u64,
        part: u32,
        parts: u32,
        text: String,
    },
    /// The summary after the user edited it, in parts like the notes.
    SaveSummary {
        id: u64,
        revision: u64,
        part: u32,
        parts: u32,
        text: String,
    },
    SaveShortcut {
        shortcut: String,
    },
    /// The template summaries use by default, and the user's own one. Hanasu Pro.
    SaveTemplate {
        template: assist::Template,
        #[serde(default)]
        custom: String,
    },
    /// Saves meetings as Markdown in a folder the user picks. Hanasu Pro.
    ChooseSaveFolder,
    StopSaveFolder,
    SaveFolder {
        #[serde(default)]
        id: Option<u64>,
        name: String,
        color: String,
        icon: String,
    },
    DeleteFolder {
        id: u64,
    },
    Move {
        id: u64,
        folder: Option<u64>,
    },
    /// Puts microphone lines that repeat the call back in the transcript.
    ShowEchoes {
        id: u64,
    },
    Rename {
        id: u64,
        title: String,
    },
    RenameSpeaker {
        id: u64,
        speaker: String,
        name: String,
    },
    /// Moves a meeting to the trash.
    Delete {
        id: u64,
    },
    Restore {
        id: u64,
    },
    DeleteForever {
        id: u64,
    },
    EmptyTrash,
    Search {
        query: String,
    },
    Export {
        id: u64,
        format: export::Format,
    },
    ShowExports,
    Play {
        id: u64,
        start_ms: u64,
    },
    StopPlayback,
    Transcribe {
        id: u64,
    },
    /// Replaces the transcript with a new one of the whole recording.
    TranscribeAgain {
        id: u64,
    },
    SeparateSpeakers {
        id: u64,
    },
    DownloadSpeakerModel,
    CancelSpeakerModel,
    Summarize {
        id: u64,
        /// How to write it this time, such as “shorter”.
        #[serde(default)]
        request: String,
        /// The default template from Meeting options when missing.
        #[serde(default)]
        template: Option<assist::Template>,
    },
    /// Asks one meeting or several and keeps the answer in a chat. A chat with the ID of its
    /// meeting belongs to that meeting's page. `from` and `to` are milliseconds
    /// since 1970 and limit the meetings by when they started.
    Chat {
        chat: u64,
        question: String,
        #[serde(default)]
        meeting: Option<u64>,
        #[serde(default)]
        folder: Option<u64>,
        #[serde(default)]
        from: Option<u64>,
        #[serde(default)]
        to: Option<u64>,
        /// The date where the user is, for questions about “today”.
        today: String,
    },
    DeleteChat {
        chat: u64,
    },
}

/// Whether this computer can record its own sound next to the microphone.
pub fn system_audio_supported() -> bool {
    #[cfg(target_os = "macos")]
    {
        macos_version().is_some_and(|version| version >= (14, 6))
    }
    #[cfg(not(target_os = "macos"))]
    {
        true
    }
}

/// A sentence for the Meetings view about what gets recorded on this system.
pub fn system_audio_note() -> &'static str {
    if cfg!(any(windows, target_os = "linux")) {
        "Your microphone plus the other people on the call."
    } else if system_audio_supported() {
        "Your microphone plus the other people on the call. macOS asks for permission once."
    } else {
        "Microphone only. The other people need macOS 14.6 or later."
    }
}

#[cfg(target_os = "macos")]
fn macos_version() -> Option<(u32, u32)> {
    let mut buffer = [0_u8; 32];
    let mut size = buffer.len();
    let status = unsafe {
        libc::sysctlbyname(
            c"kern.osproductversion".as_ptr(),
            buffer.as_mut_ptr().cast(),
            &mut size,
            std::ptr::null_mut(),
            0,
        )
    };
    if status != 0 {
        return None;
    }
    let text = std::str::from_utf8(buffer.get(..size)?).ok()?;
    let mut parts = text.trim_end_matches('\0').split('.');
    let major = parts.next()?.parse().ok()?;
    let minor = parts
        .next()
        .and_then(|minor| minor.parse().ok())
        .unwrap_or(0);
    Some((major, minor))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn meeting_settings_default_to_private_and_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let config = Config::load(dir.path());
        assert!(config.auto_summary && config.watch_calls);
        assert!(!config.ai_access && !config.consent_acknowledged && config.record_system_audio);
        Config {
            ai_access: true,
            ..config
        }
        .save(dir.path())
        .unwrap();
        assert!(Config::load(dir.path()).ai_access);
    }

    #[test]
    fn dashboard_requests_use_an_action_tag() {
        let request: Request =
            serde_json::from_str(r#"{"action":"export","id":5,"format":"srt"}"#).unwrap();
        assert!(matches!(
            request,
            Request::Export {
                id: 5,
                format: export::Format::Srt
            }
        ));
        let request: Request = serde_json::from_str(
            r#"{"action":"chat","chat":7,"question":"What?","from":5,"today":"Friday"}"#,
        )
        .unwrap();
        assert!(matches!(
            request,
            Request::Chat {
                chat: 7,
                meeting: None,
                from: Some(5),
                ..
            }
        ));
    }
}
