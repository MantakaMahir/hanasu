//! Meeting exports as Markdown, plain text, or SRT subtitles.

use super::store::{Meeting, clock, meeting_title};
use serde::Deserialize;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Format {
    Markdown,
    Text,
    Srt,
}

impl Format {
    pub fn extension(self) -> &'static str {
        match self {
            Self::Markdown => "md",
            Self::Text => "txt",
            Self::Srt => "srt",
        }
    }
}

fn date_line(meeting: &Meeting) -> String {
    let date = meeting
        .created_at
        .get(..16)
        .map(|date| format!("{} {} UTC", &date[..10], &date[11..]))
        .unwrap_or_default();
    format!("{date} · {}", clock(meeting.duration_ms))
}

pub fn render(meeting: &Meeting, format: Format) -> String {
    let title = meeting_title(meeting);
    let mut out = String::new();
    match format {
        Format::Markdown => {
            out.push_str(&format!("# {title}\n\n{}\n\n", date_line(meeting)));
            if let Some(summary) = &meeting.summary {
                out.push_str(&format!("## Summary\n\n{}\n\n", summary.trim()));
            }
            if !meeting.notes.trim().is_empty() {
                out.push_str(&format!("## My notes\n\n{}\n\n", meeting.notes.trim()));
            }
            out.push_str("## Transcript\n\n");
            for line in &meeting.lines {
                out.push_str(&format!(
                    "**[{}] {}:** {}\n\n",
                    clock(line.start_ms),
                    meeting.speaker_name(&line.speaker),
                    line.text.trim()
                ));
            }
        }
        Format::Text => {
            out.push_str(&format!("{title}\n{}\n\n", date_line(meeting)));
            if let Some(summary) = &meeting.summary {
                out.push_str(&format!("Summary\n\n{}\n\nTranscript\n\n", summary.trim()));
            }
            out.push_str(&meeting.text_for_reading());
        }
        Format::Srt => {
            for (index, line) in meeting.lines.iter().enumerate() {
                out.push_str(&format!(
                    "{}\n{} --> {}\n{}: {}\n\n",
                    index + 1,
                    srt_time(line.start_ms),
                    srt_time(line.end_ms.max(line.start_ms + 1)),
                    meeting.speaker_name(&line.speaker),
                    line.text.trim()
                ));
            }
        }
    }
    out
}

fn srt_time(ms: u64) -> String {
    format!(
        "{:02}:{:02}:{:02},{:03}",
        ms / 3_600_000,
        ms / 60_000 % 60,
        ms / 1000 % 60,
        ms % 1000
    )
}

/// A file name that every supported system accepts.
pub fn file_name(title: &str, format: Format) -> String {
    let cleaned: String = title
        .chars()
        .map(|c| {
            if c.is_control() || "<>:\"/\\|?*".contains(c) {
                ' '
            } else {
                c
            }
        })
        .collect();
    let mut name: String = cleaned
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(80)
        .collect();
    name = name.trim_matches(['.', ' ']).to_owned();
    if name.is_empty() {
        name = "Meeting".into();
    }
    format!("{name}.{}", format.extension())
}

/// The user's Downloads folder, where exports are saved.
pub fn downloads_dir() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        std::env::var_os("USERPROFILE")
            .filter(|path| !path.is_empty())
            .map(|path| PathBuf::from(path).join("Downloads"))
    }
    #[cfg(not(windows))]
    {
        dirs::download_dir().or_else(|| dirs::home_dir().map(|home| home.join("Downloads")))
    }
}

/// Saves `text` as `name` in `folder`, adding a number when the name is taken.
pub fn save(folder: &Path, name: &str, text: &str) -> Result<PathBuf, &'static str> {
    let error = "Hanasu couldn't save the export in your Downloads folder.";
    std::fs::create_dir_all(folder).map_err(|_| error)?;
    let (stem, extension) = name.rsplit_once('.').unwrap_or((name, "txt"));
    for number in 1..1000 {
        let path = if number == 1 {
            folder.join(name)
        } else {
            folder.join(format!("{stem} ({number}).{extension}"))
        };
        match std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
        {
            Ok(mut file) => {
                use std::io::Write;
                file.write_all(text.as_bytes()).map_err(|_| error)?;
                return Ok(path);
            }
            Err(failure) if failure.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(_) => return Err(error),
        }
    }
    Err(error)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::meetings::store::{Line, OTHERS, YOU};

    fn meeting() -> Meeting {
        let mut meeting = Meeting::new(1, true);
        meeting.title = "Plan: Q1/Q2?".into();
        meeting.created_at = "2026-12-16T09:05:00Z".into();
        meeting.duration_ms = 125_000;
        meeting.summary = Some("Ship it.".into());
        meeting.speakers.insert(OTHERS.into(), "Nabila".into());
        meeting.add_lines(vec![
            Line {
                start_ms: 1_500,
                end_ms: 4_000,
                speaker: YOU.into(),
                text: "Hello".into(),
            },
            Line {
                start_ms: 3_661_001,
                end_ms: 3_662_000,
                speaker: OTHERS.into(),
                text: " Hi ".into(),
            },
        ]);
        meeting
    }

    #[test]
    fn markdown_has_title_summary_and_named_speakers() {
        assert_eq!(
            render(&meeting(), Format::Markdown),
            "# Plan: Q1/Q2?\n\n2026-12-16 09:05 UTC · 2:05\n\n## Summary\n\nShip it.\n\n## Transcript\n\n**[0:01] You:** Hello\n\n**[1:01:01] Nabila:** Hi\n\n"
        );
    }

    #[test]
    fn srt_uses_subtitle_timestamps() {
        assert_eq!(
            render(&meeting(), Format::Srt),
            "1\n00:00:01,500 --> 00:00:04,000\nYou: Hello\n\n2\n01:01:01,001 --> 01:01:02,000\nNabila: Hi\n\n"
        );
    }

    #[test]
    fn text_export_reads_like_the_transcript() {
        let text = render(&meeting(), Format::Text);
        assert!(
            text.starts_with("Plan: Q1/Q2?\n2026-12-16 09:05 UTC · 2:05\n\nSummary\n\nShip it.")
        );
        assert!(text.ends_with("[0:01] You: Hello\n[1:01:01] Nabila: Hi\n"));
    }

    #[test]
    fn exports_get_safe_unique_file_names() {
        assert_eq!(file_name("Plan: Q1/Q2?", Format::Markdown), "Plan Q1 Q2.md");
        assert_eq!(file_name(" ..\u{7} ", Format::Srt), "Meeting.srt");
        let dir = tempfile::tempdir().unwrap();
        let first = save(dir.path(), "Notes.txt", "a").unwrap();
        let second = save(dir.path(), "Notes.txt", "b").unwrap();
        assert_eq!(first.file_name().unwrap(), "Notes.txt");
        assert_eq!(second.file_name().unwrap(), "Notes (2).txt");
        assert_eq!(std::fs::read_to_string(second).unwrap(), "b");
    }
}
