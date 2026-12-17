//! Takes the other people's voices out of the microphone track.
//!
//! Without headphones the microphone hears the speakers. The same sound is clean on
//! the computer's track, so this module learns how the room changes it on the way to
//! the microphone and subtracts that copy. The audio is already recorded, so it can
//! look at the whole stretch at once:
//!
//! 1. `find_echo` compares the tracks and finds how late the echo is, or that there is none.
//! 2. `predict_echo` runs an adaptive filter (a partitioned frequency-domain Kalman
//!    filter) over the audio twice: backwards to learn the room, then forwards.
//! 3. `quieten_rest` turns down what the filter missed, only where echo clearly dominates.

use realfft::num_complex::Complex32;
use realfft::{ComplexToReal, RealFftPlanner, RealToComplex};
use std::f32::consts::PI;
use std::sync::Arc;

/// Samples per second, the same as the meeting tracks.
const RATE: f32 = super::wav::RATE as f32;

/// How much earlier the microphone can be than the computer's track.
const EARLY: usize = 960;
/// How much later. The computer's track can fall half a second behind before
/// `capture` fills the gap, and the speakers and the room add their own delay.
const LATE: usize = 14_400;
const LAGS: usize = EARLY + LATE;
/// The delay is measured over windows this long, starting this far apart.
const WINDOW: usize = 32_768;
const WINDOW_STEP: usize = WINDOW / 2;
/// A computer's track quieter than this (about -80 dB) has nothing to echo.
const SILENT_POWER: f32 = 10.0;
/// The most samples the delay drifts from one window to the next.
const MAX_DRIFT: usize = 3;
/// A score up to this many times the average is common between unrelated voices.
const CHANCE: f32 = 12.0;
/// An echo scores thousands. Unrelated voices stay below this much, plus a little for
/// every window, and an echo too faint to reach it does no harm.
const MIN_SCORE: f32 = 100.0;
const MIN_SCORE_STEP: f32 = 3.0;
/// What a drift of one sample, and a sudden jump, cost in `find_echo`.
const DRIFT_COST: f32 = 3.0;
const JUMP_COST: f32 = 80.0;

/// The filter works on blocks of 16 ms and covers 256 ms of echo.
const BLOCK: usize = 256;
const PARTS: usize = 16;
/// The filter starts this long before the strongest echo, in case a weaker one is first.
const LEAD: f32 = 128.0;
/// How much of what the filter knows stays true from one block to the next.
const MEMORY: f32 = 0.9995;

/// Frames of `quieten_rest`, half overlapping.
const FRAME: usize = 512;
const HOP: usize = FRAME / 2;
/// The most it turns anything down: 20 dB.
const MIN_GAIN: f32 = 0.1;
/// How far the echo estimate is raised before it is compared with the microphone.
const MARGIN: f32 = 2.0;

/// Removes the sound of `reference` from `microphone` and returns the result from
/// `keep_from` on. The audio before that only helps to learn the room. The microphone
/// comes back unchanged when there is no echo in it.
pub fn clean(microphone: &[i16], reference: &[i16], keep_from: usize) -> Vec<i16> {
    let kept = &microphone[keep_from.min(microphone.len())..];
    let mic: Vec<f32> = microphone.iter().map(|&sample| sample.into()).collect();
    let mut far: Vec<f32> = reference.iter().map(|&sample| sample.into()).collect();
    far.resize(mic.len(), 0.0);
    let Some(delays) = find_echo(&mic, &far) else {
        return kept.to_vec();
    };
    let echo = predict_echo(&mic, &delayed(&far, &delays));
    let rest: Vec<f32> = mic
        .iter()
        .zip(&echo)
        .map(|(mic, echo)| mic - echo)
        .collect();
    let cleaned = &quieten_rest(&rest, &echo)[mic.len() - kept.len()..];
    // A filter that made things louder has learned nothing useful.
    if power(cleaned) > power(&mic[mic.len() - kept.len()..]) {
        return kept.to_vec();
    }
    // The cast saturates, so a loud sample can't wrap around.
    cleaned.iter().map(|&x| x.round() as i16).collect()
}

fn power(samples: &[f32]) -> f32 {
    samples.iter().map(|x| x * x).sum::<f32>() / samples.len().max(1) as f32
}

/// `samples[at]`, or silence outside the recording.
fn sample(samples: &[f32], at: isize) -> f32 {
    usize::try_from(at)
        .ok()
        .and_then(|at| samples.get(at))
        .copied()
        .unwrap_or(0.0)
}

struct Fft {
    size: usize,
    forward: Arc<dyn RealToComplex<f32>>,
    inverse: Arc<dyn ComplexToReal<f32>>,
    scratch: Vec<Complex32>,
}

impl Fft {
    fn new(size: usize) -> Self {
        let mut planner = RealFftPlanner::new();
        let forward = planner.plan_fft_forward(size);
        let inverse = planner.plan_fft_inverse(size);
        let scratch = forward.get_scratch_len().max(inverse.get_scratch_len());
        Self {
            size,
            forward,
            inverse,
            scratch: vec![Complex32::default(); scratch],
        }
    }

    /// Uses `signal` as working space.
    fn forward(&mut self, signal: &mut [f32], spectrum: &mut [Complex32]) {
        self.forward
            .process_with_scratch(signal, spectrum, &mut self.scratch)
            .expect("the buffers fit the transform");
    }

    /// Uses `spectrum` as working space.
    fn inverse(&mut self, spectrum: &mut [Complex32], signal: &mut [f32]) {
        // The first and last bins of a real signal have no imaginary part.
        spectrum[0].im = 0.0;
        spectrum[self.size / 2].im = 0.0;
        self.inverse
            .process_with_scratch(spectrum, signal, &mut self.scratch)
            .expect("the buffers fit the transform");
        for x in signal {
            *x /= self.size as f32;
        }
    }
}

/// The echo's delay from sample `from` on: `lag` samples there, growing by `slope` per sample.
struct Delay {
    from: usize,
    lag: f32,
    slope: f32,
}

/// How strongly each lag shows up in each window, where 1 is chance, with the window's start.
fn lag_scores(mic: &[f32], far: &[f32]) -> Vec<(usize, Vec<f32>)> {
    // Centres the search between the earliest and the latest lag.
    const SHIFT: usize = (LATE - EARLY) / 2;
    let size = 2 * WINDOW;
    let mut fft = Fft::new(size);
    let mut spectra = [(); 2].map(|()| vec![Complex32::default(); WINDOW + 1]);
    let mut buffer = vec![0.0; size];
    let mut windows = Vec::new();
    for start in (0..mic.len()).step_by(WINDOW_STEP) {
        let length = WINDOW.min(mic.len() - start);
        // The window before this one already covers a short end.
        if start > 0 && length <= WINDOW_STEP {
            break;
        }
        for (track, shift, spectrum) in [(mic, 0, 0), (far, SHIFT, 1)] {
            buffer.fill(0.0);
            for (i, x) in buffer[..length].iter_mut().enumerate() {
                let fade = (PI * i as f32 / length as f32).sin();
                *x = fade * sample(track, start as isize + i as isize - shift as isize);
            }
            if power(&buffer[..length]) < SILENT_POWER && spectrum == 1 {
                buffer.fill(0.0);
            }
            fft.forward(&mut buffer, &mut spectra[spectrum]);
        }
        // Every pitch counts the same, so the peak is sharp even for a steady voice.
        let (mine, theirs) = spectra.split_at_mut(1);
        for (bin, (a, b)) in mine[0].iter_mut().zip(&theirs[0]).enumerate() {
            let pitch = bin as f32 * RATE / size as f32;
            let product = *a * b.conj();
            *a = if (200.0..5_000.0).contains(&pitch) {
                product / (product.norm() + 1.0)
            } else {
                Complex32::default()
            };
        }
        fft.inverse(&mut spectra[0], &mut buffer);
        let mut scores: Vec<f32> = (0..LAGS)
            .map(|i| buffer[(i + size - EARLY - SHIFT) % size].powi(2))
            .collect();
        let chance = scores.iter().sum::<f32>() / LAGS as f32;
        if chance > 0.0 {
            for score in &mut scores {
                *score = (*score / chance - CHANCE).max(0.0);
            }
            windows.push((start, scores));
        }
    }
    windows
}

/// Follows the echo's delay through the recording. It may drift, because two devices never
/// run at exactly the same speed, and jump, where `capture` filled a gap. Returns `None`
/// when the tracks have nothing in common.
fn find_echo(mic: &[f32], far: &[f32]) -> Option<Vec<Delay>> {
    let windows = lag_scores(mic, far);
    // The best path to every lag so far, and the lag each step came from.
    let mut best = vec![0.0; LAGS];
    let mut steps = Vec::new();
    for (_, scores) in &windows {
        let (top, top_score) = strongest(&best);
        let (next, from): (Vec<f32>, Vec<usize>) = (0..LAGS)
            .map(|lag| {
                let near = lag.saturating_sub(MAX_DRIFT)..(lag + MAX_DRIFT + 1).min(LAGS);
                let (score, from) = near
                    .map(|from| (best[from] - DRIFT_COST * from.abs_diff(lag) as f32, from))
                    .fold((top_score - JUMP_COST, top), |a, b| {
                        if b.0 > a.0 || (b.0 == a.0 && b.1 == lag) {
                            b
                        } else {
                            a
                        }
                    });
                (score + scores[lag], from)
            })
            .unzip();
        best = next;
        steps.push(from);
    }
    let (mut lag, score) = strongest(&best);
    if score < MIN_SCORE + MIN_SCORE_STEP * windows.len() as f32 {
        return None;
    }
    let mut path: Vec<(f32, f32)> = Vec::new();
    for ((start, _), from) in windows.iter().zip(&steps).rev() {
        path.push(((start + WINDOW / 2) as f32, lag as f32 - EARLY as f32));
        lag = from[lag];
    }
    path.reverse();

    // A straight line through each stretch between jumps.
    let mut delays = Vec::new();
    for stretch in path.chunk_by(|a, b| (a.1 - b.1).abs() <= MAX_DRIFT as f32) {
        let count = stretch.len() as f32;
        let time = stretch.iter().map(|point| point.0).sum::<f32>() / count;
        let lag = stretch.iter().map(|point| point.1).sum::<f32>() / count;
        let (mut together, mut spread) = (0.0, 0.0);
        for point in stretch {
            together += (point.0 - time) * (point.1 - lag);
            spread += (point.0 - time).powi(2);
        }
        let slope = if spread > 0.0 { together / spread } else { 0.0 };
        let from = if delays.is_empty() {
            0
        } else {
            stretch[0].0 as usize - WINDOW_STEP / 2
        };
        let drift = slope * (stretch[stretch.len() - 1].0 - stretch[0].0);
        delays.push(if drift.abs() < 1.0 {
            // The clocks agree, so the reference can stay as it was recorded.
            Delay {
                from,
                lag: lag.round(),
                slope: 0.0,
            }
        } else {
            Delay {
                from,
                lag: lag + slope * (from as f32 - time),
                slope,
            }
        });
    }
    Some(delays)
}

/// The largest score and where it is.
fn strongest(scores: &[f32]) -> (usize, f32) {
    scores
        .iter()
        .copied()
        .enumerate()
        .fold((0, f32::MIN), |a, b| if b.1 > a.1 { b } else { a })
}

/// The computer's track moved to where its echo is in the microphone's, less `LEAD`.
fn delayed(far: &[f32], delays: &[Delay]) -> Vec<f32> {
    /// Samples on each side that make up one between two others.
    const REACH: usize = 8;
    /// Steps between two samples.
    const FINE: usize = 256;
    let weights: Vec<[f32; 2 * REACH]> = (0..=FINE)
        .map(|step| {
            std::array::from_fn(|i| {
                let x = i as f32 - REACH as f32 + step as f32 / FINE as f32;
                let fade = 0.5 + 0.5 * (PI * x / REACH as f32).cos();
                let wave = if x == 0.0 {
                    1.0
                } else {
                    (PI * x).sin() / (PI * x)
                };
                fade * wave
            })
        })
        .collect();
    let mut moved = Vec::with_capacity(far.len());
    for (i, delay) in delays.iter().enumerate() {
        let end = delays.get(i + 1).map_or(far.len(), |next| next.from);
        for at in delay.from..end {
            let lag = delay.lag - LEAD + delay.slope * (at - delay.from) as f32;
            let whole = lag.floor();
            let step = ((lag - whole) * FINE as f32).round() as usize;
            let at = at as isize - whole as isize;
            moved.push(if step == 0 {
                sample(far, at)
            } else {
                let first = at - REACH as isize;
                let weights = weights[step].iter().enumerate();
                weights
                    .map(|(i, weight)| weight * sample(far, first + i as isize))
                    .sum()
            });
        }
    }
    moved
}

/// The echo of `far` in `mic`. Each part of the filter covers one block of the echo's tail,
/// and for each pitch it keeps how unsure it is. It learns fast while unsure and alone
/// with the echo, and barely moves while the user talks.
fn predict_echo(mic: &[f32], far: &[f32]) -> Vec<f32> {
    const BINS: usize = BLOCK + 1;
    let blocks = mic.len().div_ceil(BLOCK);
    let mut fft = Fft::new(2 * BLOCK);
    let mut buffer = vec![0.0; 2 * BLOCK];
    let mut spectra = vec![[Complex32::default(); BINS]; blocks];
    for (block, spectrum) in spectra.iter_mut().enumerate() {
        for (i, x) in buffer.iter_mut().enumerate() {
            *x = sample(far, (block * BLOCK + i) as isize - BLOCK as isize);
        }
        fft.forward(&mut buffer, spectrum);
    }

    let mut filter = [[Complex32::default(); BINS]; PARTS];
    let mut unsure = [[1.0_f32; BINS]; PARTS];
    let mut work = [Complex32::default(); BINS];
    let mut error = [Complex32::default(); BINS];
    let mut echo = vec![0.0; blocks * BLOCK];
    // What is left in each block without the echo: the user's voice and the room's noise.
    let mut left = vec![[0.0_f32; BINS]; blocks];
    let mut near = left.clone();
    for learning in [true, false] {
        let mut recent = [0.0_f32; BINS];
        for step in 0..blocks {
            // Learning backwards ends with the room as it is at the start.
            let block = if learning { blocks - 1 - step } else { step };
            let parts = PARTS.min(block + 1);
            work.fill(Complex32::default());
            for part in 0..parts {
                for bin in 0..BINS {
                    work[bin] += filter[part][bin] * spectra[block - part][bin];
                }
            }
            fft.inverse(&mut work, &mut buffer);
            let predicted = &mut echo[block * BLOCK..][..BLOCK];
            predicted.copy_from_slice(&buffer[BLOCK..]);
            buffer.fill(0.0);
            for (i, x) in buffer[BLOCK..].iter_mut().enumerate() {
                *x = sample(mic, (block * BLOCK + i) as isize) - predicted[i];
            }
            fft.forward(&mut buffer, &mut error);

            let mut total = [0.0_f32; BINS];
            for bin in 0..BINS {
                let now = error[bin].norm_sqr();
                left[block][bin] = now;
                total[bin] = if learning {
                    recent[bin] = 0.5 * (recent[bin] + now);
                    recent[bin].max(now)
                } else {
                    near[block][bin].max(0.5 * now)
                }
                .max(1.0);
                for part in 0..parts {
                    total[bin] += 0.5 * unsure[part][bin] * spectra[block - part][bin].norm_sqr();
                }
            }
            for part in 0..parts {
                let spectrum = &spectra[block - part];
                for bin in 0..BINS {
                    work[bin] =
                        spectrum[bin].conj() * error[bin] * (unsure[part][bin] / total[bin]);
                }
                // Each part is only one block long.
                fft.inverse(&mut work, &mut buffer);
                buffer[BLOCK..].fill(0.0);
                fft.forward(&mut buffer, &mut work);
                for bin in 0..BINS {
                    filter[part][bin] += work[bin];
                    let trust = 0.5 * unsure[part][bin] / total[bin] * spectrum[bin].norm_sqr();
                    unsure[part][bin] = MEMORY.powi(2) * (1.0 - trust) * unsure[part][bin]
                        + (1.0 - MEMORY.powi(2)) * filter[part][bin].norm_sqr();
                }
            }
        }
        if learning {
            // The second pass knows when the user talks before it gets there.
            for (block, near) in near.iter_mut().enumerate() {
                let around = &left[block.saturating_sub(1)..(block + 2).min(blocks)];
                for (bin, near) in near.iter_mut().enumerate() {
                    *near = around.iter().map(|left| left[bin]).sum::<f32>() / around.len() as f32;
                }
            }
            for x in unsure.as_flattened_mut() {
                *x = x.max(0.01);
            }
        }
    }
    echo.truncate(mic.len());
    echo
}

/// Turns down what the filter left of the echo. For each pitch, the moments with the least
/// left over show how much the filter misses, and only where about that much is left does the
/// sound get quieter. The user's voice is louder than that, so it stays.
fn quieten_rest(rest: &[f32], echo: &[f32]) -> Vec<f32> {
    const BINS: usize = FRAME / 2 + 1;
    let frames = rest.len().div_ceil(HOP) + 1;
    let mut fft = Fft::new(FRAME);
    let mut buffer = vec![0.0; FRAME];
    let window: Vec<f32> = (0..FRAME)
        .map(|i| (PI * (i as f32 + 0.5) / FRAME as f32).sin())
        .collect();
    let mut analyse = |signal: &[f32]| {
        let mut spectra = vec![[Complex32::default(); BINS]; frames];
        for (frame, spectrum) in spectra.iter_mut().enumerate() {
            for (i, x) in buffer.iter_mut().enumerate() {
                *x = window[i] * sample(signal, (frame * HOP + i) as isize - HOP as isize);
            }
            fft.forward(&mut buffer, spectrum);
        }
        let powers = smooth_powers(&spectra);
        (spectra, powers)
    };
    let (mut spectra, rest_power) = analyse(rest);
    let (_, echo_power) = analyse(echo);

    let mut missed = [0.0_f32; BINS];
    for (bin, missed) in missed.iter_mut().enumerate() {
        let mut levels: Vec<f32> = echo_power.iter().map(|power| power[bin]).collect();
        levels.sort_by(f32::total_cmp);
        let loud = (0.1 * levels[frames * 9 / 10]).max(200.0);
        let mut shares: Vec<f32> = (0..frames)
            .filter(|&frame| echo_power[frame][bin] > loud)
            .map(|frame| rest_power[frame][bin] / echo_power[frame][bin])
            .collect();
        // Too little to judge from, so nothing is turned down.
        if shares.len() >= 20 {
            shares.sort_by(f32::total_cmp);
            *missed = MARGIN * shares[shares.len() / 4].min(1.0);
        }
    }

    let mut output = vec![0.0; (frames + 1) * HOP];
    for (frame, spectrum) in spectra.iter_mut().enumerate() {
        for bin in 0..BINS {
            let echo = missed[bin] * echo_power[frame][bin];
            spectrum[bin] *= (1.0 - echo / rest_power[frame][bin].max(1.0)).max(MIN_GAIN);
        }
        fft.inverse(spectrum, &mut buffer);
        for (i, x) in buffer.iter().enumerate() {
            output[frame * HOP + i] += window[i] * x;
        }
    }
    output[HOP..][..rest.len()].to_vec()
}

/// The power at each moment and pitch, averaged with its neighbours.
fn smooth_powers<const BINS: usize>(spectra: &[[Complex32; BINS]]) -> Vec<[f32; BINS]> {
    let across: Vec<[f32; BINS]> = spectra
        .iter()
        .map(|spectrum| {
            std::array::from_fn(|bin| {
                let around = &spectrum[bin.saturating_sub(2)..(bin + 3).min(BINS)];
                around.iter().map(Complex32::norm_sqr).sum::<f32>() / around.len() as f32
            })
        })
        .collect();
    (0..across.len())
        .map(|frame| {
            let around = &across[frame.saturating_sub(1)..(frame + 2).min(across.len())];
            std::array::from_fn(|bin| {
                around.iter().map(|powers| powers[bin]).sum::<f32>() / around.len() as f32
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The audio the caller passes ahead of the piece it wants.
    const WARM_UP: usize = 10 * RATE as usize;
    const LENGTH: usize = 16 * RATE as usize;

    /// Repeatable noise from -1 to 1.
    struct Noise(u32);

    impl Noise {
        fn next(&mut self) -> f32 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 17;
            self.0 ^= self.0 << 5;
            self.0 as f32 / u32::MAX as f32 * 2.0 - 1.0
        }
    }

    /// The user's voice, and another one made from the same clip played backwards.
    fn voices() -> (Vec<f32>, Vec<f32>) {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/jfk.wav");
        let clip: Vec<f32> = hound::WavReader::open(path)
            .unwrap()
            .samples::<i16>()
            .map(|sample| sample.unwrap().into())
            .collect();
        let near = clip.iter().cycle().skip(3_000).take(LENGTH);
        let far = clip.iter().rev().cycle().skip(40_000).take(LENGTH);
        (near.copied().collect(), far.copied().collect())
    }

    /// `voice` as the microphone hears it from the speakers: at 30% of its level, `delay(at)`
    /// samples late, with 200 ms of fading reflections and a little noise.
    fn echo_of(voice: &[f32], delay: impl Fn(usize) -> f32) -> Vec<f32> {
        let mut noise = Noise(77);
        let mut room = vec![(0, 1.0)];
        for at in (20..3_200).step_by(23) {
            room.push((at, 0.5 * noise.next() * (-(at as f32) / 460.0).exp()));
        }
        (0..voice.len())
            .map(|at| {
                let from = at as f32 - delay(at);
                let (whole, part) = (from.floor(), from - from.floor());
                let heard: f32 = room
                    .iter()
                    .map(|&(late, level)| {
                        let at = whole as isize - late;
                        level * (sample(voice, at) * (1.0 - part) + sample(voice, at + 1) * part)
                    })
                    .sum();
                0.3 * heard + 8.0 * noise.next()
            })
            .collect()
    }

    fn pcm(samples: &[f32]) -> Vec<i16> {
        samples.iter().map(|x| x.round() as i16).collect()
    }

    fn mix(a: &[f32], b: &[f32]) -> Vec<f32> {
        a.iter().zip(b).map(|(a, b)| a + b).collect()
    }

    fn decibels(ratio: f32) -> f32 {
        10.0 * ratio.log10()
    }

    /// How much quieter `clean` makes an echo nobody talks over, in decibels.
    fn reduction(echo: &[f32], far: &[f32]) -> f32 {
        let cleaned = clean(&pcm(echo), &pcm(far), WARM_UP);
        assert_eq!(cleaned.len(), echo.len() - WARM_UP);
        let cleaned: Vec<f32> = cleaned.into_iter().map(f32::from).collect();
        decibels(power(&echo[WARM_UP..]) / power(&cleaned))
    }

    /// How far `heard` is from the user's voice alone, in decibels.
    fn error(heard: &[f32], near: &[f32]) -> f32 {
        let difference: Vec<f32> = heard.iter().zip(near).map(|(a, b)| a - b).collect();
        decibels(power(&difference) / power(near))
    }

    #[test]
    fn removes_an_echo_at_any_delay() {
        let (_, far) = voices();
        for delay in [-800.0, 800.0, 4_800.0, 12_800.0] {
            let reduced = reduction(&echo_of(&far, |_| delay), &far);
            println!("delay {delay}: {reduced:.1} dB quieter");
            assert!(reduced > 25.0, "{reduced} dB at {delay}");
        }
    }

    #[test]
    fn follows_a_delay_that_drifts_or_jumps() {
        let (_, far) = voices();
        let drift = reduction(&echo_of(&far, |at| 1_600.0 - at as f32 * 5e-5), &far);
        let jump = |at| if at < 8 * 16_000 { 1_600.0 } else { 7_200.0 };
        let jump = reduction(&echo_of(&far, jump), &far);
        println!("drift: {drift:.1} dB quieter, jump: {jump:.1} dB quieter");
        assert!(drift > 20.0 && jump > 20.0, "{drift} dB, {jump} dB");
    }

    #[test]
    fn keeps_the_users_voice_while_both_talk() {
        let (near, far) = voices();
        // Speakers turned up until the echo is about as loud as the user.
        let loud: Vec<f32> = far.iter().map(|x| 2.5 * x).collect();
        let both = mix(&near, &echo_of(&loud, |_| 1_600.0));
        let cleaned: Vec<f32> = clean(&pcm(&both), &pcm(&far), WARM_UP)
            .into_iter()
            .map(f32::from)
            .collect();
        let (near, both) = (&near[WARM_UP..], &both[WARM_UP..]);
        let (before, after) = (error(both, near), error(&cleaned, near));
        let together: f32 = cleaned.iter().zip(near).map(|(a, b)| a * b).sum();
        let alike = together / near.len() as f32 / (power(&cleaned) * power(near)).sqrt();
        println!("error {before:.1} dB before, {after:.1} dB after, correlation {alike:.4}");
        assert!(
            after < -15.0 && after < before - 10.0,
            "{before} to {after}"
        );
        assert!(alike > 0.98, "{alike}");
    }

    #[test]
    fn leaves_a_microphone_without_echo_alone() {
        let (near, far) = voices();
        let mic = pcm(&near);
        // Headphones: the others talk, and the microphone doesn't hear them.
        assert_eq!(clean(&mic, &pcm(&far), WARM_UP), mic[WARM_UP..]);
        // Nobody else talks.
        assert_eq!(clean(&mic, &vec![0; LENGTH], WARM_UP), mic[WARM_UP..]);
        assert_eq!(clean(&mic, &[], 0), mic);
    }

    #[test]
    fn accepts_any_length() {
        let (_, far) = voices();
        let mic = pcm(&echo_of(&far, |_| 800.0));
        let far = pcm(&far);
        assert!(clean(&[], &[], 0).is_empty());
        assert!(clean(&[], &far, 5).is_empty());
        assert!(clean(&mic[..100], &far, 200).is_empty());
        for (length, reference, keep_from) in [
            (1, 1, 0),
            (100, 7, 3),
            (40_001, 50_000, 40_000),
            (50_000, 40_001, 0),
        ] {
            let cleaned = clean(&mic[..length], &far[..reference], keep_from);
            assert_eq!(cleaned.len(), length - keep_from);
        }
    }
}
