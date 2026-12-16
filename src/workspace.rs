//! Notes and file transcripts: the dashboard commands for them, and their text exports.

use crate::media::Segment;
use crate::notes::FileDestination;
use serde::Deserialize;
use std::fmt::Write;
use std::path::PathBuf;

/// Dashboard commands for Notes and file transcription. `dashboard::Command` falls back to
/// these, so their `type` names must not match one of its own.
#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Command {
    ListNotes {
        #[serde(default)]
        query: String,
    },
    OpenNote {
        id: u64,
    },
    NewNote,
    /// Note text arrives in parts, because one dashboard message holds at most 16 KB.
    SaveNote {
        id: u64,
        revision: u64,
        part: u32,
        parts: u32,
        text: String,
    },
    PinNote {
        id: u64,
    },
    DeleteNote {
        id: u64,
    },
    ExportNote {
        id: u64,
        format: Format,
    },
    ExportEntry {
        id: u64,
        format: Format,
    },
    /// The note editor gained or lost focus.
    NoteFocus {
        active: bool,
    },
    /// The microphone button in the note editor.
    DictateNote,
    SaveNotesShortcut {
        shortcut: String,
    },
    CancelFile {
        id: u64,
    },
    RemoveFile {
        id: u64,
    },
    ClearFiles,
    SetFileDestination {
        destination: FileDestination,
    },
    /// Files dropped on the window; never sent by the page.
    #[serde(skip)]
    DropFiles(Vec<PathBuf>),
}

#[derive(Clone, Copy, Deserialize, PartialEq, Eq, Debug)]
#[serde(rename_all = "snake_case")]
pub enum Format {
    Txt,
    Md,
    Srt,
}

impl Format {
    pub fn extension(self) -> &'static str {
        match self {
            Self::Txt => "txt",
            Self::Md => "md",
            Self::Srt => "srt",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Txt => "Plain text",
            Self::Md => "Markdown",
            Self::Srt => "SubRip subtitles",
        }
    }
}

/// `01:02:03`, the marker that starts each chunk of a file transcript.
pub fn timestamp(ms: u64) -> String {
    let seconds = ms / 1000;
    format!(
        "{:02}:{:02}:{:02}",
        seconds / 3600,
        seconds / 60 % 60,
        seconds % 60
    )
}

/// The transcript as text, each chunk on its own paragraph after its start time.
pub fn transcript_text(segments: &[Segment]) -> String {
    segments
        .iter()
        .map(|segment| format!("[{}] {}", timestamp(segment.start_ms), segment.text.trim()))
        .collect::<Vec<_>>()
        .join("\n\n")
}

/// Renders note or History text for export. `markdown` says whether the text is a note.
pub fn export(text: &str, audio_ms: u64, format: Format, markdown: bool) -> String {
    let mut output = match format {
        Format::Md => text.trim_end().to_owned(),
        Format::Txt if markdown => plain(text),
        Format::Txt => text.trim_end().to_owned(),
        Format::Srt => srt(text, audio_ms),
    };
    output.push('\n');
    output
}

/// Removes the Markdown marks a plain text reader would see as noise.
pub fn plain(markdown: &str) -> String {
    markdown
        .lines()
        .map(|line| {
            let trimmed = line.trim_start();
            let heading = trimmed.trim_start_matches('#');
            let line = if heading.len() < trimmed.len()
                && (heading.is_empty() || heading.starts_with(' '))
            {
                heading.trim_start()
            } else {
                line
            };
            line.replace("**", "").replace("__", "")
        })
        .collect::<Vec<_>>()
        .join("\n")
        .trim_end()
        .to_owned()
}

fn parse_marker(line: &str) -> Option<(u64, &str)> {
    let rest = line.trim_start().strip_prefix('[')?;
    let (time, text) = rest.split_once(']')?;
    let parts: Vec<&str> = time.split(':').collect();
    if parts.len() != 3
        || parts
            .iter()
            .any(|part| part.is_empty() || !part.bytes().all(|b| b.is_ascii_digit()))
    {
        return None;
    }
    let [hours, minutes, seconds] =
        [parts[0], parts[1], parts[2]].map(|part| part.parse::<u64>().ok());
    let (hours, minutes, seconds) = (hours?, minutes?, seconds?);
    if minutes >= 60 || seconds >= 60 || parts[1].len() != 2 || parts[2].len() != 2 {
        return None;
    }
    Some(((hours * 3600 + minutes * 60 + seconds) * 1000, text.trim()))
}

/// Splits text at its timestamp markers into (start, end, text) sections.
fn sections(text: &str, audio_ms: u64) -> Vec<(u64, u64, String)> {
    let mut sections: Vec<(u64, String)> = Vec::new();
    for line in text.lines() {
        if let Some((start, rest)) = parse_marker(line) {
            sections.push((start, rest.to_owned()));
        } else if let Some((_, current)) = sections.last_mut()
            && !line.trim().is_empty()
        {
            if !current.is_empty() {
                current.push(' ');
            }
            current.push_str(line.trim());
        }
    }
    if sections.is_empty() {
        let text = plain(text).split_whitespace().collect::<Vec<_>>().join(" ");
        sections.push((0, text));
    }
    let mut result = Vec::new();
    for (index, (start, text)) in sections.iter().enumerate() {
        let estimate = start + (text.split_whitespace().count() as u64 * 400).max(1000);
        let end = sections
            .get(index + 1)
            .map(|(next, _)| *next)
            .or((audio_ms > *start).then_some(audio_ms))
            .unwrap_or(estimate);
        if !text.trim().is_empty() && end > *start {
            result.push((*start, end, plain(text)));
        }
    }
    result
}

/// Breaks text into subtitle-sized pieces, at sentence ends where possible.
fn captions(text: &str) -> Vec<String> {
    const LIMIT: usize = 84;
    let mut sentences = Vec::new();
    let mut current = String::new();
    for word in text.split_whitespace() {
        if !current.is_empty() {
            current.push(' ');
        }
        current.push_str(word);
        if word.ends_with(['.', '!', '?', '।', '…']) {
            sentences.push(std::mem::take(&mut current));
        }
    }
    if !current.is_empty() {
        sentences.push(current);
    }
    let mut captions = Vec::new();
    for sentence in sentences {
        let mut line = String::new();
        for word in sentence.split(' ') {
            if !line.is_empty() && line.chars().count() + 1 + word.chars().count() > LIMIT {
                captions.push(std::mem::take(&mut line));
            }
            if !line.is_empty() {
                line.push(' ');
            }
            line.push_str(word);
        }
        if !line.is_empty() {
            captions.push(line);
        }
    }
    captions
}

/// Puts a long caption on two lines, broken at the space nearest the middle.
fn two_lines(caption: &str) -> String {
    let length = caption.chars().count();
    if length <= 42 {
        return caption.to_owned();
    }
    let middle = length / 2;
    let split = caption
        .char_indices()
        .filter(|(_, character)| *character == ' ')
        .min_by_key(|(index, _)| caption[..*index].chars().count().abs_diff(middle))
        .map(|(index, _)| index);
    match split {
        Some(index) => format!("{}\n{}", &caption[..index], &caption[index + 1..]),
        None => caption.to_owned(),
    }
}

fn srt_time(ms: u64) -> String {
    format!("{},{:03}", timestamp(ms), ms % 1000)
}

/// SubRip subtitles. Times inside a chunk are shared out by the length of each caption,
/// since providers return one block of text per chunk.
pub fn srt(text: &str, audio_ms: u64) -> String {
    let mut output = String::new();
    let mut number = 0;
    for (start, end, text) in sections(text, audio_ms) {
        let captions = captions(&text);
        let total: usize = captions
            .iter()
            .map(|caption| caption.chars().count().max(1))
            .sum();
        let span = end - start;
        let mut used = 0;
        for caption in captions {
            let from = start + span * used as u64 / total as u64;
            used += caption.chars().count().max(1);
            let to = start + span * used as u64 / total as u64;
            number += 1;
            let _ = write!(
                output,
                "{number}\n{} --> {}\n{}\n\n",
                srt_time(from),
                srt_time(to.max(from + 1)),
                two_lines(&caption)
            );
        }
    }
    output.trim_end().to_owned()
}

/// A file name made from a note title, without characters that file systems refuse.
pub fn file_name(title: &str, fallback: &str, format: Format) -> String {
    let cleaned: String = title
        .chars()
        .map(|character| {
            if character.is_control() || r#"<>:"/\|?*"#.contains(character) {
                ' '
            } else {
                character
            }
        })
        .collect();
    let mut name = cleaned
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .trim_matches('.')
        .chars()
        .take(80)
        .collect::<String>();
    if name.trim().is_empty() {
        name = fallback.into();
    }
    format!("{}.{}", name.trim(), format.extension())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn timestamps_count_hours_minutes_and_seconds() {
        assert_eq!(timestamp(0), "00:00:00");
        assert_eq!(timestamp(61_999), "00:01:01");
        assert_eq!(timestamp(7_384_000), "02:03:04");
        assert_eq!(srt_time(3_723_045), "01:02:03,045");
    }

    #[test]
    fn transcript_marks_each_chunk() {
        let segments = [
            Segment {
                start_ms: 0,
                text: "Hello there.".into(),
            },
            Segment {
                start_ms: 83_500,
                text: " বাংলা and English ".into(),
            },
        ];
        assert_eq!(
            transcript_text(&segments),
            "[00:00:00] Hello there.\n\n[00:01:23] বাংলা and English"
        );
    }

    #[test]
    fn subtitles_follow_markers_and_end_at_the_audio_length() {
        let text = "# Interview\n\n[00:00:00] First sentence. Second one!\n\n[00:01:00] Later part\ncontinues here.";
        let subtitles = srt(text, 90_000);
        assert_eq!(
            subtitles,
            "1\n00:00:00,000 --> 00:00:34,615\nFirst sentence.\n\n\
             2\n00:00:34,615 --> 00:01:00,000\nSecond one!\n\n\
             3\n00:01:00,000 --> 00:01:30,000\nLater part continues here."
        );
    }

    #[test]
    fn text_without_markers_is_one_section() {
        let subtitles = srt("Just a short note", 0);
        assert_eq!(
            subtitles,
            "1\n00:00:00,000 --> 00:00:01,600\nJust a short note"
        );
    }

    #[test]
    fn long_captions_split_into_two_lines_under_the_limit() {
        let text = "word ".repeat(60);
        for caption in captions(&text) {
            assert!(caption.chars().count() <= 84);
            for line in two_lines(&caption).lines() {
                assert!(line.chars().count() <= 44, "{line}");
            }
        }
    }

    #[test]
    fn markers_need_two_digit_minutes_and_seconds() {
        assert_eq!(parse_marker("[1:02:03] hi"), Some((3_723_000, "hi")));
        assert_eq!(parse_marker("[00:61:00] no"), None);
        assert_eq!(parse_marker("[link](url)"), None);
        assert_eq!(parse_marker("[0:1:2] no"), None);
    }

    #[test]
    fn plain_text_drops_headings_and_bold() {
        assert_eq!(
            plain("# Title\n\n**Bold** and #hashtag\n- item"),
            "Title\n\nBold and #hashtag\n- item"
        );
        assert_eq!(export("# Title", 0, Format::Md, true), "# Title\n");
        assert_eq!(export("# Title", 0, Format::Txt, true), "Title\n");
    }

    #[test]
    fn file_names_avoid_reserved_characters() {
        assert_eq!(file_name("Plan: a/b?", "Note", Format::Md), "Plan a b.md");
        assert_eq!(file_name("  ", "Note", Format::Srt), "Note.srt");
    }

    #[test]
    fn commands_have_their_own_names() {
        let command: Command = serde_json::from_str(
            r#"{"type":"save_note","id":3,"revision":1,"part":0,"parts":1,"text":"hi"}"#,
        )
        .unwrap();
        assert!(matches!(command, Command::SaveNote { id: 3, .. }));
        assert!(serde_json::from_str::<Command>(r#"{"type":"drop_files"}"#).is_err());
    }
}
