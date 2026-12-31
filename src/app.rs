use crate::assist::{self, JobAssist};
use crate::audio::{self, Clip, Devices, MAX_RECORDING, OutputMute, Playback, Recording};
use crate::chatgpt;
use crate::cleanup;
use crate::clip;
use crate::dashboard::{Command, Dashboard, ProviderUpdate};
use crate::delivery::{self, Delivery, PendingDelivery};
use crate::library::{self, Library, Replacement, Snippet, Style};
use crate::license;
use crate::local;
use crate::modes;
use crate::recovery::{self, Unfinished};
use crate::settings::{
    self, AppStyle, CleanupEndpoint, CleanupEngine, CleanupPrompt, CustomEndpoint, Provider,
    Settings, ShortcutBehavior,
};
use crate::status::StatusWindow;
use crate::textmodel;
use crate::tiny;
use crate::transcription::{PostProcess, Source, TextBackend, TranscriptionClient};
use crate::updater::{self, Download, Package, Update};
use crate::{transfer, words};
use global_hotkey::hotkey::HotKey;
use global_hotkey::{GlobalHotKeyEvent, HotKeyState};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant};
use tray_icon::menu::{
    CheckMenuItem, Menu, MenuEvent, MenuId, MenuItem, PredefinedMenuItem, Submenu,
};
use tray_icon::{Icon, TrayIcon, TrayIconBuilder};
use zeroize::Zeroizing;

#[cfg_attr(windows, path = "app/windows.rs")]
#[cfg_attr(not(windows), path = "app/unix.rs")]
mod platform;
mod syncing;
mod workspace;

mod assist_flow;

mod meetings_ui;

mod mode_flow;

use platform::{Desktop, Waker};
pub use platform::{message_box, run};

/// The system shortcut slot (GNOME on Wayland) that starts and stops a meeting.
const MEETING_SLOT: usize = 4;
const APP_NAME: &str = "Hanasu";
const TICK_MS: u32 = 16;
const VERSION: &str = env!("CARGO_PKG_VERSION");
const SOURCE_URL: &str = env!("CARGO_PKG_REPOSITORY");
const RELEASES_URL: &str = concat!(
    env!("CARGO_PKG_REPOSITORY"),
    "/releases/tag/v",
    env!("CARGO_PKG_VERSION")
);
/// The argument Hanasu gets when the system starts it at login.
const AT_LOGIN: &str = "--at-login";
const LICENSE_URL: &str = concat!(env!("CARGO_PKG_REPOSITORY"), "/blob/main/LICENSE");
const ISSUES_URL: &str = concat!(env!("CARGO_PKG_REPOSITORY"), "/issues");
const PRO_URL: &str = "https://hanasu.gotiq.co/pricing/#pro";
const TAP_TIME: Duration = Duration::from_millis(250);
/// How long to wait before looking for a new version again.
const UPDATE_INTERVAL: Duration = Duration::from_secs(6 * 60 * 60);
/// A second press this soon after a quick tap makes a double tap, which locks recording on.
const DOUBLE_TAP: Duration = Duration::from_millis(400);
/// The id that a chosen mouse button reports in place of a keyboard shortcut.
const MOUSE_SHORTCUT: u32 = 0xFFFF_FF01;
/// The id of a press that came from a shortcut the system holds.
const SYSTEM_SHORTCUT: u32 = 0xFFFF_FF02;

/// Whether a press at `now` completes a double tap: a quick first tap, then a quick press.
fn is_double_tap(first_press: Instant, released: Option<Instant>, now: Instant) -> bool {
    released.is_some_and(|released| {
        released.saturating_duration_since(first_press) < TAP_TIME
            && now.saturating_duration_since(released) <= DOUBLE_TAP
    })
}

#[cfg(test)]
mod double_tap_tests {
    use super::*;

    #[test]
    fn only_two_quick_taps_make_a_double_tap() {
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        assert!(is_double_tap(start, Some(at(120)), at(300)));
        assert!(is_double_tap(start, Some(at(240)), at(640)));
        // The first press was held, not tapped.
        assert!(!is_double_tap(start, Some(at(600)), at(700)));
        // The second press came too late.
        assert!(!is_double_tap(start, Some(at(120)), at(900)));
        // The shortcut hasn't been released yet.
        assert!(!is_double_tap(start, None, at(100)));
    }
}

fn version_parts(version: &str) -> Option<(u64, u64, u64)> {
    let mut parts = version.split(['.', '-']);
    Some((
        parts.next()?.parse().ok()?,
        parts.next()?.parse().ok()?,
        parts.next()?.parse().ok()?,
    ))
}

fn update_from(settings: &Settings, existing_install: bool) -> Option<String> {
    if !settings.show_whats_new {
        return None;
    }
    match &settings.last_seen_version {
        Some(previous)
            if version_parts(previous)
                .zip(version_parts(VERSION))
                .is_some_and(|(old, new)| old < new) =>
        {
            Some(previous.clone())
        }
        None if existing_install => Some(String::new()),
        _ => None,
    }
}

fn release_notes() -> &'static [&'static str] {
    match VERSION {
        "0.4.2" => &["The ChatGPT subscription provider is now labeled Codex throughout Hanasu."],
        "0.4.3" => &[
            "Removed the side scrollbar so the dashboard reads cleaner; scrolling still works with the wheel or keyboard.",
        ],
        "0.4.4" => &[
            "Setup shows the ChatGPT account Codex is signed in with, and you can sign out of it from Setup.",
            "Check for updates automatically and install them from About.",
        ],
        "0.4.5" => &[
            "Connect ChatGPT installs the required helper on Windows and opens browser sign-in.",
            "Try dictation shows your first transcript and copies it to the clipboard.",
        ],
        "0.4.6" => &[
            "Set shortcuts by pressing the keys you want to use.",
            "Changes in Settings save automatically.",
        ],
        "0.4.7" => &[
            "Sign in with ChatGPT in your browser. Hanasu no longer downloads or needs the Codex helper.",
            "Sign in once more after this update. Your settings and history are kept.",
        ],
        "0.4.8" => &[
            "A new dark look with a lavender-blue accent and the Inter typeface. Switch to Light in About.",
            "The floating indicator, tray icon, and app icon use the new colors.",
        ],
        "0.5.0" => &[
            "Transcribe on your own computer with 78 open-source speech models. Download one in Setup.",
            "A new dictation pill shows your voice live, with cancel and finish buttons.",
            "Every change saves automatically, and the window has a cleaner title bar.",
            "Windows: shortcuts can use the Win key, such as Ctrl+Win+Space.",
            "ChatGPT sign-in works with a code when another app is using its ports.",
        ],
        "0.9.0" => &[
            "Dictate into terminals, for Claude Code, Codex, and more. Your words are pasted on one line, and nothing runs until you press Enter.",
            "Hanasu Pro: make your own modes. One shortcut writes an email, another turns your words into a prompt or translates them.",
            "Try Hanasu Pro free for 14 days, with no card. Start in Hanasu Pro in the sidebar.",
        ],
        "0.8.1" => &[
            "TinyASR is now one model for 73 languages. Speak, and Hanasu hears which language it is and downloads it the first time you use it.",
            "TinyASR is the recommended model, and it splits long dictations into paragraphs.",
            "When a new version is out, Hanasu asks if you want to update. You can skip a version.",
            "Setup now compares transcribing on this computer with ChatGPT, so you can choose.",
            "Hanasu Pro and About have their own pages in the sidebar.",
            "New installs start with your computer, quietly in the background. Change it under Launch at login in Settings.",
            "Clean up text with your ChatGPT sign-in while transcribing on this computer. Choose it in Styles, under Cleanup model.",
        ],
        "0.8.0" => &[
            "New installs transcribe on your own computer, with no account. If you use ChatGPT, nothing changes for you.",
            "38 small TinyASR models, with 50 more languages to choose from. Download one in Settings → Transcription.",
            "ChatGPT sign-in is now marked unofficial: OpenAI doesn't support it, and it may stop working.",
        ],
        "0.7.2" => &[
            "New installs on Windows dictate by holding Ctrl+Win. To switch, open Settings → Recording → Dictation shortcut and press Ctrl+Win.",
            "New installs save recordings with your history, so you can play them back.",
            "Linux Wayland: Ctrl no longer stays held down after Hanasu pastes.",
        ],
        "0.7.1" => &[
            "Hanasu Pro: summary templates for sales calls, one-on-ones, interviews, stand-ups, lectures, or your own.",
            "Hanasu Pro: save every meeting to a folder as Markdown, such as an Obsidian vault.",
            "Everything that was free stays free. Get Hanasu Pro once for $29 at hanasu.gotiq.co.",
        ],
        "0.7.0" => &[
            "A new look, with ChatGPT, Offline, and Custom setup in Settings.",
            "Meetings: folders, trash, record more of a meeting, upload a recording, and a record shortcut.",
            "Ask has its own tab in each meeting, and answers link to the moment they come from.",
            "Cleaner transcripts: the call's echo is removed, and made-up lines are dropped.",
            "On Windows, people on Zoom, Teams, and Meet calls get their real names.",
            "Edit a meeting summary, find words in a transcript, and transcribe again.",
        ],
        "0.6.0" => &[
            "Meetings: record a call on your computer, then search it, summarize it, and ask questions.",
            "Notes: write and dictate notes, and transcribe audio and video files.",
            "Voice editing: select text in any app and say what to change. Set the shortcut in Styles.",
            "Longer dictation of up to 30 minutes, hands-free with a double tap, and recovery if something fails.",
            "Clean up text with a model on your own computer, or translate as you dictate.",
            "Sync your dictionary and snippets through a folder you choose, and see your stats.",
        ],
        _ => &[],
    }
}

#[cfg(test)]
mod update_tests {
    use super::*;

    #[test]
    fn release_notes_are_for_upgrades_and_respect_the_preference() {
        let mut settings = Settings::default();
        assert_eq!(update_from(&settings, false), None);
        assert_eq!(update_from(&settings, true), Some(String::new()));

        settings.last_seen_version = Some("0.0.1".into());
        assert_eq!(update_from(&settings, true).as_deref(), Some("0.0.1"));
        settings.show_whats_new = false;
        assert_eq!(update_from(&settings, true), None);

        settings.show_whats_new = true;
        settings.last_seen_version = Some(VERSION.into());
        assert_eq!(update_from(&settings, true), None);
        settings.last_seen_version = Some("999.0.0".into());
        assert_eq!(update_from(&settings, true), None);
    }
}

/// What happens to the audio of an unfinished dictation once its result arrives.
enum AudioFate {
    Discard,
    Keep,
    /// Decided by whether pasting or copying the text works.
    AfterDelivery,
}

struct Transcript {
    text: String,
    /// Formatted text from a rich snippet, pasted where apps accept it.
    html: Option<String>,
    audio_ms: u64,
    style: Style,
    wav: Option<Vec<u8>>,
}

type Feedback = Result<Option<Transcript>, &'static str>;

struct ModelDownload {
    id: &'static str,
    received: u64,
    size: u64,
    cancelled: Arc<AtomicBool>,
}

enum Event {
    HotkeyPressed {
        id: u32,
    },
    HotkeyReleased {
        id: u32,
        at: Instant,
    },
    Menu(MenuEvent),
    /// A Win-key combination pressed in a shortcut field.
    #[cfg(windows)]
    ShortcutCaptured {
        ctrl: bool,
        alt: bool,
        shift: bool,
        key: String,
    },
    #[cfg(windows)]
    OpenDashboard,
    Dashboard(Command),
    Devices(Result<Devices, &'static str>),
    ChatGptChecked(Result<chatgpt::Account, chatgpt::SetupError>),
    ChatGptSignInPage(chatgpt::SignInPage),
    ChatGptSignedIn(Result<chatgpt::Account, chatgpt::SetupError>),
    ChatGptLogout(Result<(), chatgpt::SetupError>),
    ModelProgress {
        id: &'static str,
        received: u64,
    },
    ModelDownloaded {
        id: &'static str,
        result: Result<(), &'static str>,
    },
    UpdateChecked(Result<Option<Update>, &'static str>, bool),
    /// Time to look for an update again, for people who keep Hanasu running for days.
    UpdateDue,
    UpdateDownloaded(Result<Download, &'static str>),
    #[cfg(target_os = "linux")]
    UpdateInstalled(Result<(), &'static str>),
    Started {
        /// The chosen microphone was missing, so the system default is recording.
        fell_back: bool,
    },
    /// The microphone has sent only silence since recording started.
    SilentInput,
    /// A long recording is being transcribed in pieces; `piece` counts from 1.
    Progress {
        piece: usize,
        pieces: usize,
    },
    /// The cleanup backend's answer for edit by voice, a quick edit, or the assistant.
    Rewritten(Result<String, &'static str>),
    /// The dictation is in a language that has to be downloaded first.
    LanguageDownload(String),
    /// The words heard so far, while recording with live preview on.
    LiveText(String),
    Sync(crate::sync::Message),
    Processing,
    Finished {
        result: Feedback,
        cancelled: bool,
    },
    Meeting(meetings_ui::Update),
    /// Progress from file transcription.
    Workspace(crate::media::Update),
}

struct Job {
    source: Source,
    style: Style,
    cleanup: Option<PostProcess>,
    languages: Vec<String>,
    dictionary: Vec<String>,
    snippets: Vec<Snippet>,
    replacements: Vec<Replacement>,
    input: Input,
    keep_audio: bool,
    assist: Option<JobAssist>,
    /// Show words while recording, when the source is an on-device model.
    live: bool,
}

enum Input {
    Microphone {
        device: Option<String>,
        channel: Option<u16>,
        stop: Receiver<Stop>,
        /// Where the audio is written while recording, so it survives a crash.
        spool: Option<PathBuf>,
    },
    File(PathBuf),
    /// The audio file of an unfinished dictation.
    Unfinished(PathBuf),
}

enum Stop {
    Transcribe,
    Discard,
}

fn worker(jobs: Receiver<Job>, waker: Waker, level: Arc<AtomicU32>) {
    let mut client = TranscriptionClient::new();
    while let Ok(Job {
        source,
        style,
        cleanup,
        languages,
        dictionary,
        snippets,
        replacements,
        input,
        keep_audio,
        mut assist,
        live,
    }) = jobs.recv()
    {
        let mut cancelled = false;
        let result = (|| {
            let client = client.as_mut().map_err(|&mut error| error)?;
            client.ready(source.destination())?;
            let microphone = matches!(input, Input::Microphone { .. });
            let recorded = match input {
                Input::Microphone {
                    device,
                    channel,
                    stop,
                    spool,
                } => {
                    match stop.try_recv() {
                        Ok(Stop::Transcribe) => return Ok(None),
                        Ok(Stop::Discard) | Err(mpsc::TryRecvError::Disconnected) => {
                            cancelled = true;
                            return Ok(None);
                        }
                        Err(mpsc::TryRecvError::Empty) => {}
                    }
                    let mut recording =
                        Recording::start(device.as_deref(), channel, &level, spool.as_deref())?;
                    waker.post(Event::Started {
                        fell_back: recording.fell_back(),
                    });
                    if let Source::Local(model) = source {
                        std::thread::spawn(move || local::preload(model));
                    }
                    if let Some(TextBackend::OnDevice(model)) =
                        cleanup.as_ref().map(|cleanup| &cleanup.backend)
                    {
                        let model = *model;
                        std::thread::spawn(move || textmodel::preload(model));
                    }
                    let preview = match source {
                        Source::Local(model) if live => {
                            let waker = std::sync::Mutex::new(waker.clone());
                            Some(crate::live::LivePreview::new(
                                model,
                                &dictionary,
                                &languages,
                                move |text| {
                                    if let Ok(waker) = waker.lock() {
                                        waker.post(Event::LiveText(text));
                                    }
                                },
                            ))
                        }
                        _ => None,
                    };
                    let finished =
                        wait_for_recording(&mut recording, &stop, &waker, preview.as_ref());
                    // Stops a preview in progress before the final transcript starts.
                    drop(preview);
                    if !finished? {
                        drop(recording);
                        cancelled = true;
                        return Ok(None);
                    }
                    waker.post(Event::Processing);
                    recording.finish()?
                }
                Input::File(path) => Some(audio::load_clip(&path)?),
                Input::Unfinished(path) => Some(recovery::load(&path)?),
            };
            let Some(Clip { mut pcm, audio_ms }) = recorded else {
                return Ok(None);
            };
            if microphone && clip::is_silent(&pcm) {
                return Err(audio::SILENT);
            }
            let saved_audio = keep_audio.then(|| clip::wav(&pcm)).transpose()?;
            let gain = clip::speech_gain(&pcm);
            clip::apply_gain(&mut pcm, gain);
            let pieces = clip::pieces(&pcm);
            let mut texts = Vec::with_capacity(pieces.len());
            for (index, piece) in pieces.iter().enumerate() {
                if pieces.len() > 1 {
                    waker.post(Event::Progress {
                        piece: index + 1,
                        pieces: pieces.len(),
                    });
                }
                let wav = clip::wav(&pcm[piece.clone()])?;
                let text = if languages.is_empty() {
                    client.transcribe(&source, wav, &dictionary)?
                } else {
                    client.transcribe_with_languages(&source, wav, &dictionary, &languages)?
                };
                texts.extend(text);
            }
            drop(pcm);
            Ok(clip::join(texts).map(|text| {
                let mut expanded = library::apply_snippets(text, &snippets);
                if expanded.matched {
                    return Transcript {
                        style: Style::Verbatim,
                        text: expanded.text,
                        html: expanded.html,
                        audio_ms,
                        wav: saved_audio,
                    };
                }
                expanded.text = assist::spoken_file_names(&expanded.text);
                let cleaned = if let Some(assist) = &mut assist {
                    assist::clean(client, assist, &expanded.text, false)
                } else {
                    cleanup
                        .as_ref()
                        .and_then(|cleanup| client.clean_up(cleanup, &expanded.text))
                };
                let style = if cleaned.is_some() {
                    style
                } else {
                    Style::Verbatim
                };
                // Rules and inline snippets run last, so cleanup can't undo them.
                let rules =
                    words::expand(&cleaned.unwrap_or(expanded.text), &snippets, &replacements);
                Transcript {
                    style,
                    text: rules.text,
                    html: rules.html,
                    audio_ms,
                    wav: saved_audio,
                }
            }))
        })();
        waker.post(Event::Finished { result, cancelled });
    }
}

/// The on-device text models for Styles, with the one that suits this computer marked.
/// Empty when this processor can't run them, which hides the option.
fn text_models_state() -> Vec<serde_json::Value> {
    if !textmodel::supported() {
        return Vec::new();
    }
    let recommended = textmodel::recommended_here();
    textmodel::catalog()
        .iter()
        .map(|model| {
            serde_json::json!({
                "id": model.id,
                "name": model.name,
                "description": model.description,
                "license": model.license,
                "parameters": model.parameters,
                "languages": model.languages,
                "recommended": model.id == recommended,
                "size": model.size,
                "installed": local::installed(model),
            })
        })
        .collect()
}

/// A downloadable speech or text model. The two catalogs share the download code.
fn find_model(id: &str) -> Option<&'static local::CatalogModel> {
    local::find(id).or_else(|| textmodel::find(id))
}

fn wait_for_recording(
    recording: &mut Recording,
    stop: &Receiver<Stop>,
    waker: &Waker,
    preview: Option<&crate::live::LivePreview>,
) -> Result<bool, &'static str> {
    let until = Instant::now() + MAX_RECORDING;
    let mut warned = false;
    loop {
        let remaining = until.saturating_duration_since(Instant::now());
        match stop.recv_timeout(remaining.min(Duration::from_millis(100))) {
            Ok(Stop::Transcribe) => return Ok(true),
            Ok(Stop::Discard) | Err(mpsc::RecvTimeoutError::Disconnected) => return Ok(false),
            Err(mpsc::RecvTimeoutError::Timeout) => {
                recording.collect()?;
                if let Some(error) = recording.failure() {
                    return Err(error);
                }
                if !warned && recording.silent_for(audio::SILENCE_WARNING) {
                    warned = true;
                    waker.post(Event::SilentInput);
                }
                if remaining.is_zero() {
                    return Ok(true);
                }
                if let Some(preview) = preview {
                    preview.tick(recording);
                }
            }
        }
    }
}

enum Phase {
    Idle,
    Listening {
        stop: Sender<Stop>,
        shortcut: Option<ShortcutPress>,
    },
    Cancelling,
    ChoosingFile,
    Transcribing,
    Delivering(PendingDelivery),
}

/// What started a dictation, which decides how its text is cleaned up.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Trigger {
    /// The main shortcut, Home, or a file.
    Dictation,
    /// The separate shortcut for the style chosen in Styles.
    Cleanup,
    /// The shortcut of one of the person's own modes, by its id.
    Mode(u32),
}

struct ShortcutPress {
    id: u32,
    at: Instant,
    behavior: ShortcutBehavior,
    /// When the shortcut was released after a quick tap.
    released: Option<Instant>,
    /// A double tap keeps recording on until the shortcut is pressed again.
    hands_free: bool,
}

enum JobDestination {
    Dictation,
    Import,
    Replace(u64),
}

#[derive(serde::Serialize)]
#[serde(tag = "status", content = "message", rename_all = "snake_case")]
enum ChatGptConnection {
    Unchecked,
    Checking,
    SignInRequired,
    SigningIn,
    SigningOut,
    SignedIn,
    Failed(&'static str),
}

impl From<chatgpt::SetupError> for ChatGptConnection {
    fn from(error: chatgpt::SetupError) -> Self {
        match error {
            chatgpt::SetupError::SignInRequired => Self::SignInRequired,
            chatgpt::SetupError::Other(message) => Self::Failed(message),
        }
    }
}

struct App {
    tray: Option<Tray>,
    status: StatusWindow,
    settings: Settings,
    dashboard: Dashboard,
    dashboard_ready: bool,
    library: Library,
    library_error: Option<&'static str>,
    data_dir: PathBuf,
    audio_devices: Devices,
    playback: Option<(Option<u64>, Playback)>,
    playback_event_at: Option<Instant>,
    output_mute: Option<OutputMute>,
    chatgpt_connection: ChatGptConnection,
    chatgpt_account: Option<chatgpt::Account>,
    chatgpt_sign_in: Option<chatgpt::SignIn>,
    /// The code to type into the sign-in page, when it needs one.
    chatgpt_code: Option<String>,
    /// The on-device model being downloaded, and the flag that cancels it.
    model_download: Option<ModelDownload>,
    waker: Waker,
    level: Arc<AtomicU32>,
    loudness: audio::Loudness,
    /// The last microphone level sent to Home's waveform.
    dashboard_level: f32,
    registered: [Option<HotKey>; 5],
    /// The shortcuts of the person's own modes, with each mode's id.
    mode_hotkeys: Vec<(u32, HotKey)>,
    capturing_shortcut: bool,
    registered_cancel: Option<HotKey>,
    worker: Sender<Job>,
    phase: Phase,
    microphone_open: bool,
    key_down: Option<u32>,
    destination: JobDestination,
    update_from: Option<String>,
    /// A fresh install shows the onboarding steps until they are closed.
    welcome: bool,
    update_package: Option<Package>,
    available_update: Option<Update>,
    update_checking: bool,
    update_installing: bool,
    update_message: &'static str,
    /// Ask about the available update in a popup.
    update_offer: bool,
    #[cfg(target_os = "linux")]
    restart_after_update: bool,
    paste_dictation: bool,
    /// The app in focus when the current dictation started, for stats.
    dictation_app: Option<String>,
    released_at: Option<Instant>,
    overlay_until: Option<Instant>,
    /// A quick tap of a held shortcut stops recording at this release, unless a second
    /// tap follows within `DOUBLE_TAP`.
    tap_stop: Option<Instant>,
    /// The unfinished dictation whose audio the current job writes or reads.
    spool: Option<u64>,
    unfinished: Vec<Unfinished>,
    /// Edit by voice, a quick edit, or the assistant in progress.
    flow: assist_flow::Flow,
    meetings: meetings_ui::Meetings,
    sync: syncing::SyncState,
    desktop: Desktop,
    /// The file transcription queue.
    workspace: workspace::Workspace,
}

impl App {
    fn new(
        desktop: Desktop,
        tray: Option<Tray>,
        status: StatusWindow,
        dashboard: Dashboard,
        waker: Waker,
        data_dir: PathBuf,
    ) -> Result<Self, &'static str> {
        let library = Library::load(&data_dir);
        let library_error = library.as_ref().err().copied();
        let saved = Settings::load();
        let settings_error = saved.as_ref().err().copied();
        let mut settings = saved.unwrap_or_default();
        let registered = settings
            .hotkey()
            .ok()
            .filter(|&key| desktop.register(key).is_ok());

        let level = Arc::new(AtomicU32::new(0));
        let worker_level = Arc::clone(&level);
        let worker_events = waker.clone();
        let (commands, command_receiver) = mpsc::channel();
        std::thread::Builder::new()
            .name("dictation".into())
            .spawn(move || worker(command_receiver, worker_events, worker_level))
            .map_err(|_| "Couldn't start the dictation worker.")?;

        let existing_install = Settings::exists() || data_dir.join("library.json").is_file();
        let update_from = settings_error
            .is_none()
            .then(|| update_from(&settings, existing_install))
            .flatten();
        let welcome = settings_error.is_none() && !existing_install;
        if welcome && Package::current().is_some_and(Package::is_installed) {
            settings.advanced.launch_at_login = true;
        }
        let cleanup_hotkey = settings
            .cleanup_hotkey()
            .ok()
            .flatten()
            .filter(|key| Some(*key) != registered && desktop.register(*key).is_ok());
        let unfinished = recovery::list(&data_dir);
        let mut registered = [registered, cleanup_hotkey, None, None, None];
        for (slot, key) in settings
            .assist_hotkeys()
            .unwrap_or_default()
            .into_iter()
            .enumerate()
        {
            if let Some(key) = key
                && !registered.contains(&Some(key))
                && desktop.register(key).is_ok()
            {
                registered[slot + 2] = Some(key);
            }
        }
        let meetings = meetings_ui::Meetings::load(&data_dir);
        let workspace = workspace::Workspace::default();
        let sync = syncing::SyncState::new(&data_dir, &waker, &settings.sync)?;
        let mut app = Self {
            tray,
            status,
            settings,
            dashboard,
            dashboard_ready: false,
            library: library.unwrap_or_default(),
            library_error,
            data_dir,
            audio_devices: Devices::default(),
            playback: None,
            playback_event_at: None,
            output_mute: None,
            chatgpt_connection: ChatGptConnection::Unchecked,
            chatgpt_account: None,
            chatgpt_sign_in: None,
            chatgpt_code: None,
            model_download: None,
            waker,
            level,
            loudness: audio::Loudness::new(),
            dashboard_level: 0.0,
            registered,
            mode_hotkeys: Vec::new(),
            capturing_shortcut: false,
            registered_cancel: None,
            worker: commands,
            phase: Phase::Idle,
            microphone_open: false,
            key_down: None,
            destination: JobDestination::Dictation,
            update_from,
            welcome,
            update_package: Package::current(),
            available_update: None,
            update_checking: false,
            update_installing: false,
            update_message: "",
            update_offer: false,
            #[cfg(target_os = "linux")]
            restart_after_update: false,
            paste_dictation: false,
            dictation_app: None,
            released_at: None,
            overlay_until: None,
            tap_stop: None,
            spool: None,
            unfinished,
            flow: assist_flow::Flow::default(),
            meetings,
            sync,
            desktop,
            workspace,
        };
        if let Err(error) = app
            .desktop
            .set_mouse_button(app.settings.dictation.mouse_button, &app.waker)
        {
            app.log(error);
        }
        app.apply_tray_setting()?;
        app.refresh_tray_languages();
        app.register_meeting_shortcut();
        app.register_modes();
        let waker = std::sync::Mutex::new(app.waker.clone());
        tiny::on_download(move |language| {
            if let Ok(waker) = waker.lock() {
                waker.post(Event::LanguageDownload(language));
            }
        });
        #[cfg(windows)]
        app.watch_calls();
        app.prune_saved_history();
        // Earlier releases kept a Codex helper here. Signing in no longer needs it.
        let _ = std::fs::remove_dir_all(app.data_dir.join("codex"));
        if app.settings.uses_chatgpt()
            && let Err(error) = app.check_chatgpt()
        {
            app.chatgpt_connection = ChatGptConnection::Failed(error);
        }
        app.refresh_ready_status();
        // Starting with the computer shouldn't put a window in the way.
        let at_login = !app.welcome && std::env::args().nth(1).as_deref() == Some(AT_LOGIN);
        if !(app.settings.start_hidden || at_login)
            || app.registered[0].is_none()
            || !app.tray_visible()
            || app.update_from.is_some()
            || (app.settings.provider == Provider::Custom && app.provider_issue().is_some())
            || settings_error.is_some()
        {
            app.dashboard.show();
        }
        if let Some(error) = settings_error {
            app.complete(error);
            app.log(error);
        } else if app.update_from.is_none()
            && app
                .settings
                .last_seen_version
                .as_deref()
                .and_then(version_parts)
                < version_parts(VERSION)
        {
            // Establish a baseline on a fresh install, and remember updates while notices are off.
            app.settings.last_seen_version = Some(VERSION.into());
            if let Err(error) = app.settings.save() {
                app.log(error);
            }
        }
        app.log("Hanasu started.");
        if app.settings.advanced.launch_at_login
            && let Err(error) = platform::set_autostart(true)
        {
            app.log(error);
        }
        Ok(app)
    }

    fn update_settings(&mut self, mut settings: Settings) -> Result<(), &'static str> {
        if !matches!(self.phase, Phase::Idle) {
            return Err("Wait for the current dictation before saving settings.");
        }
        settings.normalize_active_language();
        let requested = settings.hotkeys()?;
        settings.mode_hotkeys()?;
        let previous = self.settings.hotkeys().ok();
        let mut desired = self.registered;
        let mut new_keys = Vec::new();
        if self.desktop.shortcut_limit().is_none() {
            for (index, hotkey) in requested.into_iter().enumerate() {
                desired[index] = hotkey;
                let Some(key) = hotkey.filter(|key| !self.registered.contains(&Some(*key))) else {
                    continue;
                };
                if let Err(error) = self.desktop.register(key) {
                    if previous.is_some_and(|before| before[index] == Some(key)) {
                        desired[index] = None;
                        continue;
                    }
                    new_keys
                        .into_iter()
                        .for_each(|key| self.desktop.unregister(key));
                    return Err(error);
                }
                new_keys.push(key);
            }
        }
        let mouse_changed = settings.dictation.mouse_button != self.settings.dictation.mouse_button;
        if mouse_changed
            && let Err(error) = self
                .desktop
                .set_mouse_button(settings.dictation.mouse_button, &self.waker)
        {
            new_keys
                .into_iter()
                .for_each(|key| self.desktop.unregister(key));
            // Linux releases the old button before taking the new one.
            let _ = self
                .desktop
                .set_mouse_button(self.settings.dictation.mouse_button, &self.waker);
            return Err(error);
        }
        let startup_changed =
            settings.advanced.launch_at_login != self.settings.advanced.launch_at_login;
        let result = (|| {
            if startup_changed {
                platform::set_autostart(settings.advanced.launch_at_login)?;
            }
            if let Err(error) = settings.save() {
                if startup_changed {
                    let _ = platform::set_autostart(self.settings.advanced.launch_at_login);
                }
                return Err(error);
            }
            Ok(())
        })();
        if let Err(error) = result {
            new_keys
                .into_iter()
                .for_each(|key| self.desktop.unregister(key));
            if mouse_changed {
                let _ = self
                    .desktop
                    .set_mouse_button(self.settings.dictation.mouse_button, &self.waker);
            }
            return Err(error);
        }
        for key in self
            .registered
            .into_iter()
            .flatten()
            .filter(|key| !desired.contains(&Some(*key)))
        {
            self.desktop.unregister(key);
        }
        if self.registered != desired {
            self.key_down = None;
        }
        self.registered = desired;
        self.settings = settings;
        self.refresh_ready_status();
        self.refresh_tray_languages();
        Ok(())
    }

    fn refresh_dashboard(&self) {
        #[cfg(target_os = "macos")]
        self.dashboard.set_theme(self.settings.theme);
        if self.dashboard_ready {
            let stats = self.library.stats.summary();
            let custom_key = self
                .settings
                .custom_endpoint
                .as_ref()
                .filter(|_| self.settings.provider == Provider::Custom)
                .map(|endpoint| self.settings.endpoint_key(&endpoint.url))
                .transpose();
            self.dashboard.event(
                "state",
                serde_json::json!({
                    "settings": self.settings,
                    "style": self.settings.style(),
                    "license": self.settings.license().map(|license| serde_json::json!({
                        "plan": license.plan,
                        "order": license.order,
                        "expires": license.expires,
                        "active": license.active(),
                    })),
                    "pro": self.settings.has_pro(),
                    "trial": self.settings.trial_started.map(|started| serde_json::json!({
                        "active": self.settings.on_trial(),
                        "ends": started.saturating_add(license::TRIAL),
                    })),
                    "trial_just_ended": self.settings.trial_just_ended(),
                    "modes_available": self.mode_hotkeys.iter().map(|(id, _)| id).collect::<Vec<_>>(),
                    "can_clean_up": self.settings.can_clean_up(),
                    "has_cleanup_key": self.settings.cleanup_endpoint.as_ref().and_then(|endpoint| endpoint.url().ok()).is_some_and(|url| !matches!(self.settings.endpoint_key(url.as_str()), Ok(None))),
                    "has_key": matches!(custom_key, Ok(Some(Some(_)))),
                    "custom_key_error": custom_key.err(),
                    "chatgpt": self.chatgpt_connection,
                    "chatgpt_account": self.chatgpt_account,
                    "chatgpt_code": self.chatgpt_code,
                    "local_models": local::catalog().iter().map(|model| serde_json::json!({
                        "id": model.id,
                        "name": model.name,
                        "description": model.description,
                        "license": model.license,
                        "parameters": model.parameters,
                        "languages": model.languages,
                        "recommended": model.recommended,
                        "size": if local::installed(model) {
                            local::installed_size(model)
                        } else {
                            local::download_size(model, &self.settings.dictation.languages)
                        },
                        "engine": model.engine,
                        "installed": local::installed(model),
                    })).collect::<Vec<_>>(),
                    "text_models": text_models_state(),
                    "model_download": self.model_download.as_ref().map(|download| serde_json::json!({"id": download.id, "received": download.received, "size": download.size})),
                    "key_store": settings::KEY_STORE,
                    "platform": if cfg!(windows) { "Windows" } else if cfg!(target_os = "macos") { "Mac" } else { "Linux" },
                    "default_shortcut": settings::DEFAULT_SHORTCUT,
                    "shortcut_available": self.registered[0].is_some(),
                    "cleanup_shortcut_available": self.registered[1].is_some(),
                    "assist": assist_flow::dashboard_state(&self.registered),
                    "max_recording_seconds": MAX_RECORDING.as_secs(),
                    "shortcut_limit": self.desktop.shortcut_limit(),
                    "system_shortcut": platform::system_shortcut(),
                    "can_show_tray": self.tray.is_some(),
                    "can_float": self.status.available(),
                    "version": VERSION,
                    "update_from": self.update_from,
                    "welcome": self.welcome,
                    "updates": {
                        "supported": self.update_package.is_some(),
                        "available": self.available_update.as_ref().map(|update| &update.tag),
                        "checking": self.update_checking,
                        "installing": self.update_installing,
                        "message": self.update_message,
                        "offer": self.update_offer,
                        "can_install": self.chatgpt_sign_in.is_none()
                            && !matches!(self.chatgpt_connection, ChatGptConnection::SigningOut),
                    },
                    "release_notes": release_notes(),
                    "improve_prompt": library::IMPROVE_TRANSCRIPTIONS,
                    "data_dir": self.data_dir.to_string_lossy(),
                    "log_dir": self.data_dir.join("logs").to_string_lossy(),
                    "history": self.library.history_rows(""),
                    "unfinished": self.unfinished,
                    "can_use_mouse_button": self.desktop.can_use_mouse_button(),
                    "metrics": &stats.metrics,
                    "stats": &stats,
                    "dictionary": self.library.dictionary,
                    "starred": self.library.starred,
                    "word_uses": self.library.word_uses,
                    "replacements": self.library.replacements,
                    "snippets": self.library.snippets,
                    "audio_devices": self.audio_devices,
                    "languages": settings::LANGUAGES,
                    "library_error": self.library_error,
                    "sync": self.sync_view(),
                }),
            );
        }
    }

    fn notice(&self, text: &str, failed: bool) {
        if failed {
            self.log(text);
        }
        self.dashboard.event(
            "notice",
            serde_json::json!({ "text": text, "failed": failed }),
        );
    }

    fn refresh_microphones(&self) {
        let waker = self.waker.clone();
        let _ = std::thread::Builder::new()
            .name("microphone-list".into())
            .spawn(move || {
                waker.post(Event::Devices(audio::devices()));
            });
    }

    fn log(&self, text: &str) {
        use std::io::Write;
        let directory = self.data_dir.join("logs");
        let result = (|| -> std::io::Result<()> {
            std::fs::create_dir_all(&directory)?;
            let path = directory.join("hanasu.log");
            if path
                .metadata()
                .is_ok_and(|metadata| metadata.len() >= 256 * 1024)
            {
                let previous = directory.join("hanasu.previous.log");
                let _ = std::fs::remove_file(&previous);
                let _ = std::fs::rename(&path, previous);
            }
            let mut file = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(path)?;
            let now = time::OffsetDateTime::now_utc()
                .format(&time::format_description::well_known::Rfc3339)
                .unwrap_or_default();
            writeln!(file, "{now} v{VERSION} {text}")
        })();
        let _ = result;
    }

    fn tray_visible(&self) -> bool {
        self.tray.is_some() && self.settings.advanced.show_tray
    }

    fn set_tray_visible(&self, visible: bool) -> Result<(), &'static str> {
        if let Some(tray) = &self.tray {
            tray.icon
                .set_visible(visible)
                .map_err(|_| "Couldn't change the system tray icon.")?;
        }
        Ok(())
    }

    fn apply_tray_setting(&self) -> Result<(), &'static str> {
        if !self.settings.advanced.show_tray {
            self.set_tray_visible(false)?;
        }
        #[cfg(windows)]
        self.dashboard.hide_on_close(self.tray_visible());
        Ok(())
    }

    fn check_chatgpt(&mut self) -> Result<(), &'static str> {
        if !self.settings.uses_chatgpt() {
            return Err("Choose ChatGPT for transcription or cleanup first.");
        }
        if self.chatgpt_sign_in.is_some()
            || matches!(
                self.chatgpt_connection,
                ChatGptConnection::Checking | ChatGptConnection::SigningOut
            )
        {
            return Ok(());
        }
        if !matches!(self.phase, Phase::Idle) {
            return Err("Wait for the current dictation before checking your ChatGPT sign-in.");
        }
        let waker = self.waker.clone();
        std::thread::Builder::new()
            .name("chatgpt-check".into())
            .spawn(move || waker.post(Event::ChatGptChecked(chatgpt::check_login())))
            .map_err(|_| "Couldn't start the ChatGPT sign-in check. Try again.")?;
        self.set_chatgpt_connection(ChatGptConnection::Checking);
        Ok(())
    }

    fn logout_chatgpt(&mut self) -> Result<(), &'static str> {
        if self.update_installing {
            return Err("Wait for the Hanasu update to finish before signing out.");
        }
        if !self.settings.uses_chatgpt() {
            return Err("Choose ChatGPT for transcription or cleanup before signing out.");
        }
        if !matches!(self.phase, Phase::Idle) {
            return Err("Wait for the current dictation before signing out of ChatGPT.");
        }
        if !matches!(self.chatgpt_connection, ChatGptConnection::SignedIn) {
            return Err("Sign in with ChatGPT before signing out.");
        }
        let waker = self.waker.clone();
        std::thread::Builder::new()
            .name("chatgpt-sign-out".into())
            .spawn(move || waker.post(Event::ChatGptLogout(chatgpt::logout())))
            .map_err(|_| "Couldn't start the ChatGPT sign-out. Try again.")?;
        self.set_chatgpt_connection(ChatGptConnection::SigningOut);
        Ok(())
    }

    fn sign_in_chatgpt(&mut self) -> Result<(), &'static str> {
        if self.update_installing {
            return Err("Wait for the Hanasu update to finish before signing in.");
        }
        if !self.settings.uses_chatgpt() {
            return Err("Choose ChatGPT for transcription or cleanup before signing in.");
        }
        if !matches!(self.phase, Phase::Idle) || self.chatgpt_sign_in.is_some() {
            return Err("Wait for Hanasu to finish before signing in.");
        }
        if !matches!(self.chatgpt_connection, ChatGptConnection::SignInRequired) {
            return Err("Check your ChatGPT sign-in before starting it again.");
        }
        let page_waker = self.waker.clone();
        let waker = self.waker.clone();
        let sign_in = chatgpt::sign_in(
            move |page| page_waker.post(Event::ChatGptSignInPage(page)),
            move |result| waker.post(Event::ChatGptSignedIn(result)),
        )?;
        self.chatgpt_sign_in = Some(sign_in);
        self.set_chatgpt_connection(ChatGptConnection::SigningIn);
        Ok(())
    }

    fn cancel_chatgpt_sign_in(&mut self) {
        if self.chatgpt_sign_in.take().is_some() {
            self.set_chatgpt_connection(ChatGptConnection::SignInRequired);
        }
    }

    fn set_chatgpt_connection(&mut self, state: ChatGptConnection) {
        if !matches!(state, ChatGptConnection::SignedIn) {
            self.chatgpt_account = None;
        }
        self.chatgpt_code = None;
        self.chatgpt_connection = state;
        if matches!(self.phase, Phase::Idle) {
            self.refresh_ready_status();
        }
        self.refresh_dashboard();
    }

    fn save_provider(&mut self, update: ProviderUpdate, key: &str) -> Result<(), &'static str> {
        if !matches!(self.phase, Phase::Idle) {
            return Err("Wait for the current dictation before changing providers.");
        }
        if matches!(
            self.chatgpt_connection,
            ChatGptConnection::Checking | ChatGptConnection::SigningOut
        ) {
            return Err("Wait for the ChatGPT account action to finish.");
        }
        let mut settings = self.settings.clone();
        match update {
            ProviderUpdate::Custom {
                url,
                model,
                cleanup_model,
            } => {
                let old = settings.custom_endpoint.as_ref();
                let endpoint = CustomEndpoint::new(&url, &model, "")?;
                let keep_cleanup = old
                    .filter(|old| old.url == endpoint.url)
                    .and_then(|old| old.cleanup_model.as_deref());
                let cleanup_model = if cleanup_model.is_empty() {
                    keep_cleanup.unwrap_or_default()
                } else {
                    &cleanup_model
                };
                let endpoint = CustomEndpoint::new(&endpoint.url, &model, cleanup_model)?;
                settings.custom_endpoint = Some(endpoint);
                settings.provider = Provider::Custom;
            }
            ProviderUpdate::ChatGpt => settings.provider = Provider::ChatGpt,
            ProviderUpdate::Local { model } => {
                let model = local::find(&model).ok_or("Choose one of the listed models.")?;
                settings.local_model = Some(model.id.clone());
                settings.provider = Provider::Local;
            }
        }
        match settings.custom_endpoint.clone() {
            Some(endpoint) if settings.provider == Provider::Custom && !key.trim().is_empty() => {
                settings.set_endpoint_key(&endpoint.url, Some(key))?;
            }
            _ => settings.save()?,
        }
        self.settings = settings;
        drop(self.chatgpt_sign_in.take());
        self.chatgpt_connection = ChatGptConnection::Unchecked;
        self.chatgpt_account = None;
        if self.settings.uses_chatgpt() {
            if let Err(error) = self.check_chatgpt() {
                self.set_chatgpt_connection(ChatGptConnection::Failed(error));
            }
        } else {
            self.refresh_ready_status();
            self.refresh_dashboard();
        }
        Ok(())
    }

    fn ensure_key_endpoint(&self, url: &str) -> Result<(), &'static str> {
        if !matches!(self.phase, Phase::Idle) {
            return Err("Wait for the current dictation before changing the API key.");
        }
        self.settings
            .custom_endpoint
            .as_ref()
            .filter(|endpoint| self.settings.provider == Provider::Custom && endpoint.url == url)
            .map(|_| ())
            .ok_or("Save this endpoint before changing its API key.")
    }

    fn save_cleanup(
        &mut self,
        base_url: &str,
        model: &str,
        key: &str,
        reuse: bool,
    ) -> Result<(), &'static str> {
        if !matches!(self.phase, Phase::Idle) {
            return Err("Wait for the current dictation before changing the cleanup endpoint.");
        }
        let mut settings = self.settings.clone();
        if reuse {
            let endpoint = settings
                .custom_endpoint
                .as_ref()
                .filter(|_| settings.provider == Provider::Custom)
                .ok_or("Connect an OpenAI-compatible transcription endpoint in Setup first.")?;
            settings.custom_endpoint =
                Some(CustomEndpoint::new(&endpoint.url, &endpoint.model, model)?);
            settings.cleanup_endpoint = None;
        } else if base_url.trim().is_empty() && model.trim().is_empty() && key.trim().is_empty() {
            settings.cleanup_endpoint = None;
            if let Some(endpoint) = &mut settings.custom_endpoint {
                endpoint.cleanup_model = None;
            }
        } else {
            settings.cleanup_endpoint = Some(CleanupEndpoint::new(base_url, model)?);
        }
        if !key.trim().is_empty()
            && let Some(endpoint) = &settings.cleanup_endpoint
        {
            let url = endpoint.url()?;
            settings.set_endpoint_key(url.as_str(), Some(key))?;
        } else {
            settings.save()?;
        }
        self.settings = settings;
        self.refresh_dashboard();
        Ok(())
    }

    fn save_prompt(
        &mut self,
        id: Option<u32>,
        label: String,
        instructions: String,
    ) -> Result<(), &'static str> {
        let label = label.trim();
        let instructions = instructions.trim();
        if label.is_empty() || label.chars().count() > 64 || label.chars().any(char::is_control) {
            return Err("Enter a prompt name of up to 64 characters.");
        }
        if instructions.is_empty() || instructions.len() > 10_000 || instructions.contains('\0') {
            return Err("Enter instructions of up to 10,000 bytes.");
        }
        let mut settings = self.settings.clone();
        let prompts = &mut settings.cleanup_prompts;
        let id = match id {
            Some(id) => {
                let prompt = prompts
                    .iter_mut()
                    .find(|prompt| prompt.id == id)
                    .ok_or("That prompt was deleted.")?;
                prompt.label = label.into();
                prompt.instructions = instructions.into();
                id
            }
            None => {
                if prompts.len() >= 16 {
                    return Err("You can save up to 16 custom prompts.");
                }
                let id = prompts
                    .iter()
                    .map(|prompt| prompt.id)
                    .max()
                    .unwrap_or(0)
                    .checked_add(1)
                    .ok_or("Couldn't create another prompt.")?;
                prompts.push(CleanupPrompt {
                    id,
                    label: label.into(),
                    instructions: instructions.into(),
                });
                id
            }
        };
        settings.cleanup_prompt = Some(id);
        settings.style = Some(Style::Custom);
        self.update_settings(settings)?;
        self.refresh_dashboard();
        self.notice("Prompt saved.", false);
        Ok(())
    }

    fn check_update(&mut self, manual: bool) -> Result<(), &'static str> {
        let Some(package) = self.update_package else {
            return Ok(());
        };
        if self.update_checking || self.update_installing {
            return Ok(());
        }
        let waker = self.waker.clone();
        std::thread::Builder::new()
            .name("update-check".into())
            .spawn(move || waker.post(Event::UpdateChecked(updater::check(package), manual)))
            .map_err(|_| "Couldn't start the update check.")?;
        self.update_checking = true;
        self.update_message = "Checking for updates…";
        self.refresh_dashboard();
        Ok(())
    }

    fn can_install_update(&self) -> bool {
        matches!(self.phase, Phase::Idle)
            && self.chatgpt_sign_in.is_none()
            && !matches!(self.chatgpt_connection, ChatGptConnection::SigningOut)
    }

    fn install_update(&mut self) -> Result<(), &'static str> {
        if self.update_checking || self.update_installing {
            return Ok(());
        }
        if !self.can_install_update() {
            return Err("Wait for dictation or ChatGPT sign-in to finish before updating.");
        }
        let update = self
            .available_update
            .clone()
            .ok_or("Check for updates first.")?;
        if cfg!(target_os = "macos") {
            return self.dashboard.open_link(&update.url());
        }
        let waker = self.waker.clone();
        std::thread::Builder::new()
            .name("update-download".into())
            .spawn(move || waker.post(Event::UpdateDownloaded(update.download())))
            .map_err(|_| "Couldn't start the update download.")?;
        self.update_installing = true;
        self.update_message = "Downloading and verifying the update…";
        self.refresh_dashboard();
        Ok(())
    }

    /// Opens the window for the popup, once for each release. In the middle of a dictation
    /// or a meeting it waits for the next check.
    fn offer_update(&mut self) {
        let tag = self.available_update.as_ref().map(|update| &update.tag);
        if tag == self.settings.offered_update.as_ref()
            || !self.can_install_update()
            || self.meetings.is_recording()
        {
            return;
        }
        let settings = Settings {
            offered_update: tag.cloned(),
            ..self.settings.clone()
        };
        // If this can't be remembered, don't open the window at every start.
        if settings.save().is_ok() {
            self.settings = settings;
            self.dashboard.show();
        }
    }

    fn update_failed(&mut self, error: &'static str) {
        self.update_installing = false;
        self.update_message = error;
        self.refresh_dashboard();
        self.notice(error, true);
    }

    fn dashboard_command(&mut self, command: Command) -> Result<(), &'static str> {
        match command {
            Command::CaptureShortcut { active } => {
                if active != self.capturing_shortcut {
                    self.capturing_shortcut = active;
                    self.desktop.capture_shortcut(active);
                    self.meeting_capture(active);
                    if active {
                        self.free_mode_shortcuts();
                        for key in self.registered.into_iter().flatten() {
                            self.desktop.unregister(key);
                        }
                    } else {
                        let before = self.registered;
                        for key in &mut self.registered {
                            if key.is_some_and(|key| self.desktop.register(key).is_err()) {
                                *key = None;
                            }
                        }
                        self.register_modes();
                        self.refresh_ready_status();
                        if self.registered != before {
                            self.refresh_dashboard();
                        }
                    }
                }
            }
            Command::Ready => {
                let first_ready = !self.dashboard_ready;
                self.dashboard_ready = true;
                self.refresh_dashboard();
                self.refresh_workspace();
                self.refresh_microphones();
                if first_ready && self.update_package.is_some() {
                    let waker = self.waker.clone();
                    let _ = std::thread::Builder::new()
                        .name("update-timer".into())
                        .spawn(move || {
                            loop {
                                std::thread::sleep(UPDATE_INTERVAL);
                                waker.post(Event::UpdateDue);
                            }
                        });
                }
                if first_ready && self.settings.check_updates_automatically {
                    self.check_update(false)?;
                }
                if self.settings.uses_chatgpt()
                    && matches!(self.chatgpt_connection, ChatGptConnection::Unchecked)
                {
                    self.check_chatgpt()?;
                }
            }
            Command::RefreshMicrophones => self.refresh_microphones(),
            Command::SaveProvider { update, key } => {
                let result = self.save_provider(update, &Zeroizing::new(key));
                self.dashboard
                    .event("provider_saved", serde_json::json!({"error": result.err()}));
            }
            Command::CheckChatgpt => self.check_chatgpt()?,
            Command::SignInChatgpt => self.sign_in_chatgpt()?,
            Command::LogoutChatgpt => self.logout_chatgpt()?,
            Command::CancelChatgptSignIn => self.cancel_chatgpt_sign_in(),
            Command::DownloadModel {
                id,
                language,
                expected,
            } => {
                if self.model_download.is_none() {
                    if let Some(language) = language {
                        let mut settings = self.settings.clone();
                        settings.dictation.languages = Some(language)
                            .filter(|code| !code.is_empty())
                            .into_iter()
                            .collect();
                        settings.dictation.validate()?;
                        self.update_settings(settings)?;
                    }
                    if let Some(language) = self
                        .settings
                        .dictation
                        .languages
                        .first()
                        .or(expected.as_ref())
                    {
                        tiny::expect(language);
                    }
                }
                self.download_model(&id)?;
            }
            Command::CancelModelDownload => {
                if let Some(download) = &self.model_download {
                    download.cancelled.store(true, Ordering::Relaxed);
                }
            }
            Command::DeleteModel { id } => self.delete_model(&id)?,
            Command::SaveSettings {
                shortcut,
                auto_paste,
                save_history,
                save_recordings,
                microphone,
                show_overlay,
                start_hidden,
                mut dictation,
                advanced,
            } => {
                if !matches!(self.phase, Phase::Idle) {
                    self.dashboard
                        .event("settings_saved", serde_json::json!({"busy": true}));
                    return Ok(());
                }
                let result = (|| {
                    if microphone
                        .as_ref()
                        .is_some_and(|id| id.len() > 256 || id.parse::<cpal::DeviceId>().is_err())
                    {
                        return Err("Choose one of the listed microphones.");
                    }
                    dictation.cancel_shortcut = dictation.cancel_shortcut.trim().into();
                    dictation.validate()?;
                    advanced.validate()?;
                    if dictation
                        .output_device
                        .as_ref()
                        .is_some_and(|id| id.len() > 256 || id.parse::<cpal::DeviceId>().is_err())
                    {
                        return Err("Choose one of the listed output devices.");
                    }
                    if start_hidden && (!advanced.show_tray || self.tray.is_none()) {
                        return Err("Keep the tray icon visible to start with the window hidden.");
                    }
                    let settings = Settings {
                        shortcut: shortcut.trim().into(),
                        auto_paste,
                        save_history,
                        save_recordings,
                        microphone,
                        show_overlay,
                        start_hidden,
                        dictation,
                        advanced,
                        ..self.settings.clone()
                    };
                    let tray_changed =
                        settings.advanced.show_tray != self.settings.advanced.show_tray;
                    if tray_changed {
                        self.set_tray_visible(settings.advanced.show_tray)?;
                    }
                    if let Err(error) = self.update_settings(settings) {
                        if tray_changed {
                            let _ = self.set_tray_visible(self.settings.advanced.show_tray);
                        }
                        return Err(error);
                    }
                    #[cfg(windows)]
                    self.dashboard.hide_on_close(self.tray_visible());
                    if !self.settings.show_overlay {
                        self.status.hide();
                    }
                    self.prune_saved_history();
                    self.refresh_dashboard();
                    self.download_languages();
                    Ok(())
                })();
                self.dashboard
                    .event("settings_saved", serde_json::json!({"error": result.err()}));
            }
            Command::SaveAppearance {
                theme,
                show_whats_new,
            } => {
                let mut settings = Settings {
                    theme,
                    show_whats_new,
                    ..self.settings.clone()
                };
                if !show_whats_new && self.update_from.is_some() {
                    settings.last_seen_version = Some(VERSION.into());
                }
                settings.save()?;
                self.settings = settings;
                if !show_whats_new {
                    self.update_from = None;
                }
                self.refresh_dashboard();
            }
            Command::DismissUpdate => self.dismiss_update()?,
            Command::DismissWelcome => self.welcome = false,
            Command::CheckForUpdates => self.check_update(true)?,
            Command::InstallUpdate => self.install_update()?,
            Command::SkipUpdate => {
                let settings = Settings {
                    skipped_update: self
                        .available_update
                        .as_ref()
                        .map(|update| update.tag.clone()),
                    ..self.settings.clone()
                };
                settings.save()?;
                self.settings = settings;
                self.update_offer = false;
                self.refresh_dashboard();
            }
            Command::SetAutomaticUpdateChecks { enabled } => {
                let settings = Settings {
                    check_updates_automatically: enabled,
                    ..self.settings.clone()
                };
                let result = settings.save();
                if result.is_ok() {
                    self.settings = settings;
                }
                self.refresh_dashboard();
                result?;
                if enabled {
                    self.check_update(false)?;
                }
            }
            Command::OpenSource => self.dashboard.open_link(SOURCE_URL)?,
            Command::OpenReleases => self.dashboard.open_link(RELEASES_URL)?,
            Command::OpenLicense => self.dashboard.open_link(LICENSE_URL)?,
            Command::OpenIssues => self.dashboard.open_link(ISSUES_URL)?,
            Command::OpenAppData => self.dashboard.open_folder(&self.data_dir)?,
            Command::OpenLogs => self.dashboard.open_folder(&self.data_dir.join("logs"))?,
            Command::PreviewSound {
                output_device,
                volume,
            } => {
                if !matches!(self.phase, Phase::Idle) {
                    return Err("Wait for the current dictation before testing the sound.");
                }
                if volume > 100 {
                    return Err("Choose a volume from 0 to 100%.");
                }
                self.stop_playback();
                self.playback =
                    Some((None, Playback::cue(output_device.as_deref(), volume, true)?));
            }
            Command::SaveCleanup {
                base_url,
                model,
                key,
                use_transcription_endpoint,
            } => {
                let result = self.save_cleanup(
                    &base_url,
                    &model,
                    &Zeroizing::new(key),
                    use_transcription_endpoint,
                );
                self.dashboard
                    .event("cleanup_saved", serde_json::json!({"error": result.err()}));
            }
            Command::SetSystemShortcut { shortcut } => {
                let result = platform::set_system_shortcut(shortcut.trim());
                self.refresh_ready_status();
                self.refresh_dashboard();
                result?;
                self.notice(
                    if shortcut.trim().is_empty() {
                        "Shortcut removed."
                    } else {
                        "Shortcut saved. It works in any app."
                    },
                    false,
                );
            }
            Command::RemoveCleanupKey => {
                if !matches!(self.phase, Phase::Idle) {
                    return Err("Wait for the current dictation before changing the API key.");
                }
                let url = self
                    .settings
                    .cleanup_endpoint
                    .as_ref()
                    .ok_or("Save a cleanup endpoint first.")?
                    .url()?;
                self.settings.set_endpoint_key(url.as_str(), None)?;
                self.refresh_dashboard();
                self.notice("Cleanup API key removed.", false);
            }
            Command::SaveCleanupShortcut {
                shortcut,
                apply_to_regular,
            } => {
                self.update_settings(Settings {
                    cleanup_shortcut: shortcut.trim().into(),
                    clean_regular_dictation: apply_to_regular,
                    ..self.settings.clone()
                })?;
                self.refresh_dashboard();
                self.notice("Post-processing shortcut saved.", false);
            }
            Command::SavePrompt {
                id,
                label,
                instructions,
            } => self.save_prompt(id, label, instructions)?,
            Command::DeletePrompt { id } => {
                let mut settings = self.settings.clone();
                settings.delete_prompt(id);
                self.update_settings(settings)?;
                self.refresh_dashboard();
                self.notice("Prompt deleted.", false);
            }
            Command::SelectPrompt { style, custom_id } => {
                if style == Style::Custom
                    && !self
                        .settings
                        .cleanup_prompts
                        .iter()
                        .any(|prompt| Some(prompt.id) == custom_id)
                {
                    return Err("Choose a saved prompt.");
                }
                self.update_settings(Settings {
                    style: Some(style),
                    cleanup: style != Style::Verbatim,
                    cleanup_prompt: custom_id.filter(|_| style == Style::Custom),
                    ..self.settings.clone()
                })?;
                self.refresh_dashboard();
            }
            Command::SaveCleanupEngine { engine } => {
                self.update_settings(Settings {
                    cleanup_engine: engine,
                    ..self.settings.clone()
                })?;
                if !self.settings.uses_chatgpt() {
                    self.cancel_chatgpt_sign_in();
                } else if matches!(self.chatgpt_connection, ChatGptConnection::Unchecked) {
                    self.check_chatgpt()?;
                }
                self.refresh_dashboard();
            }
            Command::SelectTextModel { id } => {
                let model = textmodel::find(&id).ok_or("Choose one of the listed models.")?;
                if !local::installed(model) {
                    return Err(textmodel::DOWNLOAD_MODEL);
                }
                self.update_settings(Settings {
                    cleanup_engine: CleanupEngine::OnDevice,
                    text_model: Some(id),
                    ..self.settings.clone()
                })?;
                self.refresh_dashboard();
                self.notice(
                    &format!("Cleanup will use {} on this computer.", model.name),
                    false,
                );
            }
            Command::SaveCleanupStrength { strength } => {
                self.update_settings(Settings {
                    cleanup_strength: strength,
                    ..self.settings.clone()
                })?;
                self.refresh_dashboard();
            }
            Command::ListApps => self
                .dashboard
                .event("open_apps", serde_json::json!(delivery::open_apps())),
            Command::SaveAppStyle {
                app,
                style,
                custom_id,
                site,
            } => {
                if !self.settings.has_pro() {
                    return Err("A style for each app is part of Hanasu Pro.");
                }
                let mut settings = self.settings.clone();
                settings.set_app_style(AppStyle {
                    app,
                    style,
                    prompt: custom_id.filter(|_| style == Style::Custom),
                    site,
                })?;
                self.update_settings(settings)?;
                self.refresh_dashboard();
                self.notice("App style saved.", false);
            }
            Command::DeleteAppStyle { app, site } => {
                let mut settings = self.settings.clone();
                settings
                    .app_styles
                    .retain(|rule| rule.app != app || rule.site != site);
                self.update_settings(settings)?;
                self.refresh_dashboard();
                self.notice("App style removed.", false);
            }
            Command::ActivateLicense { key } => {
                let key = license::normalize(&key);
                if !license::read(&key)?.active() {
                    return Err("That license has expired. Renew it to use Hanasu Pro.");
                }
                self.update_settings(Settings {
                    license: Some(key),
                    ..self.settings.clone()
                })?;
                self.register_modes();
                self.refresh_dashboard();
                self.refresh_meetings();
                self.notice("License activated. Thank you for supporting Hanasu.", false);
            }
            Command::RemoveLicense => {
                self.update_settings(Settings {
                    license: None,
                    ..self.settings.clone()
                })?;
                self.register_modes();
                self.refresh_dashboard();
                self.refresh_meetings();
                self.notice("License removed from this computer.", false);
            }
            Command::StartTrial => {
                if self.settings.trial_started.is_some() {
                    return Err("The free trial has already been used on this computer.");
                }
                self.update_settings(Settings {
                    trial_started: Some(settings::unix_now()),
                    ..self.settings.clone()
                })?;
                self.register_modes();
                self.refresh_dashboard();
                self.refresh_meetings();
                self.notice("Hanasu Pro is on for 14 days.", false);
            }
            Command::TrialEndShown => {
                self.register_modes();
                self.update_settings(Settings {
                    trial_end_shown: true,
                    ..self.settings.clone()
                })?;
                self.refresh_dashboard();
            }
            Command::SaveMode { mode } => self.save_mode(mode)?,
            Command::DeleteMode { id } => self.delete_mode(id)?,
            Command::SaveAssist { assist } => self.save_assist(assist)?,
            Command::OpenPro => self.dashboard.open_link(PRO_URL)?,
            Command::RemoveKey { endpoint } => {
                self.ensure_key_endpoint(&endpoint)?;
                self.settings.set_endpoint_key(&endpoint, None)?;
                self.refresh_ready_status();
                self.refresh_dashboard();
                self.notice("API key removed.", false);
            }
            Command::ReadEntry { id } => {
                let entry = self
                    .library
                    .history
                    .iter()
                    .find(|entry| entry.id == id)
                    .ok_or("That dictation is no longer in History.")?;
                self.dashboard.event("entry", entry);
            }
            Command::SearchHistory { query } => {
                if query.len() > 512 {
                    return Err("The search is too long.");
                }
                self.dashboard.event(
                    "history_results",
                    serde_json::json!({"query": query, "rows": self.library.history_rows(&query)}),
                );
            }
            Command::Copy { id } => {
                if !matches!(self.phase, Phase::Idle) {
                    return Err("Wait for the current dictation to finish before copying.");
                }
                let entry = self
                    .library
                    .history
                    .iter()
                    .find(|entry| entry.id == id)
                    .ok_or("That dictation is no longer in History.")?;
                self.phase = Phase::Delivering(PendingDelivery::new(entry.text.clone(), None));
                self.tick();
            }
            Command::DeleteEntry { id } => {
                self.edit_library(|library| {
                    library.history.retain(|entry| entry.id != id);
                    Ok(())
                })?;
                self.notice("Dictation deleted.", false);
            }
            Command::FavoriteEntry { id } => {
                self.edit_library(|library| {
                    let entry = library
                        .history
                        .iter_mut()
                        .find(|entry| entry.id == id)
                        .ok_or("That dictation is no longer in History.")?;
                    entry.favorite = !entry.favorite;
                    Ok(())
                })?;
            }
            Command::OpenRecordings => self
                .dashboard
                .open_folder(&self.data_dir.join("recordings"))?,
            Command::TranscribeFile => self.pick_files()?,
            Command::Retranscribe { id } => {
                let path = self.saved_recording(id)?;
                self.start_file(Input::File(path), JobDestination::Replace(id))?;
            }
            Command::TranscribeUnfinished { id } => {
                if !self.unfinished.iter().any(|clip| clip.id == id) {
                    return Err("That unfinished dictation is no longer available.");
                }
                if let Some(error) = self.library_error {
                    return Err(error);
                }
                let path = recovery::path(&self.data_dir, id);
                self.start_file(Input::Unfinished(path), JobDestination::Import)?;
                self.spool = Some(id);
                self.refresh_unfinished();
                self.refresh_dashboard();
            }
            Command::DeleteUnfinished { id } => {
                if self.spool == Some(id) {
                    return Err("Wait for this dictation to finish transcribing.");
                }
                if !recovery::remove(&self.data_dir, id) {
                    return Err("Couldn't delete the unfinished recording. Try again.");
                }
                self.refresh_unfinished();
                self.refresh_dashboard();
                self.notice("Unfinished dictation deleted.", false);
            }
            Command::PlayRecording { id } => {
                if self
                    .playback
                    .as_ref()
                    .is_some_and(|(current, _)| *current == Some(id))
                {
                    self.stop_playback();
                } else {
                    self.play_recording(id, 0)?;
                }
            }
            Command::SeekRecording { id, elapsed_ms } => self.play_recording(id, elapsed_ms)?,
            Command::ClearHistory => {
                self.stop_playback();
                self.edit_library(|library| {
                    library.history.clear();
                    Ok(())
                })?;
                self.notice("History cleared.", false);
            }
            Command::AddWord { word } => {
                let word = library::validate_word(&word)?;
                self.edit_library(|library| {
                    if library.dictionary.len() >= library::MAX_WORDS {
                        return Err("The dictionary can hold up to 50 hints.");
                    }
                    if library
                        .dictionary
                        .iter()
                        .any(|entry| entry.to_lowercase() == word.to_lowercase())
                    {
                        return Err("That word or phrase is already in your dictionary.");
                    }
                    library.dictionary.push(word.into());
                    Ok(())
                })?;
                self.notice("Dictionary hint added.", false);
            }
            Command::RemoveWord { word } => {
                self.edit_library(|library| {
                    library.dictionary.retain(|entry| entry != &word);
                    library.starred.retain(|entry| entry != &word);
                    library.word_uses.remove(&word);
                    Ok(())
                })?;
                self.notice("Dictionary hint removed.", false);
            }
            Command::SaveSnippet { previous, snippet } => {
                let snippet = library::validate_snippet(snippet)?;
                let normalized = library::normalized_trigger(&snippet.trigger);
                self.edit_library(|library| {
                    if library.snippets.iter().any(|entry| {
                        Some(&entry.trigger) != previous.as_ref()
                            && library::normalized_trigger(&entry.trigger) == normalized
                    }) {
                        return Err("A snippet already uses that trigger.");
                    }
                    if let Some(entry) = library
                        .snippets
                        .iter_mut()
                        .find(|entry| Some(&entry.trigger) == previous.as_ref())
                    {
                        *entry = snippet;
                    } else if library.snippets.len() < library::MAX_SNIPPETS {
                        library.snippets.push(snippet);
                    } else {
                        return Err("You can save up to 50 snippets.");
                    }
                    Ok(())
                })?;
                self.notice("Snippet saved.", false);
            }
            Command::DeleteSnippet { trigger } => {
                self.edit_library(|library| {
                    library.snippets.retain(|entry| entry.trigger != trigger);
                    Ok(())
                })?;
                self.notice("Snippet deleted.", false);
            }
            Command::EditEntry { id, text } => self.edit_entry(id, text)?,
            Command::StarWord { word } => {
                self.edit_library(|library| {
                    if !library.dictionary.contains(&word) {
                        return Err("That word is no longer in your dictionary.");
                    }
                    if library.starred.contains(&word) {
                        library.starred.retain(|entry| entry != &word);
                    } else {
                        library.starred.push(word);
                    }
                    Ok(())
                })?;
            }
            Command::SaveReplacement { previous, from, to } => {
                let rule = library::validate_replacement(Replacement { from, to })?;
                let key = words::phrase_key(&rule.from);
                self.edit_library(|library| {
                    if library.replacements.iter().any(|saved| {
                        Some(&saved.from) != previous.as_ref()
                            && words::phrase_key(&saved.from) == key
                    }) {
                        return Err("A replacement for those words already exists.");
                    }
                    if let Some(saved) = library
                        .replacements
                        .iter_mut()
                        .find(|saved| Some(&saved.from) == previous.as_ref())
                    {
                        *saved = rule;
                    } else if library.replacements.len() < library::MAX_REPLACEMENTS {
                        library.replacements.push(rule);
                    } else {
                        return Err("You can save up to 100 replacements.");
                    }
                    Ok(())
                })?;
                self.notice("Replacement saved.", false);
            }
            Command::DeleteReplacement { from } => {
                self.edit_library(|library| {
                    library.replacements.retain(|rule| rule.from != from);
                    Ok(())
                })?;
                self.notice("Replacement removed.", false);
            }
            Command::SetLanguage { code } => self.set_language(code)?,
            Command::SetTimeZone { offset_minutes } => {
                if offset_minutes.abs() > 18 * 60 {
                    return Err("Hanasu couldn't read your time zone.");
                }
                if self.library_error.is_none()
                    && (self.library.stats.utc_offset_minutes != offset_minutes
                        || !self.library.stats.seeded)
                {
                    let mut updated = self.library.clone();
                    updated.stats.utc_offset_minutes = offset_minutes;
                    // Count earlier history once, on the user's own calendar.
                    updated.stats.seed(&updated.history);
                    self.persist_library(updated)?;
                    self.refresh_dashboard();
                }
            }
            Command::ClearStats => {
                self.edit_library(|library| {
                    library.stats.clear();
                    Ok(())
                })?;
                self.notice("Stats cleared.", false);
            }
            Command::ExportWords => self.export_words()?,
            Command::ImportWords => self.import_words()?,
            // The system still sends its shortcut while a new one is being chosen.
            Command::ToggleRecording | Command::ToggleSystemShortcut if self.capturing_shortcut => (),
            // Started from the system shortcut, so the result is pasted where the person was.
            Command::ToggleSystemShortcut if matches!(self.phase, Phase::Idle) => self.start(
                Some(ShortcutPress {
                    id: SYSTEM_SHORTCUT,
                    at: Instant::now(),
                    behavior: ShortcutBehavior::Toggle,
                    released: None,
                    hands_free: true,
                }),
                Trigger::Dictation,
            )?,
            Command::Meeting { request } => self.meeting_request(request)?,
            Command::Sync(command) => self.sync_command(command)?,
            Command::ToggleRecording | Command::ToggleSystemShortcut => self.toggle_recording()?,
            Command::ToggleAssist { slot: MEETING_SLOT } => self.toggle_meeting_shortcut(),
            Command::ToggleAssist { slot } => self.toggle_assist(slot)?,
            Command::CancelRecording => self.cancel_recording(),
            Command::Window { action } => self.dashboard.window_action(action),
            Command::Quit => unreachable!("quit is handled by the event loop"),
            Command::Workspace(command) => self.workspace_command(command)?,
        }
        Ok(())
    }

    fn edit_entry(&mut self, id: u64, text: String) -> Result<(), &'static str> {
        let text = text.trim().to_owned();
        if text.is_empty() || text.contains('\0') || text.chars().count() > 20_000 {
            return Err("Enter a transcript of up to 20,000 characters.");
        }
        let old = self
            .library
            .history
            .iter()
            .find(|entry| entry.id == id)
            .map(|entry| entry.text.clone())
            .ok_or("That dictation is no longer in History.")?;
        self.edit_library(|library| {
            let entry = library
                .history
                .iter_mut()
                .find(|entry| entry.id == id)
                .ok_or("That dictation is no longer in History.")?;
            entry.words = text.split_whitespace().count();
            entry.text = text.clone();
            Ok(())
        })?;
        // Offer what changed, unless it is already saved. Nothing is added without a click.
        let library = &self.library;
        let suggestions: Vec<_> = words::suggestions(&old, &text)
            .into_iter()
            .filter(|suggestion| {
                let known_word = library
                    .dictionary
                    .iter()
                    .any(|word| word.to_lowercase() == suggestion.to.to_lowercase());
                let known_rule = library.replacements.iter().any(|rule| {
                    words::phrase_key(&rule.from) == words::phrase_key(&suggestion.from)
                });
                !(known_word && known_rule)
            })
            .collect();
        if let Some(entry) = self.library.history.iter().find(|entry| entry.id == id) {
            self.dashboard.event("entry", entry);
        }
        self.dashboard.event(
            "word_suggestions",
            serde_json::json!({"id": id, "items": suggestions}),
        );
        self.notice("Transcript saved.", false);
        Ok(())
    }

    fn set_language(&mut self, code: Option<String>) -> Result<(), &'static str> {
        let name = match &code {
            None => None,
            Some(code) if self.settings.dictation.languages.contains(code) => Some(
                settings::LANGUAGES
                    .iter()
                    .find(|(supported, _)| supported == code)
                    .map_or(code.as_str(), |(_, name)| name),
            ),
            Some(_) => return Err("Choose one of your preferred languages."),
        };
        let message = match name {
            Some(name) => format!("Dictation language set to {name}."),
            None => "Dictation uses all your preferred languages.".into(),
        };
        let result = self.update_settings(Settings {
            active_language: code,
            ..self.settings.clone()
        });
        // A check mark in the tray menu flips on click, so put it back on failure.
        self.refresh_tray_languages();
        result?;
        self.refresh_dashboard();
        self.notice(&message, false);
        Ok(())
    }

    fn refresh_tray_languages(&mut self) {
        if let Some(tray) = &mut self.tray {
            tray.set_languages(
                &self.settings.dictation.languages,
                self.settings.active_language.as_deref(),
            );
        }
    }

    /// Counts a finished dictation in Stats. App names and word use are kept only
    /// while history is on.
    fn count_dictation(&mut self, text: &str, audio_ms: u64) {
        let app = self.dictation_app.take();
        if self.library_error.is_some() {
            return;
        }
        let keep_details = self.settings.save_history;
        let mut updated = self.library.clone();
        updated.stats.seed(&updated.history);
        updated.stats.record(
            text.split_whitespace().count(),
            audio_ms,
            app.as_deref().filter(|_| keep_details),
        );
        if keep_details {
            for word in &updated.dictionary {
                if words::contains_phrase(text, word) {
                    *updated.word_uses.entry(word.clone()).or_default() += 1;
                }
            }
        }
        if let Err(error) = self.persist_library(updated) {
            self.notice(error, true);
        }
        if !keep_details {
            self.refresh_dashboard();
        }
    }

    fn export_words(&mut self) -> Result<(), &'static str> {
        if !matches!(self.phase, Phase::Idle) {
            return Err("Wait for the current dictation to finish before exporting.");
        }
        self.phase = Phase::ChoosingFile;
        let choice = self.dashboard.save_words_file();
        self.phase = Phase::Idle;
        let Some(path) = choice? else {
            return Ok(());
        };
        std::fs::write(&path, transfer::export(&self.library))
            .map_err(|_| "Couldn't save the export file. Choose another folder and try again.")?;
        self.notice(
            "Exported your dictionary, replacements, and snippets.",
            false,
        );
        Ok(())
    }

    fn import_words(&mut self) -> Result<(), &'static str> {
        if let Some(error) = self.library_error {
            return Err(error);
        }
        if !matches!(self.phase, Phase::Idle) {
            return Err("Wait for the current dictation to finish before importing.");
        }
        self.phase = Phase::ChoosingFile;
        let choice = self.dashboard.pick_words_file();
        self.phase = Phase::Idle;
        let Some(path) = choice? else {
            return Ok(());
        };
        let error = "Couldn't read that file. Choose a JSON, CSV, or text file.";
        if std::fs::metadata(&path).map_err(|_| error)?.len() > transfer::MAX_FILE_BYTES {
            return Err("That file is too large to import. Choose a file under 2 MB.");
        }
        let data = std::fs::read(&path).map_err(|_| error)?;
        let extension = path
            .extension()
            .and_then(|extension| extension.to_str())
            .unwrap_or_default();
        let bundle = transfer::parse(extension, &data)?;
        let mut message = String::new();
        self.edit_library(|library| {
            message = transfer::merge(library, bundle).message();
            Ok(())
        })?;
        self.notice(&message, false);
        Ok(())
    }

    fn edit_library(
        &mut self,
        edit: impl FnOnce(&mut Library) -> Result<(), &'static str>,
    ) -> Result<(), &'static str> {
        if let Some(error) = self.library_error {
            return Err(error);
        }
        let mut updated = self.library.clone();
        edit(&mut updated)?;
        self.persist_library(updated)?;
        self.refresh_dashboard();
        Ok(())
    }

    fn persist_library(&mut self, mut updated: Library) -> Result<(), &'static str> {
        updated.apply_retention(
            self.settings.advanced.history_limit,
            self.settings.advanced.recording_days,
        );
        updated.save(&self.data_dir)?;
        for old in self
            .library
            .history
            .iter()
            .filter(|entry| entry.has_recording)
        {
            if !updated
                .history
                .iter()
                .any(|entry| entry.id == old.id && entry.has_recording)
            {
                let path = library::recording_path(&self.data_dir, old.id);
                if std::fs::remove_file(path)
                    .is_err_and(|error| error.kind() != std::io::ErrorKind::NotFound)
                {
                    self.notice(
                        "A recording couldn't be removed from the recordings folder.",
                        true,
                    );
                }
            }
        }
        self.library = updated;
        Ok(())
    }

    fn prune_saved_history(&mut self) {
        if self.library_error.is_some() {
            return;
        }
        let mut updated = self.library.clone();
        updated.apply_retention(
            self.settings.advanced.history_limit,
            self.settings.advanced.recording_days,
        );
        for entry in &mut updated.history {
            if entry.has_recording && !library::recording_path(&self.data_dir, entry.id).is_file() {
                entry.has_recording = false;
            }
        }
        if (updated.history.len() != self.library.history.len()
            || updated
                .history
                .iter()
                .zip(&self.library.history)
                .any(|(new, old)| new.has_recording != old.has_recording))
            && let Err(error) = self.persist_library(updated)
        {
            self.notice(error, true);
        }
    }

    fn store_transcript(
        &mut self,
        transcript: Transcript,
        destination: JobDestination,
    ) -> Result<(), &'static str> {
        if let Some(error) = self.library_error {
            return Err(error);
        }
        let mut updated = self.library.clone();
        if let JobDestination::Replace(id) = destination {
            let entry = updated
                .history
                .iter_mut()
                .find(|entry| entry.id == id)
                .ok_or("That dictation is no longer in History.")?;
            entry.words = transcript.text.split_whitespace().count();
            entry.text = transcript.text;
            entry.audio_ms = transcript.audio_ms;
            entry.style = transcript.style;
            self.persist_library(updated)?;
        } else {
            let id = updated.record(
                transcript.text,
                transcript.audio_ms,
                transcript.style,
                transcript.wav.is_some(),
            );
            if let Some(wav) = &transcript.wav
                && let Err(error) = library::write_recording(&self.data_dir, id, wav)
            {
                updated.history[0].has_recording = false;
                self.notice(error, true);
            }
            if let Err(error) = self.persist_library(updated) {
                if transcript.wav.is_some() {
                    let _ = std::fs::remove_file(library::recording_path(&self.data_dir, id));
                }
                return Err(error);
            }
        }
        self.refresh_dashboard();
        Ok(())
    }

    fn saved_recording(&self, id: u64) -> Result<PathBuf, &'static str> {
        let path = library::recording_path(&self.data_dir, id);
        if self
            .library
            .history
            .iter()
            .any(|entry| entry.id == id && entry.has_recording)
            && path.is_file()
        {
            Ok(path)
        } else {
            Err("This dictation doesn't have a saved recording.")
        }
    }

    fn play_recording(&mut self, id: u64, elapsed_ms: u64) -> Result<(), &'static str> {
        if !matches!(self.phase, Phase::Idle) {
            return Err("Wait for the current dictation before playing a recording.");
        }
        let path = self.saved_recording(id)?;
        self.stop_playback();
        let playback = Playback::recording(
            &path,
            self.settings.dictation.output_device.as_deref(),
            elapsed_ms,
        )?;
        self.playback = Some((Some(id), playback));
        self.advance_playback(Instant::now());
        Ok(())
    }

    fn stop_playback(&mut self) {
        if let Some((Some(id), _)) = self.playback.take() {
            self.dashboard.event(
                "playback",
                serde_json::json!({"id": id, "playing": false, "elapsed_ms": 0}),
            );
        }
        self.playback_event_at = None;
    }

    fn advance_playback(&mut self, now: Instant) {
        let Some((id, playback)) = &self.playback else {
            return;
        };
        let (elapsed_ms, playing) = playback.progress();
        if !playing {
            self.stop_playback();
        } else if let Some(id) = id
            && self.playback_event_at.is_none_or(|at| now >= at)
        {
            self.dashboard.event(
                "playback",
                serde_json::json!({"id": id, "playing": true, "elapsed_ms": elapsed_ms}),
            );
            self.playback_event_at = Some(now + Duration::from_millis(120));
        }
    }

    fn dismiss_update(&mut self) -> Result<(), &'static str> {
        let settings = Settings {
            last_seen_version: Some(VERSION.into()),
            ..self.settings.clone()
        };
        settings.save()?;
        self.settings = settings;
        self.update_from = None;
        self.refresh_dashboard();
        Ok(())
    }

    /// A system shortcut starts Rewrite by voice or Ask Hanasu, and a second press stops it.
    fn toggle_assist(&mut self, slot: usize) -> Result<(), &'static str> {
        if !matches!(self.phase, Phase::Idle) {
            return self.toggle_recording();
        }
        if !(2..=3).contains(&slot) {
            return Err("That shortcut can't be used here.");
        }
        let press = ShortcutPress {
            id: SYSTEM_SHORTCUT,
            at: Instant::now(),
            behavior: ShortcutBehavior::Toggle,
            released: None,
            hands_free: true,
        };
        self.start_assist(press, assist::Mode::for_slot(slot))
    }

    fn toggle_recording(&mut self) -> Result<(), &'static str> {
        match &self.phase {
            Phase::Idle => self.start(None, Trigger::Dictation),
            Phase::Listening { .. } if self.key_down.is_none() => {
                self.stop_recording(Instant::now());
                Ok(())
            }
            Phase::Listening { .. } => Err("Release the shortcut to finish the recording."),
            _ => Err("Hanasu is still working on the current dictation."),
        }
    }

    fn refresh_ready_status(&mut self) {
        if self.registered[0].is_none() {
            if let Some(shortcut) = platform::system_shortcut().filter(|keys| !keys.is_empty()) {
                let ready = format!("Ready · Press {shortcut}");
                let status = self.provider_issue().unwrap_or(&ready);
                self.update_tray(status, false);
                return;
            }
            self.update_tray(
                self.desktop
                    .shortcut_limit()
                    .unwrap_or("Choose an available shortcut in Settings."),
                false,
            );
            return;
        }
        let status = self.provider_issue();
        self.update_tray(
            status.unwrap_or(&format!(
                "Ready · {} {}",
                if self.settings.dictation.behavior == ShortcutBehavior::Hold {
                    "Hold"
                } else {
                    "Press"
                },
                if cfg!(windows) {
                    self.settings.shortcut.replace("Super", "Win")
                } else {
                    self.settings.shortcut.clone()
                }
            )),
            false,
        );
    }

    fn update_tray(&mut self, text: &str, recording: bool) {
        // A meeting keeps the tray red until it stops, whatever dictation shows.
        let meeting = self.meetings.is_recording() && !recording;
        if let Some(tray) = &mut self.tray {
            tray.set_status(
                if meeting { "Recording a meeting" } else { text },
                recording || meeting,
            );
        }
    }

    fn provider_issue(&self) -> Option<&'static str> {
        match self.settings.provider {
            Provider::ChatGpt => match self.chatgpt_connection {
                ChatGptConnection::Unchecked => Some("Check your ChatGPT sign-in in Setup."),
                ChatGptConnection::Checking => Some("Checking ChatGPT sign-in…"),
                ChatGptConnection::SignInRequired => Some(chatgpt::SIGN_IN),
                ChatGptConnection::SigningIn => {
                    Some("Finish signing in to ChatGPT in your browser.")
                }
                ChatGptConnection::SigningOut => Some("Signing out of ChatGPT…"),
                ChatGptConnection::Failed(error) => Some(error),
                ChatGptConnection::SignedIn => None,
            },
            Provider::Custom => match &self.settings.custom_endpoint {
                None => Some(settings::NEED_ENDPOINT),
                Some(endpoint) => self.settings.endpoint_key(&endpoint.url).err(),
            },
            Provider::Local => match self.local_model() {
                None => Some(local::CHOOSE_MODEL),
                Some(model) if !local::installed(model) => Some(local::DOWNLOAD_MODEL),
                Some(_) => None,
            },
        }
    }

    fn local_model(&self) -> Option<&'static local::CatalogModel> {
        self.settings.local_model.as_deref().and_then(local::find)
    }

    fn download_model(&mut self, id: &str) -> Result<(), &'static str> {
        if self.model_download.is_some() {
            return Err("Wait for the current model download to finish.");
        }
        let model = find_model(id).ok_or("Choose one of the listed models.")?;
        if textmodel::find(id).is_some() && !textmodel::supported() {
            return Err(textmodel::UNSUPPORTED);
        }
        let cancelled = Arc::new(AtomicBool::new(false));
        let languages = self.settings.dictation.languages.clone();
        self.model_download = Some(ModelDownload {
            id: &model.id,
            received: 0,
            size: local::download_size(model, &languages),
            cancelled: cancelled.clone(),
        });
        let waker = self.waker.clone();
        std::thread::Builder::new()
            .name("model-download".into())
            .spawn(move || {
                let mut reported = Instant::now();
                let result = local::download(model, &languages, &cancelled, &mut |received| {
                    if reported.elapsed() >= Duration::from_millis(250) {
                        reported = Instant::now();
                        waker.post(Event::ModelProgress {
                            id: model.id.as_str(),
                            received,
                        });
                    }
                });
                waker.post(Event::ModelDownloaded {
                    id: model.id.as_str(),
                    result,
                });
            })
            .map_err(|_| {
                self.model_download = None;
                "Couldn't start the model download."
            })?;
        self.refresh_dashboard();
        Ok(())
    }

    /// Gets newly chosen languages ready before the first dictation in them. If this fails,
    /// that dictation tries again.
    fn download_languages(&mut self) {
        if self.settings.provider == Provider::Local
            && let Some(model) = self.local_model()
            && local::installed(model)
            && !local::complete(model, &self.settings.dictation.languages)
        {
            let _ = self.download_model(&model.id);
        }
    }

    fn delete_model(&mut self, id: &str) -> Result<(), &'static str> {
        if !matches!(self.phase, Phase::Idle) {
            return Err("Wait for the current dictation before deleting a model.");
        }
        let text = textmodel::find(id);
        let model = find_model(id).ok_or("Choose one of the listed models.")?;
        if self
            .model_download
            .as_ref()
            .is_some_and(|download| download.id == model.id)
        {
            return Err("Cancel the download before deleting this model.");
        }
        if text.is_some() {
            textmodel::delete(model)?;
        } else {
            local::delete(model)?;
        }
        self.refresh_ready_status();
        self.refresh_dashboard();
        Ok(())
    }

    fn handle(&mut self, event: Event) -> bool {
        let local_change = matches!(event, Event::Dashboard(_) | Event::Finished { .. });
        match event {
            Event::HotkeyPressed { id } if !self.capturing_shortcut => self.press(id),
            Event::HotkeyPressed { .. } => (),
            #[cfg(windows)]
            Event::ShortcutCaptured {
                ctrl,
                alt,
                shift,
                key,
            } => self.dashboard.event(
                "shortcut_captured",
                serde_json::json!({"ctrl": ctrl, "alt": alt, "shift": shift, "key": key}),
            ),
            Event::HotkeyReleased { id, at } => self.release(id, at),
            Event::Menu(event) => {
                if let Some(tray) = &self.tray {
                    if event.id() == tray.quit.id() {
                        return false;
                    }
                    if event.id() == tray.open.id() {
                        self.dashboard.show();
                    }
                }
                let language = self
                    .tray
                    .as_ref()
                    .and_then(|tray| tray.language(event.id()));
                if let Some(code) = language
                    && let Err(error) = self.set_language(code)
                {
                    self.notice(error, true);
                }
            }
            #[cfg(windows)]
            Event::OpenDashboard => self.dashboard.show(),
            Event::Dashboard(Command::Quit) => return false,
            Event::Dashboard(command) => {
                if let Err(error) = self.dashboard_command(command) {
                    self.notice(error, true);
                }
            }
            Event::Devices(result) => match result {
                Ok(devices) => {
                    self.audio_devices = devices;
                    self.refresh_dashboard();
                }
                Err(error) => self.notice(error, true),
            },
            Event::UpdateChecked(result, manual) => {
                self.update_checking = false;
                match result {
                    Ok(update) => {
                        self.available_update = update;
                        self.update_message = if self.available_update.is_some() {
                            ""
                        } else {
                            "You're up to date."
                        };
                        self.update_offer = self.available_update.as_ref().is_some_and(|update| {
                            manual || self.settings.skipped_update.as_ref() != Some(&update.tag)
                        });
                        self.refresh_dashboard();
                        if self.update_offer && !manual {
                            self.offer_update();
                        }
                    }
                    Err(error) => {
                        self.update_message = error;
                        self.refresh_dashboard();
                        if manual {
                            self.notice(error, true);
                        }
                    }
                }
            }
            Event::UpdateDue => {
                if self.settings.check_updates_automatically
                    && let Err(error) = self.check_update(false)
                {
                    self.log(error);
                }
            }
            Event::UpdateDownloaded(result) => match result {
                Err(error) => self.update_failed(error),
                #[cfg(target_os = "macos")]
                Ok(_) => {}
                #[cfg(not(target_os = "macos"))]
                Ok(download) => {
                    #[cfg(windows)]
                    match download.launch() {
                        Ok(()) => return false,
                        Err(error) => self.update_failed(error),
                    }
                    #[cfg(target_os = "linux")]
                    {
                        let waker = self.waker.clone();
                        if std::thread::Builder::new()
                            .name("update-install".into())
                            .spawn(move || waker.post(Event::UpdateInstalled(download.install())))
                            .is_err()
                        {
                            self.update_failed("Couldn't start the Ubuntu update.");
                        } else {
                            self.update_message =
                                "Approve the Ubuntu prompt to install and restart Hanasu.";
                            self.refresh_dashboard();
                        }
                    }
                }
            },
            #[cfg(target_os = "linux")]
            Event::UpdateInstalled(result) => match result {
                Ok(()) => {
                    self.restart_after_update = true;
                    return false;
                }
                Err(error) => self.update_failed(error),
            },
            Event::ChatGptChecked(result) => {
                let connection = match result {
                    Ok(account) => {
                        self.chatgpt_account = Some(account);
                        ChatGptConnection::SignedIn
                    }
                    Err(error) => error.into(),
                };
                self.set_chatgpt_connection(connection);
            }
            Event::ChatGptSignInPage(page) => {
                if self.chatgpt_sign_in.is_some() {
                    if let Err(error) = self.dashboard.open_link(&page.url) {
                        self.cancel_chatgpt_sign_in();
                        self.notice(error, true);
                    } else if page.code.is_some() {
                        self.chatgpt_code = page.code;
                        self.refresh_dashboard();
                    }
                }
            }
            Event::ChatGptSignedIn(result) => {
                // A cancelled sign-in may still report after the browser finishes.
                if self.chatgpt_sign_in.take().is_some() {
                    match result {
                        Ok(account) => {
                            self.chatgpt_account = Some(account);
                            self.set_chatgpt_connection(ChatGptConnection::SignedIn);
                            self.dashboard.show();
                        }
                        Err(error) => {
                            self.set_chatgpt_connection(ChatGptConnection::SignInRequired);
                            self.notice(error.message(), true);
                        }
                    }
                }
            }
            Event::ChatGptLogout(result) => {
                match result {
                    Ok(()) => self.notice("Signed out of ChatGPT.", false),
                    Err(error) => self.notice(error.message(), true),
                }
                self.chatgpt_connection = ChatGptConnection::Unchecked;
                if let Err(error) = self.check_chatgpt() {
                    self.set_chatgpt_connection(ChatGptConnection::Failed(error));
                }
            }
            Event::ModelProgress { id, received } => {
                if let Some(download) = &mut self.model_download
                    && download.id == id
                {
                    download.received = received;
                    self.dashboard.event(
                        "model_progress",
                        serde_json::json!({"id": id, "received": received}),
                    );
                }
            }
            Event::ModelDownloaded { id, result } => {
                self.model_download = None;
                match result {
                    Ok(()) => {
                        let name = find_model(id).map_or("The model", |model| model.name.as_str());
                        if textmodel::find(id).is_some() && self.settings.text_model.is_none() {
                            let _ = self.update_settings(Settings {
                                text_model: Some(id.into()),
                                ..self.settings.clone()
                            });
                        }
                        // The first speech model is ready to dictate with right away.
                        if local::find(id).is_some()
                            && self.settings.provider == Provider::Local
                            && !self.local_model().is_some_and(local::installed)
                        {
                            let _ = self.update_settings(Settings {
                                local_model: Some(id.into()),
                                ..self.settings.clone()
                            });
                        }
                        self.notice(&format!("{name} is ready to use on this computer."), false);
                    }
                    Err(error) => self.notice(error, error != "Model download cancelled."),
                }
                self.refresh_ready_status();
                self.refresh_dashboard();
            }
            Event::Rewritten(result) => self.rewritten(result),
            Event::Started { fell_back } => {
                if matches!(self.phase, Phase::Listening { .. }) {
                    self.show_recording_status();
                    if fell_back {
                        self.notice(
                            "The selected microphone isn't connected, so Hanasu is recording with the system default.",
                            false,
                        );
                    }
                }
            }
            Event::SilentInput => {
                if matches!(self.phase, Phase::Listening { .. }) {
                    self.notice(
                        "Hanasu hears only silence. Check that your microphone isn't muted and that the right one is selected in Settings → Sound.",
                        true,
                    );
                    self.update_tray(
                        "No sound from the microphone. Check that it isn't muted.",
                        true,
                    );
                }
            }
            Event::Progress { piece, pieces } => {
                if matches!(self.phase, Phase::Transcribing) {
                    self.show_status(
                        &format!("Transcribing part {piece} of {pieces}…"),
                        false,
                        None,
                    );
                }
            }
            Event::LanguageDownload(code) => {
                if matches!(self.phase, Phase::Transcribing) {
                    let name = settings::LANGUAGES
                        .iter()
                        .find(|(language, _)| *language == code)
                        .map_or("the language", |(_, name)| name);
                    self.show_status(&format!("Downloading {name}…"), false, None);
                }
            }
            Event::LiveText(text) => {
                if matches!(self.phase, Phase::Listening { .. }) && self.microphone_open {
                    if self.settings.show_overlay {
                        self.status.live(&text);
                    }
                    if self.dashboard_ready {
                        self.dashboard.event("live_text", text);
                    }
                }
            }
            Event::Sync(message) => self.on_sync(message),
            Event::Processing => {
                self.end_recording_audio(true);
                if matches!(self.phase, Phase::Listening { .. }) {
                    self.transcribing();
                }
            }
            Event::Finished { result, cancelled } => {
                self.end_recording_audio(false);
                let fate = if cancelled || matches!(self.phase, Phase::Cancelling) {
                    self.complete("Recording cancelled.");
                    AudioFate::Discard
                } else {
                    self.handle_transcript(result)
                };
                match fate {
                    AudioFate::Discard => self.settle_spool(false),
                    AudioFate::Keep => self.settle_spool(true),
                    AudioFate::AfterDelivery => {}
                }
            }
            Event::Meeting(update) => self.meeting_update(update),
            Event::Workspace(update) => self.workspace_event(update),
        }
        if local_change {
            self.sync_after_change();
        }
        true
    }

    fn handle_transcript(&mut self, result: Feedback) -> AudioFate {
        let assisting = self.flow.assisting();
        let result = match self.assist_transcript(result) {
            Some(result) if !assisting => result,
            // A spoken instruction isn't a dictation, so there is nothing to recover.
            Some(Err(error)) => {
                self.log(error);
                self.complete(error);
                return AudioFate::Discard;
            }
            _ => return AudioFate::Discard,
        };
        let destination = std::mem::replace(&mut self.destination, JobDestination::Dictation);
        match result {
            Ok(Some(transcript)) => {
                if matches!(destination, JobDestination::Dictation) {
                    if !self.paste_dictation && self.dashboard_ready {
                        self.dashboard.event("dictation_preview", &transcript.text);
                    }
                    let mut text = transcript.text.clone();
                    let mut html = transcript.html.clone();
                    if self.settings.advanced.trailing_space {
                        text.push(' ');
                        if let Some(html) = &mut html {
                            html.push(' ');
                        }
                    }
                    let target = if self.paste_dictation {
                        self.desktop.focused_target()
                    } else {
                        None
                    }
                    .filter(|target| self.may_paste(target));
                    self.phase = Phase::Delivering(
                        PendingDelivery::with_shortcut(
                            text,
                            target,
                            self.settings.advanced.paste_shortcut,
                        )
                        .with_html(html),
                    );
                    self.tick();
                    self.count_dictation(&transcript.text, transcript.audio_ms);
                    // The audio waits until the text is in History or has been pasted or copied.
                    let unsaved = AudioFate::AfterDelivery;
                    if !self.settings.save_history {
                        return unsaved;
                    }
                    if let Err(error) = self.store_transcript(transcript, destination) {
                        self.notice(error, true);
                        return unsaved;
                    }
                    AudioFate::Discard
                } else if let Err(error) = self.store_transcript(transcript, destination) {
                    self.complete(error);
                    AudioFate::Keep
                } else {
                    self.complete("Transcript saved to History.");
                    AudioFate::Discard
                }
            }
            Ok(None) => {
                // A tap with no speech or an empty response never changes the clipboard.
                self.finish();
                self.status.hide();
                self.refresh_ready_status();
                self.dashboard.event(
                    "phase",
                    serde_json::json!({"state": "idle", "text": "No text was detected."}),
                );
                AudioFate::Discard
            }
            Err(error) => {
                if self.settings.provider == Provider::ChatGpt && error == chatgpt::SIGN_IN {
                    self.set_chatgpt_connection(ChatGptConnection::SignInRequired);
                }
                self.log(error);
                self.complete(error);
                if error == audio::SILENT {
                    AudioFate::Discard
                } else {
                    AudioFate::Keep
                }
            }
        }
    }

    fn may_paste(&self, target: &delivery::Target) -> bool {
        self.settings.auto_paste
            && (self.settings.advanced.paste_in_terminals || !target.is_terminal())
    }

    /// Deletes or keeps the audio of the dictation that just finished.
    fn settle_spool(&mut self, keep: bool) {
        let Some(id) = self.spool.take() else {
            return;
        };
        if !keep && !recovery::remove(&self.data_dir, id) {
            self.log("Couldn't delete the audio of a finished dictation.");
        }
        self.refresh_unfinished();
        if keep && self.unfinished.iter().any(|clip| clip.id == id) {
            self.notice(
                "Hanasu kept the recording. Transcribe it again from History.",
                false,
            );
        }
        self.refresh_dashboard();
    }

    fn refresh_unfinished(&mut self) {
        self.unfinished = recovery::list(&self.data_dir);
        self.unfinished.retain(|clip| Some(clip.id) != self.spool);
    }

    fn press(&mut self, id: u32) {
        if self.meeting_shortcut_pressed(id) {
            return;
        }
        if self
            .registered_cancel
            .is_some_and(|hotkey| hotkey.id() == id)
        {
            self.cancel_recording();
            return;
        }
        let mode = self.pressed_mode(id);
        let slot = (id == MOUSE_SHORTCUT).then_some(0).or_else(|| {
            self.registered
                .iter()
                .position(|hotkey| hotkey.is_some_and(|hotkey| hotkey.id() == id))
        });
        if mode.is_none() && slot.is_none() {
            return;
        }
        if self.key_down.is_some() {
            return;
        }
        self.key_down = Some(id);
        let now = Instant::now();
        match &mut self.phase {
            Phase::Idle => {
                let press = ShortcutPress {
                    id,
                    at: now,
                    behavior: self.settings.dictation.behavior,
                    released: None,
                    hands_free: false,
                };
                let started = match (mode, slot) {
                    (Some(mode), _) => self.start_mode(press, mode),
                    (None, Some(slot @ 2..)) => {
                        self.start_assist(press, assist::Mode::for_slot(slot))
                    }
                    (None, Some(1)) => self.start(Some(press), Trigger::Cleanup),
                    (None, _) => self.start(Some(press), Trigger::Dictation),
                };
                if let Err(error) = started {
                    self.complete(error);
                }
            }
            Phase::Listening {
                shortcut: Some(press),
                ..
            } if press.id == id => {
                if !press.hands_free && is_double_tap(press.at, press.released, now) {
                    press.hands_free = true;
                    self.tap_stop = None;
                    if self.microphone_open {
                        self.show_recording_status();
                    }
                } else if press.hands_free || press.behavior != ShortcutBehavior::Hold {
                    self.stop_recording(now)
                }
            }
            _ => {}
        }
    }

    fn release(&mut self, id: u32, at: Instant) {
        if self.key_down != Some(id) {
            return;
        }
        self.key_down = None;
        if let Phase::Listening {
            shortcut: Some(press),
            ..
        } = &mut self.phase
            && press.id == id
        {
            let tapped = at.saturating_duration_since(press.at) < TAP_TIME;
            if tapped && press.released.is_none() {
                press.released = Some(at);
            }
            if press.hands_free {
                if self.microphone_open {
                    self.show_recording_status();
                }
            } else if press.behavior == ShortcutBehavior::Hold && tapped {
                // Wait to see whether this tap is the first of a double tap.
                self.tap_stop = Some(at);
            } else if press.behavior == ShortcutBehavior::Hold
                || (press.behavior == ShortcutBehavior::Auto && !tapped)
            {
                self.stop_recording(at);
            } else if self.microphone_open {
                self.show_recording_status();
            }
        }
    }

    fn stop_recording(&mut self, at: Instant) {
        if let Phase::Listening { stop, .. } = &self.phase {
            if stop.send(Stop::Transcribe).is_ok() {
                self.released_at = Some(at);
            }
            self.transcribing();
            self.after_release();
        }
    }

    fn cancel_recording(&mut self) {
        if let Phase::Listening { stop, .. } = &self.phase
            && stop.send(Stop::Discard).is_ok()
        {
            self.phase = Phase::Cancelling;
            self.end_recording_audio(false);
            self.show_status("Cancelling recording…", false, None);
        }
    }

    fn transcription_source(&self) -> Result<Source, &'static str> {
        if self.update_installing {
            return Err("Wait for the Hanasu update to finish.");
        }
        Ok(match self.settings.provider {
            Provider::Custom => {
                let endpoint = self
                    .settings
                    .custom_endpoint
                    .clone()
                    .ok_or(settings::NEED_ENDPOINT)?;
                let key = self.settings.endpoint_key(&endpoint.url)?;
                Source::Custom { endpoint, key }
            }
            Provider::ChatGpt => {
                if let Some(error) = self.provider_issue() {
                    return Err(error);
                }
                Source::ChatGpt
            }
            Provider::Local => {
                if let Some(error) = self.provider_issue() {
                    return Err(error);
                }
                Source::Local(self.local_model().ok_or(local::CHOOSE_MODEL)?)
            }
        })
    }

    fn job(
        &self,
        input: Input,
        app: Option<&str>,
        trigger: Trigger,
        keep_audio: bool,
    ) -> Result<Job, &'static str> {
        let source = self.transcription_source()?;
        let cleanup_shortcut = trigger == Trigger::Cleanup;
        let mode = match trigger {
            Trigger::Mode(id) => Some(self.settings.mode(id).ok_or("That mode was deleted.")?),
            _ => None,
        };
        if mode.is_some() && self.settings.text_backend().is_none() {
            return Err(modes::NEED_BACKEND);
        }
        let title = app.and_then(|_| delivery::focused_title());
        // Only the main shortcut follows the app. The others always do the same thing.
        let rule = app
            .filter(|_| trigger == Trigger::Dictation)
            .and_then(|app| self.settings.app_style(app, title.as_deref()))
            .filter(|_| self.settings.has_pro());
        let (style, prompt) = match rule {
            Some(rule) => (rule.style, rule.prompt),
            None if mode.is_some() => (Style::Custom, None),
            None if cleanup_shortcut => (self.settings.style(), self.settings.cleanup_prompt),
            None => (self.settings.active_style(), self.settings.cleanup_prompt),
        };
        let instructions = self
            .settings
            .prompt(prompt)
            .filter(|_| style == Style::Custom)
            .map(|prompt| prompt.instructions.clone())
            .or_else(|| Some(mode?.instructions.clone()).filter(|text| !text.is_empty()))
            .or_else(|| cleanup::style_instructions(style, self.settings.cleanup_strength));
        let cleanup = instructions.and_then(|instructions| {
            Some(PostProcess {
                backend: self.settings.text_backend()?,
                instructions,
            })
        });
        if cleanup_shortcut && cleanup.is_none() {
            return Err(match self.settings.cleanup_engine {
                CleanupEngine::Endpoint => {
                    "Configure a cleanup endpoint and choose a prompt in Styles first."
                }
                CleanupEngine::OnDevice => {
                    "Download an on-device text model and choose a prompt in Styles first."
                }
                CleanupEngine::ChatGpt => "Choose a style or a prompt in Styles first.",
            });
        }
        // Starred words go first, in case a provider reads only the start.
        let (mut dictionary, rest): (Vec<_>, Vec<_>) = self
            .library
            .dictionary
            .iter()
            .cloned()
            .partition(|word| self.library.starred.contains(word));
        dictionary.extend(rest);
        let mut snippets = self.library.snippets.clone();
        self.add_team_entries(&mut dictionary, &mut snippets);
        Ok(Job {
            live: self.settings.dictation.live_preview && matches!(input, Input::Microphone { .. }),
            source,
            style,
            cleanup,
            languages: self.settings.job_languages(),
            dictionary,
            snippets,
            replacements: self.library.replacements.clone(),
            input,
            keep_audio,
            assist: None,
        })
    }

    fn start_file(
        &mut self,
        input: Input,
        destination: JobDestination,
    ) -> Result<(), &'static str> {
        if !matches!(self.phase, Phase::Idle) {
            return Err("Wait for the current dictation to finish before transcribing a file.");
        }
        let keep_audio =
            self.settings.save_recordings && matches!(destination, JobDestination::Import);
        let job = self.job(input, None, Trigger::Dictation, keep_audio)?;
        self.stop_playback();
        self.worker
            .send(job)
            .map_err(|_| "The dictation worker stopped. Restart Hanasu.")?;
        self.destination = destination;
        self.released_at = None;
        self.transcribing();
        Ok(())
    }

    fn start(
        &mut self,
        shortcut: Option<ShortcutPress>,
        trigger: Trigger,
    ) -> Result<(), &'static str> {
        let (stop, receiver) = mpsc::channel();
        let spool = recovery::new_id(&self.data_dir);
        let input = Input::Microphone {
            device: self.settings.microphone.clone(),
            channel: self.settings.dictation.channel,
            stop: receiver,
            spool: Some(recovery::path(&self.data_dir, spool)),
        };
        let app = shortcut.as_ref().and_then(|_| delivery::focused_app());
        let job = self.job(
            input,
            app.as_deref(),
            trigger,
            self.settings.save_history && self.settings.save_recordings,
        )?;
        let job = self.assist_job(job, app.as_deref(), trigger)?;
        self.dictation_app = app;
        self.released_at = None;
        self.microphone_open = false;
        self.level.store(0, Ordering::Relaxed);
        self.paste_dictation = shortcut.is_some();
        self.stop_playback();
        if self.settings.dictation.mute_while_recording {
            match OutputMute::begin() {
                Ok(mute) => self.output_mute = Some(mute),
                Err(error) => self.notice(error, true),
            }
        }
        if self.worker.send(job).is_err() {
            self.end_recording_audio(false);
            return Err("The dictation worker stopped. Restart Hanasu.");
        }
        self.spool = Some(spool);
        self.tap_stop = None;
        if self.output_mute.is_none() {
            self.play_cue(true);
        }
        if self.desktop.shortcut_limit().is_none()
            && let Some(key) = self.settings.cancel_hotkey().ok().flatten()
        {
            match self.desktop.register(key) {
                Ok(()) => self.registered_cancel = Some(key),
                Err(_) => self.notice(
                    "The cancel shortcut is in use. You can still cancel from Home.",
                    true,
                ),
            }
        }
        self.destination = JobDestination::Dictation;
        self.phase = Phase::Listening { stop, shortcut };
        self.show_status("Opening microphone…", false, None);
        Ok(())
    }

    fn end_recording_audio(&mut self, play_cue: bool) {
        if let Some(key) = self.registered_cancel.take() {
            self.desktop.unregister(key);
        }
        drop(self.output_mute.take());
        if play_cue {
            self.play_cue(false);
        }
    }

    fn play_cue(&mut self, started: bool) {
        let options = &self.settings.dictation;
        if options.audio_feedback && options.feedback_volume > 0 {
            match Playback::cue(
                options.output_device.as_deref(),
                options.feedback_volume,
                started,
            ) {
                Ok(playback) => self.playback = Some((None, playback)),
                Err(error) => self.notice(error, true),
            }
        }
    }

    fn transcribing(&mut self) {
        self.phase = Phase::Transcribing;
        self.show_status("Transcribing…", false, None);
    }

    fn show_recording_status(&mut self) {
        let Phase::Listening { shortcut, .. } = &self.phase else {
            return;
        };
        self.microphone_open = true;
        let text = match shortcut
            .as_ref()
            .map(|press| (press.behavior, press.hands_free))
        {
            Some((_, true)) => "Hands-free recording… Press the shortcut to finish",
            Some((ShortcutBehavior::Hold, _)) => "Recording… Release to transcribe",
            Some((ShortcutBehavior::Toggle | ShortcutBehavior::Auto, _)) => {
                "Recording… Press the shortcut to finish"
            }
            None => "Recording… Select Stop recording to finish",
        };
        self.show_status(text, true, None);
    }

    fn tick(&mut self) {
        self.advance_grab();
        let now = Instant::now();
        self.advance_playback(now);
        let level = self.loudness.next(self.level.load(Ordering::Relaxed));
        self.status.meter(level);
        if let Some(released) = self.tap_stop
            && now.saturating_duration_since(released) > DOUBLE_TAP
        {
            self.tap_stop = None;
            self.stop_recording(released);
        }
        if self.dashboard_ready
            && self.dashboard_level != level
            && matches!(self.phase, Phase::Listening { .. })
        {
            self.dashboard_level = level;
            self.dashboard.event("level", level);
        }
        // Pasting waits until reading the selection has put the clipboard back.
        if let Phase::Delivering(pending) = &mut self.phase
            && !self.flow.reading()
            && let Some(delivery) = self.desktop.deliver(pending)
        {
            self.settle_spool(matches!(delivery, Delivery::Failed(_)));
            match delivery {
                Delivery::Pasted => {
                    let status = self.released_at.map(|at| {
                        format!("Pasted · {:.1} s after release", at.elapsed().as_secs_f32())
                    });
                    self.complete(status.as_deref().unwrap_or("Pasted"));
                }
                Delivery::Copied => {
                    self.complete("Copied to clipboard. Paste it where you want it.")
                }
                Delivery::Failed(error) => self.complete(error),
            }
        }
        if self.overlay_until.is_some_and(|until| now >= until) {
            self.status.hide();
            self.overlay_until = None;
            self.refresh_ready_status();
        }
    }

    fn complete(&mut self, text: &str) {
        self.finish();
        self.show_status(text, false, Some(Duration::from_secs(4)));
    }

    fn finish(&mut self) {
        self.phase = Phase::Idle;
        self.tap_stop = None;
        self.paste_dictation = false;
        self.overlay_until = None;
        self.flow.reset();
    }

    fn show_status(&mut self, text: &str, recording: bool, for_time: Option<Duration>) {
        self.update_tray(text, recording);
        if self.settings.show_overlay {
            let completed = text.starts_with("Pasted") || text.starts_with("Copied");
            let working = matches!(self.phase, Phase::Transcribing);
            if matches!(self.phase, Phase::Idle)
                && self.dashboard_ready
                && self.dashboard.is_active()
            {
                self.status.hide();
            } else {
                self.status.show(
                    if recording { "Listening…" } else { text },
                    recording,
                    completed,
                    working,
                    // A held shortcut finishes on release, so buttons would only be in the way.
                    self.key_down.is_none(),
                    self.settings.advanced.overlay_at_top,
                );
            }
        }
        if self.dashboard_ready {
            let (state, can_stop) = match &self.phase {
                Phase::Idle => ("idle", false),
                Phase::Listening { shortcut, .. } if recording => {
                    ("recording", self.key_down.is_none() || shortcut.is_none())
                }
                Phase::Listening { .. } => ("opening", false),
                _ => ("processing", false),
            };
            self.dashboard.event(
                "phase",
                serde_json::json!({"state": state, "text": text, "can_stop": can_stop}),
            );
        }
        self.overlay_until = for_time.map(|duration| Instant::now() + duration);
    }

    fn needs_timer(&self) -> bool {
        !matches!(self.phase, Phase::Idle)
            || self.overlay_until.is_some()
            || self.playback.is_some()
            || self.flow.reading()
    }
}

fn bind_events(waker: &Waker) {
    let notify = waker.clone();
    GlobalHotKeyEvent::set_event_handler(Some(move |event: GlobalHotKeyEvent| {
        notify.post(match event.state {
            HotKeyState::Pressed => Event::HotkeyPressed { id: event.id },
            HotKeyState::Released => Event::HotkeyReleased {
                id: event.id,
                at: Instant::now(),
            },
        });
    }));
    let notify = waker.clone();
    MenuEvent::set_event_handler(Some(Arc::new(move |event| notify.post(Event::Menu(event)))));
}

fn prepare_data_dir() -> Result<PathBuf, &'static str> {
    let data_dir = library::data_dir()?;
    std::fs::create_dir_all(&data_dir)
        .map_err(|_| "Hanasu couldn't create its local data folder.")?;
    Ok(data_dir)
}

struct Tray {
    icon: TrayIcon,
    menu: Menu,
    open: MenuItem,
    quit: MenuItem,
    status: MenuItem,
    recording: bool,
    /// Quick language switch, shown when more than one language is preferred.
    languages: Submenu,
    language_items: Vec<(Option<String>, CheckMenuItem)>,
}

impl Tray {
    fn new() -> Result<Self, &'static str> {
        let menu = Menu::new();
        let status = MenuItem::new(APP_NAME, false, None);
        let open = MenuItem::new("Open Hanasu", true, None);
        let quit = MenuItem::new("Quit Hanasu", true, None);
        let error = "Couldn't create the Hanasu tray icon.";
        menu.append_items(&[&status, &PredefinedMenuItem::separator(), &open, &quit])
            .map_err(|_| error)?;
        let builder = TrayIconBuilder::new()
            .with_menu(Box::new(menu.clone()))
            .with_tooltip(APP_NAME)
            .with_icon(tray_image(false)?);
        #[cfg(windows)]
        let builder = builder.with_menu_on_left_click(false);
        let icon = builder.build().map_err(|_| error)?;
        Ok(Self {
            icon,
            menu,
            open,
            quit,
            status,
            recording: false,
            languages: Submenu::new("Dictation language", true),
            language_items: Vec::new(),
        })
    }

    fn set_languages(&mut self, languages: &[String], active: Option<&str>) {
        let choices: Vec<Option<&String>> = if languages.len() < 2 {
            Vec::new()
        } else {
            std::iter::once(None)
                .chain(languages.iter().map(Some))
                .collect()
        };
        let same = choices.len() == self.language_items.len()
            && choices
                .iter()
                .zip(&self.language_items)
                .all(|(choice, (code, _))| choice.map(String::as_str) == code.as_deref());
        if !same {
            let shown = !self.language_items.is_empty();
            for (_, item) in self.language_items.drain(..) {
                let _ = self.languages.remove(&item);
            }
            for choice in choices {
                let name = match choice {
                    None => "All preferred languages",
                    Some(code) => settings::LANGUAGES
                        .iter()
                        .find(|(supported, _)| supported == code)
                        .map_or(code.as_str(), |(_, name)| name),
                };
                let item = CheckMenuItem::new(name, true, false, None);
                if self.languages.append(&item).is_ok() {
                    self.language_items.push((choice.cloned(), item));
                }
            }
            let show = !self.language_items.is_empty();
            if show && !shown {
                let _ = self.menu.insert(&self.languages, 2);
            } else if !show && shown {
                let _ = self.menu.remove(&self.languages);
            }
        }
        for (code, item) in &self.language_items {
            item.set_checked(code.as_deref() == active);
        }
    }

    /// The language a tray menu item picks, if it is one of them.
    fn language(&self, id: &MenuId) -> Option<Option<String>> {
        self.language_items
            .iter()
            .find(|(_, item)| item.id() == id)
            .map(|(code, _)| code.clone())
    }

    fn set_status(&mut self, status: &str, recording: bool) {
        self.status.set_text(status);
        let tooltip: String = format!("{APP_NAME} · {status}").chars().take(120).collect();
        let _ = self.icon.set_tooltip(Some(tooltip));
        if recording != self.recording {
            self.recording = recording;
            if let Ok(icon) = tray_image(recording) {
                let _ = self.icon.set_icon(Some(icon));
            }
        }
    }
}

fn tray_image(recording: bool) -> Result<Icon, &'static str> {
    let mut pixels = Vec::with_capacity(32 * 32 * 4);
    for y in 0..32_i32 {
        for x in 0..32_i32 {
            let in_disc = (x - 15).pow(2) + (y - 15).pow(2) <= 15_i32.pow(2);
            let height = match x {
                7..=9 | 22..=24 => 3,
                12..=14 | 17..=19 => 7,
                _ => -1,
            };
            let color = if !in_disc {
                [0, 0, 0, 0]
            } else if (y - 15).abs() <= height {
                [255, 255, 255, 255]
            } else if recording {
                [235, 87, 87, 255]
            } else {
                [94, 106, 210, 255]
            };
            pixels.extend_from_slice(&color);
        }
    }
    Icon::from_rgba(pixels, 32, 32).map_err(|_| "Couldn't create the tray icon image.")
}
