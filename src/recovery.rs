//! Audio of dictations that haven't been delivered yet.
//!
//! While the microphone records, its audio is written to `unfinished/<id>.pcm` in the
//! data directory as raw 16 kHz mono 16-bit samples. The file is deleted once the text
//! is pasted, copied, or saved in History. If Hanasu quits, crashes, or the transcription
//! fails, the file stays and History offers to transcribe it again.

use crate::audio::{Clip, MAX_RECORDING};
use crate::clip;
use serde::Serialize;
use std::fs::{self, File};
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

const EXTENSION: &str = "pcm";

#[derive(Clone, Serialize)]
pub struct Unfinished {
    pub id: u64,
    created_at: String,
    audio_ms: u64,
}

fn directory(root: &Path) -> PathBuf {
    root.join("unfinished")
}

pub fn path(root: &Path, id: u64) -> PathBuf {
    directory(root).join(format!("{id}.{EXTENSION}"))
}

/// A new id: the current time in milliseconds, unique among the unfinished files.
pub fn new_id(root: &Path) -> u64 {
    let mut id = (OffsetDateTime::now_utc().unix_timestamp_nanos() / 1_000_000).max(1) as u64;
    while path(root, id).exists() {
        id += 1;
    }
    id
}

/// Appends recorded audio to an unfinished file as it arrives.
pub struct Spool(Option<BufWriter<File>>);

impl Spool {
    pub fn create(path: &Path) -> Self {
        let file = path
            .parent()
            .and_then(|parent| fs::create_dir_all(parent).ok())
            .and_then(|()| File::create(path).ok());
        Self(file.map(BufWriter::new))
    }

    /// Writes the samples through to the file. A full disk stops the spool, not the recording.
    pub fn append(&mut self, pcm: &[i16]) {
        if let Some(file) = &mut self.0 {
            let bytes: Vec<u8> = pcm.iter().flat_map(|sample| sample.to_le_bytes()).collect();
            if file.write_all(&bytes).and_then(|()| file.flush()).is_err() {
                self.0 = None;
            }
        }
    }
}

/// Unfinished dictations, newest first. Fragments too short to hold speech are deleted.
pub fn list(root: &Path) -> Vec<Unfinished> {
    let Ok(entries) = fs::read_dir(directory(root)) else {
        return Vec::new();
    };
    let mut found: Vec<Unfinished> = entries
        .flatten()
        .filter_map(|entry| {
            let path = entry.path();
            let id = parse_id(&path)?;
            let bytes = entry.metadata().ok()?.len();
            let audio_ms = clip::audio_ms((bytes / 2) as usize);
            if audio_ms < 100 {
                let _ = fs::remove_file(&path);
                return None;
            }
            let created_at = OffsetDateTime::from_unix_timestamp_nanos(i128::from(id) * 1_000_000)
                .ok()
                .and_then(|time| time.format(&Rfc3339).ok())
                .unwrap_or_default();
            Some(Unfinished {
                id,
                created_at,
                audio_ms,
            })
        })
        .collect();
    found.sort_by_key(|clip| std::cmp::Reverse(clip.id));
    found
}

fn parse_id(path: &Path) -> Option<u64> {
    if path.extension()? != EXTENSION {
        return None;
    }
    path.file_stem()?.to_str()?.parse().ok()
}

pub fn load(path: &Path) -> Result<Clip, &'static str> {
    let bytes = fs::read(path).map_err(|_| "This unfinished dictation is no longer on disk.")?;
    let limit = MAX_RECORDING.as_secs() as usize * clip::RATE as usize * 2;
    if bytes.len() > limit + clip::RATE as usize * 2 {
        return Err("This unfinished dictation is longer than Hanasu can transcribe.");
    }
    let pcm: Vec<i16> = bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| i16::from_le_bytes(*pair))
        .collect();
    Ok(Clip::new(pcm))
}

/// Deletes an unfinished file. Returns false when it exists but couldn't be removed.
pub fn remove(root: &Path, id: u64) -> bool {
    match fs::remove_file(path(root, id)) {
        Ok(()) => true,
        Err(error) => error.kind() == std::io::ErrorKind::NotFound,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spooled_audio_survives_and_is_listed_newest_first() {
        let root = tempfile::tempdir().unwrap();
        let first = new_id(root.path());
        let mut spool = Spool::create(&path(root.path(), first));
        spool.append(&[1, -2, 3]);
        spool.append(&vec![500; clip::RATE as usize]);
        // Every append reaches the file, so nothing depends on closing it.
        assert_eq!(
            std::fs::metadata(path(root.path(), first)).unwrap().len(),
            2 * (3 + u64::from(clip::RATE))
        );
        drop(spool);
        let second = new_id(root.path());
        assert!(second > first);
        let mut spool = Spool::create(&path(root.path(), second));
        spool.append(&vec![7; clip::RATE as usize / 2]);
        let mut short = Spool::create(&path(root.path(), 5));
        short.append(&[1; 10]);
        drop((spool, short));
        std::fs::write(directory(root.path()).join("notes.txt"), "x").unwrap();

        let listed = list(root.path());
        assert_eq!(
            listed.iter().map(|clip| clip.id).collect::<Vec<_>>(),
            [second, first]
        );
        assert_eq!(listed[0].audio_ms, 500);
        assert!(listed[1].created_at.ends_with('Z'));
        assert!(!path(root.path(), 5).exists());

        let clip = load(&path(root.path(), first)).unwrap();
        assert_eq!(&clip.pcm[..3], [1, -2, 3]);
        assert_eq!(clip.audio_ms, 1000);

        assert!(remove(root.path(), first));
        assert!(remove(root.path(), first));
        assert_eq!(list(root.path()).len(), 1);
    }
}
