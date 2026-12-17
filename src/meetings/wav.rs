//! Meeting tracks on disk: 16 kHz mono 16-bit WAV files that grow while recording.
//!
//! The header is rewritten every few seconds, so a crash leaves a playable file,
//! and `repair` fixes the sizes from the file length if the last rewrite was missed.

use std::fs::{File, OpenOptions};
use std::io::{self, BufWriter, Read, Seek, SeekFrom, Write};
use std::path::Path;

pub const RATE: u32 = 16_000;
/// Frames per millisecond.
pub const PER_MS: u64 = RATE as u64 / 1000;
const HEADER: u64 = 44;

fn header(data_bytes: u32) -> [u8; HEADER as usize] {
    let mut header = [0_u8; HEADER as usize];
    header[0..4].copy_from_slice(b"RIFF");
    header[4..8].copy_from_slice(&data_bytes.saturating_add(36).to_le_bytes());
    header[8..16].copy_from_slice(b"WAVEfmt ");
    header[16..20].copy_from_slice(&16_u32.to_le_bytes());
    header[20..22].copy_from_slice(&1_u16.to_le_bytes());
    header[22..24].copy_from_slice(&1_u16.to_le_bytes());
    header[24..28].copy_from_slice(&RATE.to_le_bytes());
    header[28..32].copy_from_slice(&(RATE * 2).to_le_bytes());
    header[32..34].copy_from_slice(&2_u16.to_le_bytes());
    header[34..36].copy_from_slice(&16_u16.to_le_bytes());
    header[36..40].copy_from_slice(b"data");
    header[40..44].copy_from_slice(&data_bytes.to_le_bytes());
    header
}

pub fn to_pcm(sample: f32) -> i16 {
    let sample = if sample.is_finite() { sample } else { 0.0 };
    (sample.clamp(-1.0, 1.0) * 32_767.0).round() as i16
}

pub struct Writer {
    file: BufWriter<File>,
    frames: u64,
}

impl Writer {
    pub fn create(path: &Path) -> io::Result<Self> {
        let mut file = BufWriter::with_capacity(64 * 1024, File::create(path)?);
        file.write_all(&header(0))?;
        Ok(Self { file, frames: 0 })
    }

    /// Opens a track to add to its end, or starts it if it doesn't exist.
    pub fn append(path: &Path) -> io::Result<Self> {
        if !path.is_file() {
            return Self::create(path);
        }
        let frames = repair(path)?;
        let mut file = OpenOptions::new().write(true).open(path)?;
        file.seek(SeekFrom::End(0))?;
        Ok(Self {
            file: BufWriter::with_capacity(64 * 1024, file),
            frames,
        })
    }

    pub fn frames(&self) -> u64 {
        self.frames
    }

    pub fn write(&mut self, samples: &[f32]) -> io::Result<()> {
        let mut bytes = Vec::with_capacity(samples.len() * 2);
        for &sample in samples {
            bytes.extend_from_slice(&to_pcm(sample).to_le_bytes());
        }
        self.file.write_all(&bytes)?;
        self.frames += samples.len() as u64;
        Ok(())
    }

    pub fn silence(&mut self, frames: u64) -> io::Result<()> {
        let block = [0_u8; 4096];
        let mut left = frames * 2;
        while left > 0 {
            let size = left.min(block.len() as u64) as usize;
            self.file.write_all(&block[..size])?;
            left -= size as u64;
        }
        self.frames += frames;
        Ok(())
    }

    /// Writes buffered audio and updates the header, so the file is complete so far.
    pub fn sync(&mut self) -> io::Result<()> {
        self.file.flush()?;
        let bytes = u32::try_from(self.frames * 2).unwrap_or(u32::MAX);
        let file = self.file.get_mut();
        file.seek(SeekFrom::Start(0))?;
        file.write_all(&header(bytes))?;
        file.seek(SeekFrom::End(0))?;
        Ok(())
    }

    pub fn finish(mut self) -> io::Result<u64> {
        self.sync()?;
        self.file.get_ref().sync_all()?;
        Ok(self.frames)
    }
}

/// The number of audio frames stored in a track, from its length on disk.
pub fn frames(path: &Path) -> u64 {
    std::fs::metadata(path)
        .map(|metadata| metadata.len().saturating_sub(HEADER) / 2)
        .unwrap_or(0)
}

/// Rewrites the header of a track that was cut off, and returns its frames.
pub fn repair(path: &Path) -> io::Result<u64> {
    let frames = frames(path);
    let mut file = OpenOptions::new().write(true).open(path)?;
    let bytes = u32::try_from(frames * 2).unwrap_or(u32::MAX);
    file.write_all(&header(bytes))?;
    file.set_len(HEADER + frames * 2)?;
    file.sync_all()?;
    Ok(frames)
}

/// Reads up to `count` frames from `start`. A shorter result means the track ends sooner.
pub fn read(path: &Path, start: u64, count: u64) -> io::Result<Vec<i16>> {
    let mut file = File::open(path)?;
    let available = frames(path).saturating_sub(start).min(count);
    file.seek(SeekFrom::Start(HEADER + start * 2))?;
    let mut bytes = vec![0_u8; available as usize * 2];
    let mut filled = 0;
    while filled < bytes.len() {
        match file.read(&mut bytes[filled..])? {
            0 => break,
            read => filled += read,
        }
    }
    bytes.truncate(filled);
    Ok(bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| i16::from_le_bytes(*pair))
        .collect())
}

/// A complete WAV file in memory, for sending one piece to a transcription service.
pub fn encode(samples: &[i16]) -> Vec<u8> {
    let bytes = u32::try_from(samples.len() * 2).unwrap_or(u32::MAX);
    let mut wav = Vec::with_capacity(HEADER as usize + samples.len() * 2);
    wav.extend_from_slice(&header(bytes));
    for sample in samples {
        wav.extend_from_slice(&sample.to_le_bytes());
    }
    wav
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_growing_track_is_readable_and_repairable_after_a_crash() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("you.wav");
        let mut writer = Writer::create(&path).unwrap();
        writer.write(&[0.5, -0.5, 1.0]).unwrap();
        writer.silence(2).unwrap();
        writer.sync().unwrap();
        assert_eq!(read(&path, 0, 10).unwrap(), [16_384, -16_384, 32_767, 0, 0]);
        assert_eq!(read(&path, 2, 2).unwrap(), [32_767, 0]);

        // More audio reaches the disk, but the header is not rewritten.
        writer.write(&[0.25; 3]).unwrap();
        drop(writer);
        assert_eq!(repair(&path).unwrap(), 8);
        let mut reader = hound::WavReader::open(&path).unwrap();
        assert_eq!(reader.spec().sample_rate, RATE);
        assert_eq!(reader.spec().channels, 1);
        assert_eq!(reader.duration(), 8);
        assert_eq!(reader.samples::<i16>().last().unwrap().unwrap(), 8192);

        // Recording more of the meeting adds to the end.
        let mut writer = Writer::append(&path).unwrap();
        assert_eq!(writer.frames(), 8);
        writer.write(&[0.5]).unwrap();
        assert_eq!(writer.finish().unwrap(), 9);
        assert_eq!(read(&path, 7, 9).unwrap(), [8192, 16_384]);
        assert_eq!(hound::WavReader::open(&path).unwrap().duration(), 9);
    }

    #[test]
    fn encoded_pieces_are_standard_wav_files() {
        let wav = encode(&[1, -1, 300]);
        let mut reader = hound::WavReader::new(std::io::Cursor::new(wav)).unwrap();
        assert_eq!(reader.spec().bits_per_sample, 16);
        assert_eq!(
            reader
                .samples::<i16>()
                .map(Result::unwrap)
                .collect::<Vec<_>>(),
            [1, -1, 300]
        );
    }
}
