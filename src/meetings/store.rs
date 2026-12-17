//! Meetings on disk: one folder per meeting under `<data>/meetings/<id>/`, with
//! `meeting.json` (title, transcript, summary) and one WAV file per track.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

pub const YOU: &str = "you";
pub const OTHERS: &str = "others";
const SAVE_ERROR: &str = "Hanasu couldn't save the meeting on this computer.";

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    #[default]
    Recording,
    Transcribing,
    Ready,
    /// Part of the audio isn't transcribed, because of `problem` or because Hanasu closed.
    Incomplete,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq)]
pub struct Line {
    pub start_ms: u64,
    pub end_ms: u64,
    /// `you`, `others`, or `speaker-N` once remote speakers are told apart.
    pub speaker: String,
    pub text: String,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct Meeting {
    pub id: u64,
    pub title: String,
    pub created_at: String,
    pub duration_ms: u64,
    pub status: Status,
    /// Whether the computer's sound was recorded as its own track.
    pub system_audio: bool,
    /// How far each track has been transcribed, in milliseconds.
    pub transcribed_ms: [u64; 2],
    pub lines: Vec<Line>,
    /// Names the user gave to speakers, by speaker key.
    pub speakers: BTreeMap<String, String>,
    pub summary: Option<String>,
    /// What the user typed before, during, or after the meeting. It guides the summary.
    pub notes: String,
    /// Microphone lines that repeat what the speakers played, kept out of the transcript.
    pub echoes: Vec<Line>,
    /// Why the meeting isn't fully transcribed, in a sentence for the user.
    pub problem: Option<String>,
    /// Something about the recording itself, such as the computer's sound being unavailable.
    pub note: Option<String>,
}

impl Meeting {
    pub fn new(id: u64, system_audio: bool) -> Self {
        let now = OffsetDateTime::now_utc();
        Self {
            id,
            title: String::new(),
            created_at: now.format(&Rfc3339).unwrap_or_default(),
            system_audio,
            ..Self::default()
        }
    }

    pub fn speaker_name(&self, key: &str) -> String {
        if let Some(name) = self
            .speakers
            .get(key)
            .filter(|name| !name.trim().is_empty())
        {
            return name.clone();
        }
        match key {
            YOU => "You".into(),
            OTHERS => "Others".into(),
            _ => key
                .strip_prefix("speaker-")
                .and_then(|number| number.parse::<u32>().ok())
                .map_or_else(|| "Speaker".into(), |number| format!("Speaker {number}")),
        }
    }

    /// Every speaker that appears in the transcript, in order of first appearance.
    pub fn speaker_keys(&self) -> Vec<String> {
        let mut keys: Vec<String> = Vec::new();
        for line in &self.lines {
            if !keys.contains(&line.speaker) {
                keys.push(line.speaker.clone());
            }
        }
        keys
    }

    /// Adds lines in time order. Lines from the two tracks arrive separately.
    pub fn add_lines(&mut self, lines: Vec<Line>) {
        self.lines.extend(lines);
        self.lines
            .sort_by(|a, b| a.start_ms.cmp(&b.start_ms).then(a.end_ms.cmp(&b.end_ms)));
    }

    /// Moves microphone lines that only repeat the computer's sound out of the transcript.
    /// Without headphones the microphone hears the other people too, so their words land on
    /// both tracks. Returns how many lines moved.
    pub fn hide_echoes(&mut self) -> usize {
        let others: Vec<(u64, u64, Vec<String>)> = self
            .lines
            .iter()
            .filter(|line| line.speaker != YOU)
            .map(|line| (line.start_ms, line.end_ms, words(&line.text)))
            .collect();
        let (echoes, lines): (Vec<_>, Vec<_>) = std::mem::take(&mut self.lines)
            .into_iter()
            .partition(|line| line.speaker == YOU && is_echo(line, &others));
        self.lines = lines;
        let moved = echoes.len();
        self.echoes.extend(echoes);
        moved
    }

    /// Puts every hidden line back.
    pub fn show_echoes(&mut self) {
        let echoes = std::mem::take(&mut self.echoes);
        self.add_lines(echoes);
    }

    pub fn text_for_reading(&self) -> String {
        let mut text = String::new();
        for line in &self.lines {
            text.push_str(&format!(
                "[{}] {}: {}\n",
                clock(line.start_ms),
                self.speaker_name(&line.speaker),
                line.text.trim()
            ));
        }
        text
    }

    pub fn summary_row(&self) -> serde_json::Value {
        serde_json::json!({
            "id": self.id,
            "title": self.title,
            "created_at": self.created_at,
            "duration_ms": self.duration_ms,
            "status": self.status,
            "lines": self.lines.len(),
            "has_summary": self.summary.is_some(),
            "preview": self.summary.as_deref().and_then(preview),
            "problem": self.problem,
        })
    }
}

/// How far apart the two tracks can be and still hold the same words.
const ECHO_SLACK_MS: u64 = 1_500;
/// Shorter replies, such as “yes, Friday works”, can repeat the other side on purpose.
const ECHO_MIN_WORDS: usize = 6;

fn words(text: &str) -> Vec<String> {
    text.split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_lowercase)
        .collect()
}

/// Whether at least four in five words of `line` were said on the other track at that moment.
fn is_echo(line: &Line, others: &[(u64, u64, Vec<String>)]) -> bool {
    let mine = words(&line.text);
    if mine.len() < ECHO_MIN_WORDS {
        return false;
    }
    let mut heard: BTreeMap<&str, usize> = BTreeMap::new();
    for (start, end, words) in others {
        if *start <= line.end_ms + ECHO_SLACK_MS && line.start_ms <= end + ECHO_SLACK_MS {
            for word in words {
                *heard.entry(word).or_default() += 1;
            }
        }
    }
    let shared = mine
        .iter()
        .filter(|word| match heard.get_mut(word.as_str()) {
            Some(left) if *left > 0 => {
                *left -= 1;
                true
            }
            _ => false,
        })
        .count();
    shared * 5 >= mine.len() * 4
}

/// The first point of a summary, for the list of meetings.
fn preview(summary: &str) -> Option<String> {
    summary
        .lines()
        .map(str::trim)
        .filter(|line| !line.starts_with('#'))
        .map(|line| line.trim_start_matches(['-', '*', ' ']).replace("**", ""))
        .find(|line| !line.is_empty())
        .map(|line| line.chars().take(160).collect())
}

/// `m:ss`, or `h:mm:ss` past an hour.
pub fn clock(ms: u64) -> String {
    let seconds = ms / 1000;
    let (hours, minutes, seconds) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    if hours > 0 {
        format!("{hours}:{minutes:02}:{seconds:02}")
    } else {
        format!("{minutes}:{seconds:02}")
    }
}

pub fn root(data_dir: &Path) -> PathBuf {
    data_dir.join("meetings")
}

pub fn folder(data_dir: &Path, id: u64) -> PathBuf {
    root(data_dir).join(id.to_string())
}

pub fn track(data_dir: &Path, id: u64, index: usize) -> PathBuf {
    folder(data_dir, id).join(if index == 0 { "you.wav" } else { "others.wav" })
}

pub fn save(data_dir: &Path, meeting: &Meeting) -> Result<(), &'static str> {
    let folder = folder(data_dir, meeting.id);
    fs::create_dir_all(&folder).map_err(|_| SAVE_ERROR)?;
    let mut file = tempfile::NamedTempFile::new_in(&folder).map_err(|_| SAVE_ERROR)?;
    serde_json::to_writer(&mut file, meeting).map_err(|_| SAVE_ERROR)?;
    file.as_file().sync_all().map_err(|_| SAVE_ERROR)?;
    file.persist(folder.join("meeting.json"))
        .map_err(|_| SAVE_ERROR)?;
    Ok(())
}

pub fn load(data_dir: &Path, id: u64) -> Option<Meeting> {
    let data = fs::read(folder(data_dir, id).join("meeting.json")).ok()?;
    serde_json::from_slice::<Meeting>(&data)
        .ok()
        .filter(|meeting| meeting.id == id)
}

/// Every saved meeting, newest first.
pub fn load_all(data_dir: &Path) -> Vec<Meeting> {
    let mut meetings: Vec<Meeting> = fs::read_dir(root(data_dir))
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| entry.file_name().to_str()?.parse::<u64>().ok())
        .filter_map(|id| load(data_dir, id))
        .collect();
    meetings.sort_by_key(|meeting| std::cmp::Reverse(meeting.id));
    meetings
}

pub fn delete(data_dir: &Path, id: u64) -> Result<(), &'static str> {
    match fs::remove_dir_all(folder(data_dir, id)) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(_) => Err(
            "Hanasu couldn't delete every file of this meeting. Close apps that use it and try again.",
        ),
    }
}

/// A title from the start time. The dashboard shows untitled meetings in local time.
pub fn default_title(created_at: &str) -> String {
    let Ok(time) = OffsetDateTime::parse(created_at, &Rfc3339) else {
        return "Meeting".into();
    };
    format!(
        "Meeting on {}-{:02}-{:02} at {:02}:{:02} UTC",
        time.year(),
        u8::from(time.month()),
        time.day(),
        time.hour(),
        time.minute()
    )
}

#[derive(Serialize)]
pub struct Hit {
    pub id: u64,
    pub title: String,
    pub created_at: String,
    pub start_ms: u64,
    pub speaker: String,
    pub text: String,
}

/// Lines, titles, and summaries that contain every word of `query`, ignoring case.
pub fn search(meetings: &[Meeting], query: &str, limit: usize) -> Vec<Hit> {
    let words: Vec<String> = query
        .split_whitespace()
        .map(str::to_lowercase)
        .take(12)
        .collect();
    let matches = |text: &str| {
        let text = text.to_lowercase();
        words.iter().all(|word| text.contains(word.as_str()))
    };
    let mut hits = Vec::new();
    if words.is_empty() {
        return hits;
    }
    for meeting in meetings {
        let title = meeting_title(meeting);
        let hit = |start_ms: u64, speaker: String, text: &str| Hit {
            id: meeting.id,
            title: title.clone(),
            created_at: meeting.created_at.clone(),
            start_ms,
            speaker,
            text: text.chars().take(400).collect(),
        };
        if matches(&title) {
            hits.push(hit(0, String::new(), ""));
        }
        if let Some(summary) = meeting
            .summary
            .as_deref()
            .filter(|summary| matches(summary))
        {
            hits.push(hit(0, "Summary".into(), summary));
        }
        if matches(&meeting.notes) {
            hits.push(hit(0, "My notes".into(), &meeting.notes));
        }
        for line in &meeting.lines {
            if matches(&line.text) {
                hits.push(hit(
                    line.start_ms,
                    meeting.speaker_name(&line.speaker),
                    &line.text,
                ));
            }
        }
        if hits.len() >= limit {
            hits.truncate(limit);
            break;
        }
    }
    hits
}

pub fn meeting_title(meeting: &Meeting) -> String {
    if meeting.title.trim().is_empty() {
        default_title(&meeting.created_at)
    } else {
        meeting.title.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(start_ms: u64, speaker: &str, text: &str) -> Line {
        Line {
            start_ms,
            end_ms: start_ms + 1000,
            speaker: speaker.into(),
            text: text.into(),
        }
    }

    #[test]
    fn meetings_round_trip_and_list_newest_first() {
        let dir = tempfile::tempdir().unwrap();
        let mut first = Meeting::new(10, true);
        first.add_lines(vec![line(5_000, OTHERS, "Budget is approved")]);
        first.add_lines(vec![line(1_000, YOU, "Let's start")]);
        save(dir.path(), &first).unwrap();
        save(dir.path(), &Meeting::new(20, false)).unwrap();
        std::fs::create_dir_all(root(dir.path()).join("exports")).unwrap();

        let all = load_all(dir.path());
        assert_eq!(
            all.iter().map(|meeting| meeting.id).collect::<Vec<_>>(),
            [20, 10]
        );
        assert_eq!(all[1].lines[0].text, "Let's start");
        assert_eq!(all[1].speaker_keys(), [YOU, OTHERS]);

        delete(dir.path(), 10).unwrap();
        delete(dir.path(), 10).unwrap();
        assert_eq!(load_all(dir.path()).len(), 1);
    }

    #[test]
    fn microphone_lines_that_repeat_the_call_are_hidden_and_can_come_back() {
        let mut meeting = Meeting::new(1, true);
        let said = "We should ship the new build on Friday morning";
        meeting.add_lines(vec![
            line(1_000, OTHERS, said),
            line(1_400, YOU, "we should ship the new build on friday"),
            line(1_500, YOU, "Friday morning"),
            line(60_000, YOU, said),
            line(1_600, YOU, "I will write the notes and send them to Nabila"),
        ]);
        assert_eq!(meeting.hide_echoes(), 1);
        assert_eq!(meeting.lines.len(), 4);
        assert_eq!(meeting.hide_echoes(), 0);
        meeting.show_echoes();
        assert_eq!((meeting.lines.len(), meeting.echoes.len()), (5, 0));
        assert_eq!(meeting.lines[1].start_ms, 1_400);
    }

    #[test]
    fn the_list_previews_the_first_point_of_a_summary() {
        assert_eq!(
            preview("## Launch\n\n- **Decided:** ship Friday\n- More").as_deref(),
            Some("Decided: ship Friday")
        );
        assert_eq!(preview("## Launch\n"), None);
    }

    #[test]
    fn speakers_have_default_names_until_renamed() {
        let mut meeting = Meeting::new(1, true);
        assert_eq!(meeting.speaker_name(YOU), "You");
        assert_eq!(meeting.speaker_name(OTHERS), "Others");
        assert_eq!(meeting.speaker_name("speaker-2"), "Speaker 2");
        meeting.speakers.insert("speaker-2".into(), "Nabila".into());
        meeting.speakers.insert(YOU.into(), "  ".into());
        assert_eq!(meeting.speaker_name("speaker-2"), "Nabila");
        assert_eq!(meeting.speaker_name(YOU), "You");
    }

    #[test]
    fn search_needs_every_word_and_ignores_case() {
        let mut meeting = Meeting::new(1, true);
        meeting.title = "Weekly sync".into();
        meeting.summary = Some("Decided to ship on Friday.".into());
        meeting.add_lines(vec![
            line(61_000, OTHERS, "The BUDGET for March is approved"),
            line(70_000, YOU, "budget later"),
        ]);
        let hits = search(&[meeting.clone()], "march budget", 10);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].start_ms, 61_000);
        assert_eq!(hits[0].speaker, "Others");
        assert_eq!(search(&[meeting.clone()], "weekly", 10)[0].text, "");
        assert_eq!(
            search(&[meeting.clone()], "friday", 10)[0].speaker,
            "Summary"
        );
        assert_eq!(search(&[meeting.clone()], "budget", 1).len(), 1);
        assert!(search(&[meeting], "   ", 10).is_empty());
    }

    #[test]
    fn transcript_text_has_times_and_names() {
        let mut meeting = Meeting::new(1, true);
        meeting.add_lines(vec![line(3_725_000, YOU, " Hello ")]);
        assert_eq!(meeting.text_for_reading(), "[1:02:05] You: Hello\n");
        assert_eq!(clock(65_000), "1:05");
        assert_eq!(
            default_title("2026-12-16T09:05:00Z"),
            "Meeting on 2026-12-16 at 09:05 UTC"
        );
    }
}
