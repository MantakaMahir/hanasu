use crate::assist::AssistOptions;
use crate::cleanup::Strength;
use crate::library::Style;
use crate::license::{self, License};
use crate::modes::VoiceMode;
use crate::local;
use crate::textmodel;
use crate::tiny;
use crate::transcription::TextBackend;
use global_hotkey::hotkey::{Code, HotKey, Modifiers};
use reqwest::Url;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
#[cfg(not(windows))]
use std::collections::BTreeSet;
use std::fmt::Write as _;
#[cfg(windows)]
use std::mem::size_of_val;
use std::net::IpAddr;
#[cfg(windows)]
use std::ptr::null_mut;
#[cfg(windows)]
use windows_sys::Win32::Foundation::{
    ERROR_FILE_NOT_FOUND, ERROR_NOT_FOUND, ERROR_SUCCESS, GetLastError,
};
#[cfg(windows)]
use windows_sys::Win32::Security::Credentials::*;
#[cfg(windows)]
use windows_sys::Win32::System::Registry::*;
#[cfg(windows)]
use zeroize::Zeroize;
use zeroize::Zeroizing;

#[cfg(windows)]
const REGISTRY_KEY: &str = "Software\\DesktopDictation";
#[cfg(any(windows, test))]
const LEGACY_ENDPOINT: &str = "https://codex.gotiq.co/v1/audio/transcriptions";
#[cfg(windows)]
const LEGACY_CREDENTIAL: &str = "DesktopDictation/codex.gotiq.co";
#[cfg(any(windows, test))]
pub const DEFAULT_MODEL: &str = "gpt-4o-transcribe";
pub const NEED_ENDPOINT: &str = "Save a transcription endpoint in Setup to start dictating.";
// The F keys on a Mac control brightness and sound by default.
#[cfg(target_os = "macos")]
pub const DEFAULT_SHORTCUT: &str = "Ctrl+Shift+Space";
// Hold Ctrl and Win together, as in Wispr Flow. windows_hook.rs watches for it.
#[cfg(windows)]
pub const DEFAULT_SHORTCUT: &str = "Ctrl+Super";
#[cfg(target_os = "linux")]
pub const DEFAULT_SHORTCUT: &str = "Ctrl+Shift+F9";
#[cfg(windows)]
pub const KEY_STORE: &str = "Windows Credential Manager";
#[cfg(target_os = "linux")]
pub const KEY_STORE: &str = "the desktop keyring";
#[cfg(target_os = "macos")]
pub const KEY_STORE: &str = "your Mac’s Keychain";
const MAX_KEY: usize = 512;
const MAX_HOTKEY: usize = 64;
#[cfg(windows)]
const MAX_SETTINGS_BYTES: u32 = 512 * 1024;
pub const DEFAULT_CANCEL_SHORTCUT: &str = "Escape";
pub const LANGUAGES: &[(&str, &str)] = &[
    ("af", "Afrikaans"),
    ("sq", "Albanian"),
    ("am", "Amharic"),
    ("ar", "Arabic"),
    ("hy", "Armenian"),
    ("as", "Assamese"),
    ("az", "Azerbaijani"),
    ("bn", "Bangla"),
    ("ba", "Bashkir"),
    ("be", "Belarusian"),
    ("bs", "Bosnian"),
    ("bg", "Bulgarian"),
    ("my", "Burmese"),
    ("yue", "Cantonese"),
    ("zh", "Chinese"),
    ("hr", "Croatian"),
    ("cs", "Czech"),
    ("da", "Danish"),
    ("nl", "Dutch"),
    ("en", "English"),
    ("et", "Estonian"),
    ("fil", "Filipino"),
    ("fi", "Finnish"),
    ("fr", "French"),
    ("ka", "Georgian"),
    ("de", "German"),
    ("el", "Greek"),
    ("gu", "Gujarati"),
    ("he", "Hebrew"),
    ("hi", "Hindi"),
    ("hu", "Hungarian"),
    ("is", "Icelandic"),
    ("id", "Indonesian"),
    ("it", "Italian"),
    ("ja", "Japanese"),
    ("kn", "Kannada"),
    ("kk", "Kazakh"),
    ("km", "Khmer"),
    ("ko", "Korean"),
    ("ku", "Kurdish"),
    ("ky", "Kyrgyz"),
    ("lo", "Lao"),
    ("lv", "Latvian"),
    ("lt", "Lithuanian"),
    ("mk", "Macedonian"),
    ("ms", "Malay"),
    ("ml", "Malayalam"),
    ("mr", "Marathi"),
    ("mn", "Mongolian"),
    ("no", "Norwegian"),
    ("or", "Odia"),
    ("fa", "Persian"),
    ("pl", "Polish"),
    ("pt", "Portuguese"),
    ("pa", "Punjabi"),
    ("ro", "Romanian"),
    ("ru", "Russian"),
    ("sr", "Serbian"),
    ("si", "Sinhala"),
    ("sk", "Slovak"),
    ("sl", "Slovenian"),
    ("es", "Spanish"),
    ("sv", "Swedish"),
    ("tg", "Tajik"),
    ("ta", "Tamil"),
    ("tt", "Tatar"),
    ("te", "Telugu"),
    ("th", "Thai"),
    ("tr", "Turkish"),
    ("tk", "Turkmen"),
    ("uk", "Ukrainian"),
    ("ur", "Urdu"),
    ("uz", "Uzbek"),
    ("vi", "Vietnamese"),
];

#[derive(Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ShortcutBehavior {
    Auto,
    #[default]
    Hold,
    Toggle,
}

/// An extra mouse button that works like the dictation shortcut.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MouseButton {
    Middle,
    Back,
    Forward,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct DictationOptions {
    pub behavior: ShortcutBehavior,
    pub cancel_shortcut: String,
    pub languages: Vec<String>,
    pub channel: Option<u16>,
    pub mute_while_recording: bool,
    pub audio_feedback: bool,
    pub output_device: Option<String>,
    pub feedback_volume: u8,
    pub mouse_button: Option<MouseButton>,
    /// Shows the words heard so far while recording with an on-device model.
    pub live_preview: bool,
}

impl Default for DictationOptions {
    fn default() -> Self {
        Self {
            behavior: ShortcutBehavior::Hold,
            cancel_shortcut: DEFAULT_CANCEL_SHORTCUT.into(),
            languages: Vec::new(),
            channel: None,
            mute_while_recording: false,
            audio_feedback: false,
            output_device: None,
            feedback_volume: 100,
            mouse_button: None,
            live_preview: false,
        }
    }
}

impl DictationOptions {
    pub fn validate(&self) -> Result<(), &'static str> {
        if self.feedback_volume > 100 || self.channel == Some(0) {
            return Err("Choose a valid input channel and a volume from 0 to 100%.");
        }
        if self.languages.len() > 5
            || self.languages.iter().enumerate().any(|(index, code)| {
                !LANGUAGES.iter().any(|(supported, _)| supported == code)
                    || self.languages[..index].contains(code)
            })
        {
            return Err("Choose up to five different preferred languages.");
        }
        Ok(())
    }
}

#[derive(Clone, Serialize, Deserialize)]
pub struct CleanupEndpoint {
    pub base_url: String,
    pub model: String,
}

impl CleanupEndpoint {
    pub fn new(base_url: &str, model: &str) -> Result<Self, &'static str> {
        let mut base = endpoint_url(base_url)?;
        let path = base.path().trim_end_matches('/');
        let path = path
            .strip_suffix("/chat/completions")
            .unwrap_or(path)
            .to_owned();
        base.set_path(&path);
        let model = model.trim();
        if model.is_empty() || model.len() > 200 || model.chars().any(char::is_control) {
            return Err("Enter the name of a cleanup model (up to 200 characters).");
        }
        Ok(Self {
            base_url: base.into(),
            model: model.into(),
        })
    }

    pub fn url(&self) -> Result<Url, &'static str> {
        let mut url = endpoint_url(&self.base_url)?;
        let path = format!("{}/chat/completions", url.path().trim_end_matches('/'));
        url.set_path(&path);
        Ok(url)
    }
}

#[derive(Clone, Serialize, Deserialize)]
pub struct CleanupPrompt {
    pub id: u32,
    pub label: String,
    pub instructions: String,
}

/// The cleanup to use when dictating into one app. Part of Hanasu Pro.
#[derive(Clone, Serialize, Deserialize)]
pub struct AppStyle {
    /// The app's name from `delivery::focused_app()`.
    pub app: String,
    pub style: Style,
    /// The custom prompt to use with `Style::Custom`.
    pub prompt: Option<u32>,
    /// Words in the window title, such as a website's name. Such a rule has an empty `app`
    /// and applies in any app whose title contains them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub site: Option<String>,
}

#[derive(Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Theme {
    Light,
    #[default]
    Dark,
    System,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PasteShortcut {
    #[default]
    CtrlV,
    CtrlShiftV,
    ShiftInsert,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AdvancedOptions {
    pub launch_at_login: bool,
    pub show_tray: bool,
    pub overlay_at_top: bool,
    pub paste_shortcut: PasteShortcut,
    /// Terminals get the text on one line. When off, it is only copied there.
    pub paste_in_terminals: bool,
    pub trailing_space: bool,
    pub history_limit: usize,
    pub recording_days: Option<u16>,
}

impl Default for AdvancedOptions {
    fn default() -> Self {
        Self {
            launch_at_login: false,
            show_tray: true,
            overlay_at_top: false,
            paste_shortcut: PasteShortcut::CtrlV,
            paste_in_terminals: true,
            trailing_space: false,
            history_limit: 200,
            recording_days: None,
        }
    }
}

impl AdvancedOptions {
    pub fn validate(&self) -> Result<(), &'static str> {
        if !matches!(self.history_limit, 25 | 50 | 100 | 200 | 500)
            || !matches!(self.recording_days, None | Some(1 | 7 | 30 | 90))
        {
            return Err("Choose a listed history limit and recording retention period.");
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Provider {
    Custom,
    // Earlier releases reached ChatGPT through Codex and saved this name.
    #[serde(rename = "chatgpt", alias = "codex")]
    ChatGpt,
    /// An open-source model running on this computer. New installs start here.
    #[default]
    Local,
}

/// Where cleanup runs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CleanupEngine {
    /// The OpenAI-compatible chat endpoint in `cleanup_endpoint`, or the one derived
    /// from the transcription endpoint.
    #[default]
    Endpoint,
    /// The text model in `text_model`, running on this computer.
    OnDevice,
    /// The ChatGPT sign-in, whatever does the transcribing.
    #[serde(rename = "chatgpt")]
    ChatGpt,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct CustomEndpoint {
    pub url: String,
    pub model: String,
    pub cleanup_model: Option<String>,
}

impl CustomEndpoint {
    pub fn new(url: &str, model: &str, cleanup_model: &str) -> Result<Self, &'static str> {
        let url = endpoint_url(url)?;
        let model = model.trim();
        let cleanup_model = cleanup_model.trim();
        if model.is_empty()
            || [model, cleanup_model]
                .into_iter()
                .any(|name| name.len() > 200 || name.chars().any(char::is_control))
        {
            return Err("Enter a transcription model and keep model names under 200 characters.");
        }
        let endpoint = Self {
            url: url.into(),
            model: model.into(),
            cleanup_model: (!cleanup_model.is_empty()).then(|| cleanup_model.into()),
        };
        if endpoint.cleanup_model.is_some() && endpoint.cleanup_url().is_none() {
            return Err("Cleanup needs a transcription URL ending in /audio/transcriptions.");
        }
        Ok(endpoint)
    }

    pub fn cleanup_url(&self) -> Option<Url> {
        let mut url = self.parsed_url().ok()?;
        let prefix = url.path().strip_suffix("/audio/transcriptions")?;
        let path = format!("{prefix}/chat/completions");
        url.set_path(&path);
        Some(url)
    }

    pub fn parsed_url(&self) -> Result<Url, &'static str> {
        endpoint_url(&self.url)
    }
}

fn endpoint_url(input: &str) -> Result<Url, &'static str> {
    let input = input.trim();
    let invalid = "Enter an endpoint URL without embedded credentials or a fragment.";
    if input.len() > 2048 || input.chars().any(char::is_control) {
        return Err(invalid);
    }
    let url = Url::parse(input).map_err(|_| invalid)?;
    if url.as_str().len() > 2048
        || url.host_str().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.fragment().is_some()
    {
        return Err(invalid);
    }
    if url.scheme() != "https"
        && !(url.scheme() == "http" && url.host_str().is_some_and(is_loopback))
    {
        return Err("Use HTTPS for your endpoint, or HTTP for localhost or a loopback address.");
    }
    Ok(url)
}

fn is_loopback(host: &str) -> bool {
    host == "localhost"
        || host
            .trim_matches(['[', ']'])
            .parse::<IpAddr>()
            .is_ok_and(|ip| ip.is_loopback())
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub shortcut: String,
    pub auto_paste: bool,
    pub cleanup: bool,
    pub style: Option<Style>,
    pub save_history: bool,
    pub save_recordings: bool,
    pub microphone: Option<String>,
    pub show_overlay: bool,
    pub start_hidden: bool,
    pub provider: Provider,
    pub custom_endpoint: Option<CustomEndpoint>,
    /// Catalog id of the on-device model, from `local::catalog()`.
    pub local_model: Option<String>,
    pub dictation: DictationOptions,
    /// One of `dictation.languages` to use alone, picked from Home or the tray.
    /// None uses all of them.
    pub active_language: Option<String>,
    pub cleanup_endpoint: Option<CleanupEndpoint>,
    pub cleanup_engine: CleanupEngine,
    /// Catalog id of the on-device text model, from `textmodel::catalog()`.
    pub text_model: Option<String>,
    pub cleanup_strength: Strength,
    pub cleanup_shortcut: String,
    pub cleanup_prompt: Option<u32>,
    pub cleanup_prompts: Vec<CleanupPrompt>,
    pub clean_regular_dictation: bool,
    pub app_styles: Vec<AppStyle>,
    pub license: Option<String>,
    /// When the free trial of Pro began, in Unix seconds. It can only be used once.
    pub trial_started: Option<i64>,
    /// The end of the trial has been shown.
    pub trial_end_shown: bool,
    /// Shortcuts with their own instructions. Part of Hanasu Pro.
    pub modes: Vec<VoiceMode>,
    pub advanced: AdvancedOptions,
    /// Edit by voice, quick edits, the assistant, and extra cleanup rules.
    pub assist: AssistOptions,
    /// Saved under a new name so installs that kept the old light default move to dark once.
    #[serde(rename = "color_theme")]
    pub theme: Theme,
    pub show_whats_new: bool,
    pub check_updates_automatically: bool,
    /// The release the user doesn't want to be asked about again.
    pub skipped_update: Option<String>,
    /// The release the window was last opened for.
    pub offered_update: Option<String>,
    pub last_seen_version: Option<String>,
    pub sync: crate::sync::SyncOptions,
    #[cfg(not(windows))]
    pub(crate) saved_keys: BTreeSet<String>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            shortcut: DEFAULT_SHORTCUT.into(),
            auto_paste: true,
            cleanup: false,
            style: None,
            save_history: true,
            save_recordings: true,
            microphone: None,
            show_overlay: true,
            start_hidden: false,
            provider: Provider::default(),
            custom_endpoint: None,
            local_model: None,
            dictation: DictationOptions::default(),
            active_language: None,
            cleanup_endpoint: None,
            cleanup_engine: CleanupEngine::default(),
            text_model: None,
            cleanup_strength: Strength::default(),
            cleanup_shortcut: String::new(),
            cleanup_prompt: None,
            cleanup_prompts: Vec::new(),
            clean_regular_dictation: true,
            app_styles: Vec::new(),
            license: None,
            trial_started: None,
            trial_end_shown: false,
            modes: Vec::new(),
            advanced: AdvancedOptions::default(),
            assist: AssistOptions::default(),
            theme: Theme::default(),
            show_whats_new: true,
            check_updates_automatically: true,
            skipped_update: None,
            offered_update: None,
            last_seen_version: None,
            sync: crate::sync::SyncOptions::default(),
            #[cfg(not(windows))]
            saved_keys: BTreeSet::new(),
        }
    }
}

#[derive(Deserialize)]
struct StoredSettings {
    provider: Option<Provider>,
    #[serde(flatten)]
    settings: Settings,
}

impl StoredSettings {
    /// A new install, or one whose only trace is a key from the first releases.
    #[cfg(any(windows, test))]
    fn first_run(has_legacy_key: impl FnOnce() -> bool) -> Result<Settings, &'static str> {
        let mut settings = Self {
            provider: None,
            settings: Settings::default(),
        }
        .into_settings(has_legacy_key)?;
        if settings.custom_endpoint.is_none() {
            settings.provider = Provider::default();
        }
        Ok(settings)
    }

    fn into_settings(
        self,
        has_legacy_key: impl FnOnce() -> bool,
    ) -> Result<Settings, &'static str> {
        let mut settings = self.settings;
        if let Some(endpoint) = settings.custom_endpoint.as_mut() {
            *endpoint = CustomEndpoint::new(
                &endpoint.url,
                &endpoint.model,
                endpoint.cleanup_model.as_deref().unwrap_or_default(),
            )?;
        }
        if let Some(endpoint) = settings.cleanup_endpoint.as_mut() {
            *endpoint = CleanupEndpoint::new(&endpoint.base_url, &endpoint.model)?;
        }
        settings.advanced.validate()?;
        settings.dictation.validate()?;
        settings.normalize_active_language();
        // Hanasu 0.8.0 listed the parts of tinyasr as separate models.
        if let Some(model) = &mut settings.local_model
            && model.starts_with("tinyasr-")
        {
            *model = tiny::ID.into();
        }
        #[cfg(any(windows, test))]
        if settings.custom_endpoint.is_none() && has_legacy_key() {
            // Carry forward the previous endpoint only for existing users.
            settings.custom_endpoint = Some(CustomEndpoint {
                url: LEGACY_ENDPOINT.into(),
                model: DEFAULT_MODEL.into(),
                cleanup_model: Some("gpt-6-luna".into()),
            });
        }
        #[cfg(not(any(windows, test)))]
        let _ = has_legacy_key;
        settings.provider = self
            .provider
            // Settings saved before there was a choice belong to someone using ChatGPT.
            .unwrap_or(if settings.custom_endpoint.is_some() {
                Provider::Custom
            } else {
                Provider::ChatGpt
            });
        Ok(settings)
    }
}

impl Settings {
    #[cfg(windows)]
    pub fn exists() -> bool {
        let mut bytes = 0;
        unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                wide(REGISTRY_KEY).as_ptr(),
                wide("Settings").as_ptr(),
                RRF_RT_REG_SZ,
                null_mut(),
                null_mut(),
                &mut bytes,
            ) == ERROR_SUCCESS
        }
    }

    #[cfg(not(windows))]
    pub fn exists() -> bool {
        settings_file().is_ok_and(|path| path.is_file())
    }

    pub fn style(&self) -> Style {
        self.style.unwrap_or(if self.cleanup {
            Style::Clean
        } else {
            Style::Verbatim
        })
    }

    /// Whether the ChatGPT sign-in is needed, for transcription or for text.
    pub fn uses_chatgpt(&self) -> bool {
        self.provider == Provider::ChatGpt || self.cleanup_engine == CleanupEngine::ChatGpt
    }

    /// What runs cleanup and every other text feature, as chosen in Styles.
    pub fn text_backend(&self) -> Option<TextBackend> {
        if self.cleanup_engine == CleanupEngine::ChatGpt {
            return Some(TextBackend::ChatGpt);
        }
        if self.cleanup_engine == CleanupEngine::OnDevice {
            let model = self.text_model.as_deref().and_then(textmodel::find)?;
            let ready = local::installed(model) && textmodel::supported();
            return ready.then_some(TextBackend::OnDevice(model));
        }
        if let Some(endpoint) = &self.cleanup_endpoint {
            let url = endpoint.url().ok()?;
            let key = self.endpoint_key(url.as_str()).ok()?;
            return Some(TextBackend::Endpoint {
                url,
                model: endpoint.model.clone(),
                key,
            });
        }
        match self.provider {
            Provider::ChatGpt => Some(TextBackend::ChatGpt),
            Provider::Local => None,
            Provider::Custom => {
                let endpoint = self.custom_endpoint.as_ref()?;
                Some(TextBackend::Endpoint {
                    url: endpoint.cleanup_url()?,
                    model: endpoint.cleanup_model.clone()?,
                    key: self.endpoint_key(&endpoint.url).ok()?,
                })
            }
        }
    }

    pub fn can_clean_up(&self) -> bool {
        if self.cleanup_engine == CleanupEngine::OnDevice {
            return self.text_model.is_some();
        }
        self.cleanup_endpoint.is_some()
            || self.uses_chatgpt()
            || (self.provider == Provider::Custom
                && self
                    .custom_endpoint
                    .as_ref()
                    .is_some_and(|endpoint| endpoint.cleanup_model.is_some()))
    }

    pub fn active_style(&self) -> Style {
        if self.can_clean_up() && self.clean_regular_dictation {
            self.style()
        } else {
            Style::Verbatim
        }
    }

    pub fn prompt(&self, id: Option<u32>) -> Option<&CleanupPrompt> {
        let id = id?;
        self.cleanup_prompts.iter().find(|prompt| prompt.id == id)
    }

    pub fn license(&self) -> Option<License> {
        license::read(self.license.as_deref()?).ok()
    }

    pub fn on_trial(&self) -> bool {
        self.trial_started
            .is_some_and(|started| license::trial_active(started, unix_now()))
    }

    fn licensed(&self) -> bool {
        self.license().is_some_and(|license| license.active())
    }

    /// Whether Pro is on: with a license, which can be a business one, or during the trial.
    pub fn has_pro(&self) -> bool {
        self.licensed() || self.on_trial()
    }

    /// Whether to tell the person that their trial is over.
    pub fn trial_just_ended(&self) -> bool {
        self.trial_started.is_some() && !self.trial_end_shown && !self.has_pro()
    }

    pub fn mode(&self, id: u32) -> Option<&VoiceMode> {
        self.modes.iter().find(|mode| mode.id == id)
    }

    /// The style for the focused window. A website rule matched by its title comes first.
    pub fn app_style(&self, app: &str, title: Option<&str>) -> Option<&AppStyle> {
        let title = title.map(str::to_lowercase);
        self.app_styles
            .iter()
            .find(|rule| {
                rule.site.as_ref().is_some_and(|site| {
                    title
                        .as_ref()
                        .is_some_and(|title| title.contains(&site.to_lowercase()))
                })
            })
            .or_else(|| {
                self.app_styles
                    .iter()
                    .find(|rule| rule.site.is_none() && rule.app == app)
            })
    }

    /// Sets the style for one app, replacing the one it had.
    pub fn set_app_style(&mut self, mut rule: AppStyle) -> Result<(), &'static str> {
        if let Some(site) = &mut rule.site {
            *site = site.trim().into();
            if !rule.app.is_empty()
                || site.is_empty()
                || site.chars().count() > 100
                || site.chars().any(char::is_control)
            {
                return Err("Enter up to 100 characters from the website's window title.");
            }
        } else if rule.app.is_empty()
            || rule.app.len() > 255
            || rule.app.chars().any(char::is_control)
        {
            return Err("Choose an app from the list.");
        }
        if rule.style == Style::Custom && self.prompt(rule.prompt).is_none() {
            return Err("Choose a saved prompt.");
        }
        if let Some(saved) = self
            .app_styles
            .iter_mut()
            .find(|saved| saved.app == rule.app && saved.site == rule.site)
        {
            *saved = rule;
        } else if self.app_styles.len() < 50 {
            self.app_styles.push(rule);
        } else {
            return Err("You can set a style for up to 50 apps.");
        }
        Ok(())
    }

    /// Forgets the quick language choice when it is no longer a preferred language.
    pub fn normalize_active_language(&mut self) {
        if self.dictation.languages.len() < 2
            || self
                .active_language
                .as_ref()
                .is_some_and(|code| !self.dictation.languages.contains(code))
        {
            self.active_language = None;
        }
    }

    /// The languages a dictation is sent with.
    pub fn job_languages(&self) -> Vec<String> {
        match &self.active_language {
            Some(code) if self.dictation.languages.contains(code) => vec![code.clone()],
            _ => self.dictation.languages.clone(),
        }
    }

    pub fn delete_prompt(&mut self, id: u32) {
        self.cleanup_prompts.retain(|prompt| prompt.id != id);
        self.app_styles.retain(|rule| rule.prompt != Some(id));
        if self.cleanup_prompt == Some(id) {
            self.cleanup_prompt = None;
            self.style = Some(Style::Verbatim);
        }
    }

    pub fn endpoint_key(&self, endpoint: &str) -> Result<Option<Zeroizing<String>>, &'static str> {
        #[cfg(not(windows))]
        {
            if !self.saved_keys.contains(&credential_id(endpoint)) {
                // A keyless endpoint should also work without a running desktop keyring.
                return Ok(None);
            }
            return read_key(endpoint)?.map(Some).ok_or("The saved API key is missing from your system keyring. Add it again or remove it in Settings.");
        }
        #[cfg(windows)]
        read_key(endpoint)
    }

    pub fn set_endpoint_key(
        &mut self,
        endpoint: &str,
        key: Option<&str>,
    ) -> Result<(), &'static str> {
        #[cfg(windows)]
        if key.is_none() {
            return remove_key(endpoint);
        }

        let previous = read_key(endpoint)?;
        #[cfg(windows)]
        let updated = self;
        #[cfg(not(windows))]
        let mut updated = self.clone();
        match key {
            Some(key) => {
                save_key(endpoint, key)?;
                #[cfg(not(windows))]
                updated.saved_keys.insert(credential_id(endpoint));
            }
            None => {
                remove_key(endpoint)?;
                #[cfg(not(windows))]
                updated.saved_keys.remove(&credential_id(endpoint));
            }
        }
        if let Err(error) = updated.save() {
            let reverted = match previous {
                Some(previous) => save_key(endpoint, &previous),
                None => remove_key(endpoint),
            };
            return Err(if reverted.is_ok() {
                error
            } else {
                "Couldn't save transcription settings or restore the previous API key. Check your system credential store."
            });
        }
        #[cfg(not(windows))]
        {
            *self = updated;
        }
        Ok(())
    }

    #[cfg(windows)]
    pub fn load() -> Result<Self, &'static str> {
        let path = wide(REGISTRY_KEY);
        let name = wide("Settings");
        let error = "Saved settings couldn't be read. Save them again in Settings.";
        let mut bytes = 0;
        let size_status = unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                path.as_ptr(),
                name.as_ptr(),
                RRF_RT_REG_SZ,
                null_mut(),
                null_mut(),
                &mut bytes,
            )
        };
        let has_legacy_key = || matches!(read_key(LEGACY_ENDPOINT), Ok(Some(_)));
        if size_status == ERROR_FILE_NOT_FOUND {
            return StoredSettings::first_run(has_legacy_key);
        }
        if size_status != ERROR_SUCCESS || bytes == 0 || bytes > MAX_SETTINGS_BYTES {
            return Err(error);
        }
        let mut data = vec![0_u16; (bytes as usize).div_ceil(2)];
        let status = unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                path.as_ptr(),
                name.as_ptr(),
                RRF_RT_REG_SZ,
                null_mut(),
                data.as_mut_ptr().cast(),
                &mut bytes,
            )
        };
        let stored = match status {
            ERROR_SUCCESS => {
                let len = data
                    .iter()
                    .position(|&item| item == 0)
                    .unwrap_or(data.len());
                let text = String::from_utf16_lossy(&data[..len]);
                serde_json::from_str::<StoredSettings>(&text).map_err(|_| error)?
            }
            ERROR_FILE_NOT_FOUND => return StoredSettings::first_run(has_legacy_key),
            _ => return Err(error),
        };
        stored.into_settings(has_legacy_key)
    }

    #[cfg(windows)]
    pub fn save(&self) -> Result<(), &'static str> {
        let error = "Couldn't write desktop settings to the Windows registry.";
        let path = wide(REGISTRY_KEY);
        let name = wide("Settings");
        let text = wide(&serde_json::to_string(self).map_err(|_| error)?);
        if size_of_val(text.as_slice()) > MAX_SETTINGS_BYTES as usize {
            return Err("Settings are too large. Shorten or remove a cleanup prompt.");
        }
        let status = unsafe {
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                path.as_ptr(),
                name.as_ptr(),
                REG_SZ,
                text.as_ptr().cast(),
                size_of_val(text.as_slice()) as u32,
            )
        };
        (status == ERROR_SUCCESS).then_some(()).ok_or(error)
    }

    #[cfg(not(windows))]
    pub fn load() -> Result<Self, &'static str> {
        let error = "Saved settings couldn't be read. Save them again in Settings.";
        match std::fs::read(settings_file()?) {
            Ok(bytes) => serde_json::from_slice::<StoredSettings>(&bytes)
                .map_err(|_| error)?
                .into_settings(|| false),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(_) => Err(error),
        }
    }

    #[cfg(not(windows))]
    pub fn save(&self) -> Result<(), &'static str> {
        let error = "Couldn't save Hanasu settings in your local configuration folder.";
        let path = settings_file()?;
        let directory = path.parent().ok_or(error)?;
        std::fs::create_dir_all(directory).map_err(|_| error)?;
        let mut file = tempfile::NamedTempFile::new_in(directory).map_err(|_| error)?;
        serde_json::to_writer(file.as_file_mut(), self).map_err(|_| error)?;
        file.as_file().sync_all().map_err(|_| error)?;
        file.persist(path).map_err(|_| error)?;
        Ok(())
    }

    pub fn hotkey(&self) -> Result<HotKey, &'static str> {
        parse_shortcut(&self.shortcut, false)
    }

    pub fn cancel_hotkey(&self) -> Result<Option<HotKey>, &'static str> {
        optional_shortcut(&self.dictation.cancel_shortcut, true)
    }

    pub fn cleanup_hotkey(&self) -> Result<Option<HotKey>, &'static str> {
        optional_shortcut(&self.cleanup_shortcut, false)
    }

    /// Shortcuts for edit by voice, the assistant, and quick edits, in that order.
    pub fn assist_hotkeys(&self) -> Result<[Option<HotKey>; 3], &'static str> {
        Ok([
            optional_shortcut(&self.assist.edit_shortcut, false)?,
            optional_shortcut(&self.assist.assistant_shortcut, false)?,
            optional_shortcut(&self.assist.transform_shortcut, false)?,
        ])
    }

    /// Dictation, post-processing, edit by voice, assistant, and quick edit shortcuts.
    pub fn hotkeys(&self) -> Result<[Option<HotKey>; 5], &'static str> {
        let primary = self.hotkey()?;
        let cleanup = self.cleanup_hotkey()?;
        let cancel = self.cancel_hotkey()?;
        if cleanup == Some(primary)
            || cancel == Some(primary)
            || (cancel.is_some() && cancel == cleanup)
        {
            return Err(
                "Choose a different shortcut for dictation, cancellation, and post-processing.",
            );
        }
        let [edit, assistant, transform] = self.assist_hotkeys()?;
        let keys = [Some(primary), cleanup, edit, assistant, transform];
        if keys
            .iter()
            .enumerate()
            .any(|(index, key)| key.is_some() && (keys[..index].contains(key) || *key == cancel))
        {
            return Err(
                "Choose a different shortcut for each action, including editing by voice and the assistant.",
            );
        }
        Ok(keys)
    }

    /// The shortcut of each mode, by the mode's id.
    pub fn mode_hotkeys(&self) -> Result<Vec<(u32, HotKey)>, &'static str> {
        let mut used: Vec<_> = self.hotkeys()?.into_iter().flatten().collect();
        used.extend(self.cancel_hotkey()?);
        self.modes
            .iter()
            .map(|mode| {
                let key = parse_shortcut(&mode.shortcut, false)?;
                if used.contains(&key) {
                    return Err(
                        "Another action or mode already uses that shortcut. Choose a different one.",
                    );
                }
                used.push(key);
                Ok((mode.id, key))
            })
            .collect()
    }
}

pub fn unix_now() -> i64 {
    time::OffsetDateTime::now_utc().unix_timestamp()
}

pub fn optional_shortcut(
    shortcut: &str,
    allow_escape: bool,
) -> Result<Option<HotKey>, &'static str> {
    (!shortcut.trim().is_empty())
        .then(|| parse_shortcut(shortcut, allow_escape))
        .transpose()
}

/// Ctrl and Win held together with no other key.
#[cfg(windows)]
fn is_ctrl_win(shortcut: &str) -> bool {
    let mut keys: Vec<String> = shortcut
        .split('+')
        .map(|key| key.trim().to_ascii_lowercase())
        .collect();
    keys.sort();
    keys == ["ctrl", "super"] || keys == ["ctrl", "win"]
}

pub fn parse_shortcut(shortcut: &str, allow_escape: bool) -> Result<HotKey, &'static str> {
    if shortcut.len() > MAX_HOTKEY {
        return Err("Enter a shortcut under 64 characters.");
    }
    #[cfg(windows)]
    if is_ctrl_win(shortcut) {
        // Fn has no Windows key code, so only the keyboard hook can take this one.
        return Ok(HotKey::new(Some(Modifiers::CONTROL | Modifiers::META), Code::Fn));
    }
    let hotkey: HotKey = shortcut
        .parse()
        .map_err(|_| "Enter a valid shortcut, for example Ctrl+Shift+F9.")?;
    if hotkey.mods.is_empty() && !(allow_escape && hotkey.key == Code::Escape) {
        return Err("Include a modifier such as Ctrl, Shift, Alt, or Super.");
    }
    let paste = (hotkey.key == Code::KeyV
        && [Modifiers::CONTROL, Modifiers::CONTROL | Modifiers::SHIFT].contains(&hotkey.mods))
        || (hotkey.key == Code::Insert && hotkey.mods == Modifiers::SHIFT)
        || (cfg!(target_os = "macos")
            && hotkey.key == Code::KeyV
            && hotkey.mods.contains(Modifiers::META));
    if paste {
        return Err("That shortcut is used to paste. Choose another shortcut.");
    }
    Ok(hotkey)
}

#[cfg(target_os = "macos")]
fn settings_file() -> Result<std::path::PathBuf, &'static str> {
    Ok(crate::library::data_dir()?.join("settings.json"))
}

#[cfg(target_os = "linux")]
fn settings_file() -> Result<std::path::PathBuf, &'static str> {
    // Keep the configuration path used by the Flow preview.
    dirs::config_dir()
        .map(|path| path.join("Flow").join("settings.json"))
        .ok_or("Hanasu couldn't find your local configuration folder.")
}

fn credential_id(endpoint: &str) -> String {
    let mut id = String::with_capacity(64);
    for byte in Sha256::digest(endpoint.as_bytes()) {
        write!(id, "{byte:02x}").expect("writing to a String is infallible");
    }
    id
}

#[cfg(windows)]
fn credential_name(endpoint: &str) -> Vec<u16> {
    if endpoint == LEGACY_ENDPOINT {
        wide(LEGACY_CREDENTIAL)
    } else {
        // Windows compares credential target names case-insensitively. URL paths need not be.
        wide(&format!(
            "DesktopDictation/transcription/{}",
            credential_id(endpoint)
        ))
    }
}

#[cfg(windows)]
fn read_key(endpoint: &str) -> Result<Option<Zeroizing<String>>, &'static str> {
    let name = credential_name(endpoint);
    let mut entry = null_mut();
    let error = "Couldn't read this endpoint's API key from Windows Credential Manager.";
    unsafe {
        if CredReadW(name.as_ptr(), CRED_TYPE_GENERIC, 0, &mut entry) == 0 {
            return if GetLastError() == ERROR_NOT_FOUND {
                Ok(None)
            } else {
                Err(error)
            };
        }
        let count = (*entry).CredentialBlobSize as usize;
        let blob = (*entry).CredentialBlob;
        let result = if count == 0 || blob.is_null() {
            Err(error)
        } else {
            let bytes = std::slice::from_raw_parts_mut(blob, count);
            let result = std::str::from_utf8(bytes)
                .ok()
                .filter(|key| valid_key(key))
                .map(|key| Some(Zeroizing::new(key.to_owned())))
                .ok_or(error);
            bytes.zeroize();
            result
        };
        CredFree(entry.cast());
        result
    }
}

#[cfg(windows)]
fn save_key(endpoint: &str, key: &str) -> Result<(), &'static str> {
    let key = key.trim();
    if !valid_key(key) {
        return Err("Enter a valid API key without spaces.");
    }
    let mut name = credential_name(endpoint);
    let mut user = wide("Hanasu");
    let mut bytes = Zeroizing::new(key.as_bytes().to_vec());
    let entry = CREDENTIALW {
        Type: CRED_TYPE_GENERIC,
        TargetName: name.as_mut_ptr(),
        CredentialBlobSize: bytes.len() as u32,
        CredentialBlob: bytes.as_mut_ptr(),
        Persist: CRED_PERSIST_LOCAL_MACHINE,
        UserName: user.as_mut_ptr(),
        ..Default::default()
    };
    (unsafe { CredWriteW(&entry, 0) } != 0)
        .then_some(())
        .ok_or("Couldn't save the API key in Windows Credential Manager.")
}

#[cfg(windows)]
fn remove_key(endpoint: &str) -> Result<(), &'static str> {
    let name = credential_name(endpoint);
    if unsafe {
        CredDeleteW(name.as_ptr(), CRED_TYPE_GENERIC, 0) != 0 || GetLastError() == ERROR_NOT_FOUND
    } {
        return Ok(());
    }
    Err("Couldn't remove the API key from Windows Credential Manager.")
}

#[cfg(not(windows))]
const KEY_ERROR: &str = "Couldn't access this endpoint's API key. Check that your system keyring is available and unlocked.";

#[cfg(not(windows))]
fn key_entry(endpoint: &str) -> Result<keyring::Entry, &'static str> {
    // The service name is part of the keyring lookup, so keep it for existing users.
    keyring::Entry::new("Flow transcription", &credential_id(endpoint)).map_err(|_| KEY_ERROR)
}

#[cfg(not(windows))]
fn read_key(endpoint: &str) -> Result<Option<Zeroizing<String>>, &'static str> {
    match key_entry(endpoint)?.get_password() {
        Ok(key) => {
            let key = Zeroizing::new(key);
            valid_key(&key).then_some(Some(key)).ok_or(KEY_ERROR)
        }
        Err(keyring::Error::NoEntry) => Ok(None),
        Err(_) => Err(KEY_ERROR),
    }
}

#[cfg(not(windows))]
fn save_key(endpoint: &str, key: &str) -> Result<(), &'static str> {
    let key = key.trim();
    if !valid_key(key) {
        return Err("Enter a valid API key without spaces.");
    }
    key_entry(endpoint)?
        .set_password(key)
        .map_err(|_| KEY_ERROR)
}

#[cfg(not(windows))]
fn remove_key(endpoint: &str) -> Result<(), &'static str> {
    match key_entry(endpoint)?.delete_credential() {
        Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
        Err(_) => Err(KEY_ERROR),
    }
}

/// Reads a secret Hanasu saved for itself, such as the ChatGPT sign-in.
pub fn read_secret(name: &str) -> Result<Option<Zeroizing<String>>, &'static str> {
    read_key(name)
}

pub fn save_secret(name: &str, secret: &str) -> Result<(), &'static str> {
    save_key(name, secret)
}

pub fn remove_secret(name: &str) -> Result<(), &'static str> {
    remove_key(name)
}

fn valid_key(key: &str) -> bool {
    !key.is_empty() && key.len() <= MAX_KEY && key.bytes().all(|byte| byte.is_ascii_graphic())
}

#[cfg(windows)]
pub fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quick_language_choice_narrows_dictation_to_one_preferred_language() {
        let mut settings = Settings::default();
        settings.dictation.languages = vec!["bn".into(), "en".into()];
        assert_eq!(settings.job_languages(), ["bn", "en"]);
        settings.active_language = Some("en".into());
        settings.normalize_active_language();
        assert_eq!(settings.job_languages(), ["en"]);
        settings.dictation.languages = vec!["bn".into(), "ar".into()];
        settings.normalize_active_language();
        assert_eq!(settings.active_language, None);
        assert_eq!(settings.job_languages(), ["bn", "ar"]);
    }

    #[test]
    fn the_trial_turns_on_pro_for_a_while_and_its_end_is_shown_once() {
        let mut settings = Settings::default();
        assert!(!settings.has_pro() && !settings.trial_just_ended());

        settings.trial_started = Some(unix_now() - 60);
        assert!(settings.has_pro() && !settings.trial_just_ended());

        settings.trial_started = Some(unix_now() - license::TRIAL);
        assert!(!settings.has_pro() && settings.trial_just_ended());
        settings.trial_end_shown = true;
        assert!(!settings.trial_just_ended());

        let json = serde_json::to_string(&settings).unwrap();
        let loaded = serde_json::from_str::<StoredSettings>(&json)
            .unwrap()
            .into_settings(|| false)
            .unwrap();
        assert_eq!(loaded.trial_started, settings.trial_started);
        assert!(loaded.trial_end_shown);
    }

    #[test]
    fn mode_shortcuts_never_share_keys_with_another_action() {
        let mode = |id, shortcut: &str| VoiceMode {
            id,
            name: "Email".into(),
            shortcut: shortcut.into(),
            instructions: "Write an email.".into(),
            language: None,
        };
        let mut settings = Settings {
            modes: vec![mode(1, "Ctrl+Alt+E"), mode(4, "Ctrl+Alt+M")],
            ..Settings::default()
        };
        let ids = |settings: &Settings| {
            settings
                .mode_hotkeys()
                .map(|keys| keys.into_iter().map(|(id, _)| id).collect::<Vec<_>>())
        };
        assert_eq!(ids(&settings), Ok(vec![1, 4]));

        settings.modes[1].shortcut = "Ctrl+Alt+E".into();
        assert!(ids(&settings).is_err());
        settings.modes[1].shortcut = settings.shortcut.clone();
        assert!(ids(&settings).is_err());
        settings.modes[1].shortcut = settings.dictation.cancel_shortcut.clone();
        assert!(ids(&settings).is_err());
        settings.modes[1].shortcut = "Nonsense".into();
        assert!(ids(&settings).is_err());
    }

    #[test]
    fn theme_defaults_to_dark_and_ignores_the_old_light_default() {
        let load = |json| {
            serde_json::from_str::<StoredSettings>(json)
                .unwrap()
                .into_settings(|| false)
                .unwrap()
                .theme
        };
        assert!(load("{}") == Theme::Dark);
        assert!(load(r#"{"theme":"light"}"#) == Theme::Dark);
        assert!(load(r#"{"color_theme":"light"}"#) == Theme::Light);
        assert!(load(r#"{"color_theme":"system"}"#) == Theme::System);
    }

    #[test]
    fn mouse_button_is_off_by_default_and_saved_by_name() {
        let load = |json| {
            serde_json::from_str::<StoredSettings>(json)
                .unwrap()
                .into_settings(|| false)
                .unwrap()
                .dictation
                .mouse_button
        };
        assert_eq!(load("{}"), None);
        assert_eq!(load(r#"{"dictation":{"behavior":"toggle"}}"#), None);
        assert_eq!(
            load(r#"{"dictation":{"mouse_button":"back"}}"#),
            Some(MouseButton::Back)
        );
        assert!(
            serde_json::from_str::<StoredSettings>(r#"{"dictation":{"mouse_button":"left"}}"#)
                .is_err()
        );
        let mut settings = Settings::default();
        settings.dictation.mouse_button = Some(MouseButton::Middle);
        assert!(
            serde_json::to_string(&settings)
                .unwrap()
                .contains(r#""mouse_button":"middle""#)
        );
    }

    #[test]
    fn cleanup_engine_defaults_to_the_endpoint_and_on_device_needs_a_model() {
        let load = |json| {
            serde_json::from_str::<StoredSettings>(json)
                .unwrap()
                .into_settings(|| false)
                .unwrap()
        };
        let old = load(r#"{"cleanup_endpoint":{"base_url":"https://example.com/v1","model":"m"}}"#);
        assert!(old.cleanup_engine == CleanupEngine::Endpoint);
        assert!(old.cleanup_strength == Strength::Standard);
        assert!(old.can_clean_up());
        let on_device = load(r#"{"cleanup_engine":"on_device","cleanup_strength":"light"}"#);
        assert!(!on_device.can_clean_up());
        assert!(on_device.cleanup_strength == Strength::Light);
        let ready = load(r#"{"cleanup_engine":"on_device","text_model":"qwen3-0.6b"}"#);
        assert!(ready.can_clean_up());
        let chatgpt = load(
            r#"{"provider":"local","cleanup_engine":"chatgpt","cleanup_endpoint":{"base_url":"https://example.com/v1","model":"chat"}}"#,
        );
        assert!(chatgpt.uses_chatgpt() && chatgpt.can_clean_up());
        assert!(matches!(chatgpt.text_backend(), Some(TextBackend::ChatGpt)));
        assert!(!load(r#"{"provider":"local"}"#).uses_chatgpt());
    }

    #[cfg(windows)]
    #[test]
    fn ctrl_win_is_a_shortcut_on_its_own() {
        let hotkey = parse_shortcut(DEFAULT_SHORTCUT, false).unwrap();
        assert_eq!(hotkey.mods, Modifiers::CONTROL | Modifiers::META);
        assert_eq!(parse_shortcut("Win+Ctrl", false).unwrap(), hotkey);
        assert!(parse_shortcut("Ctrl+Alt", false).is_err());
    }

    #[test]
    fn first_run_is_on_device_without_changing_a_saved_provider() {
        let load = |json, legacy_key| {
            serde_json::from_str::<StoredSettings>(json)
                .unwrap()
                .into_settings(|| legacy_key)
                .unwrap()
        };
        let fresh = StoredSettings::first_run(|| false).unwrap();
        assert!(fresh.provider == Provider::Local);
        assert!(fresh.custom_endpoint.is_none());
        assert!(StoredSettings::first_run(|| true).unwrap().provider == Provider::Custom);
        // Someone already using Hanasu with ChatGPT keeps it.
        assert!(load("{}", false).provider == Provider::ChatGpt);
        assert!(load(r#"{"provider":"chatgpt"}"#, false).provider == Provider::ChatGpt);
        let legacy = load(r#"{"shortcut":"Ctrl+Alt+F10","save_history":false}"#, true);
        assert!(legacy.provider == Provider::Custom);
        assert_eq!(legacy.shortcut, "Ctrl+Alt+F10");
        assert!(!legacy.save_history);
        assert_eq!(legacy.custom_endpoint.unwrap().url, LEGACY_ENDPOINT);
        let codex = load(
            r#"{"provider":"codex","custom_endpoint":{"url":"http://localhost:8000/audio/transcriptions","model":"whisper-1","cleanup_model":null}}"#,
            false,
        );
        assert!(codex.provider == Provider::ChatGpt);
        assert_eq!(codex.custom_endpoint.unwrap().model, "whisper-1");
        assert!(load(r#"{"provider":"custom"}"#, false).provider == Provider::Custom);
        let local = load(
            r#"{"provider":"local","local_model":"whisper-small"}"#,
            false,
        );
        assert!(local.provider == Provider::Local);
        assert_eq!(local.local_model.as_deref(), Some("whisper-small"));
        let tiny = load(
            r#"{"provider":"local","local_model":"tinyasr-en-ru-uk"}"#,
            false,
        );
        assert_eq!(tiny.local_model.as_deref(), Some("tinyasr"));
    }

    #[test]
    fn polish_is_opt_in_and_needs_a_way_to_clean_up() {
        let mut settings = Settings::default();
        assert!(!settings.can_clean_up());
        settings.provider = Provider::ChatGpt;
        assert!(settings.can_clean_up());
        assert!(settings.active_style() == Style::Verbatim);
        settings.style = Some(Style::Polish);
        assert!(settings.active_style() == Style::Polish);
        settings.provider = Provider::Local;
        assert!(settings.active_style() == Style::Verbatim);
        settings.style = None;
        settings.provider = Provider::ChatGpt;
        assert!(settings.active_style() == Style::Verbatim);
    }

    #[test]
    fn app_styles_replace_earlier_rules_and_go_away_with_their_prompt() {
        let rule = |app: &str, style, prompt| AppStyle {
            app: app.into(),
            style,
            prompt,
            site: None,
        };
        let mut settings = Settings::default();
        settings.cleanup_prompts.push(CleanupPrompt {
            id: 7,
            label: "Bullets".into(),
            instructions: "Use bullets.".into(),
        });
        settings
            .set_app_style(rule("slack.exe", Style::Casual, None))
            .unwrap();
        settings
            .set_app_style(rule("slack.exe", Style::Custom, Some(7)))
            .unwrap();
        settings
            .set_app_style(rule("code.exe", Style::Verbatim, None))
            .unwrap();
        assert_eq!(settings.app_styles.len(), 2);
        assert!(settings.app_style("slack.exe", None).unwrap().style == Style::Custom);
        assert!(settings.app_style("chrome.exe", None).is_none());
        assert!(
            settings
                .set_app_style(rule("", Style::Clean, None))
                .is_err()
        );
        assert!(
            settings
                .set_app_style(rule("mail.exe", Style::Custom, Some(8)))
                .is_err()
        );

        settings.delete_prompt(7);
        assert!(settings.app_style("slack.exe", None).is_none());
        assert!(settings.app_style("code.exe", None).is_some());
    }

    #[test]
    fn website_rules_match_the_window_title_before_the_app() {
        let mut settings = Settings::default();
        let site = |site: &str| AppStyle {
            app: String::new(),
            style: Style::Professional,
            prompt: None,
            site: Some(site.into()),
        };
        settings
            .set_app_style(AppStyle {
                app: "chrome.exe".into(),
                style: Style::Casual,
                prompt: None,
                site: None,
            })
            .unwrap();
        settings.set_app_style(site(" Gmail ")).unwrap();
        settings.set_app_style(site("Gmail")).unwrap();
        assert_eq!(settings.app_styles.len(), 2);
        let gmail = settings
            .app_style("chrome.exe", Some("Inbox - me@example.com - gmail"))
            .unwrap();
        assert!(gmail.style == Style::Professional);
        assert!(
            settings
                .app_style("chrome.exe", Some("News"))
                .unwrap()
                .style
                == Style::Casual
        );
        assert!(settings.app_style("chrome.exe", None).unwrap().style == Style::Casual);
        assert!(settings.set_app_style(site("  ")).is_err());
        let mut both = site("Docs");
        both.app = "chrome.exe".into();
        assert!(settings.set_app_style(both).is_err());
    }

    #[test]
    fn every_shortcut_must_be_different() {
        let mut settings = Settings::default();
        settings.assist.edit_shortcut = "Ctrl+Alt+E".into();
        settings.assist.assistant_shortcut = "Ctrl+Alt+A".into();
        let keys = settings.hotkeys().unwrap();
        assert!(keys[2].is_some() && keys[3].is_some() && keys[4].is_none());
        settings.assist.transform_shortcut = "Ctrl+Alt+E".into();
        assert!(settings.hotkeys().is_err());
        settings.assist.transform_shortcut = settings.shortcut.clone();
        assert!(settings.hotkeys().is_err());
        settings.assist.transform_shortcut = "Escape".into();
        assert!(settings.hotkeys().is_err());
    }

    #[test]
    fn custom_endpoints_validate_transport_and_derive_cleanup_on_the_same_host() {
        for url in [
            "http://example.com/v1/audio/transcriptions",
            "https://user:pass@example.com/v1/audio/transcriptions",
            "https://example.com/voice#fragment",
            "http://localhost.example/voice",
        ] {
            assert!(
                CustomEndpoint::new(url, DEFAULT_MODEL, "").is_err(),
                "{url}"
            );
        }
        assert!(CustomEndpoint::new("http://[::1]:8000/voice", DEFAULT_MODEL, "").is_ok());
        let endpoint = CustomEndpoint::new(
            "https://EXAMPLE.com:443/prefix/v1/audio/transcriptions?api-version=1",
            DEFAULT_MODEL,
            "cleanup",
        )
        .unwrap();
        assert_eq!(
            endpoint.cleanup_url().unwrap().as_str(),
            "https://example.com/prefix/v1/chat/completions?api-version=1"
        );
        assert!(
            CustomEndpoint::new("https://example.com/voice", DEFAULT_MODEL, "cleanup").is_err()
        );
    }

    #[test]
    fn credential_names_preserve_the_existing_key_and_distinguish_case_sensitive_paths() {
        #[cfg(windows)]
        assert_eq!(credential_name(LEGACY_ENDPOINT), wide(LEGACY_CREDENTIAL));
        assert_ne!(
            credential_id("https://example.com/voice"),
            credential_id("https://example.com/Voice")
        );
    }
}
