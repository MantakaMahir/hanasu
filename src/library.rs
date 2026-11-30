use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

const MAX_HISTORY: usize = 200;
const TYPING_WORDS_PER_MINUTE: f64 = 40.0;

#[derive(Clone, Copy, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Style {
    #[default]
    Verbatim,
    Clean,
    Casual,
    Professional,
}

impl Style {
    pub fn instructions(self) -> Option<&'static str> {
        match self {
            Self::Verbatim => None,
            Self::Clean => Some(
                "Remove filler words and fix punctuation. Keep the speaker's voice and wording.",
            ),
            Self::Casual => Some(
                "Remove fillers and fix punctuation. Keep the language conversational, natural, and close to how the speaker said it.",
            ),
            Self::Professional => Some(
                "Remove fillers and fix punctuation. Use clear sentences suitable for a work message. Don't add a greeting, signoff, or facts that weren't spoken.",
            ),
        }
    }
}

#[derive(Clone, Deserialize, Serialize)]
pub struct Snippet {
    pub trigger: String,
    pub expansion: String,
}

#[derive(Clone, Deserialize, Serialize)]
pub struct Entry {
    pub id: u64,
    pub text: String,
    pub created_at: String,
    pub audio_ms: u64,
    pub words: usize,
    pub style: Style,
}

#[derive(Clone, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct Library {
    pub history: Vec<Entry>,
    pub dictionary: Vec<String>,
    pub snippets: Vec<Snippet>,
    next_id: u64,
}

impl Library {
    pub fn load(root: &Path) -> Result<Self, &'static str> {
        match fs::read(root.join("library.json")) {
            Ok(data) => serde_json::from_slice(&data)
                .map_err(|_| "Hanasu could not read its local library."),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(_) => Err("Hanasu could not open its local library."),
        }
    }

    pub fn save(&self, root: &Path) -> Result<(), &'static str> {
        let error = "Hanasu could not save changes to its local library.";
        fs::create_dir_all(root).map_err(|_| error)?;
        let mut file = tempfile::NamedTempFile::new_in(root).map_err(|_| error)?;
        serde_json::to_writer(&mut file, self).map_err(|_| error)?;
        file.as_file().sync_all().map_err(|_| error)?;
        file.persist(root.join("library.json")).map_err(|_| error)?;
        Ok(())
    }

    pub fn record(&mut self, text: String, audio_ms: u64, style: Style) {
        self.next_id += 1;
        self.history.insert(
            0,
            Entry {
                id: self.next_id,
                words: text.split_whitespace().count(),
                text,
                created_at: OffsetDateTime::now_utc()
                    .format(&Rfc3339)
                    .unwrap_or_default(),
                audio_ms,
                style,
            },
        );
        self.history.truncate(MAX_HISTORY);
    }

    pub fn metrics(&self) -> Metrics {
        let words = self.history.iter().map(|entry| entry.words).sum::<usize>();
        let audio_ms = self.history.iter().map(|entry| entry.audio_ms).sum::<u64>();
        let minutes = audio_ms as f64 / 60_000.0;
        Metrics {
            words,
            words_per_minute: if audio_ms == 0 {
                0
            } else {
                (words as f64 / minutes).round() as usize
            },
            saved_minutes: (words as f64 / TYPING_WORDS_PER_MINUTE - minutes).max(0.0),
        }
    }

    pub fn history_rows(&self, query: &str) -> Vec<HistoryRow<'_>> {
        let query = query.trim().to_lowercase();
        self.history
            .iter()
            .filter(|entry| query.is_empty() || entry.text.to_lowercase().contains(&query))
            .map(|entry| HistoryRow {
                id: entry.id,
                preview: entry.text.chars().take(340).collect(),
                created_at: &entry.created_at,
                audio_ms: entry.audio_ms,
                words: entry.words,
                style: entry.style,
            })
            .collect()
    }
}

#[derive(Serialize)]
pub struct HistoryRow<'a> {
    id: u64,
    preview: String,
    created_at: &'a str,
    audio_ms: u64,
    words: usize,
    style: Style,
}

#[derive(Serialize)]
pub struct Metrics {
    words: usize,
    words_per_minute: usize,
    saved_minutes: f64,
}

#[cfg(windows)]
pub fn data_dir() -> Result<PathBuf, &'static str> {
    std::env::var_os("LOCALAPPDATA")
        .filter(|path| !path.is_empty())
        .map(|path| PathBuf::from(path).join("DesktopDictation"))
        .ok_or("Hanasu could not find your Windows local app data folder.")
}

#[cfg(not(windows))]
pub fn data_dir() -> Result<PathBuf, &'static str> {
    dirs::data_local_dir()
        .map(|path| path.join("Flow"))
        .ok_or("Hanasu could not find your local app data folder.")
}

pub struct SnippetResult {
    pub text: String,
    pub matched: bool,
}

pub fn apply_snippets(text: String, snippets: &[Snippet]) -> SnippetResult {
    let spoken = normalized_trigger(&text);
    match snippets
        .iter()
        .find(|snippet| normalized_trigger(&snippet.trigger) == spoken)
    {
        Some(snippet) => SnippetResult {
            text: snippet.expansion.clone(),
            matched: true,
        },
        None => SnippetResult {
            text,
            matched: false,
        },
    }
}

pub fn normalized_trigger(text: &str) -> String {
    text.trim()
        .trim_end_matches(['.', '!', '?', '।', '…', ','])
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snippets_match_a_complete_dictation_without_case_or_trailing_punctuation() {
        let snippets = [Snippet {
            trigger: "my email".into(),
            expansion: "me@example.test".into(),
        }];
        assert_eq!(
            apply_snippets("  My EMAIL!  ".into(), &snippets).text,
            "me@example.test"
        );
        assert_eq!(
            apply_snippets("Use my email.".into(), &snippets).text,
            "Use my email."
        );
    }

    #[test]
    fn saves_real_history_and_reloads_after_deletion() {
        let dir = tempfile::tempdir().unwrap();
        let mut library = Library::default();
        library.record("বাংলা and English".into(), 3000, Style::Verbatim);
        library.save(dir.path()).unwrap();
        let mut restored = Library::load(dir.path()).unwrap();
        assert_eq!(restored.history[0].text, "বাংলা and English");
        assert_eq!(restored.metrics().words_per_minute, 60);
        restored.history.clear();
        restored.save(dir.path()).unwrap();
        assert!(Library::load(dir.path()).unwrap().history.is_empty());
    }
}
