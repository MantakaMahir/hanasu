//! Records the microphone and the computer's sound at the same time, each into
//! its own growing WAV file, so a crash loses at most the last second.
//!
//! The computer's sound comes from the default output device: WASAPI loopback on
//! Windows, the PulseAudio or PipeWire monitor source on Linux, and a Core Audio
//! process tap on macOS 14.6 or later.

use super::awake::Awake;
use super::wav::{PER_MS, RATE, Writer};
use crate::audio;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{ErrorKind, FromSample, SampleFormat, SizedSample};
use rubato::audioadapter_buffers::direct::InterleavedSlice;
use rubato::{Fft, FixedSync, Resampler};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};

pub const MAX_DURATION: Duration = Duration::from_secs(3 * 60 * 60);
const NO_INPUT_TIMEOUT: Duration = Duration::from_secs(5);
/// A track that falls this far behind the clock gets silence, since loopback
/// capture delivers nothing while the computer is quiet.
const GAP_FRAMES: u64 = 500 * PER_MS;
const DISK_ERROR: &str = "Hanasu couldn't keep saving the recording. Check that your disk has free space. The audio saved so far is kept.";

/// State shared between the recording thread, the live transcriber, and the window.
#[derive(Default)]
pub struct Shared {
    pub stop: AtomicBool,
    /// Nothing is recorded while this is set, and the tracks continue where they left off.
    pub paused: AtomicBool,
    /// Set once the files are complete and `frames` is final.
    pub done: AtomicBool,
    /// Frames of each track already on disk.
    pub frames: [AtomicU64; 2],
    /// The loudest recent sample of each track, in thousandths.
    pub levels: [AtomicU32; 2],
    pub elapsed_ms: AtomicU64,
}

pub struct Options {
    pub tracks: [PathBuf; 2],
    pub microphone: Option<String>,
    pub channel: Option<u16>,
    pub system_audio: bool,
    /// Where to go on from in a meeting that was already recorded once.
    pub start_ms: u64,
}

pub struct Outcome {
    pub duration_ms: u64,
    /// Whether the computer's sound was recorded.
    pub system_audio: bool,
    /// Something the user should know about a recording that was still saved.
    pub problem: Option<&'static str>,
}

pub enum Report {
    /// The microphone is open. Carries why the computer's sound isn't recorded, if it isn't.
    Started(Option<&'static str>),
    Progress,
    Finished(Result<Outcome, &'static str>),
}

enum Packet {
    Audio(usize, Vec<f32>),
    Failed(usize, ErrorKind),
}

/// Records until `shared.stop` is set, the microphone fails, or three hours pass.
/// Tracks that exist already continue after what they hold.
pub fn run(options: Options, shared: &Shared, report: &dyn Fn(Report)) {
    let awake = Awake::hold();
    let result = record(options, shared, report);
    drop(awake);
    shared.done.store(true, Ordering::Release);
    report(Report::Finished(result));
}

/// How long the meeting has recorded, without the time it was paused.
struct Clock {
    before: Duration,
    started: Instant,
    paused_at: Option<Instant>,
    paused: Duration,
}

impl Clock {
    fn new(before: Duration, started: Instant) -> Self {
        Self {
            before,
            started,
            paused_at: None,
            paused: Duration::ZERO,
        }
    }

    fn set_paused(&mut self, paused: bool) {
        match self.paused_at {
            None if paused => self.paused_at = Some(Instant::now()),
            Some(at) if !paused => {
                self.paused += at.elapsed();
                self.paused_at = None;
            }
            _ => {}
        }
    }

    fn is_paused(&self) -> bool {
        self.paused_at.is_some()
    }

    fn elapsed(&self) -> Duration {
        self.paused_at
            .map_or_else(|| self.started.elapsed(), |at| at - self.started)
            .saturating_sub(self.paused)
            + self.before
    }
}

struct Track {
    writer: Writer,
    resampler: Downsampler,
}

fn record(
    options: Options,
    shared: &Shared,
    report: &dyn Fn(Report),
) -> Result<Outcome, &'static str> {
    let (sender, packets) = mpsc::channel();
    let (microphone, rate) = open_microphone(&options, sender.clone())?;
    let files = "Hanasu couldn't create the recording files. Check that your disk has free space.";
    let mut tracks: [Option<Track>; 2] = [
        Some(Track {
            writer: open_track(&options, 0).map_err(|_| files)?,
            resampler: Downsampler::new(rate)?,
        }),
        None,
    ];
    let mut system = None;
    let system_problem = if options.system_audio {
        match open_system(sender) {
            Ok((stream, rate)) => match (open_track(&options, 1), Downsampler::new(rate)) {
                (Ok(writer), Ok(resampler)) => {
                    tracks[1] = Some(Track { writer, resampler });
                    system = Some(stream);
                    None
                }
                _ => Some(files),
            },
            Err(problem) => Some(problem),
        }
    } else {
        None
    };
    report(Report::Started(system_problem));

    let before = Duration::from_millis(options.start_ms);
    let mut clock = Clock::new(before, Instant::now());
    let mut last_sync = clock.started;
    let mut last_report = clock.started;
    let mut heard = false;
    let mut problem = system_problem;
    let mut output = Vec::new();
    let result = loop {
        clock.set_paused(shared.paused.load(Ordering::Relaxed));
        match packets.recv_timeout(Duration::from_millis(50)) {
            Ok(Packet::Audio(index, samples)) => {
                heard |= index == 0;
                if !clock.is_paused() {
                    let peak = samples
                        .iter()
                        .fold(0.0_f32, |peak, sample| peak.max(sample.abs()));
                    shared.levels[index]
                        .fetch_max((peak.clamp(0.0, 1.0) * 1000.0) as u32, Ordering::Relaxed);
                    if let Some(track) = &mut tracks[index]
                        && let Err(error) = append(track, &samples, clock.elapsed(), &mut output)
                    {
                        break Err(error);
                    }
                }
            }
            Ok(Packet::Failed(index, kind)) if !ignorable(kind) => {
                if index == 0 {
                    problem = Some(audio::microphone_error(kind));
                    break Ok(());
                }
                if system.take().is_some() {
                    problem = Some(
                        "Hanasu stopped recording the computer's sound because the output device changed. The microphone kept recording.",
                    );
                }
            }
            Ok(Packet::Failed(..)) | Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break Ok(()),
        }
        let elapsed = clock.elapsed();
        if shared.stop.load(Ordering::Relaxed) || elapsed >= before + MAX_DURATION {
            break Ok(());
        }
        if !heard && elapsed >= before + NO_INPUT_TIMEOUT {
            problem = Some(
                "The microphone sent no audio. Check the input level and selected microphone in Settings → Sound.",
            );
            break Ok(());
        }
        if last_sync.elapsed() >= Duration::from_secs(1) {
            last_sync = Instant::now();
            if let Err(error) = sync(&mut tracks, shared) {
                break Err(error);
            }
        }
        if last_report.elapsed() >= Duration::from_millis(500) {
            last_report = Instant::now();
            shared
                .elapsed_ms
                .store(elapsed.as_millis() as u64, Ordering::Relaxed);
            report(Report::Progress);
        }
    };
    drop(microphone);
    drop(system);
    // Audio that arrived while the streams were closing.
    while let Ok(packet) = packets.try_recv() {
        if let Packet::Audio(index, samples) = packet
            && !clock.is_paused()
            && let Some(track) = &mut tracks[index]
        {
            let _ = append(track, &samples, clock.elapsed(), &mut output);
        }
    }
    let end = clock.elapsed().as_millis() as u64 * PER_MS;
    let mut frames = 0;
    let system_audio = tracks[1].is_some();
    for (index, track) in tracks.into_iter().enumerate() {
        let Some(mut track) = track else { continue };
        let behind = end.saturating_sub(track.writer.frames());
        if behind > GAP_FRAMES {
            let _ = track.writer.silence(behind);
        }
        let written = track.writer.finish().map_err(|_| DISK_ERROR)?;
        shared.frames[index].store(written, Ordering::Release);
        frames = frames.max(written);
    }
    result?;
    if let Some(problem) = problem
        && frames < (options.start_ms + 500) * PER_MS
    {
        return Err(problem);
    }
    Ok(Outcome {
        duration_ms: frames / PER_MS,
        system_audio,
        problem,
    })
}

/// A track ready for the next sound, with silence up to where this recording starts.
fn open_track(options: &Options, index: usize) -> std::io::Result<Writer> {
    let mut writer = Writer::append(&options.tracks[index])?;
    writer.silence((options.start_ms * PER_MS).saturating_sub(writer.frames()))?;
    Ok(writer)
}

fn append(
    track: &mut Track,
    samples: &[f32],
    elapsed: Duration,
    output: &mut Vec<f32>,
) -> Result<(), &'static str> {
    output.clear();
    track.resampler.push(samples, output)?;
    let expected = elapsed.as_millis() as u64 * PER_MS;
    let have = track.writer.frames() + output.len() as u64;
    if have + GAP_FRAMES < expected {
        track
            .writer
            .silence(expected - have)
            .map_err(|_| DISK_ERROR)?;
    }
    track.writer.write(output).map_err(|_| DISK_ERROR)
}

fn sync(tracks: &mut [Option<Track>; 2], shared: &Shared) -> Result<(), &'static str> {
    for (index, track) in tracks.iter_mut().enumerate() {
        if let Some(track) = track {
            track.writer.sync().map_err(|_| DISK_ERROR)?;
            shared.frames[index].store(track.writer.frames(), Ordering::Release);
        }
    }
    Ok(())
}

/// Recoverable glitches that still deliver audio.
fn ignorable(kind: ErrorKind) -> bool {
    matches!(
        kind,
        ErrorKind::Xrun | ErrorKind::RealtimeDenied | ErrorKind::DeviceChanged
    )
}

fn open_microphone(
    options: &Options,
    sender: Sender<Packet>,
) -> Result<(cpal::Stream, u32), &'static str> {
    let device = if let Some(id) = &options.microphone {
        audio::find_device(id)
            .ok_or("The selected microphone is unavailable. Choose another in Settings → Sound.")?
    } else {
        audio::audio_host()
            .default_input_device()
            .ok_or("No default microphone is available. Choose an input in Settings → Sound.")?
    };
    let config = device
        .default_input_config()
        .map_err(|error| audio::microphone_error(error.kind()))?;
    let channel = options
        .channel
        .map(|number| usize::from(number.saturating_sub(1)));
    if channel.is_some_and(|index| index >= usize::from(config.channels())) {
        return Err(
            "That input channel isn't available on this microphone. Choose another in Settings.",
        );
    }
    open(&device, config, 0, channel, sender).map_err(|error| audio::microphone_error(error.kind()))
}

fn open_system(sender: Sender<Packet>) -> Result<(cpal::Stream, u32), &'static str> {
    let (device, config) = system_device()?;
    open(&device, config, 1, None, sender).map_err(
        |_| "Hanasu couldn't record the computer's sound, so only your microphone is recorded.",
    )
}

#[cfg(any(windows, target_os = "macos"))]
fn system_device() -> Result<(cpal::Device, cpal::SupportedStreamConfig), &'static str> {
    #[cfg(target_os = "macos")]
    if !super::system_audio_supported() {
        return Err(
            "Recording the computer's sound needs macOS 14.6 or later, so only your microphone is recorded.",
        );
    }
    let error = "There's no sound output to record from, so only your microphone is recorded.";
    let device = cpal::default_host().default_output_device().ok_or(error)?;
    let config = device.default_output_config().map_err(|_| error)?;
    Ok((device, config))
}

#[cfg(target_os = "linux")]
fn system_device() -> Result<(cpal::Device, cpal::SupportedStreamConfig), &'static str> {
    let error = "Recording the computer's sound needs PulseAudio or PipeWire, so only your microphone is recorded.";
    let host = cpal::host_from_id(cpal::HostId::PulseAudio).map_err(|_| error)?;
    let output = host.default_output_device().ok_or(error)?;
    let monitor = format!("{}.monitor", output.id().map_err(|_| error)?);
    let device = host
        .input_devices()
        .map_err(|_| error)?
        .find(|device| device.id().is_ok_and(|id| id.to_string() == monitor))
        .ok_or(error)?;
    let config = device.default_input_config().map_err(|_| error)?;
    Ok((device, config))
}

fn open(
    device: &cpal::Device,
    native: cpal::SupportedStreamConfig,
    track: usize,
    channel: Option<usize>,
    sender: Sender<Packet>,
) -> Result<(cpal::Stream, u32), cpal::Error> {
    let config = native.config();
    macro_rules! stream {
        ($sample:ty) => {
            build::<$sample>(device, config, track, channel, sender)
        };
    }
    let stream = match native.sample_format() {
        SampleFormat::F32 => stream!(f32),
        SampleFormat::F64 => stream!(f64),
        SampleFormat::I8 => stream!(i8),
        SampleFormat::I16 => stream!(i16),
        SampleFormat::I24 => stream!(cpal::I24),
        SampleFormat::I32 => stream!(i32),
        SampleFormat::I64 => stream!(i64),
        SampleFormat::U8 => stream!(u8),
        SampleFormat::U16 => stream!(u16),
        SampleFormat::U24 => stream!(cpal::U24),
        SampleFormat::U32 => stream!(u32),
        SampleFormat::U64 => stream!(u64),
        _ => Err(ErrorKind::UnsupportedConfig.into()),
    }?;
    stream.play()?;
    Ok((stream, config.sample_rate))
}

fn build<T>(
    device: &cpal::Device,
    config: cpal::StreamConfig,
    track: usize,
    channel: Option<usize>,
    sender: Sender<Packet>,
) -> Result<cpal::Stream, cpal::Error>
where
    T: SizedSample,
    f32: FromSample<T>,
{
    let channels = usize::from(config.channels).max(1);
    let failures = sender.clone();
    device.build_input_stream(
        config,
        move |data: &[T], _| {
            let samples = data
                .chunks_exact(channels)
                .map(|frame| match channel {
                    Some(index) => frame[index].to_sample::<f32>(),
                    None => {
                        frame
                            .iter()
                            .map(|sample| sample.to_sample::<f32>())
                            .sum::<f32>()
                            / channels as f32
                    }
                })
                .collect();
            let _ = sender.send(Packet::Audio(track, samples));
        },
        move |error| {
            let _ = failures.send(Packet::Failed(track, error.kind()));
        },
        None,
    )
}

/// Converts a device's sample rate to 16 kHz piece by piece.
struct Downsampler {
    resampler: Option<Fft<f32>>,
    pending: Vec<f32>,
    /// Output frames still to drop, so both tracks start at the same moment.
    delay: usize,
}

impl Downsampler {
    fn new(rate: u32) -> Result<Self, &'static str> {
        let resampler = if rate == RATE || rate == 0 {
            None
        } else {
            Some(
                Fft::<f32>::new(rate as usize, RATE as usize, 1024, 1, FixedSync::Input)
                    .map_err(|_| "Couldn't convert this audio device's sample rate.")?,
            )
        };
        Ok(Self {
            delay: resampler
                .as_ref()
                .map_or(0, |resampler| resampler.output_delay()),
            resampler,
            pending: Vec::new(),
        })
    }

    fn push(&mut self, input: &[f32], output: &mut Vec<f32>) -> Result<(), &'static str> {
        let Some(resampler) = &mut self.resampler else {
            output.extend_from_slice(input);
            return Ok(());
        };
        let error = "Couldn't convert this audio device's sample rate.";
        self.pending.extend_from_slice(input);
        let mut used = 0;
        loop {
            let needed = resampler.input_frames_next();
            if self.pending.len() - used < needed {
                break;
            }
            let piece = InterleavedSlice::new(&self.pending[used..used + needed], 1, needed)
                .map_err(|_| error)?;
            let data = resampler
                .process(&piece, None)
                .map_err(|_| error)?
                .take_data();
            let skip = self.delay.min(data.len());
            self.delay -= skip;
            output.extend_from_slice(&data[skip..]);
            used += needed;
        }
        self.pending.drain(..used);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn device_audio_becomes_16_khz_with_the_same_duration() {
        for rate in [16_000, 44_100, 48_000] {
            let mut downsampler = Downsampler::new(rate).unwrap();
            let mut output = Vec::new();
            let second: Vec<f32> = (0..rate)
                .map(|index| (index as f32 * 0.05).sin() * 0.5)
                .collect();
            for piece in second.chunks(441) {
                downsampler.push(piece, &mut output).unwrap();
            }
            for piece in second.chunks(480) {
                downsampler.push(piece, &mut output).unwrap();
            }
            let expected = 2 * RATE as usize;
            assert!(
                output.len() + 2048 >= expected && output.len() <= expected,
                "{rate}: {}",
                output.len()
            );
        }
    }

    #[test]
    fn paused_time_does_not_count() {
        let mut clock = Clock::new(Duration::ZERO, Instant::now() - Duration::from_secs(10));
        clock.paused_at = Some(Instant::now() - Duration::from_secs(4));
        assert!(clock.is_paused() && clock.elapsed().as_secs() == 6);
        clock.set_paused(true);
        assert_eq!(clock.elapsed().as_secs(), 6);
        clock.set_paused(false);
        assert!(!clock.is_paused() && clock.elapsed().as_secs() == 6);
        clock.set_paused(false);
        assert_eq!(clock.elapsed().as_secs(), 6);
    }

    #[test]
    fn device_glitches_do_not_stop_a_meeting() {
        assert!(ignorable(ErrorKind::Xrun));
        assert!(ignorable(ErrorKind::DeviceChanged));
        assert!(!ignorable(ErrorKind::DeviceNotAvailable));
    }

    /// Run by hand with `--ignored` while something plays, to hear the real output device.
    #[test]
    #[ignore = "records this computer's sound output"]
    fn loopback_records_what_the_computer_plays() {
        let (sender, packets) = mpsc::channel();
        let (stream, rate) = open_system(sender).unwrap();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("others.wav");
        let mut track = Track {
            writer: Writer::create(&path).unwrap(),
            resampler: Downsampler::new(rate).unwrap(),
        };
        let started = Instant::now();
        let mut output = Vec::new();
        let mut peak = 0.0_f32;
        while started.elapsed() < Duration::from_secs(6) {
            if let Ok(Packet::Audio(_, samples)) = packets.recv_timeout(Duration::from_millis(100))
            {
                peak = samples
                    .iter()
                    .fold(peak, |peak, sample| peak.max(sample.abs()));
                append(&mut track, &samples, started.elapsed(), &mut output).unwrap();
            }
        }
        drop(stream);
        let frames = track.writer.finish().unwrap();
        eprintln!("device rate {rate} Hz, {frames} frames at 16 kHz, peak {peak}");
        assert!(frames >= 5 * u64::from(RATE));
        assert!(peak > 0.01, "nothing was playing");
    }

    #[test]
    fn quiet_loopback_is_filled_with_silence_to_keep_tracks_aligned() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("others.wav");
        let mut track = Track {
            writer: Writer::create(&path).unwrap(),
            resampler: Downsampler::new(RATE).unwrap(),
        };
        append(
            &mut track,
            &[0.5; 160],
            Duration::from_secs(2),
            &mut Vec::new(),
        )
        .unwrap();
        let frames = track.writer.finish().unwrap();
        assert!(
            (2 * RATE as u64..2 * RATE as u64 + 4_000).contains(&frames),
            "{frames}"
        );
        assert_eq!(
            super::super::wav::read(&path, frames - 1, 1).unwrap(),
            [16_384]
        );
    }
}
