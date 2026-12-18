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

pub const FOLDER_NEEDS_PRO: &str = "Saving meetings to a folder is part of Hanasu Pro.";

/// The folder meetings are saved to, while Hanasu Pro is active.
pub fn save_folder(folder: Option<&str>, pro: bool) -> Option<PathBuf> {
    folder
        .filter(|folder| pro && !folder.is_empty())
        .map(PathBuf::from)
}

/// `<YYYY-MM-DD> <title>.md`, for a meeting saved in the user's folder.
pub fn folder_file_name(meeting: &Meeting) -> String {
    let date = meeting.created_at.get(..10).unwrap_or_default();
    file_name(
        &format!("{date} {}", meeting_title(meeting)),
        Format::Markdown,
    )
}

/// Writes a meeting as Markdown in the user's folder, replacing the file it wrote there
/// before. Returns the file name to remember for next time.
pub fn save_to_folder(folder: &Path, meeting: &Meeting) -> Result<String, &'static str> {
    let error = "Hanasu couldn't save the meeting in your meetings folder. It's still here in Hanasu.";
    if !folder.is_dir() {
        return Err(
            "Hanasu couldn't find your meetings folder. Choose it again in Meeting options.",
        );
    }
    let name = match &meeting.saved_file {
        Some(name) if is_plain_name(name) => name.clone(),
        _ => free_name(folder, &folder_file_name(meeting)),
    };
    // Written beside it first, so a sync app never picks up half a file.
    let partial = folder.join(format!(".{name}.partial"));
    std::fs::write(&partial, render(meeting, Format::Markdown)).map_err(|_| error)?;
    std::fs::rename(&partial, folder.join(&name)).map_err(|_| {
        let _ = std::fs::remove_file(&partial);
        error
    })?;
    Ok(name)
}

/// A name that stays inside the folder.
fn is_plain_name(name: &str) -> bool {
    name.ends_with(".md") && !name.starts_with('.') && !name.contains(['/', '\\', ':'])
}

/// `name`, or `name (2)` and so on when another meeting has that file already.
fn free_name(folder: &Path, name: &str) -> String {
    let stem = name.strip_suffix(".md").unwrap_or(name);
    (1..1000)
        .map(|number| {
            if number == 1 {
                name.to_owned()
            } else {
                format!("{stem} ({number}).md")
            }
        })
        .find(|name| !folder.join(name).exists())
        .unwrap_or_else(|| name.to_owned())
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
    fn meetings_save_to_a_folder_under_one_name() {
        let dir = tempfile::tempdir().unwrap();
        let mut meeting = meeting();
        assert_eq!(folder_file_name(&meeting), "2026-12-16 Plan Q1 Q2.md");
        std::fs::write(dir.path().join("2026-12-16 Plan Q1 Q2.md"), "someone else's").unwrap();
        let name = save_to_folder(dir.path(), &meeting).unwrap();
        assert_eq!(name, "2026-12-16 Plan Q1 Q2 (2).md");
        meeting.saved_file = Some(name.clone());
        meeting.title = "Renamed".into();
        meeting.summary = Some("Shipped.".into());
        assert_eq!(save_to_folder(dir.path(), &meeting).unwrap(), name);
        let saved = std::fs::read_to_string(dir.path().join(&name)).unwrap();
        assert!(saved.starts_with("# Renamed\n") && saved.contains("Shipped."));
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 2);
        // A remembered name that leaves the folder is not used.
        meeting.saved_file = Some("../escape.md".into());
        assert_eq!(
            save_to_folder(dir.path(), &meeting).unwrap(),
            "2026-12-16 Renamed.md"
        );
        assert!(save_to_folder(&dir.path().join("gone"), &meeting).is_err());
    }

    #[test]
    fn the_meetings_folder_needs_pro() {
        assert_eq!(save_folder(Some("D:/Vault"), false), None);
        assert_eq!(save_folder(Some(""), true), None);
        assert_eq!(
            save_folder(Some("D:/Vault"), true),
            Some(PathBuf::from("D:/Vault"))
        );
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
