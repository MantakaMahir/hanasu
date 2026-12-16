//! Connects the sync thread in `crate::sync` to the app: what to send, and how
//! merged changes come back into the library and settings.

use super::{App, Event, Phase, Waker};
use crate::library::Snippet;
use crate::settings::{self, Settings};
use crate::sync::{self, Items, Ledger, Message, Scope, Status, SyncCommand, SyncOptions};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::mpsc::Sender;
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;
use zeroize::Zeroizing;

/// Team entries added to each dictation, at most.
const TEAM_WORDS: usize = 100;
const TEAM_SNIPPETS: usize = 200;

pub(super) struct SyncState {
    jobs: Sender<sync::Job>,
    ledger: Ledger,
    passphrase: Option<Zeroizing<String>>,
    running: bool,
    /// Run again when the current round finishes.
    again: bool,
    /// The local items as they were after the last merge, to notice changes made here.
    applied: Option<[u8; 32]>,
    publish: Vec<(String, Option<Value>)>,
    team: Items,
    status: Status,
}

impl SyncState {
    pub(super) fn new(
        data_dir: &Path,
        waker: &Waker,
        options: &SyncOptions,
    ) -> Result<Self, &'static str> {
        let waker = waker.clone();
        let jobs = sync::spawn(move |message| waker.post(Event::Sync(message)))?;
        let passphrase = options
            .encrypt
            .then(|| {
                settings::read_secret(sync::PASSPHRASE_SECRET)
                    .ok()
                    .flatten()
            })
            .flatten()
            .and_then(|saved| sync::decode_passphrase(&saved));
        Ok(Self {
            jobs,
            ledger: Ledger::load(data_dir),
            passphrase,
            running: false,
            again: false,
            applied: None,
            publish: Vec::new(),
            team: Items::new(),
            status: Status::default(),
        })
    }
}

impl App {
    fn sync_scope(&self) -> Scope {
        let options = &self.settings.sync;
        let kept: Vec<_> = self
            .library
            .history
            .iter()
            .filter(|entry| !entry.favorite)
            .collect();
        let history_floor = (kept.len() >= self.settings.advanced.history_limit)
            .then(|| {
                kept.iter()
                    .filter_map(|entry| OffsetDateTime::parse(&entry.created_at, &Rfc3339).ok())
                    .min()
            })
            .flatten();
        Scope {
            preferences: options.preferences,
            history: options.history,
            history_floor,
        }
    }

    fn sync_ready(&self) -> bool {
        (self.settings.sync.folder.is_some() || self.settings.sync.team_folder.is_some())
            && self.library_error.is_none()
            && matches!(self.phase, Phase::Idle)
    }

    fn local_fingerprint(&self, scope: &Scope) -> [u8; 32] {
        sync::fingerprint(&sync::snapshot(&self.library, &self.settings, scope))
    }

    pub(super) fn start_sync(&mut self) {
        if !self.sync_ready() {
            return;
        }
        if self.sync.running {
            self.sync.again = true;
            return;
        }
        let scope = self.sync_scope();
        let options = &self.settings.sync;
        let job = sync::Job {
            folder: options.folder.as_ref().map(PathBuf::from),
            team_folder: options.team_folder.as_ref().map(PathBuf::from),
            passphrase: self.sync.passphrase.clone().filter(|_| options.encrypt),
            ledger: self.sync.ledger.clone(),
            local: sync::snapshot(&self.library, &self.settings, &scope),
            scope,
            publish: std::mem::take(&mut self.sync.publish),
        };
        match self.sync.jobs.send(job) {
            Ok(()) => {
                self.sync.running = true;
                self.sync.again = false;
            }
            Err(failed) => {
                self.sync.publish = failed.0.publish;
                self.sync.status.problem = Some("Syncing stopped working. Restart Hanasu.");
            }
        }
    }

    /// Syncs soon after a change on this computer to anything that's synced.
    pub(super) fn sync_after_change(&mut self) {
        if !self.sync_ready() {
            return;
        }
        let changed = self.settings.sync.folder.is_some()
            && self.sync.applied != Some(self.local_fingerprint(&self.sync_scope()));
        if changed || !self.sync.publish.is_empty() {
            self.start_sync();
        }
    }

    pub(super) fn on_sync(&mut self, message: Message) {
        match message {
            Message::Due => self.start_sync(),
            Message::Done(outcome) => self.finish_sync(*outcome),
        }
    }

    fn finish_sync(&mut self, outcome: sync::Outcome) {
        self.sync.running = false;
        let sync::Outcome {
            ledger,
            items,
            team,
            status,
            local,
        } = outcome;
        let status_changed =
            serde_json::to_value(&status).ok() != serde_json::to_value(&self.sync.status).ok();
        let team_changed = team != self.sync.team;
        self.sync.status = status;
        self.sync.team = team;
        let scope = self.sync_scope();
        let mut changed = false;
        if self.sync_ready() && self.local_fingerprint(&scope) == local {
            self.sync.ledger = ledger;
            if let Some(items) = items {
                changed = self.apply_synced(&items, &scope);
            }
            self.sync.applied = Some(self.local_fingerprint(&self.sync_scope()));
        } else {
            // Something changed here meanwhile. Keep the team folder's news, and
            // merge the rest again with the change included.
            self.sync.ledger.team = ledger.team;
            self.sync.ledger.team_checked = ledger.team_checked;
            self.sync.again = true;
        }
        if let Err(error) = self.sync.ledger.save(&self.data_dir) {
            self.log(error);
        }
        if changed || status_changed || team_changed {
            self.refresh_dashboard();
        }
        if self.sync.again {
            self.start_sync();
        }
    }

    fn apply_synced(&mut self, items: &Items, scope: &Scope) -> bool {
        let mut library = self.library.clone();
        let mut settings = self.settings.clone();
        let (library_changed, settings_changed) =
            sync::apply(items, scope, &mut library, &mut settings);
        if settings_changed {
            match settings.save() {
                Ok(()) => {
                    self.settings = settings;
                    self.refresh_ready_status();
                }
                Err(error) => self.notice(error, true),
            }
        }
        if library_changed && let Err(error) = self.persist_library(library) {
            self.notice(error, true);
        }
        library_changed || settings_changed
    }

    fn save_sync_options(
        &mut self,
        edit: impl FnOnce(&mut SyncOptions),
    ) -> Result<(), &'static str> {
        let mut settings: Settings = self.settings.clone();
        edit(&mut settings.sync);
        settings.save()?;
        self.settings = settings;
        Ok(())
    }

    /// Team entries this computer published, which it may also remove.
    fn published_here(&self) -> impl Iterator<Item = &String> {
        let device = &self.sync.ledger.device;
        self.sync
            .ledger
            .team
            .iter()
            .filter(move |(key, record)| &record.by == device && self.sync.team.contains_key(*key))
            .map(|(key, _)| key)
    }

    /// Your own dictionary word or snippet with this key, as it's published.
    fn publishable(&self, key: &str) -> Option<Value> {
        if let Some(word) = self
            .library
            .dictionary
            .iter()
            .find(|word| sync::word_key(word) == key)
        {
            return Some(json!(word));
        }
        self.library
            .snippets
            .iter()
            .find(|snippet| sync::snippet_key(&snippet.trigger) == key)
            .map(|snippet| json!(snippet))
    }

    pub(super) fn sync_command(&mut self, command: SyncCommand) -> Result<(), &'static str> {
        match command {
            SyncCommand::ChooseFolder | SyncCommand::ChooseTeamFolder => {
                let team = matches!(command, SyncCommand::ChooseTeamFolder);
                let title = if team {
                    "Choose the folder your team shares"
                } else {
                    "Choose a folder to sync through"
                };
                let Some(folder) = self.dashboard.pick_folder(title)? else {
                    return Ok(());
                };
                let folder = folder
                    .to_str()
                    .ok_or("Hanasu can't use a folder with this name. Choose another folder.")?
                    .to_owned();
                if team {
                    if self.settings.sync.team_folder.as_deref() != Some(folder.as_str()) {
                        // Entries from an earlier team stay out of the new one.
                        self.sync.ledger.team.clear();
                        self.sync.ledger.team_checked = None;
                        self.sync.team.clear();
                    }
                    self.save_sync_options(|options| options.team_folder = Some(folder))?;
                    self.notice("Team folder connected.", false);
                } else {
                    self.save_sync_options(|options| options.folder = Some(folder))?;
                    self.notice(
                        "Sync is on. Choose the same folder on your other computers.",
                        false,
                    );
                }
                self.start_sync();
            }
            SyncCommand::StopSync => {
                self.save_sync_options(|options| options.folder = None)?;
                self.sync.status.problem = None;
                self.sync.status.computers = 0;
                self.notice("Sync is off. Everything stays on this computer.", false);
            }
            SyncCommand::LeaveTeam => {
                self.save_sync_options(|options| options.team_folder = None)?;
                self.sync.ledger.team.clear();
                self.sync.ledger.team_checked = None;
                self.sync.team.clear();
                self.sync.status.team_problem = None;
                self.sync.status.team_checked = None;
                if let Err(error) = self.sync.ledger.save(&self.data_dir) {
                    self.log(error);
                }
                self.notice("Team entries removed from this computer.", false);
            }
            SyncCommand::SetPassphrase { passphrase } => {
                let passphrase = Zeroizing::new(passphrase);
                if passphrase.is_empty() {
                    settings::remove_secret(sync::PASSPHRASE_SECRET)?;
                    self.sync.passphrase = None;
                    self.save_sync_options(|options| options.encrypt = false)?;
                    self.notice("Sync files are no longer encrypted.", false);
                } else {
                    sync::valid_passphrase(&passphrase)?;
                    settings::save_secret(
                        sync::PASSPHRASE_SECRET,
                        &sync::encode_passphrase(&passphrase),
                    )?;
                    self.sync.passphrase = Some(passphrase);
                    self.save_sync_options(|options| options.encrypt = true)?;
                    self.notice(
                        "Passphrase saved. Hanasu encrypts everything it writes to the sync folder.",
                        false,
                    );
                }
                self.start_sync();
            }
            SyncCommand::SaveOptions {
                preferences,
                history,
            } => {
                self.save_sync_options(|options| {
                    options.preferences = preferences;
                    options.history = history;
                })?;
                self.start_sync();
            }
            SyncCommand::SyncNow => {
                if self.settings.sync.folder.is_none() && self.settings.sync.team_folder.is_none() {
                    return Err("Choose a sync folder first.");
                }
                if !matches!(self.phase, Phase::Idle) {
                    return Err("Wait for the current dictation to finish, then sync.");
                }
                self.start_sync();
            }
            SyncCommand::Publish { key } => {
                if self.settings.sync.team_folder.is_none() {
                    return Err("Choose a team folder first.");
                }
                let value = self
                    .publishable(&key)
                    .ok_or("That entry is no longer in your dictionary or snippets.")?;
                self.sync.publish.push((key, Some(value)));
                self.start_sync();
                self.notice("Publishing to your team folder…", false);
            }
            SyncCommand::Unpublish { key } => {
                if self.settings.sync.team_folder.is_none() {
                    return Err("Choose a team folder first.");
                }
                if !self.published_here().any(|published| published == &key) {
                    return Err("You can only remove entries you published from this computer.");
                }
                self.sync.publish.push((key, None));
                self.start_sync();
                self.notice("Removing the entry from your team folder…", false);
            }
        }
        self.refresh_dashboard();
        Ok(())
    }

    pub(super) fn sync_view(&self) -> Value {
        let options = &self.settings.sync;
        json!({
            "folder": options.folder,
            "encrypted": options.encrypt && self.sync.passphrase.is_some(),
            "passphrase_missing": options.encrypt && self.sync.passphrase.is_none(),
            "preferences": options.preferences,
            "history": options.history,
            "team_folder": options.team_folder,
            "running": self.sync.running,
            "status": self.sync.status,
            "team": self.sync.team,
            "team_own": self.published_here().collect::<Vec<_>>(),
            "dictionary_keys": self.library.dictionary.iter().map(|word| sync::word_key(word)).collect::<Vec<_>>(),
            "snippet_keys": self.library.snippets.iter().map(|snippet| sync::snippet_key(&snippet.trigger)).collect::<Vec<_>>(),
        })
    }

    /// Adds the team's words and snippets after your own. Yours win when both have one.
    pub(super) fn add_team_entries(
        &self,
        dictionary: &mut Vec<String>,
        snippets: &mut Vec<Snippet>,
    ) {
        let mut words = 0;
        let mut added = 0;
        for (key, value) in &self.sync.team {
            if key.starts_with("word:") {
                if let Some(word) = value.as_str().filter(|word| {
                    word.chars().count() <= 100
                        && !dictionary.iter().any(|own| sync::word_key(own) == *key)
                }) && words < TEAM_WORDS
                {
                    dictionary.push(word.trim().to_owned());
                    words += 1;
                }
            } else if key.starts_with("snippet:")
                && let Ok(snippet) = serde_json::from_value::<Snippet>(value.clone())
                && snippet.expansion.chars().count() <= 2000
                && !snippets
                    .iter()
                    .any(|own| sync::snippet_key(&own.trigger) == *key)
                && added < TEAM_SNIPPETS
            {
                snippets.push(snippet);
                added += 1;
            }
        }
    }
}
