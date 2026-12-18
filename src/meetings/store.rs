//! Meetings on disk: one folder per meeting under `<data>/meetings/<id>/`, with
//! `meeting.json` (title, transcript, summary) and one WAV file per track.

use super::callnames::Timeline;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

pub const YOU: &str = "you";
pub const OTHERS: &str = "others";
/// Microphone lines of several people in one room are `room-1`, `room-2`, and so on.
pub const ROOM: &str = "room-";
/// Before a name that the call app showed.
const CALL: &str = "call-";
/// Deleted meetings stay in the trash this long.
const TRASH_MS: u64 = 30 * 24 * 60 * 60 * 1000;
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
    /// `you` or `others`. Once speakers are told apart, `speaker-N` for the others
    /// and `room-N` for people around one microphone. `call-` comes before a name from the call app.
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
    /// The user changed the summary by hand, so nothing overwrites it unasked.
    pub summary_edited: bool,
    /// Made from a file. Its sound is the second track.
    pub uploaded: bool,
    pub folder: Option<u64>,
    /// When it went to the trash, in milliseconds since 1970.
    pub deleted_at: Option<u64>,
    /// Who the call app showed as talking.
    #[serde(skip_serializing_if = "Timeline::is_empty")]
    pub call_names: Timeline,
    /// What the user typed before, during, or after the meeting. It guides the summary.
    pub notes: String,
    /// Microphone lines that repeat what the speakers played, kept out of the transcript.
    pub echoes: Vec<Line>,
    /// Why the meeting isn't fully transcribed, in a sentence for the user.
    pub problem: Option<String>,
    /// Something about the recording itself, such as the computer's sound being unavailable.
    pub note: Option<String>,
    /// The Markdown file this meeting was saved as in the user's meetings folder, so it
    /// keeps the same name when the title changes.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub saved_file: Option<String>,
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
            _ if key.starts_with(CALL) => key[CALL.len()..].into(),
            OTHERS if self.uploaded => "Speaker".into(),
            OTHERS => "Others".into(),
            _ => key
                .strip_prefix("speaker-")
                .or_else(|| key.strip_prefix(ROOM))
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
            .filter(|line| !from_microphone(&line.speaker))
            .map(|line| (line.start_ms, line.end_ms, words(&line.text)))
            .collect();
        let (echoes, lines): (Vec<_>, Vec<_>) = std::mem::take(&mut self.lines)
            .into_iter()
            .partition(|line| from_microphone(&line.speaker) && is_echo(line, &others));
        self.lines = lines;
        let moved = echoes.len();
        self.echoes.extend(echoes);
        moved
    }

    /// Gives the other side's lines the names the call app showed. A voice that has one name in
    /// most of its lines gets it in the rest too.
    pub fn name_callers(&mut self) {
        if self.call_names.is_empty() {
            return;
        }
        let times: Vec<(u64, u64)> = self
            .lines
            .iter()
            .map(|line| (line.start_ms, line.end_ms))
            .collect();
        let mut names = self.call_names.names(&times);
        let mut voices: BTreeMap<&str, (u64, BTreeMap<&str, u64>)> = BTreeMap::new();
        for (line, name) in self.lines.iter().zip(&mut names) {
            if from_microphone(&line.speaker) {
                *name = None;
            }
        }
        for (line, name) in self.lines.iter().zip(&names) {
            if line.speaker.starts_with("speaker-") {
                let length = line.end_ms.saturating_sub(line.start_ms);
                let (total, named) = voices.entry(&line.speaker).or_default();
                *total += length;
                if let Some(name) = name {
                    *named.entry(name).or_default() += length;
                }
            }
        }
        let known: BTreeMap<String, String> = voices
            .into_iter()
            .filter_map(|(voice, (total, named))| {
                let all: u64 = named.values().sum();
                let (name, time) = named.into_iter().max_by_key(|(_, time)| *time)?;
                (time * 2 > total && time * 5 >= all * 4).then(|| (voice.into(), name.into()))
            })
            .collect();
        for (line, name) in self.lines.iter_mut().zip(names) {
            if let Some(name) = name.or_else(|| known.get(&line.speaker).cloned()) {
                line.speaker = format!("{CALL}{name}");
            }
        }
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
            "folder": self.folder,
            "deleted_at": self.deleted_at,
            "uploaded": self.uploaded,
            "status": self.status,
            "people": self.speaker_keys().iter().map(|key| self.speaker_name(key)).collect::<Vec<_>>(),
            "problem": self.problem,
        })
    }
}

/// Whether a line with this speaker comes from the microphone track.
pub fn from_microphone(speaker: &str) -> bool {
    speaker == YOU || speaker.starts_with(ROOM)
}

/// How far apart the two tracks can be and still hold the same words.
const ECHO_SLACK_MS: u64 = 1_500;
/// Shorter replies, such as “yes, Friday works”, can repeat the other side on purpose.
const ECHO_MIN_WORDS: usize = 6;

pub fn words(text: &str) -> Vec<String> {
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

/// Reads one of the small files beside the meetings, or the default when there is none.
pub fn read_json<T: serde::de::DeserializeOwned + Default>(data_dir: &Path, file: &str) -> T {
    fs::read(root(data_dir).join(file))
        .ok()
        .and_then(|data| serde_json::from_slice(&data).ok())
        .unwrap_or_default()
}

pub fn write_json<T: Serialize + ?Sized>(
    data_dir: &Path,
    file: &str,
    value: &T,
) -> std::io::Result<()> {
    let root = root(data_dir);
    fs::create_dir_all(&root)?;
    let mut draft = tempfile::NamedTempFile::new_in(&root)?;
    serde_json::to_writer(&mut draft, value)?;
    draft.as_file().sync_all()?;
    draft.persist(root.join(file))?;
    Ok(())
}

pub fn now_ms() -> u64 {
    OffsetDateTime::now_utc().unix_timestamp_nanos() as u64 / 1_000_000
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

/// Every saved meeting that isn't in the trash, newest first.
pub fn load_all(data_dir: &Path) -> Vec<Meeting> {
    let mut meetings = read_all(data_dir);
    meetings.retain(|meeting| meeting.deleted_at.is_none());
    meetings
}

/// Meetings in the trash, newest first. Those deleted 30 days ago are removed for good.
pub fn load_trash(data_dir: &Path, now_ms: u64) -> Vec<Meeting> {
    let mut meetings = read_all(data_dir);
    meetings.retain(|meeting| match meeting.deleted_at {
        Some(at) if now_ms.saturating_sub(at) >= TRASH_MS => delete(data_dir, meeting.id).is_err(),
        at => at.is_some(),
    });
    meetings
}

fn read_all(data_dir: &Path) -> Vec<Meeting> {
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
    fn names_from_the_call_go_to_lines_and_their_voices() {
        let mut meeting = Meeting::new(1, true);
        let line = |start_ms, speaker: &str| Line {
            start_ms,
            end_ms: start_ms + 8_000,
            speaker: speaker.into(),
            text: String::new(),
        };
        meeting.add_lines(vec![
            line(0, "speaker-1"),
            line(10_000, "speaker-1"),
            line(20_000, YOU),
            line(30_000, "speaker-1"),
            line(40_000, "speaker-2"),
        ]);
        meeting.name_callers();
        assert_eq!(meeting.lines[0].speaker, "speaker-1");
        meeting.call_names = serde_json::from_value(serde_json::json!({
            "names": ["Dana Smith", "Ann Lee", "Alex Morgan"],
            "me": [2],
            "spans": [
                {"start": 0, "end": 29_000, "speaking": [0], "people": [0, 1, 2]},
                {"start": 29_000, "end": 50_000, "people": [0, 1, 2]},
            ],
        }))
        .unwrap();
        meeting.name_callers();
        let names: Vec<_> = meeting
            .lines
            .iter()
            .map(|line| meeting.speaker_name(&line.speaker))
            .collect();
        // The fourth line has no mark of its own, but it is Dana's voice.
        assert_eq!(
            names,
            ["Dana Smith", "Dana Smith", "You", "Dana Smith", "Speaker 2"]
        );
    }

    #[test]
    fn deleted_meetings_wait_in_the_trash_for_thirty_days() {
        let dir = tempfile::tempdir().unwrap();
        let day = 24 * 60 * 60 * 1000;
        for (id, deleted_at) in [(1, None), (2, Some(100 * day)), (3, Some(80 * day))] {
            let mut meeting = Meeting::new(id, true);
            meeting.deleted_at = deleted_at;
            save(dir.path(), &meeting).unwrap();
        }
        let ids = |list: Vec<Meeting>| list.iter().map(|meeting| meeting.id).collect::<Vec<_>>();
        assert_eq!(ids(load_all(dir.path())), [1]);
        assert_eq!(ids(load_trash(dir.path(), 109 * day)), [3, 2]);
        assert_eq!(ids(load_trash(dir.path(), 110 * day)), [2]);
        assert!(!folder(dir.path(), 3).exists());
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
