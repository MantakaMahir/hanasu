//! Tells the other people on a call apart, on this computer, with NVIDIA's
//! Streaming Sortformer (up to four speakers) run by the bundled transcription engine.
//! The model is downloaded only when the user turns this on.

use super::store::{self, Line, OTHERS, ROOM, YOU};
use super::wav::{self, PER_MS};
use crate::local::{self, CatalogModel};
use std::path::Path;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};
use transcribe_cpp::{DiarizeOptions, Model, Role};

const FAILED: &str = "Hanasu couldn't tell the speakers apart in this meeting.";

pub fn model() -> &'static CatalogModel {
    static MODEL: OnceLock<CatalogModel> = OnceLock::new();
    MODEL.get_or_init(|| CatalogModel {
        id: "diar-streaming-sortformer-4spk-v2.1".into(),
        name: "Streaming Sortformer".into(),
        description: "Tells up to four speakers apart.".into(),
        repository: "handy-computer/diar_streaming_sortformer_4spk-v2.1-gguf".into(),
        revision: "60ebab3ef7cae9869be0abcde13360347e96ba03".into(),
        license: "NVIDIA Open Model License".into(),
        parameters: "117M".into(),
        languages: vec!["en".into()],
        recommended: false,
        filename: "diar_streaming_sortformer_4spk-v2.1-Q8_0.gguf".into(),
        size: 139_310_336,
        sha256: "a5dacdc650790266c7a362e54e6bf51952015487edaa606c4e11632bc32442a9".into(),
        engine: local::Engine::default(),
    })
}

pub fn installed() -> bool {
    local::installed(model())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Turn {
    pub start_ms: u64,
    pub end_ms: u64,
    pub speaker: i32,
}

/// Who spoke when on a track, reading it from disk a minute at a time.
pub fn turns(track: &Path, cancel: &AtomicBool) -> Result<Vec<Turn>, &'static str> {
    let path = local::model_path(model())
        .filter(|_| installed())
        .ok_or("Download the speaker model in Meetings first.")?;
    let model = Model::load(&path)
        .map_err(|_| "Couldn't load the speaker model. Turn speaker separation off and on to download it again.")?;
    if !model.roles().contains(Role::Diarize) {
        return Err(FAILED);
    }
    let mut session = model.diarize_session().map_err(|_| FAILED)?;
    let mut stream = session
        .stream(&DiarizeOptions::default())
        .map_err(|_| FAILED)?;
    let step = 60_000 * PER_MS;
    let mut position = 0;
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err(super::transcribe::STOPPED);
        }
        let samples = wav::read(track, position, step).map_err(|_| FAILED)?;
        if samples.is_empty() {
            break;
        }
        position += samples.len() as u64;
        let pcm: Vec<f32> = samples
            .iter()
            .map(|&sample| f32::from(sample) / 32_768.0)
            .collect();
        stream.feed(&pcm).map_err(|_| FAILED)?;
    }
    let update = stream.flush().map_err(|_| FAILED)?;
    Ok(update
        .segments
        .iter()
        .filter(|segment| segment.t1_ms > segment.t0_ms && segment.t0_ms >= 0)
        .map(|segment| Turn {
            start_ms: segment.t0_ms as u64,
            end_ms: segment.t1_ms as u64,
            speaker: segment.speaker_id,
        })
        .collect())
}

/// Labels each line of one track with the speaker heard most during it, numbered in order
/// of appearance. With only one voice, the lines stay "Others", or "You" for the microphone.
pub fn label(lines: &mut [Line], turns: &[Turn], microphone: bool) -> usize {
    let (prefix, one) = if microphone {
        (ROOM, YOU)
    } else {
        ("speaker-", OTHERS)
    };
    let mut order: Vec<i32> = Vec::new();
    let mut chosen = Vec::new();
    for (index, line) in lines.iter().enumerate() {
        if store::from_microphone(&line.speaker) != microphone {
            continue;
        }
        let mut overlap: Vec<(i32, u64)> = Vec::new();
        for turn in turns {
            let shared = line
                .end_ms
                .min(turn.end_ms)
                .saturating_sub(line.start_ms.max(turn.start_ms));
            if shared == 0 {
                continue;
            }
            match overlap
                .iter_mut()
                .find(|(speaker, _)| *speaker == turn.speaker)
            {
                Some((_, total)) => *total += shared,
                None => overlap.push((turn.speaker, shared)),
            }
        }
        let best = overlap
            .iter()
            .max_by_key(|(_, total)| *total)
            .map(|(speaker, _)| *speaker);
        if let Some(speaker) = best
            && !order.contains(&speaker)
        {
            order.push(speaker);
        }
        chosen.push((index, best));
    }
    for (index, best) in chosen {
        lines[index].speaker = match best {
            Some(speaker) if order.len() > 1 => {
                let number = order
                    .iter()
                    .position(|&known| known == speaker)
                    .unwrap_or(0)
                    + 1;
                format!("{prefix}{number}")
            }
            _ => one.into(),
        };
    }
    if order.len() > 1 { order.len() } else { 0 }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(start_ms: u64, end_ms: u64, speaker: &str) -> Line {
        Line {
            start_ms,
            end_ms,
            speaker: speaker.into(),
            text: String::new(),
        }
    }

    fn turn(start_ms: u64, end_ms: u64, speaker: i32) -> Turn {
        Turn {
            start_ms,
            end_ms,
            speaker,
        }
    }

    #[test]
    fn remote_lines_get_the_speaker_heard_most_numbered_by_appearance() {
        let mut lines = [
            line(0, 5_000, YOU),
            line(1_000, 6_000, OTHERS),
            line(7_000, 12_000, OTHERS),
            line(13_000, 14_000, OTHERS),
        ];
        let turns = [
            turn(900, 5_000, 3),
            turn(5_000, 10_000, 0),
            turn(10_000, 12_000, 3),
            turn(20_000, 21_000, 0),
        ];
        assert_eq!(label(&mut lines, &turns, false), 2);
        let speakers: Vec<_> = lines.iter().map(|line| line.speaker.as_str()).collect();
        assert_eq!(speakers, [YOU, "speaker-1", "speaker-2", OTHERS]);
    }

    #[test]
    fn a_single_remote_voice_stays_others() {
        let mut lines = [line(0, 5_000, "speaker-2"), line(6_000, 8_000, OTHERS)];
        assert_eq!(label(&mut lines, &[turn(0, 9_000, 1)], false), 0);
        assert!(lines.iter().all(|line| line.speaker == OTHERS));
    }

    #[test]
    fn people_around_one_microphone_are_told_apart() {
        let mut lines = [line(0, 5_000, YOU), line(6_000, 8_000, YOU)];
        let turns = [turn(0, 5_000, 2), turn(6_000, 8_000, 0)];
        assert_eq!(label(&mut lines, &turns, true), 2);
        assert_eq!(lines[0].speaker, "room-1");
        assert_eq!(lines[1].speaker, "room-2");
        assert_eq!(label(&mut lines, &turns[..1], true), 0);
        assert!(lines.iter().all(|line| line.speaker == YOU));
    }

    /// Downloads the real model, so CI runs it with the other model tests.
    #[test]
    #[ignore = "downloads about 140 MB"]
    fn downloads_transcribes_and_separates_speakers_with_the_real_model() {
        let dir = tempfile::tempdir().unwrap();
        let wav = include_bytes!("../../tests/fixtures/jfk.wav");
        let mut reader = hound::WavReader::new(std::io::Cursor::new(&wav[..])).unwrap();
        assert_eq!(reader.spec().sample_rate, 16_000);
        let samples: Vec<f32> = reader
            .samples::<i16>()
            .map(|sample| f32::from(sample.unwrap()) / 32_768.0)
            .collect();
        let track = dir.path().join("others.wav");
        let mut writer = wav::Writer::create(&track).unwrap();
        writer.write(&samples).unwrap();
        writer.finish().unwrap();

        let already = installed();
        local::download(model(), &[], &AtomicBool::new(false), &mut |_| {}).unwrap();
        let turns = turns(&track, &AtomicBool::new(false)).unwrap();
        assert!(!turns.is_empty(), "no speech found");
        let spoken: u64 = turns.iter().map(|turn| turn.end_ms - turn.start_ms).sum();
        assert!(spoken > 5_000, "{turns:?}");
        // Another test may hold the shared model cache; leaving the file behind is harmless.
        if !already {
            let _ = local::delete(model());
        }
    }
}
