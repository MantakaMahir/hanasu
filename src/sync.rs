//! Private sync through a folder the user picks, and a shared team folder.
//!
//! Each computer writes one file of its own into the folder and reads everyone's.
//! A file holds one record per item (a dictionary word, a snippet, a prompt, …)
//! with the time it last changed and a marker when it was deleted. Two computers
//! that change different items keep both changes, and when they change the same
//! item the newer change wins. Files that are half written, damaged, or copies a
//! sync service made after a conflict are merged or skipped without losing
//! anything, because merging the same records twice changes nothing.
//!
//! Nothing here talks to a server. API keys, sign-ins, and the license key are
//! never part of a record.

use crate::library::{self, Library, Snippet, Style};
use crate::settings::{AppStyle, CleanupPrompt, Settings, ShortcutBehavior, Theme};
use argon2::{Algorithm, Argon2, Params, Version};
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;
use zeroize::Zeroizing;

/// How often Hanasu looks for changes from other computers.
pub const POLL: Duration = Duration::from_secs(30);
/// The credential store entry that keeps the sync passphrase.
pub const PASSPHRASE_SECRET: &str = "hanasu-sync-passphrase";
const SYNC_EXTENSION: &str = "hanasu-sync";
const TEAM_EXTENSION: &str = "hanasu-team";
const FORMAT: &str = "hanasu-sync";
const VERSION: u32 = 1;
const MAX_FILE: u64 = 16 * 1024 * 1024;
const MAX_RECORDS: usize = 20_000;
/// Argon2id cost for new files: 19 MiB and two passes, OWASP's recommendation.
const MEMORY_KIB: u32 = if cfg!(test) { 64 } else { 19 * 1024 };
const PASSES: u32 = 2;

const FOLDER_ERROR: &str =
    "Hanasu can't open the sync folder. Check that it still exists and that you can open it.";
const WRITE_ERROR: &str =
    "Hanasu couldn't save its file in the sync folder. Check that you can add files there.";
const TEAM_FOLDER_ERROR: &str =
    "Hanasu can't open the team folder. Check that it still exists and that you can open it.";
const TEAM_WRITE_ERROR: &str = "You can read the team folder, but Hanasu couldn't publish to it. Ask the folder's owner for permission to add files.";

/// One item as it was last changed. A record without a value marks a deletion,
/// so the deletion reaches computers that still have the item.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Record {
    /// Milliseconds since 1970 when the item last changed.
    pub at: u64,
    /// The computer that changed it, which also breaks ties.
    pub by: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<Value>,
}

impl Record {
    fn newer_than(&self, other: &Self) -> bool {
        (self.at, &self.by) > (other.at, &other.by)
    }
}

pub type Records = BTreeMap<String, Record>;
/// Items that exist, by key, such as `word:nabila` or `snippet:my email`.
pub type Items = BTreeMap<String, Value>;

/// Merges `from` into `into`, keeping the newer record for each item.
pub fn merge(into: &mut Records, from: Records) {
    for (key, record) in from {
        if into
            .get(&key)
            .is_none_or(|current| record.newer_than(current))
        {
            into.insert(key, record);
        }
    }
}

fn set(records: &mut Records, key: String, value: Option<Value>, device: &str, now: u64) {
    // A change always counts as newer than the version it replaced, even if this
    // computer's clock is behind the one that wrote that version.
    let at = records
        .get(&key)
        .map_or(now, |previous| now.max(previous.at + 1));
    records.insert(
        key,
        Record {
            at,
            by: device.into(),
            value,
        },
    );
}

/// What to keep in step besides the dictionary, replacements, snippets, prompts, and app styles.
#[derive(Clone, Default)]
pub struct Scope {
    pub preferences: bool,
    pub history: bool,
    /// Saved dictations older than this left because of the history limit, not
    /// because someone deleted them, so they aren't deleted elsewhere.
    pub history_floor: Option<OffsetDateTime>,
}

impl Scope {
    pub fn covers(&self, key: &str) -> bool {
        match key.split_once(':').map(|(kind, _)| kind) {
            Some("word" | "star" | "replacement" | "snippet" | "prompt" | "app_style") => true,
            Some("pref") => self.preferences,
            Some("history") => self.history,
            // Items from a newer Hanasu are kept and passed on, but not used here.
            _ => false,
        }
    }

    fn keeps(&self, key: &str) -> bool {
        key.strip_prefix("history:")
            .and_then(parse_time)
            .zip(self.history_floor)
            .is_some_and(|(created, floor)| created < floor)
    }
}

/// Records what changed on this computer since the items were last noted.
pub fn note_local(records: &mut Records, local: &Items, scope: &Scope, device: &str, now: u64) {
    for (key, value) in local.iter().filter(|(key, _)| scope.covers(key)) {
        if records
            .get(key)
            .is_none_or(|record| record.value.as_ref() != Some(value))
        {
            set(records, key.clone(), Some(value.clone()), device, now);
        }
    }
    let gone: Vec<String> = records
        .iter()
        .filter(|(key, record)| {
            record.value.is_some()
                && scope.covers(key)
                && !local.contains_key(*key)
                && !scope.keeps(key)
        })
        .map(|(key, _)| key.clone())
        .collect();
    for key in gone {
        set(records, key, None, device, now);
    }
}

/// The items that exist after merging, limited to `scope`.
pub fn live(records: &Records, scope: &Scope) -> Items {
    records
        .iter()
        .filter(|(key, _)| scope.covers(key))
        .filter_map(|(key, record)| Some((key.clone(), record.value.clone()?)))
        .collect()
}

fn team_items(records: &Records) -> Items {
    records
        .iter()
        .filter(|(key, _)| key.starts_with("word:") || key.starts_with("snippet:"))
        .filter_map(|(key, record)| Some((key.clone(), record.value.clone()?)))
        .collect()
}

pub fn word_key(word: &str) -> String {
    format!("word:{}", word.trim().to_lowercase())
}

pub fn snippet_key(trigger: &str) -> String {
    format!("snippet:{}", library::normalized_trigger(trigger))
}

fn replacement_key(from: &str) -> String {
    format!("replacement:{}", crate::words::phrase_key(from).join(" "))
}

/// Prompt keys follow the label. A second prompt with the same label gets `#2`.
fn prompt_keys(prompts: &[CleanupPrompt]) -> Vec<(u32, String)> {
    let mut used = HashSet::new();
    prompts
        .iter()
        .map(|prompt| {
            let base = format!("prompt:{}", prompt.label.trim().to_lowercase());
            let mut key = base.clone();
            let mut number = 1;
            while !used.insert(key.clone()) {
                number += 1;
                key = format!("{base}#{number}");
            }
            (prompt.id, key)
        })
        .collect()
}

fn history_value(entry: &library::Entry) -> Value {
    json!({
        "text": entry.text,
        "audio_ms": entry.audio_ms,
        "style": entry.style,
        "favorite": entry.favorite,
    })
}

/// The items on this computer, in the form they're synced.
pub fn snapshot(library: &Library, settings: &Settings, scope: &Scope) -> Items {
    let mut items = Items::new();
    for word in &library.dictionary {
        items.insert(word_key(word), json!(word));
    }
    for word in &library.starred {
        items.insert(format!("star:{}", word_key(word)), json!(word));
    }
    for rule in &library.replacements {
        items.insert(replacement_key(&rule.from), json!(rule));
    }
    for snippet in &library.snippets {
        items.insert(snippet_key(&snippet.trigger), json!(snippet));
    }
    let prompts = prompt_keys(&settings.cleanup_prompts);
    let prompt_key = |id: Option<u32>| {
        prompts
            .iter()
            .find(|(prompt, _)| Some(*prompt) == id)
            .map(|(_, key)| key.clone())
    };
    for (prompt, (_, key)) in settings.cleanup_prompts.iter().zip(&prompts) {
        items.insert(
            key.clone(),
            json!({"label": prompt.label, "instructions": prompt.instructions}),
        );
    }
    for rule in &settings.app_styles {
        items.insert(
            // App names can't hold a line break, so a website rule never clashes with one.
            match &rule.site {
                Some(site) => format!("app_style:\n{site}"),
                None => format!("app_style:{}", rule.app),
            },
            json!({"style": rule.style, "prompt": prompt_key(rule.prompt), "site": rule.site}),
        );
    }
    if scope.preferences {
        let style = settings.style();
        items.insert(
            "pref:style".into(),
            json!({"style": style, "prompt": prompt_key(settings.cleanup_prompt.filter(|_| style == Style::Custom))}),
        );
        items.insert(
            "pref:clean_regular_dictation".into(),
            json!(settings.clean_regular_dictation),
        );
        items.insert("pref:languages".into(), json!(settings.dictation.languages));
        items.insert("pref:behavior".into(), json!(settings.dictation.behavior));
        items.insert(
            "pref:trailing_space".into(),
            json!(settings.advanced.trailing_space),
        );
        items.insert("pref:theme".into(), json!(settings.theme));
    }
    if scope.history {
        for entry in &library.history {
            items.insert(
                format!("history:{}", entry.created_at),
                history_value(entry),
            );
        }
    }
    items
}

/// A fingerprint of the items, to notice local changes without keeping a copy.
pub fn fingerprint(items: &Items) -> [u8; 32] {
    Sha256::digest(serde_json::to_vec(items).unwrap_or_default()).into()
}

fn parse_time(text: &str) -> Option<OffsetDateTime> {
    OffsetDateTime::parse(text, &Rfc3339).ok()
}

fn with_prefix<'a>(
    items: &'a Items,
    prefix: &'a str,
) -> impl Iterator<Item = (&'a str, &'a Value)> {
    items
        .range::<str, _>((
            std::ops::Bound::Included(prefix),
            std::ops::Bound::Unbounded,
        ))
        .take_while(move |(key, _)| key.starts_with(prefix))
        .map(|(key, value)| (key.as_str(), value))
}

/// Orders synced items like the local list, with new ones at the end.
fn in_local_order<'a>(
    items: &'a Items,
    prefix: &'a str,
    local_keys: &[String],
) -> Vec<(&'a str, &'a Value)> {
    let mut ordered: Vec<_> = local_keys
        .iter()
        .filter_map(|key| items.get_key_value(key.as_str()))
        .map(|(key, value)| (key.as_str(), value))
        .collect();
    let seen: HashSet<&str> = ordered.iter().map(|(key, _)| *key).collect();
    ordered.extend(with_prefix(items, prefix).filter(|(key, _)| !seen.contains(key)));
    ordered
}

fn valid_text(text: &str, limit: usize) -> bool {
    !text.trim().is_empty() && text.chars().count() <= limit && !text.contains('\0')
}

#[derive(Deserialize)]
struct SyncedPrompt {
    label: String,
    instructions: String,
}

#[derive(Deserialize)]
struct SyncedStyle {
    style: Style,
    prompt: Option<String>,
    /// Words in a window title that the rule is for.
    #[serde(default)]
    site: Option<String>,
}

#[derive(Deserialize)]
struct SyncedEntry {
    text: String,
    #[serde(default)]
    audio_ms: u64,
    #[serde(default)]
    style: Style,
    #[serde(default)]
    favorite: bool,
}

/// Puts merged items into the library and settings. Items that can't be used
/// here are left out. Returns whether the library and the settings changed.
pub fn apply(
    items: &Items,
    scope: &Scope,
    library: &mut Library,
    settings: &mut Settings,
) -> (bool, bool) {
    let library_before = serde_json::to_vec(&*library).unwrap_or_default();
    let settings_before = serde_json::to_vec(&*settings).unwrap_or_default();

    let local: Vec<String> = library
        .dictionary
        .iter()
        .map(|word| word_key(word))
        .collect();
    library.dictionary = in_local_order(items, "word:", &local)
        .into_iter()
        .filter_map(|(_, value)| value.as_str())
        .filter(|word| valid_text(word, 100))
        .map(|word| word.trim().to_owned())
        .collect();

    library.starred = library
        .dictionary
        .iter()
        .filter(|word| items.contains_key(&format!("star:{}", word_key(word))))
        .cloned()
        .collect();

    let local: Vec<String> = library
        .replacements
        .iter()
        .map(|rule| replacement_key(&rule.from))
        .collect();
    library.replacements = in_local_order(items, "replacement:", &local)
        .into_iter()
        .filter_map(|(_, value)| serde_json::from_value(value.clone()).ok())
        .filter_map(|rule| library::validate_replacement(rule).ok())
        .take(library::MAX_REPLACEMENTS)
        .collect();

    let local: Vec<String> = library
        .snippets
        .iter()
        .map(|snippet| snippet_key(&snippet.trigger))
        .collect();
    library.snippets = in_local_order(items, "snippet:", &local)
        .into_iter()
        .filter_map(|(_, value)| serde_json::from_value::<Snippet>(value.clone()).ok())
        .filter(|snippet| valid_text(&snippet.trigger, 100) && valid_text(&snippet.expansion, 2000))
        .collect();

    // Prompts keep their local id, so app styles and the selected prompt still point at them.
    let local = prompt_keys(&settings.cleanup_prompts);
    let local_keys: Vec<String> = local.iter().map(|(_, key)| key.clone()).collect();
    let mut next_id = settings
        .cleanup_prompts
        .iter()
        .map(|prompt| prompt.id)
        .max()
        .unwrap_or(0);
    let mut prompt_ids: HashMap<String, u32> = HashMap::new();
    let mut prompts = Vec::new();
    for (key, value) in in_local_order(items, "prompt:", &local_keys) {
        let Ok(prompt) = serde_json::from_value::<SyncedPrompt>(value.clone()) else {
            continue;
        };
        if !valid_text(&prompt.label, 64)
            || prompt.label.chars().any(char::is_control)
            || prompt.instructions.trim().is_empty()
            || prompt.instructions.len() > 10_000
            || prompt.instructions.contains('\0')
        {
            continue;
        }
        let id = match local.iter().find(|(_, local_key)| local_key == key) {
            Some((id, _)) => *id,
            None => {
                next_id += 1;
                next_id
            }
        };
        prompt_ids.insert(key.to_owned(), id);
        prompts.push(CleanupPrompt {
            id,
            label: prompt.label.trim().into(),
            instructions: prompt.instructions.trim().into(),
        });
    }
    settings.cleanup_prompts = prompts;
    let prompt_id =
        |key: &Option<String>| key.as_ref().and_then(|key| prompt_ids.get(key).copied());

    settings.app_styles = with_prefix(items, "app_style:")
        .filter_map(|(key, value)| {
            let key = key.strip_prefix("app_style:")?;
            let app = if key.starts_with('\n') { "" } else { key };
            let synced = serde_json::from_value::<SyncedStyle>(value.clone()).ok()?;
            let prompt = prompt_id(&synced.prompt);
            let usable = app.is_empty() == synced.site.is_some()
                && app.len() <= 255
                && !app.chars().any(char::is_control)
                && synced
                    .site
                    .as_ref()
                    .is_none_or(|site| valid_text(site, 100))
                && (synced.style != Style::Custom || prompt.is_some());
            usable.then(|| AppStyle {
                app: app.into(),
                site: synced.site,
                style: synced.style,
                prompt: prompt.filter(|_| synced.style == Style::Custom),
            })
        })
        .take(50)
        .collect();

    if scope.preferences {
        apply_preferences(items, settings, &prompt_id);
    }
    if settings.cleanup_prompt.is_some_and(|id| {
        !settings
            .cleanup_prompts
            .iter()
            .any(|prompt| prompt.id == id)
    }) {
        // The selected prompt was deleted on another computer.
        settings.cleanup_prompt = None;
        settings.style = Some(Style::Verbatim);
    }

    if scope.history {
        apply_history(items, library);
    }

    (
        serde_json::to_vec(&*library).unwrap_or_default() != library_before,
        serde_json::to_vec(&*settings).unwrap_or_default() != settings_before,
    )
}

fn apply_preferences(
    items: &Items,
    settings: &mut Settings,
    prompt_id: &dyn Fn(&Option<String>) -> Option<u32>,
) {
    let get = |name: &str| items.get(&format!("pref:{name}")).cloned();
    if let Some(Ok(synced)) = get("style").map(serde_json::from_value::<SyncedStyle>) {
        let prompt = prompt_id(&synced.prompt);
        if synced.style != Style::Custom || prompt.is_some() {
            settings.style = Some(synced.style);
            settings.cleanup = synced.style != Style::Verbatim;
            settings.cleanup_prompt = prompt.filter(|_| synced.style == Style::Custom);
        }
    }
    if let Some(Value::Bool(value)) = get("clean_regular_dictation") {
        settings.clean_regular_dictation = value;
    }
    if let Some(Ok(languages)) = get("languages").map(serde_json::from_value::<Vec<String>>) {
        let mut dictation = settings.dictation.clone();
        dictation.languages = languages;
        if dictation.validate().is_ok() {
            settings.dictation = dictation;
        }
    }
    if let Some(Ok(behavior)) = get("behavior").map(serde_json::from_value::<ShortcutBehavior>) {
        settings.dictation.behavior = behavior;
    }
    if let Some(Value::Bool(value)) = get("trailing_space") {
        settings.advanced.trailing_space = value;
    }
    if let Some(Ok(theme)) = get("theme").map(serde_json::from_value::<Theme>) {
        settings.theme = theme;
    }
}

fn apply_history(items: &Items, library: &mut Library) {
    let mut synced: HashMap<&str, SyncedEntry> = with_prefix(items, "history:")
        .filter_map(|(key, value)| {
            let created = key.strip_prefix("history:")?;
            parse_time(created)?;
            let entry = serde_json::from_value::<SyncedEntry>(value.clone()).ok()?;
            valid_text(&entry.text, 100_000).then_some((created, entry))
        })
        .collect();
    library.history.retain_mut(|entry| {
        let Some(update) = synced.remove(entry.created_at.as_str()) else {
            return false;
        };
        if entry.text != update.text {
            entry.words = update.text.split_whitespace().count();
            entry.text = update.text;
        }
        entry.audio_ms = update.audio_ms;
        entry.style = update.style;
        entry.favorite = update.favorite;
        true
    });
    for (created, entry) in synced {
        library.add_synced(
            entry.text,
            created.into(),
            entry.audio_ms,
            entry.style,
            entry.favorite,
        );
    }
    library.history.sort_by(|a, b| {
        parse_time(&b.created_at)
            .cmp(&parse_time(&a.created_at))
            .then(b.id.cmp(&a.id))
    });
}

/// What this computer knows about synced items, kept in the data folder.
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Ledger {
    /// A random name for this computer's files.
    pub device: String,
    /// The salt for this computer's encrypted files.
    pub salt: String,
    /// Every synced item, including deletions.
    pub records: Records,
    /// Every item in the team folder, including deletions.
    pub team: Records,
    /// Milliseconds since 1970 when the sync folder was last read without problems.
    pub last_sync: Option<u64>,
    pub team_checked: Option<u64>,
}

impl Ledger {
    pub fn load(root: &Path) -> Self {
        let mut ledger: Self = fs::read(root.join("sync.json"))
            .ok()
            .and_then(|data| serde_json::from_slice(&data).ok())
            .unwrap_or_default();
        if ledger.device.len() != 32 || !ledger.device.bytes().all(|byte| byte.is_ascii_hexdigit())
        {
            ledger.device = random_hex::<16>();
        }
        if STANDARD
            .decode(&ledger.salt)
            .map_or(true, |salt| salt.len() != 16)
        {
            ledger.salt = STANDARD.encode(random::<16>());
        }
        ledger
    }

    pub fn save(&self, root: &Path) -> Result<(), &'static str> {
        let error = "Hanasu couldn't save its sync records.";
        fs::create_dir_all(root).map_err(|_| error)?;
        let mut file = tempfile::NamedTempFile::new_in(root).map_err(|_| error)?;
        serde_json::to_writer(&mut file, self).map_err(|_| error)?;
        file.as_file().sync_all().map_err(|_| error)?;
        file.persist(root.join("sync.json")).map_err(|_| error)?;
        Ok(())
    }
}

fn random<const N: usize>() -> [u8; N] {
    let mut bytes = [0_u8; N];
    if getrandom::fill(&mut bytes).is_err() {
        // Never expected; fall back to the clock so names still differ between computers.
        let seed = Sha256::digest(now_ms().to_le_bytes());
        for (byte, value) in bytes.iter_mut().zip(seed.iter().cycle()) {
            *byte = *value;
        }
    }
    bytes
}

fn random_hex<const N: usize>() -> String {
    random::<N>()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |time| time.as_millis() as u64)
}

pub fn format_ms(ms: u64) -> Option<String> {
    OffsetDateTime::from_unix_timestamp_nanos(i128::from(ms) * 1_000_000)
        .ok()?
        .format(&Rfc3339)
        .ok()
}

/// Keys derived from the passphrase, cached by salt because deriving is slow on purpose.
#[derive(Default)]
pub struct Keys {
    passphrase: Option<Zeroizing<String>>,
    derived: HashMap<(Vec<u8>, u32, u32), Zeroizing<[u8; 32]>>,
}

impl Keys {
    fn set_passphrase(&mut self, passphrase: Option<Zeroizing<String>>) {
        if self.passphrase.as_deref().map(String::as_str)
            != passphrase.as_deref().map(String::as_str)
        {
            self.derived.clear();
            self.passphrase = passphrase;
        }
    }

    fn key(&mut self, salt: &[u8], memory: u32, passes: u32) -> Option<&[u8; 32]> {
        let passphrase = self.passphrase.as_ref()?;
        if !(8..=64).contains(&salt.len())
            || !(8..=256 * 1024).contains(&memory)
            || !(1..=16).contains(&passes)
        {
            return None;
        }
        let id = (salt.to_vec(), memory, passes);
        if !self.derived.contains_key(&id) {
            let params = Params::new(memory, passes, 1, Some(32)).ok()?;
            let mut key = Zeroizing::new([0_u8; 32]);
            Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
                .hash_password_into(passphrase.as_bytes(), salt, &mut key[..])
                .ok()?;
            self.derived.insert(id.clone(), key);
        }
        self.derived.get(&id).map(|key| &**key)
    }
}

#[derive(Serialize, Deserialize)]
struct SyncFile {
    format: String,
    version: u32,
    device: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    records: Option<Records>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    sealed: Option<Sealed>,
}

/// Records encrypted with XChaCha20-Poly1305 under a key from Argon2id.
#[derive(Serialize, Deserialize)]
struct Sealed {
    salt: String,
    memory: u32,
    passes: u32,
    nonce: String,
    data: String,
}

/// Why a file in the folder couldn't be used, most important first.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
enum Problem {
    Locked,
    WrongPassphrase,
    Unencrypted,
    Newer,
    Damaged,
}

impl Problem {
    fn message(self) -> &'static str {
        match self {
            Self::Locked => {
                "Files in the sync folder are encrypted. Enter the passphrase you chose on your other computer."
            }
            Self::WrongPassphrase => {
                "Some files in the sync folder don't open with this passphrase. Use the same passphrase on every computer."
            }
            Self::Unencrypted => {
                "Another computer is syncing without encryption, so Hanasu skipped its changes. Enter the same passphrase there too."
            }
            Self::Newer => {
                "Another computer uses a newer version of Hanasu. Update Hanasu here to sync with it."
            }
            Self::Damaged => {
                "A file in the sync folder was incomplete, so Hanasu skipped it this time. This usually clears up on its own."
            }
        }
    }
}

fn seal(keys: &mut Keys, salt: &[u8], device: &str, plain: &[u8]) -> Option<Sealed> {
    let key = keys.key(salt, MEMORY_KIB, PASSES)?;
    let cipher = XChaCha20Poly1305::new_from_slice(key).ok()?;
    let nonce = random::<24>();
    let data = cipher
        .encrypt(
            &XNonce::from(nonce),
            Payload {
                msg: plain,
                aad: device.as_bytes(),
            },
        )
        .ok()?;
    Some(Sealed {
        salt: STANDARD.encode(salt),
        memory: MEMORY_KIB,
        passes: PASSES,
        nonce: STANDARD.encode(nonce),
        data: STANDARD.encode(data),
    })
}

fn open(keys: &mut Keys, sealed: &Sealed, device: &str) -> Result<Zeroizing<Vec<u8>>, Problem> {
    if keys.passphrase.is_none() {
        return Err(Problem::Locked);
    }
    let salt = STANDARD
        .decode(&sealed.salt)
        .map_err(|_| Problem::Damaged)?;
    let nonce: [u8; 24] = STANDARD
        .decode(&sealed.nonce)
        .ok()
        .and_then(|nonce| nonce.try_into().ok())
        .ok_or(Problem::Damaged)?;
    let data = STANDARD
        .decode(&sealed.data)
        .map_err(|_| Problem::Damaged)?;
    let key = keys
        .key(&salt, sealed.memory, sealed.passes)
        .ok_or(Problem::Damaged)?;
    let cipher = XChaCha20Poly1305::new_from_slice(key).map_err(|_| Problem::Damaged)?;
    cipher
        .decrypt(
            &XNonce::from(nonce),
            Payload {
                msg: &data,
                aad: device.as_bytes(),
            },
        )
        .map(Zeroizing::new)
        .map_err(|_| Problem::WrongPassphrase)
}

struct Contents {
    device: String,
    records: Records,
    sealed: bool,
}

fn read_file(path: &Path, keys: &mut Keys, own: bool) -> Result<Contents, Problem> {
    if fs::metadata(path).map_or(true, |metadata| metadata.len() > MAX_FILE) {
        return Err(Problem::Damaged);
    }
    let bytes = fs::read(path).map_err(|_| Problem::Damaged)?;
    let file: SyncFile = serde_json::from_slice(&bytes).map_err(|_| Problem::Damaged)?;
    if file.format != FORMAT {
        return Err(Problem::Damaged);
    }
    if file.version > VERSION {
        return Err(Problem::Newer);
    }
    let (records, sealed) = match (file.records, file.sealed) {
        // This computer's own older file may still be unencrypted right after
        // encryption is turned on; it's replaced below.
        (Some(_), None) if keys.passphrase.is_some() && !own => {
            return Err(Problem::Unencrypted);
        }
        (Some(records), None) => (records, false),
        (None, Some(sealed)) => {
            let plain = open(keys, &sealed, &file.device)?;
            (
                serde_json::from_slice(&plain).map_err(|_| Problem::Damaged)?,
                true,
            )
        }
        _ => return Err(Problem::Damaged),
    };
    if records.len() > MAX_RECORDS {
        return Err(Problem::Damaged);
    }
    Ok(Contents {
        device: file.device,
        records,
        sealed,
    })
}

fn write_file(
    folder: &Path,
    name: &str,
    device: &str,
    records: &Records,
    salt: &[u8],
    keys: &mut Keys,
) -> Option<()> {
    let plain = Zeroizing::new(serde_json::to_vec(records).ok()?);
    let mut file = SyncFile {
        format: FORMAT.into(),
        version: VERSION,
        device: device.into(),
        records: None,
        sealed: None,
    };
    if keys.passphrase.is_some() {
        file.sealed = Some(seal(keys, salt, device, &plain)?);
    } else {
        file.records = Some(records.clone());
    }
    // Written beside the target and renamed, so other computers never read half a file
    // from this computer. Sync services skip or soon remove the temporary name.
    let mut temporary = tempfile::Builder::new()
        .prefix(".hanasu-")
        .suffix(".tmp")
        .tempfile_in(folder)
        .ok()?;
    serde_json::to_writer(&mut temporary, &file).ok()?;
    temporary.flush().ok()?;
    temporary.as_file().sync_all().ok()?;
    temporary.persist(folder.join(name)).ok()?;
    Some(())
}

struct Exchange {
    others: usize,
    problem: Option<Problem>,
}

/// Reads every file in `folder` into `records`, then saves this computer's file
/// when it's out of date.
fn exchange(
    folder: &Path,
    extension: &str,
    records: &mut Records,
    device: &str,
    salt: &[u8],
    keys: &mut Keys,
    may_write: bool,
) -> Result<Exchange, bool> {
    let entries = fs::read_dir(folder).map_err(|_| false)?;
    let own_name = format!("{device}.{extension}");
    let mut own = None;
    let mut others = HashSet::new();
    let mut problem: Option<Problem> = None;
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|value| value.to_str()) != Some(extension)
            || !entry.file_type().is_ok_and(|kind| kind.is_file())
        {
            continue;
        }
        let is_own = entry.file_name().to_str() == Some(own_name.as_str());
        match read_file(&path, keys, is_own) {
            Ok(contents) => {
                if is_own {
                    own = Some((contents.records.clone(), contents.sealed));
                } else if contents.device != device {
                    others.insert(contents.device);
                }
                merge(records, contents.records);
            }
            Err(found) => problem = Some(problem.map_or(found, |current| current.min(found))),
        }
    }
    let sealed = keys.passphrase.is_some();
    let stale = own
        .as_ref()
        .is_none_or(|(saved, was_sealed)| saved != records || *was_sealed != sealed);
    if stale && may_write && write_file(folder, &own_name, device, records, salt, keys).is_none() {
        return Err(true);
    }
    Ok(Exchange {
        others: others.len(),
        problem,
    })
}

/// One round of syncing, prepared by the app and run on the sync thread.
pub struct Job {
    pub folder: Option<PathBuf>,
    pub team_folder: Option<PathBuf>,
    pub passphrase: Option<Zeroizing<String>>,
    pub ledger: Ledger,
    pub local: Items,
    pub scope: Scope,
    /// Team items to publish, or to withdraw when the value is `None`.
    pub publish: Vec<(String, Option<Value>)>,
}

#[derive(Clone, Default, Serialize)]
pub struct Status {
    pub last_sync: Option<String>,
    pub problem: Option<&'static str>,
    /// Other computers with a file in the sync folder.
    pub computers: usize,
    pub team_checked: Option<String>,
    pub team_problem: Option<&'static str>,
}

pub struct Outcome {
    pub ledger: Ledger,
    /// The synced items after merging, when a sync folder is set.
    pub items: Option<Items>,
    pub team: Items,
    pub status: Status,
    pub local: [u8; 32],
}

pub fn run(job: Job, keys: &mut Keys) -> Outcome {
    let Job {
        folder,
        team_folder,
        passphrase,
        mut ledger,
        local,
        scope,
        publish,
    } = job;
    let now = now_ms();
    let fingerprint = fingerprint(&local);
    keys.set_passphrase(passphrase);
    let salt = STANDARD.decode(&ledger.salt).unwrap_or_default();
    let device = ledger.device.clone();
    let mut status = Status::default();
    let mut items = None;
    if let Some(folder) = &folder {
        note_local(&mut ledger.records, &local, &scope, &device, now);
        match exchange(
            folder,
            SYNC_EXTENSION,
            &mut ledger.records,
            &device,
            &salt,
            keys,
            true,
        ) {
            Ok(exchange) => {
                status.computers = exchange.others;
                status.problem = exchange.problem.map(Problem::message);
                if exchange.problem.is_none() {
                    ledger.last_sync = Some(now);
                }
            }
            Err(wrote) => status.problem = Some(if wrote { WRITE_ERROR } else { FOLDER_ERROR }),
        }
        items = Some(live(&ledger.records, &scope));
    }
    if let Some(team) = &team_folder {
        let publishing = !publish.is_empty();
        for (key, value) in publish {
            set(&mut ledger.team, key, value, &device, now);
        }
        // People who only read the team folder never try to write to it.
        let authored = ledger.team.values().any(|record| record.by == device);
        let mut unlocked = Keys::default();
        match exchange(
            team,
            TEAM_EXTENSION,
            &mut ledger.team,
            &device,
            &salt,
            &mut unlocked,
            publishing || authored,
        ) {
            Ok(exchange) => {
                status.team_problem = exchange.problem.map(Problem::message);
                ledger.team_checked = Some(now);
            }
            Err(wrote) => {
                status.team_problem = Some(if wrote {
                    TEAM_WRITE_ERROR
                } else {
                    TEAM_FOLDER_ERROR
                });
            }
        }
    }
    status.last_sync = ledger.last_sync.and_then(format_ms);
    status.team_checked = ledger.team_checked.and_then(format_ms);
    Outcome {
        team: if team_folder.is_some() {
            team_items(&ledger.team)
        } else {
            Items::new()
        },
        ledger,
        items,
        status,
        local: fingerprint,
    }
}

pub enum Message {
    /// Time to look for changes from other computers.
    Due,
    Done(Box<Outcome>),
}

/// Starts the sync thread. It runs jobs it's given and asks for one every `POLL`.
pub fn spawn(post: impl Fn(Message) + Send + 'static) -> Result<Sender<Job>, &'static str> {
    let (jobs, receiver): (Sender<Job>, Receiver<Job>) = mpsc::channel();
    std::thread::Builder::new()
        .name("sync".into())
        .spawn(move || {
            let mut keys = Keys::default();
            loop {
                match receiver.recv_timeout(POLL) {
                    Ok(job) => post(Message::Done(Box::new(run(job, &mut keys)))),
                    Err(RecvTimeoutError::Timeout) => post(Message::Due),
                    Err(RecvTimeoutError::Disconnected) => break,
                }
            }
        })
        .map_err(|_| "Couldn't start syncing.")?;
    Ok(jobs)
}

/// Commands from the Sync and Team settings.
#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum SyncCommand {
    ChooseFolder,
    StopSync,
    SetPassphrase {
        passphrase: String,
    },
    SaveOptions {
        preferences: bool,
        history: bool,
    },
    SyncNow,
    ChooseTeamFolder,
    LeaveTeam,
    /// Publishes one of your dictionary words or snippets to the team folder.
    Publish {
        key: String,
    },
    /// Removes an entry from the team folder.
    Unpublish {
        key: String,
    },
}

/// Where to sync, saved with the settings. Passphrases live in the credential store.
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct SyncOptions {
    pub folder: Option<String>,
    pub encrypt: bool,
    pub preferences: bool,
    pub history: bool,
    pub team_folder: Option<String>,
}

pub fn valid_passphrase(passphrase: &str) -> Result<(), &'static str> {
    let length = passphrase.chars().count();
    if !(8..=200).contains(&length) || passphrase.contains('\0') {
        return Err("Choose a passphrase of 8 to 200 characters.");
    }
    Ok(())
}

/// The passphrase as the credential store keeps it, which allows no spaces.
pub fn encode_passphrase(passphrase: &str) -> Zeroizing<String> {
    Zeroizing::new(STANDARD.encode(passphrase.as_bytes()))
}

pub fn decode_passphrase(saved: &str) -> Option<Zeroizing<String>> {
    let bytes = Zeroizing::new(STANDARD.decode(saved).ok()?);
    std::str::from_utf8(&bytes)
        .ok()
        .map(|text| Zeroizing::new(text.to_owned()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(at: u64, by: &str, value: Option<Value>) -> Record {
        Record {
            at,
            by: by.into(),
            value,
        }
    }

    #[test]
    fn merging_keeps_the_newer_change_and_deletions_and_is_repeatable() {
        let mut mine = Records::new();
        mine.insert("word:a".into(), record(10, "one", Some(json!("A"))));
        mine.insert("word:b".into(), record(10, "one", Some(json!("B"))));
        let mut theirs = Records::new();
        theirs.insert("word:a".into(), record(20, "two", None));
        theirs.insert("word:b".into(), record(5, "two", Some(json!("old"))));
        theirs.insert("word:c".into(), record(1, "two", Some(json!("C"))));
        merge(&mut mine, theirs.clone());
        let once = mine.clone();
        merge(&mut mine, theirs);
        assert_eq!(mine, once);
        let scope = Scope::default();
        let items = live(&mine, &scope);
        assert_eq!(items.keys().collect::<Vec<_>>(), ["word:b", "word:c"]);
        assert_eq!(items["word:b"], json!("B"));
        // Equal times fall back to the computer name, the same way everywhere.
        let mut tie = Records::new();
        tie.insert("word:d".into(), record(7, "b", Some(json!("from b"))));
        merge(
            &mut tie,
            [("word:d".to_owned(), record(7, "a", Some(json!("from a"))))].into(),
        );
        assert_eq!(tie["word:d"].value, Some(json!("from b")));
    }

    #[test]
    fn local_changes_become_records_and_missing_items_become_deletions() {
        let scope = Scope::default();
        let mut records = Records::new();
        let mut local = Items::new();
        local.insert("word:a".into(), json!("a"));
        local.insert("pref:theme".into(), json!("dark"));
        note_local(&mut records, &local, &scope, "me", 100);
        assert_eq!(records["word:a"].at, 100);
        // Preferences are out of scope, so they aren't recorded or deleted.
        assert!(!records.contains_key("pref:theme"));
        records.insert(
            "pref:theme".into(),
            record(1, "other", Some(json!("light"))),
        );

        local.remove("word:a");
        note_local(&mut records, &local, &scope, "me", 50);
        // A clock running behind still produces a newer change.
        assert_eq!(records["word:a"], record(101, "me", None));
        assert!(records["pref:theme"].value.is_some());
    }

    #[test]
    fn history_left_out_by_the_limit_is_not_deleted_elsewhere() {
        let floor = parse_time("2026-01-02T00:00:00Z");
        let scope = Scope {
            history: true,
            history_floor: floor,
            ..Scope::default()
        };
        let mut records = Records::new();
        records.insert(
            "history:2026-01-01T00:00:00.5Z".into(),
            record(1, "other", Some(json!({"text": "old"}))),
        );
        records.insert(
            "history:2026-01-03T00:00:00Z".into(),
            record(1, "other", Some(json!({"text": "deleted here"}))),
        );
        note_local(&mut records, &Items::new(), &scope, "me", 10);
        assert!(records["history:2026-01-01T00:00:00.5Z"].value.is_some());
        assert!(records["history:2026-01-03T00:00:00Z"].value.is_none());
    }

    fn sample() -> (Library, Settings) {
        let mut library = Library::default();
        library.dictionary = vec!["Nabila".into(), "Shadhin".into()];
        library.snippets = vec![Snippet {
            trigger: "my email".into(),
            expansion: "me@example.test".into(),
            ..Snippet::default()
        }];
        library.starred = vec!["Nabila".into()];
        library.replacements = vec![library::Replacement {
            from: "hana sue".into(),
            to: "Hanasu".into(),
        }];
        let mut settings = Settings {
            cleanup_prompts: vec![CleanupPrompt {
                id: 4,
                label: "Bullets".into(),
                instructions: "Use bullets.".into(),
            }],
            ..Settings::default()
        };
        settings
            .set_app_style(AppStyle {
                app: "slack.exe".into(),
                site: None,
                style: Style::Custom,
                prompt: Some(4),
            })
            .unwrap();
        settings
            .set_app_style(AppStyle {
                app: String::new(),
                site: Some("Gmail".into()),
                style: Style::Verbatim,
                prompt: None,
            })
            .unwrap();
        settings.license = Some("HANASU-secret".into());
        (library, settings)
    }

    #[test]
    fn snapshots_never_include_keys_or_the_license() {
        let (library, settings) = sample();
        let scope = Scope {
            preferences: true,
            history: true,
            history_floor: None,
        };
        let text = serde_json::to_string(&snapshot(&library, &settings, &scope)).unwrap();
        assert!(!text.contains("HANASU-secret"));
        assert!(!text.contains("custom_endpoint"));
        assert!(text.contains("Nabila"));
    }

    #[test]
    fn two_computers_end_up_with_both_changes() {
        let scope = Scope {
            preferences: true,
            history: true,
            history_floor: None,
        };
        let (mut library_a, mut settings_a) = sample();
        library_a.record("from a".into(), 1000, Style::Verbatim, false);
        let mut library_b = Library::default();
        let mut settings_b = Settings {
            cleanup_prompts: vec![CleanupPrompt {
                id: 1,
                label: "Formal".into(),
                instructions: "Be formal.".into(),
            }],
            ..Settings::default()
        };
        library_b.dictionary = vec!["Dhaka".into()];

        let mut a = Records::new();
        let mut b = Records::new();
        note_local(
            &mut a,
            &snapshot(&library_a, &settings_a, &scope),
            &scope,
            "a",
            10,
        );
        note_local(
            &mut b,
            &snapshot(&library_b, &settings_b, &scope),
            &scope,
            "b",
            20,
        );
        merge(&mut a, b.clone());
        merge(&mut b, a.clone());
        assert_eq!(a, b);
        let items = live(&a, &scope);
        apply(&items, &scope, &mut library_a, &mut settings_a);
        apply(&items, &scope, &mut library_b, &mut settings_b);

        assert_eq!(library_a.dictionary, ["Nabila", "Shadhin", "Dhaka"]);
        assert_eq!(library_b.dictionary, ["Dhaka", "Nabila", "Shadhin"]);
        assert_eq!(library_b.snippets.len(), 1);
        assert_eq!(library_b.history[0].text, "from a");
        assert_eq!(settings_a.cleanup_prompts.len(), 2);
        // The app style follows the prompt, whatever id it has on each computer.
        let bullets = settings_b
            .cleanup_prompts
            .iter()
            .find(|prompt| prompt.label == "Bullets")
            .unwrap();
        let slack = settings_b
            .app_styles
            .iter()
            .find(|rule| rule.site.is_none());
        assert_eq!(slack.unwrap().prompt, Some(bullets.id));
        assert!(
            settings_b
                .app_styles
                .iter()
                .any(|rule| rule.site.as_deref() == Some("Gmail"))
        );
        assert_eq!(library_b.starred, ["Nabila"]);
        assert_eq!(library_b.replacements[0].to, "Hanasu");
        assert!(settings_b.license.is_none());
        // Applying again changes nothing.
        assert_eq!(
            apply(&items, &scope, &mut library_b, &mut settings_b),
            (false, false)
        );
        assert_eq!(
            fingerprint(&snapshot(&library_b, &settings_b, &scope)),
            fingerprint(&items)
        );
    }

    #[test]
    fn a_deletion_on_one_computer_reaches_the_other() {
        let scope = Scope::default();
        let (mut library, mut settings) = sample();
        let mut records = Records::new();
        note_local(
            &mut records,
            &snapshot(&library, &settings, &scope),
            &scope,
            "a",
            10,
        );
        let mut other = records.clone();
        set(&mut other, "word:nabila".into(), None, "b", 20);
        set(&mut other, "prompt:bullets".into(), None, "b", 20);
        merge(&mut records, other);
        apply(&live(&records, &scope), &scope, &mut library, &mut settings);
        assert_eq!(library.dictionary, ["Shadhin"]);
        assert!(settings.cleanup_prompts.is_empty());
        // The rule that used the prompt goes with it; the website rule stays.
        assert_eq!(settings.app_styles.len(), 1);
        assert!(settings.app_styles[0].site.is_some());
        assert!(library.starred.is_empty());
        assert_eq!(library.replacements.len(), 1);
    }

    #[test]
    fn folders_tolerate_damaged_files_and_conflicted_copies() {
        let folder = tempfile::tempdir().unwrap();
        let mut keys = Keys::default();
        let mut records = Records::new();
        records.insert("word:a".into(), record(1, "aaaa", Some(json!("a"))));
        let salt = [7_u8; 16];
        write_file(
            folder.path(),
            "aaaa.hanasu-sync",
            "aaaa",
            &records,
            &salt,
            &mut keys,
        )
        .unwrap();
        fs::copy(
            folder.path().join("aaaa.hanasu-sync"),
            folder.path().join("aaaa (conflicted copy).hanasu-sync"),
        )
        .unwrap();
        fs::write(
            folder.path().join("bbbb.hanasu-sync"),
            b"{\"format\":\"hanasu-sy",
        )
        .unwrap();
        fs::write(folder.path().join("notes.txt"), b"not ours").unwrap();

        let mut mine = Records::new();
        mine.insert("word:c".into(), record(2, "cccc", Some(json!("c"))));
        let exchange = exchange(
            folder.path(),
            SYNC_EXTENSION,
            &mut mine,
            "cccc",
            &salt,
            &mut keys,
            true,
        )
        .ok()
        .unwrap();
        assert_eq!(exchange.others, 1);
        assert_eq!(exchange.problem, Some(Problem::Damaged));
        assert_eq!(mine.len(), 2);
        let written = read_file(&folder.path().join("cccc.hanasu-sync"), &mut keys, true)
            .ok()
            .unwrap();
        assert_eq!(written.records, mine);
    }

    #[test]
    fn encrypted_files_need_the_same_passphrase() {
        let folder = tempfile::tempdir().unwrap();
        let salt = [9_u8; 16];
        let mut records = Records::new();
        records.insert(
            "word:secret".into(),
            record(1, "aaaa", Some(json!("Secret"))),
        );
        let mut keys = Keys::default();
        keys.set_passphrase(Some(Zeroizing::new("correct horse".into())));
        write_file(
            folder.path(),
            "aaaa.hanasu-sync",
            "aaaa",
            &records,
            &salt,
            &mut keys,
        )
        .unwrap();
        let path = folder.path().join("aaaa.hanasu-sync");
        let text = fs::read_to_string(&path).unwrap();
        assert!(!text.contains("Secret") && !text.contains("secret"));

        assert_eq!(
            read_file(&path, &mut keys, false).ok().unwrap().records,
            records
        );
        let mut wrong = Keys::default();
        wrong.set_passphrase(Some(Zeroizing::new("wrong horse".into())));
        assert_eq!(
            read_file(&path, &mut wrong, false).err(),
            Some(Problem::WrongPassphrase)
        );
        assert_eq!(
            read_file(&path, &mut Keys::default(), false).err(),
            Some(Problem::Locked)
        );

        // A file renamed to another computer's name doesn't open either.
        let mut file: SyncFile = serde_json::from_str(&text).unwrap();
        file.device = "bbbb".into();
        fs::write(&path, serde_json::to_vec(&file).unwrap()).unwrap();
        assert_eq!(
            read_file(&path, &mut keys, false).err(),
            Some(Problem::WrongPassphrase)
        );

        // With encryption on, other computers' plain files are skipped.
        let mut plain = Keys::default();
        write_file(
            folder.path(),
            "cccc.hanasu-sync",
            "cccc",
            &records,
            &salt,
            &mut plain,
        )
        .unwrap();
        let plain_path = folder.path().join("cccc.hanasu-sync");
        assert_eq!(
            read_file(&plain_path, &mut keys, false).err(),
            Some(Problem::Unencrypted)
        );
        assert!(read_file(&plain_path, &mut keys, true).is_ok());
    }

    #[test]
    fn runs_publish_to_the_team_folder_and_read_others() {
        let sync = tempfile::tempdir().unwrap();
        let team = tempfile::tempdir().unwrap();
        let mut keys = Keys::default();
        let ledger = Ledger::load(Path::new("missing folder"));
        let mut local = Items::new();
        local.insert("word:dhaka".into(), json!("Dhaka"));
        let outcome = run(
            Job {
                folder: Some(sync.path().into()),
                team_folder: Some(team.path().into()),
                passphrase: None,
                ledger,
                local: local.clone(),
                scope: Scope::default(),
                publish: vec![("word:dhaka".into(), Some(json!("Dhaka")))],
            },
            &mut keys,
        );
        assert_eq!(outcome.items.unwrap(), local);
        assert_eq!(outcome.team, local);
        assert!(outcome.status.problem.is_none() && outcome.status.team_problem.is_none());
        assert!(outcome.status.last_sync.is_some());
        assert_eq!(fs::read_dir(team.path()).unwrap().count(), 1);

        // Someone else who only reads the folder sees it and writes nothing.
        let reader = run(
            Job {
                folder: None,
                team_folder: Some(team.path().into()),
                passphrase: None,
                ledger: Ledger::load(Path::new("missing folder")),
                local: Items::new(),
                scope: Scope::default(),
                publish: Vec::new(),
            },
            &mut Keys::default(),
        );
        assert_eq!(reader.team, local);
        assert!(reader.items.is_none());
        assert_eq!(fs::read_dir(team.path()).unwrap().count(), 1);
    }

    #[test]
    fn passphrases_survive_the_credential_store_format() {
        let saved = encode_passphrase("a long passphrase with spaces ✓");
        assert!(saved.bytes().all(|byte| byte.is_ascii_graphic()));
        assert_eq!(
            decode_passphrase(&saved).unwrap().as_str(),
            "a long passphrase with spaces ✓"
        );
        assert!(valid_passphrase("short").is_err());
    }

    #[test]
    fn dashboard_sync_commands_deserialize() {
        let command: crate::dashboard::Command =
            serde_json::from_str(r#"{"type":"sync","action":"publish","key":"word:dhaka"}"#)
                .unwrap();
        assert!(matches!(
            command,
            crate::dashboard::Command::Sync(SyncCommand::Publish { key }) if key == "word:dhaka"
        ));
    }
}
