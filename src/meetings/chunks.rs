//! Splits a track into pieces at quiet points, so each transcript line is a
//! sentence or a few, and no word is cut in half.

use super::wav::PER_MS;

/// 20 ms of 16 kHz audio.
const WINDOW: usize = 320;
const WINDOW_MS: u64 = 20;
/// A pause this long after this much speech ends a line.
pub const MIN_PIECE_MS: u64 = 6_000;
const PAUSE_MS: u64 = 700;
/// Without a pause, a line ends at the quietest moment between these lengths.
const FORCED_MIN_MS: u64 = 10_000;
pub const MAX_PIECE_MS: u64 = 30_000;
/// Silence kept before speech, so the first word isn't clipped.
const PRE_ROLL_MS: u64 = 200;
/// Long silence is skipped without waiting for the rest of a piece.
const SKIP_SILENCE_MS: u64 = 5_000;
/// Quieter than this always counts as silence.
const SILENCE: f32 = 0.004;
/// The loudest level still treated as background noise.
const MAX_QUIET: f32 = 0.02;
/// A piece needs this much audio above `SPEECH` to be worth transcribing.
const SPEECH: f32 = 0.01;
const SPEECH_MS: u64 = 200;

#[derive(Debug, PartialEq, Eq)]
pub enum Step {
    /// Not enough audio yet to decide.
    Wait,
    /// Silence: move ahead this many frames without transcribing.
    Skip(u64),
    /// Transcribe the first `end` frames.
    Piece(u64),
}

/// The most audio `next` needs to see at once.
pub fn window_frames() -> u64 {
    MAX_PIECE_MS * PER_MS
}

pub fn rms(window: &[i16]) -> f32 {
    let sum = window
        .iter()
        .map(|&sample| (f32::from(sample) / 32_768.0).powi(2))
        .sum::<f32>();
    (sum / window.len().max(1) as f32).sqrt()
}

/// The loudness of each 20 ms window; with `partial`, of the shorter last one too.
fn levels(samples: &[i16], partial: bool) -> Vec<f32> {
    let (whole, rest) = samples.as_chunks::<WINDOW>();
    let mut levels: Vec<f32> = whole.iter().map(|window| rms(window)).collect();
    if partial && !rest.is_empty() {
        levels.push(rms(rest));
    }
    levels
}

fn frames(windows: usize) -> u64 {
    (windows * WINDOW) as u64
}

const fn windows(ms: u64) -> usize {
    (ms / WINDOW_MS) as usize
}

/// Decides what to do with the audio that starts at the current position.
/// `samples` holds up to `window_frames()` of it; `finished` means no more will come.
pub fn next(samples: &[i16], finished: bool) -> Step {
    let levels = levels(samples, finished);
    if levels.is_empty() {
        return if finished && !samples.is_empty() {
            Step::Skip(samples.len() as u64)
        } else {
            Step::Wait
        };
    }
    let mut sorted = levels.clone();
    sorted.sort_by(f32::total_cmp);
    let noise = sorted[sorted.len() / 10];
    let quiet = (noise * 2.0).clamp(SILENCE, MAX_QUIET);

    let Some(first) = levels.iter().position(|&level| level > quiet) else {
        let all = if finished {
            samples.len() as u64
        } else {
            frames(levels.len())
        };
        return if finished || levels.len() >= windows(SKIP_SILENCE_MS) {
            Step::Skip(all)
        } else {
            Step::Wait
        };
    };
    if first > windows(PRE_ROLL_MS) {
        return Step::Skip(frames(first - windows(PRE_ROLL_MS)));
    }

    // The first pause long enough to end a sentence, after enough speech.
    let mut run = 0;
    for (index, &level) in levels.iter().enumerate() {
        if level > quiet {
            run = 0;
            continue;
        }
        run += 1;
        let start = index + 1 - run;
        if run >= windows(PAUSE_MS) && start >= windows(MIN_PIECE_MS) {
            return Step::Piece(frames(start + windows(PRE_ROLL_MS)));
        }
    }

    if levels.len() >= windows(MAX_PIECE_MS) {
        // No pause: cut at the quietest quarter second in the second half.
        let span = windows(250);
        let from = windows(FORCED_MIN_MS);
        let quietest = (from..=levels.len() - span)
            .min_by(|&a, &b| {
                let sum = |start: usize| levels[start..start + span].iter().sum::<f32>();
                sum(a).total_cmp(&sum(b))
            })
            .unwrap_or(levels.len() - span);
        return Step::Piece(frames(quietest + span / 2));
    }
    if finished {
        return Step::Piece(samples.len() as u64);
    }
    Step::Wait
}

/// Whether a piece holds anything louder than background noise.
pub fn has_speech(samples: &[i16]) -> bool {
    levels(samples, true)
        .iter()
        .filter(|&&level| level > SPEECH)
        .count()
        >= windows(SPEECH_MS)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(ms: u64) -> Vec<i16> {
        (0..ms * PER_MS)
            .map(|index| ((index as f32 * 0.2).sin() * 6_000.0) as i16)
            .collect()
    }

    fn silence(ms: u64) -> Vec<i16> {
        (0..ms * PER_MS)
            .map(|index| (index % 3) as i16 * 20)
            .collect()
    }

    fn join(parts: &[Vec<i16>]) -> Vec<i16> {
        parts.concat()
    }

    #[test]
    fn leading_silence_is_skipped_but_keeps_a_moment_before_speech() {
        let audio = join(&[silence(3_000), tone(2_000)]);
        assert_eq!(next(&audio, false), Step::Skip(2_800 * PER_MS));
        assert_eq!(
            next(&audio[2_800 * PER_MS as usize..], true),
            Step::Piece(2_200 * PER_MS)
        );
    }

    #[test]
    fn a_line_ends_at_the_first_long_pause_after_enough_speech() {
        // A short breath early on doesn't end the line; the pause after 7 seconds does.
        let audio = join(&[
            tone(2_000),
            silence(900),
            tone(4_100),
            silence(1_000),
            tone(3_000),
        ]);
        assert_eq!(next(&audio, false), Step::Piece(7_200 * PER_MS));
    }

    #[test]
    fn waits_for_more_audio_until_a_piece_is_complete() {
        assert_eq!(next(&tone(8_000), false), Step::Wait);
        assert_eq!(next(&silence(1_000), false), Step::Wait);
        assert_eq!(next(&[], false), Step::Wait);
        assert_eq!(next(&tone(8_000), true), Step::Piece(8_000 * PER_MS));
    }

    #[test]
    fn long_silence_is_passed_over_in_one_step() {
        assert_eq!(next(&silence(6_000), false), Step::Skip(6_000 * PER_MS));
        assert_eq!(next(&silence(1_234), true), Step::Skip(1_234 * PER_MS));
        assert_eq!(next(&[5; 100], true), Step::Skip(100));
    }

    #[test]
    fn unbroken_speech_is_cut_at_the_quietest_moment_within_the_limit() {
        let mut audio = tone(MAX_PIECE_MS);
        let dip = (17_000 * PER_MS) as usize;
        for sample in &mut audio[dip..dip + (300 * PER_MS) as usize] {
            *sample /= 8;
        }
        let Step::Piece(end) = next(&audio, false) else {
            panic!("expected a piece");
        };
        assert!((17_000 * PER_MS..17_300 * PER_MS).contains(&end), "{end}");
    }

    #[test]
    fn only_pieces_with_speech_are_sent_for_transcription() {
        assert!(has_speech(&tone(500)));
        assert!(!has_speech(&silence(5_000)));
        assert!(!has_speech(&tone(100)));
    }
}
