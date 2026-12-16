//! 16 kHz mono 16-bit audio on its way to a transcription provider: quiet-speech gain,
//! splitting long recordings at pauses, joining the pieces' text, and WAV encoding.

use std::io::Cursor;
use std::ops::Range;

pub const RATE: u32 = 16_000;
/// 20 ms, the unit for loudness measurements.
const FRAME: usize = RATE as usize / 50;
/// Recordings up to this long go to the provider in one piece.
const MAX_PIECE: usize = 60 * RATE as usize;
/// Pieces of a longer recording are at least this long.
const MIN_PIECE: usize = 30 * RATE as usize;
/// A pause is judged over 300 ms, so a single quiet frame inside a word doesn't count.
const PAUSE_FRAMES: usize = 15;
/// Whole recordings no louder than this (about -66 dBFS) contain nothing to transcribe.
pub const SILENT_PEAK: u16 = 16;
/// Speech whose loud parts reach this RMS level (about -30 dBFS) is left alone.
const QUIET_SPEECH: f32 = 0.03;
/// Quiet speech is raised toward this RMS level (-20 dBFS).
const TARGET_SPEECH: f32 = 0.1;
const MAX_GAIN: f32 = 16.0;
/// Speech must be at least this many times louder than the background (12 dB) to be raised.
const MIN_CONTRAST: f32 = 4.0;
/// Raised audio peaks no higher than this.
const HEADROOM: f32 = 0.9;

pub fn audio_ms(samples: usize) -> u64 {
    samples as u64 * 1000 / u64::from(RATE)
}

/// Whether the recording never rose above the microphone's own hiss.
pub fn is_silent(pcm: &[i16]) -> bool {
    pcm.iter()
        .all(|sample| sample.unsigned_abs() <= SILENT_PEAK)
}

fn rms(frame: &[i16]) -> f32 {
    let sum = frame
        .iter()
        .map(|&sample| f64::from(sample) * f64::from(sample))
        .sum::<f64>();
    ((sum / frame.len() as f64).sqrt() / 32_768.0) as f32
}

/// The gain that brings very quiet speech, such as a whisper, up to a normal level.
///
/// Returns 1 when the speech is already loud enough, and when the recording is steady
/// noise without louder speech in it, so background hiss is never turned into words.
pub fn speech_gain(pcm: &[i16]) -> f32 {
    let mut levels: Vec<f32> = pcm
        .as_chunks::<FRAME>()
        .0
        .iter()
        .map(|frame| rms(frame.as_slice()))
        .collect();
    if levels.len() < 10 {
        return 1.0;
    }
    levels.sort_by(f32::total_cmp);
    let background = levels[levels.len() / 10].max(1.0 / 32_768.0);
    let speech = levels[levels.len() * 95 / 100];
    let peak = f32::from(
        pcm.iter()
            .map(|sample| sample.unsigned_abs())
            .max()
            .unwrap_or(0),
    ) / 32_768.0;
    if speech >= QUIET_SPEECH || speech < background * MIN_CONTRAST || peak == 0.0 {
        return 1.0;
    }
    (TARGET_SPEECH / speech)
        .min(MAX_GAIN)
        .min(HEADROOM / peak)
        .max(1.0)
}

pub fn apply_gain(pcm: &mut [i16], gain: f32) {
    if gain > 1.0 {
        for sample in pcm {
            *sample = (f32::from(*sample) * gain)
                .round()
                .clamp(-32_768.0, 32_767.0) as i16;
        }
    }
}

/// Splits a long recording into pieces of 30 to 60 seconds, cutting at the quietest
/// moment in each window so words aren't cut in half.
pub fn pieces(pcm: &[i16]) -> Vec<Range<usize>> {
    let mut pieces = Vec::new();
    let mut start = 0;
    while pcm.len() - start > MAX_PIECE {
        let first = start + MIN_PIECE;
        let last = (start + MAX_PIECE).min(pcm.len() - MIN_PIECE);
        let split = quietest(pcm, first, last);
        pieces.push(start..split);
        start = split;
    }
    pieces.push(start..pcm.len());
    pieces
}

/// The middle of the quietest 300 ms that starts between `first` and `last`.
fn quietest(pcm: &[i16], first: usize, last: usize) -> usize {
    let end = (last + PAUSE_FRAMES * FRAME).min(pcm.len());
    let energy: Vec<f64> = pcm[first..end]
        .as_chunks::<FRAME>()
        .0
        .iter()
        .map(|frame| {
            frame
                .iter()
                .map(|&sample| f64::from(sample) * f64::from(sample))
                .sum()
        })
        .collect();
    let mut best = (f64::INFINITY, first);
    for (index, window) in energy.windows(PAUSE_FRAMES).enumerate() {
        let at = first + index * FRAME;
        if at > last {
            break;
        }
        let total = window.iter().sum::<f64>();
        // Later pauses win ties, which keeps the pieces long and the requests few.
        if total <= best.0 {
            best = (total, at);
        }
    }
    (best.1 + PAUSE_FRAMES / 2 * FRAME).clamp(first, last)
}

/// Joins the text of consecutive pieces. Chinese and Japanese text has no spaces between
/// words, so pieces in those scripts are joined directly.
pub fn join(texts: Vec<String>) -> Option<String> {
    let mut joined = String::new();
    for text in texts {
        let text = text.trim();
        if text.is_empty() {
            continue;
        }
        let unspaced = |character: Option<char>| {
            character.is_some_and(|character| {
                matches!(character, '\u{3000}'..='\u{9FFF}' | '\u{F900}'..='\u{FAFF}' | '\u{FF00}'..='\u{FFEF}')
            })
        };
        if !joined.is_empty() && !unspaced(joined.chars().last()) && !unspaced(text.chars().next())
        {
            joined.push(' ');
        }
        joined.push_str(text);
    }
    (!joined.is_empty()).then_some(joined)
}

pub fn wav(pcm: &[i16]) -> Result<Vec<u8>, &'static str> {
    let error = "Couldn't encode the recorded audio as WAV.";
    let mut bytes = Cursor::new(Vec::with_capacity(44 + pcm.len() * 2));
    let spec = hound::WavSpec {
        channels: 1,
        sample_rate: RATE,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let mut writer = hound::WavWriter::new(&mut bytes, spec).map_err(|_| error)?;
    for &sample in pcm {
        writer.write_sample(sample).map_err(|_| error)?;
    }
    writer.finalize().map_err(|_| error)?;
    Ok(bytes.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(seconds: f32, amplitude: f32) -> Vec<i16> {
        (0..(seconds * RATE as f32) as usize)
            .map(|index| {
                let time = index as f32 / RATE as f32;
                ((std::f32::consts::TAU * 220.0 * time).sin() * amplitude * 32_767.0) as i16
            })
            .collect()
    }

    /// Repeatable white noise.
    fn noise(seconds: f32, amplitude: f32, seed: u32) -> Vec<i16> {
        let mut state = seed;
        (0..(seconds * RATE as f32) as usize)
            .map(|_| {
                state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                let unit = (state >> 8) as f32 / (1 << 24) as f32 * 2.0 - 1.0;
                (unit * amplitude * 32_767.0) as i16
            })
            .collect()
    }

    fn mix(a: &[i16], b: &[i16]) -> Vec<i16> {
        a.iter().zip(b).map(|(a, b)| a.saturating_add(*b)).collect()
    }

    /// Speech-like bursts: half a second of tone, half a second of pause.
    fn bursts(seconds: usize, amplitude: f32) -> Vec<i16> {
        (0..seconds)
            .flat_map(|_| [tone(0.5, amplitude), tone(0.5, 0.0)].concat())
            .collect()
    }

    #[test]
    fn whispered_speech_is_raised_without_clipping() {
        let whisper = mix(&bursts(6, 0.01), &noise(6.0, 0.0005, 1));
        let gain = speech_gain(&whisper);
        assert!(gain > 8.0, "gain {gain}");
        let mut raised = whisper.clone();
        apply_gain(&mut raised, gain);
        let peak = raised
            .iter()
            .map(|sample| sample.unsigned_abs())
            .max()
            .unwrap();
        assert!(f32::from(peak) / 32_768.0 <= HEADROOM + 0.01);
        assert!(peak > 2_000);
    }

    #[test]
    fn steady_noise_and_silence_are_never_raised() {
        assert_eq!(speech_gain(&noise(6.0, 0.003, 7)), 1.0);
        assert_eq!(speech_gain(&noise(6.0, 0.02, 9)), 1.0);
        assert_eq!(speech_gain(&vec![0; RATE as usize * 6]), 1.0);
        assert_eq!(speech_gain(&tone(0.1, 0.01)), 1.0);
    }

    #[test]
    fn normal_speech_is_left_alone() {
        assert_eq!(speech_gain(&bursts(6, 0.3)), 1.0);
        let mut loud = bursts(2, 0.3);
        let before = loud.clone();
        apply_gain(&mut loud, 1.0);
        assert_eq!(loud, before);
    }

    #[test]
    fn a_loud_click_limits_the_gain() {
        let mut whisper = mix(&bursts(6, 0.01), &noise(6.0, 0.0005, 3));
        whisper[1000] = 16_000;
        let gain = speech_gain(&whisper);
        assert!(
            gain <= HEADROOM / (16_000.0 / 32_768.0) + 0.001,
            "gain {gain}"
        );
    }

    #[test]
    fn silence_is_detected_but_quiet_speech_is_not() {
        assert!(is_silent(&[0, 3, -5, 16, -16]));
        assert!(is_silent(&noise(1.0, 0.0004, 5)));
        assert!(!is_silent(&bursts(1, 0.01)));
    }

    #[test]
    fn short_recordings_stay_in_one_piece() {
        assert_eq!(pieces(&[]).len(), 1);
        assert_eq!(pieces(&[])[0], 0..0);
        let minute = vec![0; MAX_PIECE];
        assert_eq!(pieces(&minute).len(), 1);
        assert_eq!(pieces(&minute)[0], 0..MAX_PIECE);
    }

    #[test]
    fn long_recordings_split_at_pauses_into_pieces_of_30_to_60_seconds() {
        let second = RATE as usize;
        // Continuous sound with a pause from 44.0 to 44.6 seconds.
        let mut pcm = noise(150.0, 0.2, 11);
        pcm[44 * second..44 * second + second * 6 / 10].fill(0);
        let pieces = pieces(&pcm);
        assert_eq!(pieces.first().unwrap().start, 0);
        assert_eq!(pieces.last().unwrap().end, pcm.len());
        for pair in pieces.windows(2) {
            assert_eq!(pair[0].end, pair[1].start);
        }
        for piece in &pieces[..pieces.len() - 1] {
            assert!((MIN_PIECE..=MAX_PIECE).contains(&piece.len()), "{piece:?}");
        }
        assert!(pieces.last().unwrap().len() <= MAX_PIECE);
        let split = pieces[0].end;
        assert!(
            (44 * second..44 * second + second * 6 / 10).contains(&split),
            "split at {split}"
        );
    }

    #[test]
    fn the_longest_recording_splits_without_a_tiny_last_piece() {
        let pcm = vec![0; 30 * 60 * RATE as usize + 7];
        let pieces = pieces(&pcm);
        assert!(pieces.len() >= 30 && pieces.len() <= 60);
        assert!(
            pieces
                .iter()
                .all(|piece| piece.len() >= MIN_PIECE.min(pcm.len()))
        );
        assert_eq!(pieces.iter().map(Range::len).sum::<usize>(), pcm.len());
    }

    #[test]
    fn joins_pieces_with_spaces_except_between_chinese_or_japanese() {
        assert_eq!(
            join(vec![
                " Hello there.".into(),
                "".into(),
                "How are you? ".into()
            ])
            .as_deref(),
            Some("Hello there. How are you?")
        );
        assert_eq!(
            join(vec!["今日は".into(), "いい天気です。".into()]).as_deref(),
            Some("今日はいい天気です。")
        );
        assert_eq!(
            join(vec!["আমি".into(), "ভালো আছি".into()]).as_deref(),
            Some("আমি ভালো আছি")
        );
        assert_eq!(join(vec![" ".into()]), None);
        assert_eq!(join(Vec::new()), None);
    }

    #[test]
    fn wav_is_mono_16khz_pcm() {
        let wav = wav(&[0, 16_384, -32_768]).unwrap();
        let mut decoded = hound::WavReader::new(Cursor::new(wav)).unwrap();
        assert_eq!(decoded.spec().channels, 1);
        assert_eq!(decoded.spec().sample_rate, RATE);
        assert_eq!(
            decoded
                .samples::<i16>()
                .map(Result::unwrap)
                .collect::<Vec<_>>(),
            [0, 16_384, -32_768]
        );
        assert_eq!(audio_ms(RATE as usize * 3 / 2), 1500);
    }
}
