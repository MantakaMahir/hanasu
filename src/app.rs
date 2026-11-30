use crate::audio::{MAX_RECORDING, Recording};
use crate::codex;
use crate::dashboard::{Command, Dashboard, ProviderUpdate};
use crate::delivery::{Delivery, PendingDelivery, Target};
use crate::library::{self, Library, Snippet, Style};
use crate::settings::{self, CustomEndpoint, Provider, Settings};
use crate::status::StatusWindow;
use crate::transcription::{Source, TranscriptionClient};
use global_hotkey::hotkey::HotKey;
use global_hotkey::{GlobalHotKeyEvent, HotKeyState};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant};
use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, TrayIcon, TrayIconBuilder};
use zeroize::Zeroizing;

#[cfg_attr(windows, path = "app/windows.rs")]
#[cfg_attr(not(windows), path = "app/unix.rs")]
mod platform;

use platform::{Desktop, Origin, Waker};
pub use platform::{message_box, run};

const APP_NAME: &str = "Hanasu";
const TICK_MS: u32 = 30;

struct Transcript {
    text: String,
    audio_ms: u64,
    style: Style,
}

type Feedback = Result<Option<Transcript>, &'static str>;

enum Event {
    HotkeyPressed {
        id: u32,
        origin: Origin,
    },
    HotkeyReleased {
        id: u32,
        at: Instant,
    },
    Menu(MenuEvent),
    #[cfg(windows)]
    OpenDashboard,
    Dashboard(Command),
    Microphones(Result<Vec<crate::audio::Microphone>, &'static str>),
    CodexChecked(Result<(), codex::SetupError>),
    Started(Result<(), &'static str>),
    Processing,
    Finished(Feedback),
}

struct Job {
    source: Source,
    style: Style,
    microphone: Option<String>,
    dictionary: Vec<String>,
    snippets: Vec<Snippet>,
    stop: Receiver<()>,
}

fn worker(jobs: Receiver<Job>, waker: Waker, level: Arc<AtomicU32>, data_dir: PathBuf) {
    let mut client = TranscriptionClient::new();
    while let Ok(Job {
        source,
        style,
        microphone,
        dictionary,
        snippets,
        stop,
    }) = jobs.recv()
    {
        match stop.try_recv() {
            Ok(()) => {
                waker.post(Event::Finished(Ok(None)));
                continue;
            }
            Err(mpsc::TryRecvError::Disconnected) => return,
            Err(mpsc::TryRecvError::Empty) => {}
        }
        let capture = client
            .as_mut()
            .map_err(|&mut error| error)
            .and_then(|client| client.ready(source.destination()))
            .and_then(|()| Recording::start(microphone.as_deref(), &level));
        let recording = match capture {
            Ok(recording) => recording,
            Err(error) => {
                waker.post(Event::Started(Err(error)));
                continue;
            }
        };
        waker.post(Event::Started(Ok(())));
        let until = Instant::now() + MAX_RECORDING;
        loop {
            let remaining = until.saturating_duration_since(Instant::now());
            match stop.recv_timeout(remaining.min(Duration::from_millis(100))) {
                Ok(()) => break,
                Err(mpsc::RecvTimeoutError::Disconnected) => return,
                Err(mpsc::RecvTimeoutError::Timeout)
                    if remaining.is_zero() || recording.failed() =>
                {
                    break;
                }
                Err(mpsc::RecvTimeoutError::Timeout) => {}
            }
        }
        waker.post(Event::Processing);
        let result = recording.finish().and_then(|clip| {
            let Some(clip) = clip else { return Ok(None) };
            let client = client.as_mut().map_err(|&mut error| error)?;
            let text = client.transcribe(&source, &data_dir, clip.wav, &dictionary)?;
            Ok(text.map(|text| {
                let expanded = library::apply_snippets(text, &snippets);
                let text = if expanded.matched {
                    expanded.text
                } else if let Some(instructions) = style.instructions() {
                    client
                        .clean_up(&source, &expanded.text, instructions)
                        .unwrap_or(expanded.text)
                } else {
                    expanded.text
                };
                Transcript {
                    text,
                    audio_ms: clip.audio_ms,
                    style,
                }
            }))
        });
        waker.post(Event::Finished(result));
    }
}

enum Phase {
    Idle,
    Listening { stop: Sender<()> },
    Transcribing,
    Delivering(PendingDelivery),
}

#[derive(serde::Serialize)]
#[serde(tag = "status", content = "message", rename_all = "snake_case")]
enum CodexConnection {
    Unchecked,
    Checking,
    Missing,
    SignInRequired,
    Installing,
    SigningIn,
    SignedIn,
    Failed(&'static str),
}

impl From<codex::SetupError> for CodexConnection {
    fn from(error: codex::SetupError) -> Self {
        match error {
            codex::SetupError::NotInstalled => Self::Missing,
            codex::SetupError::SignInRequired => Self::SignInRequired,
            codex::SetupError::Other(message) => Self::Failed(message),
        }
    }
}

enum CodexAction {
    Install,
    SignIn,
}

struct CodexSetupProcess {
    action: CodexAction,
    child: std::process::Child,
    expires: Instant,
}

impl Drop for CodexSetupProcess {
    fn drop(&mut self) {
        if matches!(self.action, CodexAction::SignIn)
            && !matches!(self.child.try_wait(), Ok(Some(_)))
        {
            codex::stop(&mut self.child);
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
    microphones: Vec<crate::audio::Microphone>,
    codex_connection: CodexConnection,
    codex_setup: Option<CodexSetupProcess>,
    can_install_codex: bool,
    waker: Waker,
    level: Arc<AtomicU32>,
    registered: Option<HotKey>,
    worker: Sender<Job>,
    phase: Phase,
    holding: bool,
    target: Option<Target>,
    released_at: Option<Instant>,
    overlay_until: Option<Instant>,
    desktop: Desktop,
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
        let settings = saved.unwrap_or_default();
        let registered = settings
            .hotkey()
            .ok()
            .filter(|&key| desktop.register(key).is_ok());

        let level = Arc::new(AtomicU32::new(0));
        let worker_level = Arc::clone(&level);
        let worker_data = data_dir.clone();
        let worker_events = waker.clone();
        let (commands, command_receiver) = mpsc::channel();
        std::thread::Builder::new()
            .name("dictation".into())
            .spawn(move || worker(command_receiver, worker_events, worker_level, worker_data))
            .map_err(|_| "Couldn't start the dictation worker.")?;

        let mut app = Self {
            tray,
            status,
            settings,
            dashboard,
            dashboard_ready: false,
            library: library.unwrap_or_default(),
            library_error,
            data_dir,
            microphones: Vec::new(),
            codex_connection: CodexConnection::Unchecked,
            codex_setup: None,
            can_install_codex: codex::can_install(),
            waker,
            level,
            registered,
            worker: commands,
            phase: Phase::Idle,
            holding: false,
            target: None,
            released_at: None,
            overlay_until: None,
            desktop,
        };
        if app.settings.provider == Provider::Codex
            && let Err(error) = app.check_codex()
        {
            app.codex_connection = CodexConnection::Failed(error);
        }
        app.refresh_ready_status();
        if !app.settings.start_hidden
            || app.registered.is_none()
            || (app.settings.provider == Provider::Custom && app.provider_issue().is_some())
            || settings_error.is_some()
        {
            app.dashboard.show();
        }
        if let Some(error) = settings_error {
            app.complete(error);
        }
        Ok(app)
    }

    fn update_settings(&mut self, settings: Settings) -> Result<(), &'static str> {
        let hotkey = settings.hotkey()?;
        let differs = self.desktop.shortcut_limit().is_none() && self.registered != Some(hotkey);
        if differs {
            if !matches!(self.phase, Phase::Idle) {
                return Err("Wait for the current dictation before changing the shortcut.");
            }
            self.desktop.register(hotkey)?;
        }
        if let Err(error) = settings.save() {
            if differs {
                self.desktop.unregister(hotkey);
            }
            return Err(error);
        }
        if differs {
            if let Some(old) = self.registered.replace(hotkey) {
                self.desktop.unregister(old);
            }
            self.holding = false;
        }
        self.settings = settings;
        if matches!(self.phase, Phase::Idle) {
            self.refresh_ready_status();
        }
        Ok(())
    }

    fn refresh_dashboard(&self) {
        if self.dashboard_ready {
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
                    "style": self.settings.active_style(),
                    "can_clean_up": self.settings.can_clean_up(),
                    "has_key": matches!(custom_key, Ok(Some(Some(_)))),
                    "custom_key_error": custom_key.err(),
                    "codex": self.codex_connection,
                    "can_install_codex": self.can_install_codex,
                    "install_description": codex::INSTALL_DESCRIPTION,
                    "sign_in_description": codex::SIGN_IN_DESCRIPTION,
                    "key_store": settings::KEY_STORE,
                    "platform": if cfg!(windows) { "Windows" } else { "Linux" },
                    "default_shortcut": settings::DEFAULT_SHORTCUT,
                    "shortcut_available": self.registered.is_some(),
                    "shortcut_limit": self.desktop.shortcut_limit(),
                    "has_tray": self.tray.is_some(),
                    "can_float": self.status.available(),
                    "history": self.library.history_rows(""),
                    "metrics": self.library.metrics(),
                    "dictionary": self.library.dictionary,
                    "snippets": self.library.snippets,
                    "microphones": self.microphones,
                    "library_error": self.library_error,
                }),
            );
        }
    }

    fn notice(&self, text: &str, failed: bool) {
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
                waker.post(Event::Microphones(crate::audio::microphones()));
            });
    }

    fn check_codex(&mut self) -> Result<(), &'static str> {
        if self.settings.provider != Provider::Codex {
            return Err("Save Codex CLI as your transcription provider first.");
        }
        if self.codex_setup.is_some() || matches!(self.codex_connection, CodexConnection::Checking)
        {
            return Ok(());
        }
        if !matches!(self.phase, Phase::Idle) {
            return Err("Wait for the current dictation before checking your Codex sign-in.");
        }
        let path = self.settings.codex_path.clone();
        let data_dir = self.data_dir.clone();
        let waker = self.waker.clone();
        std::thread::Builder::new()
            .name("codex-sign-in".into())
            .spawn(move || {
                waker.post(Event::CodexChecked(codex::check_login(
                    &data_dir,
                    path.as_deref(),
                )))
            })
            .map_err(|_| "Couldn't start the Codex sign-in check. Try again.")?;
        self.set_codex_connection(CodexConnection::Checking);
        Ok(())
    }

    fn begin_codex_setup(&mut self, action: CodexAction) -> Result<(), &'static str> {
        if self.settings.provider != Provider::Codex {
            return Err("Choose Codex CLI in Transcription settings first.");
        }
        if !matches!(self.phase, Phase::Idle)
            || self.codex_setup.is_some()
            || matches!(self.codex_connection, CodexConnection::Checking)
        {
            return Err("Wait for Hanasu to finish before starting Codex setup.");
        }
        let (child, state) = match action {
            CodexAction::Install => {
                if !matches!(self.codex_connection, CodexConnection::Missing) {
                    return Err("Check for Codex before installing it.");
                }
                match codex::install(&self.data_dir) {
                    Ok(child) => (child, CodexConnection::Installing),
                    Err(error) => {
                        self.can_install_codex = false;
                        self.refresh_dashboard();
                        return Err(error);
                    }
                }
            }
            CodexAction::SignIn => {
                if !matches!(self.codex_connection, CodexConnection::SignInRequired) {
                    return Err("Check your Codex sign-in before starting it again.");
                }
                match codex::sign_in(&self.data_dir, self.settings.codex_path.as_deref()) {
                    Ok(child) => (child, CodexConnection::SigningIn),
                    Err(error) => {
                        self.set_codex_connection(error.into());
                        return Err(error.message());
                    }
                }
            }
        };
        self.codex_setup = Some(CodexSetupProcess {
            action,
            child,
            expires: Instant::now() + Duration::from_secs(600),
        });
        self.set_codex_connection(state);
        Ok(())
    }

    fn set_codex_connection(&mut self, state: CodexConnection) {
        self.codex_connection = state;
        if matches!(self.phase, Phase::Idle) {
            self.refresh_ready_status();
        }
        self.refresh_dashboard();
    }

    fn advance_codex_setup(&mut self, now: Instant) {
        let Some(setup) = self.codex_setup.as_mut() else {
            return;
        };
        let succeeded = match setup.child.try_wait() {
            Ok(Some(status)) => status.success(),
            Ok(None) if matches!(setup.action, CodexAction::Install) || now < setup.expires => {
                return;
            }
            _ => false,
        };
        if matches!(setup.action, CodexAction::Install) && !succeeded {
            self.can_install_codex = false;
            self.notice("Codex installation didn't finish. Open the install guide or check again after installing.", true);
        }
        self.finish_codex_setup();
    }

    fn cancel_codex_setup(&mut self) {
        if self
            .codex_setup
            .as_ref()
            .is_some_and(|setup| matches!(setup.action, CodexAction::SignIn))
        {
            self.finish_codex_setup();
        }
    }

    fn finish_codex_setup(&mut self) {
        drop(self.codex_setup.take());
        if self.settings.provider == Provider::Codex
            && let Err(error) = self.check_codex()
        {
            self.set_codex_connection(CodexConnection::Failed(error));
        }
    }

    fn save_provider(&mut self, update: ProviderUpdate, key: &str) -> Result<(), &'static str> {
        if !matches!(self.phase, Phase::Idle) {
            return Err("Wait for the current dictation before changing providers.");
        }
        if matches!(self.codex_connection, CodexConnection::Checking) {
            return Err("Wait for the Codex sign-in check to finish.");
        }
        let mut settings = self.settings.clone();
        match update {
            ProviderUpdate::Custom {
                url,
                model,
                cleanup_model,
            } => {
                let endpoint = CustomEndpoint::new(&url, &model, &cleanup_model)?;
                settings.custom_endpoint = Some(endpoint);
                settings.provider = Provider::Custom;
            }
            ProviderUpdate::Codex { path } => {
                settings.codex_path = (!path.trim().is_empty())
                    .then(|| codex::explicit_executable(&path))
                    .transpose()?;
                settings.provider = Provider::Codex;
            }
        }
        match settings.custom_endpoint.clone() {
            Some(endpoint) if settings.provider == Provider::Custom && !key.trim().is_empty() => {
                settings.set_endpoint_key(&endpoint.url, Some(key))?;
            }
            _ => settings.save()?,
        }
        self.settings = settings;
        if matches!(self.codex_connection, CodexConnection::SigningIn) {
            drop(self.codex_setup.take());
        }
        self.codex_connection = CodexConnection::Unchecked;
        if self.settings.provider == Provider::Codex {
            if self.codex_setup.is_some() {
                self.set_codex_connection(CodexConnection::Installing);
            } else if let Err(error) = self.check_codex() {
                self.set_codex_connection(CodexConnection::Failed(error));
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

    fn dashboard_command(&mut self, command: Command) -> Result<(), &'static str> {
        match command {
            Command::Ready => {
                self.dashboard_ready = true;
                self.refresh_dashboard();
                self.refresh_microphones();
                if self.settings.provider == Provider::Codex
                    && matches!(self.codex_connection, CodexConnection::Unchecked)
                {
                    self.check_codex()?;
                }
            }
            Command::RefreshMicrophones => self.refresh_microphones(),
            Command::SaveProvider { update, key } => {
                let result = self.save_provider(update, &Zeroizing::new(key));
                self.dashboard
                    .event("provider_saved", serde_json::json!({"error": result.err()}));
            }
            Command::CheckCodex => self.check_codex()?,
            Command::InstallCodex => self.begin_codex_setup(CodexAction::Install)?,
            Command::OpenCodexInstallGuide => self.dashboard.open_codex_install_guide()?,
            Command::SignInCodex => self.begin_codex_setup(CodexAction::SignIn)?,
            Command::CancelCodexSetup => self.cancel_codex_setup(),
            Command::SaveSettings {
                shortcut,
                auto_paste,
                save_history,
                microphone,
                show_overlay,
                start_hidden,
            } => {
                if microphone
                    .as_ref()
                    .is_some_and(|id| id.len() > 256 || id.parse::<cpal::DeviceId>().is_err())
                {
                    return Err("Choose one of the listed microphones.");
                }
                let settings = Settings {
                    shortcut: shortcut.trim().into(),
                    auto_paste,
                    save_history,
                    microphone,
                    show_overlay,
                    start_hidden,
                    ..self.settings.clone()
                };
                self.update_settings(settings)?;
                if !self.settings.show_overlay {
                    self.status.hide();
                }
                self.refresh_dashboard();
                self.notice("Settings saved.", false);
            }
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
            Command::ClearHistory => {
                self.edit_library(|library| {
                    library.history.clear();
                    Ok(())
                })?;
                self.notice("History cleared.", false);
            }
            Command::AddWord { word } => {
                let word = word.trim();
                if word.is_empty() || word.contains('\0') || word.chars().count() > 100 {
                    return Err("Enter a word or phrase of up to 100 characters.");
                }
                self.edit_library(|library| {
                    if library.dictionary.len() >= 50 {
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
                    Ok(())
                })?;
                self.notice("Dictionary hint removed.", false);
            }
            Command::SaveSnippet { previous, snippet } => {
                let trigger = snippet.trigger.trim().to_owned();
                let normalized = library::normalized_trigger(&trigger);
                if normalized.is_empty() || trigger.contains('\0') || trigger.chars().count() > 100
                {
                    return Err("Enter a spoken trigger of up to 100 characters.");
                }
                if snippet.expansion.trim().is_empty()
                    || snippet.expansion.contains('\0')
                    || snippet.expansion.chars().count() > 2000
                {
                    return Err("Enter replacement text of up to 2,000 characters.");
                }
                self.edit_library(|library| {
                    if library.snippets.iter().any(|entry| {
                        Some(&entry.trigger) != previous.as_ref()
                            && library::normalized_trigger(&entry.trigger) == normalized
                    }) {
                        return Err("A snippet already uses that trigger.");
                    }
                    let snippet = Snippet {
                        trigger,
                        expansion: snippet.expansion,
                    };
                    if let Some(entry) = library
                        .snippets
                        .iter_mut()
                        .find(|entry| Some(&entry.trigger) == previous.as_ref())
                    {
                        *entry = snippet;
                    } else if library.snippets.len() < 50 {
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
            Command::SetStyle { style } => {
                if style != Style::Verbatim && !self.settings.can_clean_up() {
                    return Err("Add a cleanup model in Transcription settings to use this style.");
                }
                self.update_settings(Settings {
                    style: Some(style),
                    cleanup: style.instructions().is_some(),
                    ..self.settings.clone()
                })?;
                self.refresh_dashboard();
                self.notice("Dictation style saved.", false);
            }
            Command::ToggleRecording => self.toggle_recording()?,
            Command::Quit => unreachable!("quit is handled by the event loop"),
        }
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
        updated.save(&self.data_dir)?;
        self.library = updated;
        self.refresh_dashboard();
        Ok(())
    }

    fn toggle_recording(&mut self) -> Result<(), &'static str> {
        match &self.phase {
            Phase::Idle => self.start(None),
            Phase::Listening { .. } if !self.holding => {
                self.stop_recording(Instant::now());
                Ok(())
            }
            Phase::Listening { .. } => Err("Release the shortcut to finish the recording."),
            _ => Err("Hanasu is still working on the current dictation."),
        }
    }

    fn refresh_ready_status(&mut self) {
        if self.registered.is_none() {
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
            status.unwrap_or(&format!("Ready · Hold {}", self.settings.shortcut)),
            false,
        );
    }

    fn update_tray(&mut self, text: &str, recording: bool) {
        if let Some(tray) = &mut self.tray {
            tray.set_status(text, recording);
        }
    }

    fn provider_issue(&self) -> Option<&'static str> {
        match self.settings.provider {
            Provider::Codex => match self.codex_connection {
                CodexConnection::Unchecked => Some("Check Codex sign-in in Settings."),
                CodexConnection::Checking => Some("Checking Codex sign-in…"),
                CodexConnection::Missing => Some(codex::NOT_INSTALLED),
                CodexConnection::SignInRequired => Some(codex::SIGN_IN),
                CodexConnection::Installing => Some("Installing Codex CLI…"),
                CodexConnection::SigningIn => Some("Finish signing in to Codex in your browser."),
                CodexConnection::Failed(error) => Some(error),
                CodexConnection::SignedIn => None,
            },
            Provider::Custom => match &self.settings.custom_endpoint {
                None => Some(settings::NEED_ENDPOINT),
                Some(endpoint) => self.settings.endpoint_key(&endpoint.url).err(),
            },
        }
    }

    fn handle(&mut self, event: Event) -> bool {
        match event {
            Event::HotkeyPressed { id, origin } => self.press(id, origin),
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
            }
            #[cfg(windows)]
            Event::OpenDashboard => self.dashboard.show(),
            Event::Dashboard(Command::Quit) => return false,
            Event::Dashboard(command) => {
                if let Err(error) = self.dashboard_command(command) {
                    self.notice(error, true);
                }
            }
            Event::Microphones(result) => match result {
                Ok(microphones) => {
                    self.microphones = microphones;
                    self.refresh_dashboard();
                }
                Err(error) => self.notice(error, true),
            },
            Event::CodexChecked(result) => {
                self.set_codex_connection(match result {
                    Ok(()) => CodexConnection::SignedIn,
                    Err(error) => error.into(),
                });
            }
            Event::Started(Ok(())) => {
                if matches!(self.phase, Phase::Listening { .. }) {
                    self.show_status("Recording… Release to transcribe", true, None);
                }
            }
            Event::Started(Err(error)) => self.complete(error),
            Event::Processing => {
                if matches!(self.phase, Phase::Listening { .. }) {
                    self.transcribing();
                }
            }
            Event::Finished(Ok(Some(transcript))) => {
                self.phase = Phase::Delivering(PendingDelivery::new(
                    transcript.text.clone(),
                    self.target.take(),
                ));
                self.tick();
                if self.settings.save_history
                    && let Err(error) = self.edit_library(move |library| {
                        library.record(transcript.text, transcript.audio_ms, transcript.style);
                        Ok(())
                    })
                {
                    self.notice(error, true);
                }
            }
            Event::Finished(Ok(None)) => {
                // A tap with no speech or an empty response never changes the clipboard.
                self.finish();
                self.status.hide();
                self.refresh_ready_status();
                self.dashboard.event(
                    "phase",
                    serde_json::json!({"state": "idle", "text": "No text was detected."}),
                );
            }
            Event::Finished(Err(error)) => {
                if self.settings.provider == Provider::Codex {
                    let state = match error {
                        codex::SIGN_IN => Some(CodexConnection::SignInRequired),
                        codex::NOT_INSTALLED => Some(CodexConnection::Missing),
                        _ => None,
                    };
                    if let Some(state) = state {
                        self.set_codex_connection(state);
                    }
                }
                self.complete(error);
            }
        }
        true
    }

    fn press(&mut self, id: u32, origin: Origin) {
        if self.registered.map(|hotkey| hotkey.id()) != Some(id) || self.holding {
            return;
        }
        self.holding = true;
        if matches!(self.phase, Phase::Idle)
            && let Err(error) = self.start(Some(origin))
        {
            self.complete(error);
        }
    }

    fn release(&mut self, id: u32, at: Instant) {
        if self.registered.map(|hotkey| hotkey.id()) != Some(id) || !self.holding {
            return;
        }
        self.holding = false;
        self.stop_recording(at);
    }

    fn stop_recording(&mut self, at: Instant) {
        if let Phase::Listening { stop } = &self.phase {
            if stop.send(()).is_ok() {
                self.released_at = Some(at);
            }
            self.transcribing();
        }
    }

    fn start(&mut self, origin: Option<Origin>) -> Result<(), &'static str> {
        let source = match self.settings.provider {
            Provider::Custom => {
                let endpoint = self
                    .settings
                    .custom_endpoint
                    .clone()
                    .ok_or(settings::NEED_ENDPOINT)?;
                let key = self.settings.endpoint_key(&endpoint.url)?;
                Source::Custom { endpoint, key }
            }
            Provider::Codex => {
                if let Some(error) = self.provider_issue() {
                    return Err(error);
                }
                Source::Codex {
                    path: self.settings.codex_path.clone(),
                }
            }
        };
        self.released_at = None;
        self.level.store(0, Ordering::Relaxed);
        self.target = if self.settings.auto_paste {
            origin.and_then(|origin| self.desktop.target(origin))
        } else {
            None
        };
        let (stop, stop_receiver) = mpsc::channel();
        if self
            .worker
            .send(Job {
                source,
                style: self.settings.active_style(),
                microphone: self.settings.microphone.clone(),
                dictionary: self.library.dictionary.clone(),
                snippets: self.library.snippets.clone(),
                stop: stop_receiver,
            })
            .is_err()
        {
            return Err("The dictation worker stopped. Restart Hanasu.");
        }
        self.phase = Phase::Listening { stop };
        self.show_status("Opening microphone…", false, None);
        Ok(())
    }

    fn transcribing(&mut self) {
        self.phase = Phase::Transcribing;
        self.show_status("Transcribing…", false, None);
    }

    fn tick(&mut self) {
        let now = Instant::now();
        self.advance_codex_setup(now);
        if matches!(self.phase, Phase::Listening { .. }) {
            self.status.meter(self.level.load(Ordering::Relaxed));
        }
        self.desktop.track_focus(&mut self.target);
        if let Phase::Delivering(pending) = &mut self.phase
            && let Some(delivery) = self.desktop.deliver(pending)
        {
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
        self.target = None;
        self.overlay_until = None;
    }

    fn show_status(&mut self, text: &str, recording: bool, for_time: Option<Duration>) {
        self.update_tray(text, recording);
        if self.settings.show_overlay {
            let completed = text.starts_with("Pasted") || text.starts_with("Copied");
            let working = matches!(self.phase, Phase::Transcribing);
            self.status.show(
                if recording { "Listening…" } else { text },
                recording,
                completed,
                working,
            );
        }
        if self.dashboard_ready {
            let state = match self.phase {
                Phase::Idle => "idle",
                Phase::Listening { .. } if recording => "recording",
                Phase::Listening { .. } => "opening",
                _ => "processing",
            };
            self.dashboard
                .event("phase", serde_json::json!({"state": state, "text": text}));
        }
        self.overlay_until = for_time.map(|duration| Instant::now() + duration);
    }

    fn needs_timer(&self) -> bool {
        !matches!(self.phase, Phase::Idle)
            || self.overlay_until.is_some()
            || self.codex_setup.is_some()
    }
}

fn bind_events(waker: &Waker) {
    let notify = waker.clone();
    GlobalHotKeyEvent::set_event_handler(Some(move |event: GlobalHotKeyEvent| {
        notify.post(match event.state {
            HotKeyState::Pressed => Event::HotkeyPressed {
                id: event.id,
                origin: platform::shortcut_origin(),
            },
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
    open: MenuItem,
    quit: MenuItem,
    status: MenuItem,
    recording: bool,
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
            .with_menu(Box::new(menu))
            .with_tooltip(APP_NAME)
            .with_icon(tray_image(false)?);
        #[cfg(windows)]
        let builder = builder.with_menu_on_left_click(false);
        let icon = builder.build().map_err(|_| error)?;
        Ok(Self {
            icon,
            open,
            quit,
            status,
            recording: false,
        })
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
                [255, 255, 235, 255]
            } else if recording {
                [26, 26, 26, 255]
            } else {
                [3, 79, 70, 255]
            };
            pixels.extend_from_slice(&color);
        }
    }
    Icon::from_rgba(pixels, 32, 32).map_err(|_| "Couldn't create the tray icon image.")
}
