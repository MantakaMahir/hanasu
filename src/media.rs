//! Transcribes audio and video files of any length.
//!
//! Symphonia decodes the file a packet at a time. The audio is mixed to mono, resampled to
//! 16 kHz as it arrives, and cut at a quiet moment every minute or so. Each chunk is sent to
//! the transcription provider on its own, so a two-hour recording never sits in memory at once.

use crate::transcription::{self, Source, TranscriptionClient};
use rubato::audioadapter_buffers::direct::InterleavedSlice;
use rubato::{Fft, FixedSync, Resampler};
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant};
use symphonia::core::codecs::CodecParameters;
use symphonia::core::codecs::audio::{AudioDecoder, AudioDecoderOptions};
use symphonia::core::codecs::registry::CodecRegistry;
use symphonia::core::errors::Error as MediaError;
use symphonia::core::formats::probe::Hint;
use symphonia::core::formats::{FormatOptions, FormatReader, TrackType};
use symphonia::core::io::{MediaSourceStream, MediaSourceStreamOptions};
use symphonia::core::meta::MetadataOptions;

/// The sample rate every provider receives.
pub const RATE: u32 = 16_000;
/// A chunk ends at the quietest moment between these lengths, in samples.
const MIN_CHUNK: usize = 45 * RATE as usize;
const MAX_CHUNK: usize = 90 * RATE as usize;
/// Longer files are refused, which also bounds a file that never ends.
const MAX_LENGTH_MS: u64 = 12 * 60 * 60 * 1000;
/// A chunk of about 90 seconds is a 2.9 MB upload, so allow more than a dictation does.
const CHUNK_TIMEOUT: Duration = Duration::from_secs(180);

/// File extensions offered in the file picker. Others are still tried when dropped.
pub const EXTENSIONS: &[&str] = &[
    "mp3", "m4a", "m4b", "aac", "mp4", "m4v", "mov", "mkv", "mka", "webm", "ogg", "oga", "opus",
    "flac", "wav", "aif", "aiff", "caf",
];

pub const CANCELLED: &str = "File transcription cancelled.";
const UNREADABLE: &str = "Couldn't read this file. Choose an MP3, M4A, FLAC, OGG, Opus, WAV, MP4, MOV, MKV, or WebM file.";
const NO_AUDIO: &str = "This file has no audio track that Hanasu can read.";
const UNSUPPORTED_CODEC: &str =
    "This file's audio format isn't supported. Convert it to MP3, M4A, FLAC, or WAV and try again.";
const DAMAGED: &str = "Hanasu couldn't decode this file. It may be damaged or incomplete.";
const TOO_LONG: &str = "Choose a file up to 12 hours long.";

static CODECS: LazyLock<CodecRegistry> = LazyLock::new(|| {
    let mut registry = CodecRegistry::new();
    symphonia::default::register_enabled_codecs(&mut registry);
    registry.register_audio_decoder::<symphonia_opus::OpusDecoder>();
    registry
});

/// Reads one file and returns its audio as 16 kHz mono samples, a packet at a time.
pub struct MediaReader {
    format: Box<dyn FormatReader>,
    decoder: Box<dyn AudioDecoder>,
    track: u32,
    duration_ms: Option<u64>,
    resampler: Option<Resample>,
    interleaved: Vec<f32>,
    mono: Vec<f32>,
    ended: bool,
}

impl MediaReader {
    pub fn open(path: &Path) -> Result<Self, &'static str> {
        let file = std::fs::File::open(path)
            .map_err(|_| "Couldn't open this file. Check that it still exists.")?;
        let stream = MediaSourceStream::new(Box::new(file), MediaSourceStreamOptions::default());
        let mut hint = Hint::new();
        if let Some(extension) = path.extension().and_then(|extension| extension.to_str()) {
            hint.with_extension(&extension.to_ascii_lowercase());
        }
        let format = symphonia::default::get_probe()
            .probe(
                &hint,
                stream,
                FormatOptions::default(),
                MetadataOptions::default(),
            )
            .map_err(|_| UNREADABLE)?;
        let track = format
            .default_track(TrackType::Audio)
            .ok_or(NO_AUDIO)?
            .clone();
        let Some(CodecParameters::Audio(params)) = &track.codec_params else {
            return Err(NO_AUDIO);
        };
        let decoder = CODECS
            .make_audio_decoder(params, &AudioDecoderOptions::default())
            .map_err(|_| UNSUPPORTED_CODEC)?;
        let from_duration = track
            .time_base
            .zip(track.duration)
            .and_then(|(base, duration)| base.calc_duration(duration))
            .map(|time| (time.as_secs_f64() * 1000.0) as u64);
        let from_frames = track
            .num_frames
            .zip(params.sample_rate.filter(|&rate| rate > 0))
            .map(|(frames, rate)| frames.saturating_mul(1000) / u64::from(rate));
        Ok(Self {
            format,
            decoder,
            track: track.id,
            duration_ms: from_duration.or(from_frames).filter(|&ms| ms > 0),
            resampler: None,
            interleaved: Vec::new(),
            mono: Vec::new(),
            ended: false,
        })
    }

    /// The length the file declares, when it declares one.
    pub fn duration_ms(&self) -> Option<u64> {
        self.duration_ms
    }

    /// Appends the next decoded audio to `out`. Returns `false` once the file has ended.
    pub fn read(&mut self, out: &mut Vec<f32>) -> Result<bool, &'static str> {
        let mut failures = 0;
        loop {
            if self.ended {
                return Ok(false);
            }
            let packet = match self.format.next_packet() {
                Ok(Some(packet)) => packet,
                Ok(None) => return self.end(out),
                Err(MediaError::IoError(error))
                    if error.kind() == std::io::ErrorKind::UnexpectedEof =>
                {
                    return self.end(out);
                }
                Err(MediaError::ResetRequired) => return Err(UNSUPPORTED_CODEC),
                Err(_) => return Err(DAMAGED),
            };
            if packet.track_id != self.track {
                continue;
            }
            let decoded = match self.decoder.decode(&packet) {
                Ok(decoded) => decoded,
                // A damaged packet is skipped, as players do, unless the whole file is damaged.
                Err(MediaError::DecodeError(_) | MediaError::IoError(_)) => {
                    failures += 1;
                    if failures > 200 {
                        return Err(DAMAGED);
                    }
                    continue;
                }
                Err(_) => return Err(UNSUPPORTED_CODEC),
            };
            if decoded.frames() == 0 {
                continue;
            }
            let rate = decoded.spec().rate();
            let channels = decoded.spec().channels().count().max(1);
            decoded.copy_to_vec_interleaved(&mut self.interleaved);
            self.mono.clear();
            self.mono
                .extend(self.interleaved.chunks_exact(channels).map(|frame| {
                    frame.iter().map(|&sample| finite(sample)).sum::<f32>() / channels as f32
                }));
            if self
                .resampler
                .as_ref()
                .is_some_and(|resampler| resampler.rate != rate)
            {
                // The rate changed midway, which a few streams do. Finish the old rate first.
                if let Some(mut previous) = self.resampler.take() {
                    previous.finish(out)?;
                }
            }
            if self.resampler.is_none() {
                self.resampler = Some(Resample::new(rate)?);
            }
            if let Some(resampler) = &mut self.resampler {
                resampler.push(&self.mono, out)?;
            }
            return Ok(true);
        }
    }

    fn end(&mut self, out: &mut Vec<f32>) -> Result<bool, &'static str> {
        self.ended = true;
        if let Some(mut resampler) = self.resampler.take() {
            resampler.finish(out)?;
        }
        Ok(true)
    }
}

fn finite(sample: f32) -> f32 {
    if sample.is_finite() {
        sample.clamp(-1.0, 1.0)
    } else {
        0.0
    }
}

/// Resamples a stream to 16 kHz in fixed blocks, so memory stays flat for any length.
pub(crate) struct Resample {
    rate: u32,
    fft: Option<Fft<f32>>,
    pending: Vec<f32>,
    output: Vec<f32>,
    /// Output frames still to drop for the resampler's start-up delay.
    delay: usize,
    consumed: u64,
    produced: u64,
}

impl Resample {
    const ERROR: &'static str = "Couldn't resample the file's audio.";

    pub(crate) fn new(rate: u32) -> Result<Self, &'static str> {
        if !(1000..=768_000).contains(&rate) {
            return Err(UNSUPPORTED_CODEC);
        }
        let fft = (rate != RATE)
            .then(|| Fft::<f32>::new(rate as usize, RATE as usize, 1024, 1, FixedSync::Input))
            .transpose()
            .map_err(|_| Self::ERROR)?;
        let output = vec![0.0; fft.as_ref().map_or(0, |fft| fft.output_frames_max())];
        let delay = fft.as_ref().map_or(0, |fft| fft.output_delay());
        Ok(Self {
            rate,
            fft,
            pending: Vec::new(),
            output,
            delay,
            consumed: 0,
            produced: 0,
        })
    }

    pub(crate) fn push(&mut self, input: &[f32], out: &mut Vec<f32>) -> Result<(), &'static str> {
        self.consumed += input.len() as u64;
        let Some(fft) = &mut self.fft else {
            out.extend_from_slice(input);
            self.produced += input.len() as u64;
            return Ok(());
        };
        self.pending.extend_from_slice(input);
        let need = fft.input_frames_next();
        let mut start = 0;
        while self.pending.len() - start >= need {
            let block = &self.pending[start..start + need];
            let written = process(fft, block, &mut self.output)?;
            emit(
                &self.output[..written],
                &mut self.delay,
                out,
                &mut self.produced,
            );
            start += need;
        }
        self.pending.drain(..start);
        Ok(())
    }

    /// Flushes the resampler and trims the output to the exact resampled length.
    pub(crate) fn finish(&mut self, out: &mut Vec<f32>) -> Result<(), &'static str> {
        let Some(fft) = &mut self.fft else {
            return Ok(());
        };
        let expected =
            (self.consumed * u64::from(RATE) + u64::from(self.rate) / 2) / u64::from(self.rate);
        let mut rounds = 0;
        while self.produced < expected && rounds < 64 {
            let need = fft.input_frames_next();
            self.pending.resize(need, 0.0);
            let block = std::mem::take(&mut self.pending);
            let written = process(fft, &block, &mut self.output)?;
            emit(
                &self.output[..written],
                &mut self.delay,
                out,
                &mut self.produced,
            );
            rounds += 1;
        }
        let extra = self.produced.saturating_sub(expected) as usize;
        out.truncate(out.len().saturating_sub(extra));
        self.produced -= extra as u64;
        Ok(())
    }
}

fn process(fft: &mut Fft<f32>, block: &[f32], output: &mut [f32]) -> Result<usize, &'static str> {
    let frames = output.len();
    let input = InterleavedSlice::new(block, 1, block.len()).map_err(|_| Resample::ERROR)?;
    let mut buffer = InterleavedSlice::new_mut(output, 1, frames).map_err(|_| Resample::ERROR)?;
    let (_, written) = fft
        .process_into_buffer(&input, &mut buffer, None)
        .map_err(|_| Resample::ERROR)?;
    Ok(written)
}

fn emit(samples: &[f32], delay: &mut usize, out: &mut Vec<f32>, produced: &mut u64) {
    let skip = (*delay).min(samples.len());
    *delay -= skip;
    out.extend_from_slice(&samples[skip..]);
    *produced += (samples.len() - skip) as u64;
}

/// Collects 16 kHz audio and hands it out in chunks that end at quiet moments.
pub struct Chunker {
    samples: Vec<f32>,
    /// Samples handed out so far, which is where the buffered audio starts.
    start: u64,
    min: usize,
    max: usize,
}

pub struct Chunk {
    pub start: u64,
    pub samples: Vec<f32>,
}

impl Chunker {
    pub fn new(min: usize, max: usize) -> Self {
        Self {
            samples: Vec::with_capacity(max + RATE as usize),
            start: 0,
            min,
            max: max.max(min + 1),
        }
    }

    pub fn push(&mut self, samples: &[f32]) {
        self.samples.extend_from_slice(samples);
    }

    pub fn ready(&self) -> bool {
        self.samples.len() >= self.max
    }

    /// Samples received so far.
    pub fn received(&self) -> u64 {
        self.start + self.samples.len() as u64
    }

    /// The next chunk, once enough audio is buffered or the file has ended.
    pub fn take(&mut self, ended: bool) -> Option<Chunk> {
        let cut = if self.ready() {
            quietest(&self.samples, self.min, self.max)
        } else if ended && !self.samples.is_empty() {
            self.samples.len()
        } else {
            return None;
        };
        let rest = self.samples.split_off(cut);
        let samples = std::mem::replace(&mut self.samples, rest);
        let start = self.start;
        self.start += samples.len() as u64;
        Some(Chunk { start, samples })
    }
}

/// The middle of the quietest tenth of a second between `from` and `to`.
fn quietest(samples: &[f32], from: usize, to: usize) -> usize {
    let window = RATE as usize / 10;
    let step = window / 2;
    let to = to.min(samples.len());
    let mut best = (f32::INFINITY, to);
    let mut position = from;
    while position + window <= to {
        let energy: f32 = samples[position..position + window]
            .iter()
            .map(|sample| sample * sample)
            .sum();
        // Later wins a tie, which keeps chunks long through stretches of silence.
        if energy <= best.0 {
            best = (energy, position + window / 2);
        }
        position += step;
    }
    best.1
}

/// Digital silence and very short scraps are not worth a request; models invent text for them.
fn audible(samples: &[f32]) -> bool {
    samples.len() >= RATE as usize / 5 && samples.iter().any(|sample| sample.abs() > 0.003)
}

pub fn wav(samples: &[f32]) -> Result<Vec<u8>, &'static str> {
    let error = "Couldn't prepare the file's audio for transcription.";
    let mut bytes = Cursor::new(Vec::with_capacity(44 + samples.len() * 2));
    let spec = hound::WavSpec {
        channels: 1,
        sample_rate: RATE,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let mut writer = hound::WavWriter::new(&mut bytes, spec).map_err(|_| error)?;
    for &sample in samples {
        let pcm = (finite(sample) * 32_767.0).round() as i16;
        writer.write_sample(pcm).map_err(|_| error)?;
    }
    writer.finalize().map_err(|_| error)?;
    Ok(bytes.into_inner())
}

pub struct Segment {
    pub start_ms: u64,
    pub text: String,
}

pub struct FileTranscript {
    pub segments: Vec<Segment>,
    pub audio_ms: u64,
}

pub struct FileJob {
    pub id: u64,
    pub path: PathBuf,
    pub source: Source,
    pub dictionary: Vec<String>,
    pub languages: Vec<String>,
    pub cancel: Arc<AtomicBool>,
}

pub enum Update {
    Started {
        id: u64,
        total_ms: Option<u64>,
    },
    Progress {
        id: u64,
        done_ms: u64,
    },
    Finished {
        id: u64,
        result: Result<FileTranscript, &'static str>,
    },
}

/// Starts the thread that transcribes queued files one after another.
pub fn spawn(post: impl Fn(Update) + Send + 'static) -> Result<Sender<FileJob>, &'static str> {
    let (jobs, receiver) = mpsc::channel::<FileJob>();
    std::thread::Builder::new()
        .name("file-transcription".into())
        .spawn(move || {
            let mut client =
                TranscriptionClient::new().map(|client| client.with_request_timeout(CHUNK_TIMEOUT));
            while let Ok(job) = receiver.recv() {
                let result = match &mut client {
                    Ok(client) => transcribe(&job, client, &post),
                    Err(error) => Err(*error),
                };
                post(Update::Finished { id: job.id, result });
            }
        })
        .map_err(|_| "Couldn't start file transcription.")?;
    Ok(jobs)
}

fn transcribe(
    job: &FileJob,
    client: &mut TranscriptionClient,
    post: &impl Fn(Update),
) -> Result<FileTranscript, &'static str> {
    check(&job.cancel)?;
    let mut reader = MediaReader::open(&job.path)?;
    if reader.duration_ms().is_some_and(|ms| ms > MAX_LENGTH_MS) {
        return Err(TOO_LONG);
    }
    post(Update::Started {
        id: job.id,
        total_ms: reader.duration_ms(),
    });
    let mut chunker = Chunker::new(MIN_CHUNK, MAX_CHUNK);
    let mut segments = Vec::new();
    let mut decoded = Vec::new();
    let mut more = true;
    loop {
        check(&job.cancel)?;
        if more && !chunker.ready() {
            decoded.clear();
            more = reader.read(&mut decoded)?;
            chunker.push(&decoded);
            if chunker.received() * 1000 / u64::from(RATE) > MAX_LENGTH_MS {
                return Err(TOO_LONG);
            }
            continue;
        }
        let Some(chunk) = chunker.take(!more) else {
            break;
        };
        let start_ms = chunk.start * 1000 / u64::from(RATE);
        if audible(&chunk.samples)
            && let Some(text) = transcribe_chunk(job, client, &chunk.samples)?
        {
            let text = text.trim();
            if !text.is_empty() {
                segments.push(Segment {
                    start_ms,
                    text: text.into(),
                });
            }
        }
        post(Update::Progress {
            id: job.id,
            done_ms: (chunk.start + chunk.samples.len() as u64) * 1000 / u64::from(RATE),
        });
    }
    Ok(FileTranscript {
        segments,
        audio_ms: chunker.received() * 1000 / u64::from(RATE),
    })
}

fn transcribe_chunk(
    job: &FileJob,
    client: &mut TranscriptionClient,
    samples: &[f32],
) -> Result<Option<String>, &'static str> {
    let wav = wav(samples)?;
    let mut retried = false;
    let mut rate_limits = 0;
    loop {
        wait_until_ready(job, client)?;
        match client.transcribe_with_languages(
            &job.source,
            wav.clone(),
            &job.dictionary,
            &job.languages,
        ) {
            Ok(text) => return Ok(text),
            // A long file can outrun a rate limit; wait it out instead of losing the work.
            Err(transcription::RATE_LIMITED) if rate_limits < 20 => rate_limits += 1,
            // One retry rides out a dropped connection or a busy server.
            Err(_) if !retried => {
                retried = true;
                pause(&job.cancel, Duration::from_secs(5))?;
            }
            Err(error) => return Err(error),
        }
    }
}

fn wait_until_ready(job: &FileJob, client: &mut TranscriptionClient) -> Result<(), &'static str> {
    let started = Instant::now();
    while client.ready(job.source.destination()).is_err() {
        if started.elapsed() > Duration::from_secs(3600) {
            return Err(transcription::RATE_LIMITED);
        }
        pause(&job.cancel, Duration::from_millis(500))?;
    }
    Ok(())
}

fn pause(cancel: &AtomicBool, duration: Duration) -> Result<(), &'static str> {
    let until = Instant::now() + duration;
    while Instant::now() < until {
        check(cancel)?;
        std::thread::sleep(Duration::from_millis(100));
    }
    check(cancel)
}

fn check(cancel: &AtomicBool) -> Result<(), &'static str> {
    if cancel.load(Ordering::Relaxed) {
        Err(CANCELLED)
    } else {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(seconds: f32, rate: u32, amplitude: f32) -> Vec<f32> {
        (0..(seconds * rate as f32) as usize)
            .map(|index| {
                (index as f32 * 440.0 * std::f32::consts::TAU / rate as f32).sin() * amplitude
            })
            .collect()
    }

    #[test]
    fn chunks_end_in_the_quietest_moment_and_cover_every_sample() {
        let mut audio = tone(5.0, RATE, 0.5);
        let pause_at = audio.len() + RATE as usize / 4;
        audio.extend(std::iter::repeat_n(0.0, RATE as usize / 2));
        audio.extend(tone(5.0, RATE, 0.5));
        let mut chunker = Chunker::new(RATE as usize * 3, RATE as usize * 8);
        chunker.push(&audio);
        let first = chunker.take(false).unwrap();
        assert_eq!(first.start, 0);
        assert!(
            first.samples.len().abs_diff(pause_at) < RATE as usize / 4,
            "{}",
            first.samples.len()
        );
        assert!(chunker.take(false).is_none());
        let rest = chunker.take(true).unwrap();
        assert_eq!(rest.start, first.samples.len() as u64);
        assert_eq!(first.samples.len() + rest.samples.len(), audio.len());
        assert!(chunker.take(true).is_none());
        assert_eq!(chunker.received(), audio.len() as u64);
    }

    #[test]
    fn silence_and_scraps_are_not_sent() {
        assert!(!audible(&vec![0.0; RATE as usize * 3]));
        assert!(!audible(&tone(0.1, RATE, 0.5)));
        assert!(audible(&tone(1.0, RATE, 0.05)));
    }

    #[test]
    fn streaming_resampler_keeps_duration_for_common_rates() {
        for rate in [8_000, 16_000, 22_050, 44_100, 48_000, 96_000] {
            let input = tone(2.5, rate, 0.5);
            let mut resample = Resample::new(rate).unwrap();
            let mut out = Vec::new();
            // Uneven pieces, as packets arrive.
            for piece in input.chunks(1_153) {
                resample.push(piece, &mut out).unwrap();
            }
            resample.finish(&mut out).unwrap();
            assert_eq!(out.len(), 40_000, "rate {rate}");
            let middle = &out[18_000..22_000];
            let peak = middle
                .iter()
                .fold(0.0_f32, |peak, sample| peak.max(sample.abs()));
            assert!((peak - 0.5).abs() < 0.05, "rate {rate}: peak {peak}");
        }
    }

    #[test]
    fn decodes_a_wav_file_to_16khz_mono() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("stereo.wav");
        let spec = hound::WavSpec {
            channels: 2,
            sample_rate: 44_100,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        };
        let mut writer = hound::WavWriter::create(&path, spec).unwrap();
        for sample in tone(3.0, 44_100, 0.5) {
            let value = (sample * 32_767.0) as i16;
            writer.write_sample(value).unwrap();
            writer.write_sample(value).unwrap();
        }
        writer.finalize().unwrap();

        let mut reader = MediaReader::open(&path).unwrap();
        assert_eq!(reader.duration_ms(), Some(3000));
        let mut out = Vec::new();
        while reader.read(&mut out).unwrap() {}
        assert_eq!(out.len(), 48_000);
        let peak = out[20_000..28_000]
            .iter()
            .fold(0.0_f32, |peak, sample| peak.max(sample.abs()));
        assert!((peak - 0.5).abs() < 0.05, "peak {peak}");
    }

    #[test]
    fn decodes_compressed_audio_and_the_audio_of_videos() {
        let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/media");
        // Three seconds of speech in each container and codec.
        for name in [
            "sample.mp3",
            "sample.m4a",
            "sample.opus",
            "sample.ogg",
            "sample.flac",
            "sample.webm",
            "sample.mkv",
            "sample.mp4",
        ] {
            let mut reader = MediaReader::open(&fixtures.join(name))
                .unwrap_or_else(|error| panic!("{name}: {error}"));
            if let Some(ms) = reader.duration_ms() {
                assert!(ms.abs_diff(3000) < 150, "{name}: {ms} ms");
            }
            let mut out = Vec::new();
            while reader
                .read(&mut out)
                .unwrap_or_else(|error| panic!("{name}: {error}"))
            {}
            assert!(
                out.len().abs_diff(48_000) < 3_200,
                "{name}: {} samples",
                out.len()
            );
            let peak = out
                .iter()
                .fold(0.0_f32, |peak, sample| peak.max(sample.abs()));
            assert!(peak > 0.05, "{name}: peak {peak}");
        }
    }

    /// Answers each upload with the next transcript, then reports what it received.
    fn mock_endpoint(
        answers: &'static [&'static str],
    ) -> (String, std::thread::JoinHandle<Vec<usize>>) {
        use std::io::{BufRead, BufReader, Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!(
            "http://localhost:{}/v1/audio/transcriptions",
            listener.local_addr().unwrap().port()
        );
        let server = std::thread::spawn(move || {
            let mut sizes = Vec::new();
            for answer in answers {
                let (socket, _) = listener.accept().unwrap();
                socket
                    .set_read_timeout(Some(Duration::from_secs(10)))
                    .unwrap();
                let mut request = BufReader::new(socket);
                let mut headers = String::new();
                while !headers.ends_with("\r\n\r\n") {
                    assert_ne!(request.read_line(&mut headers).unwrap(), 0);
                }
                let length: usize = headers
                    .lines()
                    .find_map(|line| {
                        let (name, value) = line.split_once(':')?;
                        name.eq_ignore_ascii_case("content-length")
                            .then(|| value.trim().parse().unwrap())
                    })
                    .unwrap();
                let mut body = vec![0; length];
                request.read_exact(&mut body).unwrap();
                sizes.push(length);
                let json = format!(r#"{{"text":"{answer}"}}"#);
                write!(
                    request.get_mut(),
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{json}",
                    json.len()
                )
                .unwrap();
            }
            sizes
        });
        (url, server)
    }

    #[test]
    fn long_files_are_sent_in_chunks_with_their_start_times() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("talk.wav");
        let spec = hound::WavSpec {
            channels: 1,
            sample_rate: 48_000,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        };
        // 100 seconds of tone with a pause at 60 seconds.
        let mut writer = hound::WavWriter::create(&path, spec).unwrap();
        for second in 0..100 {
            let amplitude = if second == 60 { 0.0 } else { 0.3 };
            for sample in tone(1.0, 48_000, amplitude) {
                writer.write_sample((sample * 32_767.0) as i16).unwrap();
            }
        }
        writer.finalize().unwrap();

        let (url, server) = mock_endpoint(&["First part.", "Second part."]);
        let job = FileJob {
            id: 7,
            path,
            source: Source::Custom {
                endpoint: crate::settings::CustomEndpoint::new(&url, "test-model", "").unwrap(),
                key: None,
            },
            dictionary: Vec::new(),
            languages: Vec::new(),
            cancel: Arc::new(AtomicBool::new(false)),
        };
        let mut client = TranscriptionClient::new()
            .unwrap()
            .with_request_timeout(CHUNK_TIMEOUT);
        let updates = std::cell::RefCell::new(Vec::new());
        let transcript = transcribe(&job, &mut client, &|update| {
            if let Update::Progress { done_ms, .. } = update {
                updates.borrow_mut().push(done_ms);
            }
        })
        .unwrap();
        assert_eq!(transcript.audio_ms, 100_000);
        assert_eq!(transcript.segments.len(), 2);
        assert_eq!(transcript.segments[0].start_ms, 0);
        assert_eq!(transcript.segments[0].text, "First part.");
        let cut = transcript.segments[1].start_ms;
        assert!((60_000..=61_000).contains(&cut), "{cut}");
        assert_eq!(transcript.segments[1].text, "Second part.");
        assert_eq!(updates.borrow().last(), Some(&100_000));
        let sizes = server.join().unwrap();
        // 16 kHz, 16-bit audio split in the pause, plus the form fields.
        let first = cut as usize * 32;
        assert!(sizes[0].abs_diff(first) < 2_000, "{sizes:?}");
        assert!(sizes[1].abs_diff(3_200_000 - first) < 2_000, "{sizes:?}");
    }

    #[test]
    fn a_cancelled_job_stops_before_reading() {
        let job = FileJob {
            id: 1,
            path: PathBuf::from("missing.mp3"),
            source: Source::Custom {
                endpoint: crate::settings::CustomEndpoint::new(
                    "http://localhost:9/v1/audio/transcriptions",
                    "m",
                    "",
                )
                .unwrap(),
                key: None,
            },
            dictionary: Vec::new(),
            languages: Vec::new(),
            cancel: Arc::new(AtomicBool::new(true)),
        };
        let mut client = TranscriptionClient::new().unwrap();
        assert_eq!(
            transcribe(&job, &mut client, &|_| {}).err(),
            Some(CANCELLED)
        );
    }

    #[test]
    fn rejects_files_that_are_not_media() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("notes.mp3");
        std::fs::write(&path, b"This is a text file, not audio.").unwrap();
        assert_eq!(MediaReader::open(&path).err(), Some(UNREADABLE));
    }

    #[test]
    fn transcription_wav_is_16khz_mono_pcm() {
        let bytes = wav(&[0.0, 1.0, -1.0, f32::NAN]).unwrap();
        let mut reader = hound::WavReader::new(Cursor::new(bytes)).unwrap();
        assert_eq!(reader.spec().sample_rate, RATE);
        assert_eq!(reader.spec().channels, 1);
        let samples: Vec<i16> = reader.samples().map(Result::unwrap).collect();
        assert_eq!(samples, [0, 32_767, -32_767, 0]);
    }
}
