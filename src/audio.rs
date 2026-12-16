use crate::clip;
use crate::recovery::Spool;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{ErrorKind, FromSample, SampleFormat, SizedSample};
use rubato::audioadapter_buffers::direct::InterleavedSlice;
use rubato::{Fft, FixedSync, Resampler};
use serde::Serialize;
use std::io::{Read, Seek};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

pub const MAX_RECORDING: Duration = Duration::from_secs(30 * 60);
const WAV_RATE: u32 = clip::RATE;
const NO_INPUT_TIMEOUT: Duration = Duration::from_secs(5);
/// How long the microphone may send only silence before Hanasu warns about it.
pub const SILENCE_WARNING: Duration = Duration::from_secs(4);
pub const SILENT: &str = "The microphone recorded only silence. Check that it isn't muted and that the right one is selected in Settings → Sound.";
const RESAMPLE_ERROR: &str = "Couldn't resample microphone audio.";

#[cfg(windows)]
pub struct OutputMute {
    endpoint: Option<windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume>,
    uninitialize_com: bool,
    changed: bool,
}

#[cfg(windows)]
impl OutputMute {
    pub fn begin() -> Result<Self, &'static str> {
        use windows::Win32::Media::Audio::{
            IMMDeviceEnumerator, MMDeviceEnumerator, eMultimedia, eRender,
        };
        use windows::Win32::System::Com::{
            CLSCTX_ALL, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize,
        };

        let error = "Couldn't mute the default Windows audio output.";
        unsafe {
            let status = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            let uninitialize_com = status.is_ok();
            if !uninitialize_com && status.0 != windows_sys::Win32::Foundation::RPC_E_CHANGED_MODE {
                return Err(error);
            }
            let endpoint =
                CoCreateInstance::<_, IMMDeviceEnumerator>(&MMDeviceEnumerator, None, CLSCTX_ALL)
                    .and_then(|devices| devices.GetDefaultAudioEndpoint(eRender, eMultimedia))
                    .and_then(|device| device.Activate(CLSCTX_ALL, None));
            let Ok(endpoint) = endpoint else {
                if uninitialize_com {
                    CoUninitialize();
                }
                return Err(error);
            };
            let mut mute = Self {
                endpoint: Some(endpoint),
                uninitialize_com,
                changed: false,
            };
            let endpoint = mute.endpoint.as_ref().expect("endpoint just initialized");
            if !endpoint.GetMute().map_err(|_| error)?.as_bool() {
                endpoint
                    .SetMute(true, std::ptr::null())
                    .map_err(|_| error)?;
                mute.changed = true;
            }
            Ok(mute)
        }
    }
}

#[cfg(windows)]
impl Drop for OutputMute {
    fn drop(&mut self) {
        unsafe {
            if let Some(endpoint) = self.endpoint.take()
                && self.changed
            {
                let _ = endpoint.SetMute(false, std::ptr::null());
            }
            if self.uninitialize_com {
                windows::Win32::System::Com::CoUninitialize();
            }
        }
    }
}

/// Mutes the Mac's sound output, and turns it back on when dropped if it was on.
#[cfg(target_os = "macos")]
pub struct OutputMute(bool);

#[cfg(target_os = "macos")]
impl OutputMute {
    pub fn begin() -> Result<Self, &'static str> {
        let error = "Couldn't mute the sound on this Mac.";
        let muted = osascript("output muted of (get volume settings)").ok_or(error)?;
        if muted.trim() == "true" {
            return Ok(Self(false));
        }
        osascript("set volume output muted true").ok_or(error)?;
        Ok(Self(true))
    }
}

#[cfg(target_os = "macos")]
impl Drop for OutputMute {
    fn drop(&mut self) {
        if self.0 {
            let _ = osascript("set volume output muted false");
        }
    }
}

#[cfg(target_os = "macos")]
fn osascript(script: &str) -> Option<String> {
    let output = std::process::Command::new("/usr/bin/osascript")
        .args(["-e", script])
        .output()
        .ok()?;
    output
        .status
        .success()
        .then(|| String::from_utf8_lossy(&output.stdout).into_owned())
}

#[cfg(target_os = "linux")]
pub struct OutputMute(Option<String>);

#[cfg(target_os = "linux")]
impl OutputMute {
    pub fn begin() -> Result<Self, &'static str> {
        let error = "Couldn't mute desktop audio. Check that your PulseAudio or PipeWire audio service is running.";
        let output = pactl(&["get-default-sink"]).ok_or(error)?;
        let sink = output.trim();
        if sink.is_empty() || sink.starts_with('-') {
            return Err(error);
        }
        match pactl(&["get-sink-mute", sink]).as_deref().map(str::trim) {
            Some("Mute: yes") => Ok(Self(None)),
            Some("Mute: no") => {
                pactl(&["set-sink-mute", sink, "1"]).ok_or(error)?;
                Ok(Self(Some(sink.into())))
            }
            _ => Err(error),
        }
    }
}

#[cfg(target_os = "linux")]
impl Drop for OutputMute {
    fn drop(&mut self) {
        if let Some(sink) = &self.0 {
            let _ = pactl(&["set-sink-mute", sink, "0"]);
        }
    }
}

#[cfg(target_os = "linux")]
fn pactl(args: &[&str]) -> Option<String> {
    let output = std::process::Command::new("pactl")
        .args(args)
        .env("LC_ALL", "C")
        .output()
        .ok()?;
    output
        .status
        .success()
        .then(|| String::from_utf8_lossy(&output.stdout).into_owned())
}

#[derive(Serialize)]
pub struct Microphone {
    pub id: String,
    pub name: String,
    pub channels: u16,
}

#[derive(Serialize)]
pub struct OutputDevice {
    pub id: String,
    pub name: String,
}

#[derive(Serialize, Default)]
pub struct Devices {
    pub microphones: Vec<Microphone>,
    /// The microphone the system uses by default, when Hanasu can tell.
    pub default_microphone: Option<String>,
    pub default_channels: u16,
    pub outputs: Vec<OutputDevice>,
}

fn audio_host() -> cpal::Host {
    #[cfg(target_os = "linux")]
    if let Ok(host) = cpal::host_from_id(cpal::HostId::PulseAudio)
        && host.default_input_device().is_some()
    {
        return host;
    }
    cpal::default_host()
}

pub fn devices() -> Result<Devices, &'static str> {
    let host = audio_host();
    let microphones = host
        .input_devices()
        .map_err(|_| "Couldn't list microphones.")?
        .filter_map(|device| {
            Some(Microphone {
                id: device.id().ok()?.to_string(),
                name: device.description().ok()?.name().into(),
                channels: device
                    .default_input_config()
                    .map_or(0, |config| config.channels()),
            })
        })
        .collect();
    let default_input = host.default_input_device();
    let default_microphone = default_input
        .as_ref()
        .and_then(|device| device.id().ok())
        .map(|id| id.to_string());
    let default_channels = default_input
        .and_then(|device| device.default_input_config().ok())
        .map_or(0, |config| config.channels());
    let outputs = host
        .output_devices()
        .ok()
        .into_iter()
        .flatten()
        .filter_map(|device| {
            Some(OutputDevice {
                id: device.id().ok()?.to_string(),
                name: device.description().ok()?.name().into(),
            })
        })
        .collect();
    Ok(Devices {
        microphones,
        default_microphone,
        default_channels,
        outputs,
    })
}

fn find_device(id: &str) -> Option<cpal::Device> {
    let id: cpal::DeviceId = id.parse().ok()?;
    cpal::host_from_id(id.host()).ok()?.device_by_id(&id)
}

/// Recorded or imported audio as 16 kHz mono 16-bit samples.
pub struct Clip {
    pub pcm: Vec<i16>,
    pub audio_ms: u64,
}

impl Clip {
    pub fn new(pcm: Vec<i16>) -> Self {
        Self {
            audio_ms: clip::audio_ms(pcm.len()),
            pcm,
        }
    }
}

fn pcm_sample(sample: f32) -> i16 {
    let sample = if sample.is_finite() { sample } else { 0.0 };
    (sample.clamp(-1.0, 1.0) * 32_768.0).round() as i16
}

/// Turns mono audio at any rate into 16 kHz samples a piece at a time, so a long
/// recording never needs its full native-rate audio in memory.
struct Downsampler {
    resampler: Option<Fft<f32>>,
    rate: u32,
    /// Input that doesn't yet fill one resampler chunk.
    pending: Vec<f32>,
    output: Vec<f32>,
    /// Output frames still to drop for the resampler's delay.
    trim: usize,
    consumed: u64,
    produced: u64,
}

impl Downsampler {
    fn new(rate: u32) -> Result<Self, &'static str> {
        // The FFT resampler low-pass filters before downsampling.
        let resampler = if rate == WAV_RATE {
            None
        } else {
            Some(
                Fft::<f32>::new(rate as usize, WAV_RATE as usize, 1024, 1, FixedSync::Input)
                    .map_err(|_| RESAMPLE_ERROR)?,
            )
        };
        Ok(Self {
            trim: resampler
                .as_ref()
                .map_or(0, |resampler| resampler.output_delay()),
            output: vec![
                0.0;
                resampler
                    .as_ref()
                    .map_or(0, |resampler| resampler.output_frames_max())
            ],
            resampler,
            rate,
            pending: Vec::new(),
            consumed: 0,
            produced: 0,
        })
    }

    fn push(&mut self, input: &[f32], pcm: &mut Vec<i16>) -> Result<(), &'static str> {
        self.consumed += input.len() as u64;
        let Some(resampler) = &mut self.resampler else {
            pcm.extend(input.iter().map(|&sample| pcm_sample(sample)));
            self.produced += input.len() as u64;
            return Ok(());
        };
        self.pending.extend_from_slice(input);
        let mut offset = 0;
        loop {
            let needed = resampler.input_frames_next();
            if self.pending.len() - offset < needed {
                break;
            }
            let (used, made) = resample(
                resampler,
                &self.pending[offset..offset + needed],
                &mut self.output,
            )?;
            offset += used.max(1);
            keep(
                &self.output[..made],
                &mut self.trim,
                &mut self.produced,
                u64::MAX,
                pcm,
            );
        }
        self.pending.drain(..offset.min(self.pending.len()));
        Ok(())
    }

    /// Resamples what's left, so the output covers exactly the input's duration.
    fn finish(&mut self, pcm: &mut Vec<i16>) -> Result<(), &'static str> {
        let Some(resampler) = &mut self.resampler else {
            return Ok(());
        };
        let expected = (self.consumed * u64::from(WAV_RATE)).div_ceil(u64::from(self.rate));
        let mut input = std::mem::take(&mut self.pending);
        for _ in 0..64 {
            if self.produced >= expected {
                break;
            }
            input.resize(resampler.input_frames_next(), 0.0);
            let (_, made) = resample(resampler, &input, &mut self.output)?;
            input.fill(0.0);
            keep(
                &self.output[..made],
                &mut self.trim,
                &mut self.produced,
                expected,
                pcm,
            );
        }
        Ok(())
    }
}

fn resample(
    resampler: &mut Fft<f32>,
    input: &[f32],
    output: &mut [f32],
) -> Result<(usize, usize), &'static str> {
    let input = InterleavedSlice::new(input, 1, input.len()).map_err(|_| RESAMPLE_ERROR)?;
    let frames = output.len();
    let mut output = InterleavedSlice::new_mut(output, 1, frames).map_err(|_| RESAMPLE_ERROR)?;
    resampler
        .process_into_buffer(&input, &mut output, None)
        .map_err(|_| RESAMPLE_ERROR)
}

/// Appends resampled audio after dropping the resampler's delay, up to `limit` frames in all.
fn keep(chunk: &[f32], trim: &mut usize, produced: &mut u64, limit: u64, pcm: &mut Vec<i16>) {
    let skip = (*trim).min(chunk.len());
    *trim -= skip;
    let take = ((chunk.len() - skip) as u64).min(limit.saturating_sub(*produced)) as usize;
    pcm.extend(
        chunk[skip..skip + take]
            .iter()
            .map(|&sample| pcm_sample(sample)),
    );
    *produced += take as u64;
}

/// Audio from the microphone callback that the worker hasn't collected yet.
#[derive(Default)]
struct Capture {
    fresh: Vec<f32>,
    /// Mono frames captured so far.
    frames: usize,
}

pub struct Recording {
    stream: Option<cpal::Stream>,
    capture: Arc<Mutex<Capture>>,
    failure: Arc<OnceLock<ErrorKind>>,
    opened_at: Instant,
    downsampler: Downsampler,
    collected: Vec<f32>,
    pcm: Vec<i16>,
    loudest: u16,
    spool: Option<Spool>,
    fell_back: bool,
}

impl Recording {
    /// Opens the microphone. When the chosen microphone is missing, the system default
    /// is used instead and `fell_back` reports it.
    pub fn start(
        microphone: Option<&str>,
        channel: Option<u16>,
        level: &Arc<AtomicU32>,
        spool: Option<&Path>,
    ) -> Result<Self, &'static str> {
        let selected = microphone.and_then(find_device);
        let fell_back = microphone.is_some() && selected.is_none();
        let device = match selected {
            Some(device) => device,
            None => audio_host().default_input_device().ok_or(
                "No microphone is available. Connect one or choose an input in Settings → Sound.",
            )?,
        };
        // A channel chosen for the missing microphone means nothing on the default one.
        let channel = channel.filter(|_| !fell_back);
        let native = device
            .default_input_config()
            .map_err(|error| microphone_error(error.kind()))?;
        let config = native.config();
        let channel = channel.map(|number| usize::from(number.saturating_sub(1)));
        if channel.is_some_and(|index| index >= usize::from(config.channels)) {
            return Err(
                "That input channel isn't available on this microphone. Choose another in Settings.",
            );
        }
        let max_frames = (config.sample_rate as usize)
            .checked_mul(MAX_RECORDING.as_secs() as usize)
            .filter(|_| config.channels > 0)
            .filter(|&size| size > 0)
            .ok_or("The microphone reported an invalid sample rate or channel count.")?;
        let downsampler = Downsampler::new(config.sample_rate)?;
        let capture = Arc::new(Mutex::new(Capture::default()));
        let failure = Arc::new(OnceLock::new());

        macro_rules! stream {
            ($sample:ty) => {
                build_stream::<$sample>(
                    &device, config, &capture, &failure, level, max_frames, channel,
                )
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
            _ => return Err("This microphone's sample format isn't supported."),
        }
        .map_err(|error| microphone_error(error.kind()))?;
        stream
            .play()
            .map_err(|error| microphone_error(error.kind()))?;

        Ok(Self {
            stream: Some(stream),
            capture,
            failure,
            opened_at: Instant::now(),
            downsampler,
            collected: Vec::new(),
            pcm: Vec::new(),
            loudest: 0,
            spool: spool.map(Spool::create),
            fell_back,
        })
    }

    pub fn fell_back(&self) -> bool {
        self.fell_back
    }

    /// Moves audio from the microphone callback into the 16 kHz recording and its file.
    pub fn collect(&mut self) -> Result<(), &'static str> {
        if let Ok(mut capture) = self.capture.lock() {
            std::mem::swap(&mut capture.fresh, &mut self.collected);
        }
        let start = self.pcm.len();
        let result = self.downsampler.push(&self.collected, &mut self.pcm);
        self.collected.clear();
        self.store(start);
        result
    }

    fn store(&mut self, start: usize) {
        let added = &self.pcm[start..];
        self.loudest = added
            .iter()
            .map(|sample| sample.unsigned_abs())
            .fold(self.loudest, u16::max);
        if let Some(spool) = &mut self.spool {
            spool.append(added);
        }
    }

    /// Whether the microphone has been open this long and sent nothing but silence.
    pub fn silent_for(&self, time: Duration) -> bool {
        self.opened_at.elapsed() >= time && self.loudest <= clip::SILENT_PEAK
    }

    pub fn failure(&self) -> Option<&'static str> {
        if let Some(&kind) = self.failure.get() {
            return Some(microphone_error(kind));
        }
        if self.opened_at.elapsed() >= NO_INPUT_TIMEOUT
            && self.capture.lock().is_ok_and(|capture| capture.frames == 0)
        {
            return Some(
                "The microphone sent no audio. Check the input level and selected microphone in Settings → Sound.",
            );
        }
        None
    }

    pub fn finish(mut self) -> Result<Option<Clip>, &'static str> {
        drop(self.stream.take());
        if let Some(&kind) = self.failure.get() {
            return Err(microphone_error(kind));
        }
        self.collect()?;
        let start = self.pcm.len();
        self.downsampler.finish(&mut self.pcm)?;
        self.store(start);
        // A quick tap may deliver no audio or only a partial input buffer.
        if self.pcm.len() < (WAV_RATE / 10) as usize {
            return Ok(None);
        }
        Ok(Some(Clip::new(std::mem::take(&mut self.pcm))))
    }
}

/// Scales microphone peaks to the speaker, so quiet and loud voices both fill the meter.
pub struct Loudness {
    /// The loudest recent peak, in decibels.
    reference: f32,
}

impl Loudness {
    /// Quieter than this counts as room noise, and never sets the scale.
    const QUIET: f32 = -30.0;

    pub fn new() -> Self {
        Self {
            reference: Self::QUIET,
        }
    }

    /// Turns the newest peak, in thousandths, into a height from 0 to 1.
    pub fn next(&mut self, peak: u32) -> f32 {
        let decibels = 20.0 * (peak.clamp(1, 1000) as f32 / 1000.0).log10();
        self.reference = (self.reference - 0.05).max(decibels).max(Self::QUIET);
        ((decibels - self.reference + 24.0) / 24.0)
            .max(0.0)
            .powf(1.6)
    }
}

#[allow(clippy::too_many_arguments)]
fn build_stream<T>(
    device: &cpal::Device,
    config: cpal::StreamConfig,
    capture: &Arc<Mutex<Capture>>,
    failure: &Arc<OnceLock<ErrorKind>>,
    level: &Arc<AtomicU32>,
    max_frames: usize,
    channel: Option<usize>,
) -> Result<cpal::Stream, cpal::Error>
where
    T: SizedSample,
    f32: FromSample<T>,
{
    let capture = Arc::clone(capture);
    let failure = Arc::clone(failure);
    let level = Arc::clone(level);
    let channels = usize::from(config.channels);
    device.build_input_stream(
        config,
        move |data: &[T], _| {
            if let Ok(mut capture) = capture.lock() {
                let remaining = max_frames.saturating_sub(capture.frames);
                let start = capture.fresh.len();
                let frames = data.chunks_exact(channels).take(remaining);
                if let Some(channel) = channel {
                    capture
                        .fresh
                        .extend(frames.map(|frame| frame[channel].to_sample::<f32>()));
                } else {
                    capture.fresh.extend(frames.map(|frame| {
                        frame
                            .iter()
                            .map(|sample| sample.to_sample::<f32>())
                            .sum::<f32>()
                            / channels as f32
                    }));
                }
                let added = capture.fresh.len() - start;
                capture.frames += added;
                let peak = capture.fresh[start..]
                    .iter()
                    .fold(0.0_f32, |peak, sample| peak.max(sample.abs()));
                level.store((peak.clamp(0.0, 1.0) * 1000.0) as u32, Ordering::Relaxed);
            }
        },
        move |error| note_capture_notification(&failure, error.kind()),
        None,
    )
}

fn note_capture_notification(failure: &OnceLock<ErrorKind>, kind: ErrorKind) {
    // WASAPI reports a recoverable buffer discontinuity as Xrun and still delivers audio.
    if !matches!(
        kind,
        ErrorKind::Xrun | ErrorKind::RealtimeDenied | ErrorKind::DeviceChanged
    ) {
        let _ = failure.set(kind);
    }
}

fn microphone_error(kind: ErrorKind) -> &'static str {
    match kind {
        ErrorKind::DeviceNotAvailable => {
            "The microphone is no longer available. Reconnect it or choose another in Settings → Sound."
        }
        ErrorKind::PermissionDenied => {
            "Microphone access is blocked. Allow desktop apps to use the microphone in your system settings."
        }
        ErrorKind::DeviceBusy => {
            "The microphone is busy. Close the other app using it or choose another input in Settings → Sound."
        }
        ErrorKind::StreamInvalidated => {
            "The microphone connection changed. Try again or choose an input in Settings → Sound."
        }
        ErrorKind::UnsupportedConfig => {
            "This microphone's audio format isn't supported. Change its format in system sound settings or choose another input."
        }
        ErrorKind::HostUnavailable => {
            "The system audio service isn't available. Check your system sound settings."
        }
        _ => "Couldn't record from the microphone. Check your input in Settings → Sound.",
    }
}

const WAV_ERROR: &str = "Couldn't read that WAV file. Choose a PCM or float WAV recording.";
const WAV_TOO_LONG: &str = "Choose a WAV recording up to 30 minutes long.";

/// Reads a WAV file of any supported format straight into 16 kHz mono, a block at a time.
pub fn load_clip(path: &Path) -> Result<Clip, &'static str> {
    let file = std::fs::File::open(path).map_err(|_| WAV_ERROR)?;
    let mut reader = hound::WavReader::new(std::io::BufReader::new(file)).map_err(|_| WAV_ERROR)?;
    let spec = check_wav(&reader)?;
    let channels = usize::from(spec.channels);
    let mut downsampler = Downsampler::new(spec.sample_rate)?;
    let mut pcm = Vec::new();
    match spec.sample_format {
        hound::SampleFormat::Float => downmix(
            reader.samples::<f32>(),
            channels,
            &mut downsampler,
            &mut pcm,
        )?,
        hound::SampleFormat::Int => {
            let scale = 2.0_f32.powi(i32::from(spec.bits_per_sample) - 1);
            downmix(
                reader
                    .samples::<i32>()
                    .map(|sample| sample.map(|value| value as f32 / scale)),
                channels,
                &mut downsampler,
                &mut pcm,
            )?
        }
    }
    let clip = Clip::new(pcm);
    if clip.audio_ms < 100 {
        return Err("Choose a WAV recording at least a tenth of a second long.");
    }
    Ok(clip)
}

fn check_wav<R: Read>(reader: &hound::WavReader<R>) -> Result<hound::WavSpec, &'static str> {
    let spec = reader.spec();
    if !(1..=32).contains(&spec.channels) || !(1000..=192_000).contains(&spec.sample_rate) {
        return Err("Choose a WAV file with a supported sample rate and channel count.");
    }
    if u64::from(reader.duration())
        > u64::from(spec.sample_rate) * MAX_RECORDING.as_secs() + u64::from(spec.sample_rate)
    {
        return Err(WAV_TOO_LONG);
    }
    Ok(spec)
}

fn downmix(
    samples: impl Iterator<Item = Result<f32, hound::Error>>,
    channels: usize,
    downsampler: &mut Downsampler,
    pcm: &mut Vec<i16>,
) -> Result<(), &'static str> {
    const BLOCK: usize = 8192;
    let mut frame = Vec::with_capacity(channels);
    let mut mono = Vec::with_capacity(BLOCK);
    for sample in samples {
        let sample = sample.map_err(|_| WAV_ERROR)?;
        frame.push(if sample.is_finite() { sample } else { 0.0 });
        if frame.len() == channels {
            mono.push(frame.iter().sum::<f32>() / channels as f32);
            frame.clear();
            if mono.len() == BLOCK {
                downsampler.push(&mono, pcm)?;
                mono.clear();
            }
        }
    }
    downsampler.push(&mono, pcm)?;
    downsampler.finish(pcm)
}

/// Reads a whole WAV file, for playing back a saved recording.
fn read_wav(reader: impl Read + Seek) -> Result<(Vec<f32>, usize, u32), &'static str> {
    let mut reader = hound::WavReader::new(reader).map_err(|_| WAV_ERROR)?;
    let spec = check_wav(&reader)?;
    if reader.len() > 64_000_000 {
        return Err(WAV_TOO_LONG);
    }
    let samples = match spec.sample_format {
        hound::SampleFormat::Float => reader.samples::<f32>().collect::<Result<Vec<_>, _>>(),
        hound::SampleFormat::Int => {
            let scale = 2.0_f32.powi(i32::from(spec.bits_per_sample) - 1);
            reader
                .samples::<i32>()
                .map(|sample| sample.map(|value| value as f32 / scale))
                .collect()
        }
    }
    .map_err(|_| WAV_ERROR)?;
    Ok((samples, spec.channels.into(), spec.sample_rate))
}

pub struct Playback {
    _stream: cpal::Stream,
    cursor: Arc<AtomicUsize>,
    failed: Arc<AtomicBool>,
    frames: usize,
    rate: usize,
}

impl Playback {
    pub fn recording(
        path: &Path,
        device: Option<&str>,
        elapsed_ms: u64,
    ) -> Result<Self, &'static str> {
        let file =
            std::fs::File::open(path).map_err(|_| "This recording isn't available on disk.")?;
        let (samples, channels, rate) = read_wav(std::io::BufReader::new(file))?;
        if channels != 1 {
            return Err("This is not a saved Hanasu recording.");
        }
        Self::start(samples, rate, device, elapsed_ms)
    }

    pub fn cue(device: Option<&str>, volume: u8, started: bool) -> Result<Self, &'static str> {
        let length = WAV_RATE as usize * 85 / 1000;
        let pitch = if started { 660.0 } else { 490.0 };
        let samples = (0..length)
            .map(|index| {
                let time = index as f32 / WAV_RATE as f32;
                let envelope = (std::f32::consts::PI * index as f32 / length as f32).sin();
                (std::f32::consts::TAU * pitch * time).sin() * envelope * f32::from(volume) * 0.0025
            })
            .collect();
        Self::start(samples, WAV_RATE, device, 0)
    }

    fn start(
        samples: Vec<f32>,
        rate: u32,
        output: Option<&str>,
        elapsed_ms: u64,
    ) -> Result<Self, &'static str> {
        let device = if let Some(id) = output {
            find_device(id)
        } else {
            audio_host().default_output_device()
        }
        .ok_or("The selected audio output is unavailable.")?;
        let error = "Couldn't play audio on the selected output device.";
        let native = device.default_output_config().map_err(|_| error)?;
        let config = native.config();
        let output_rate = config.sample_rate as usize;
        if config.channels == 0 || output_rate == 0 {
            return Err(error);
        }
        let frames = samples.len().checked_mul(output_rate).ok_or(error)? / rate as usize;
        let start = (elapsed_ms.min(MAX_RECORDING.as_millis() as u64) as usize * output_rate
            / 1000)
            .min(frames);
        let cursor = Arc::new(AtomicUsize::new(start));
        let failed = Arc::new(AtomicBool::new(false));
        macro_rules! stream {
            ($sample:ty) => {{
                let cursor = Arc::clone(&cursor);
                let failed = Arc::clone(&failed);
                let channels = usize::from(config.channels);
                let ratio = f64::from(rate) / output_rate as f64;
                device.build_output_stream(
                    config,
                    move |output: &mut [$sample], _| {
                        let mut index = cursor.load(Ordering::Relaxed);
                        for frame in output.chunks_mut(channels) {
                            let source = index as f64 * ratio;
                            let base = source as usize;
                            let first = samples.get(base).copied().unwrap_or_default();
                            let second = samples.get(base + 1).copied().unwrap_or_default();
                            let sample = if index < frames {
                                first + (second - first) * source.fract() as f32
                            } else {
                                0.0
                            };
                            frame.fill(cpal::Sample::from_sample(sample.clamp(-1.0, 1.0)));
                            index = (index + 1).min(frames);
                        }
                        cursor.store(index, Ordering::Relaxed);
                    },
                    move |_| failed.store(true, Ordering::Relaxed),
                    None,
                )
            }};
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
            _ => return Err(error),
        }
        .map_err(|_| error)?;
        stream.play().map_err(|_| error)?;
        Ok(Self {
            _stream: stream,
            cursor,
            failed,
            frames,
            rate: output_rate,
        })
    }

    pub fn progress(&self) -> (u64, bool) {
        let frame = self.cursor.load(Ordering::Relaxed);
        (
            frame as u64 * 1000 / self.rate as u64,
            frame < self.frames && !self.failed.load(Ordering::Relaxed),
        )
    }
}

#[cfg(test)]
fn encode_wav(samples: &[f32], channels: usize, rate: u32) -> Result<Vec<u8>, &'static str> {
    let mut downsampler = Downsampler::new(rate)?;
    let mut pcm = Vec::new();
    downmix(
        samples.iter().map(|&sample| Ok(sample)),
        channels,
        &mut downsampler,
        &mut pcm,
    )?;
    clip::wav(&pcm)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn microphone_audio_resampled_in_small_pieces_keeps_its_length_and_shape() {
        for rate in [16_000, 44_100, 48_000] {
            let frames = rate as usize * 37 / 10;
            let tone: Vec<f32> = (0..frames)
                .map(|index| {
                    (std::f32::consts::TAU * 300.0 * index as f32 / rate as f32).sin() * 0.5
                })
                .collect();
            let mut downsampler = Downsampler::new(rate).unwrap();
            let mut pcm = Vec::new();
            for piece in tone.chunks(rate as usize / 100 + 7) {
                downsampler.push(piece, &mut pcm).unwrap();
            }
            downsampler.finish(&mut pcm).unwrap();
            assert_eq!(pcm.len(), 59_200, "rate {rate}");
            for index in [16_000, 30_001, 50_000] {
                let expected =
                    (std::f32::consts::TAU * 300.0 * index as f32 / 16_000.0).sin() * 0.5;
                let actual = f32::from(pcm[index]) / 32_768.0;
                assert!(
                    (actual - expected).abs() < 0.02,
                    "rate {rate} at {index}: {actual} vs {expected}"
                );
            }
        }
    }

    #[test]
    fn loudness_is_flat_in_silence_and_adapts_to_the_voice() {
        let mut loudness = Loudness::new();
        assert_eq!(loudness.next(0), 0.0);
        assert!(loudness.next(4) < 0.2);
        assert!(loudness.next(40) > 0.9);
        assert_eq!(loudness.next(1000), 1.0);
        assert!(loudness.next(250) < 0.5);
    }

    #[test]
    fn capture_survives_buffer_glitches_and_reports_the_first_fatal_error() {
        let failure = OnceLock::new();
        for kind in [
            ErrorKind::Xrun,
            ErrorKind::RealtimeDenied,
            ErrorKind::DeviceChanged,
        ] {
            note_capture_notification(&failure, kind);
        }
        assert_eq!(failure.get(), None);
        note_capture_notification(&failure, ErrorKind::StreamInvalidated);
        note_capture_notification(&failure, ErrorKind::DeviceNotAvailable);
        assert_eq!(failure.get(), Some(&ErrorKind::StreamInvalidated));
    }

    #[test]
    fn transcription_wav_is_mono_16khz_signed_pcm() {
        let wav = encode_wav(&[1.0, -1.0, 0.25, 0.75, -1.0, -1.0], 2, 16_000).unwrap();
        let mut decoded = hound::WavReader::new(Cursor::new(wav)).unwrap();
        assert_eq!(decoded.spec().channels, 1);
        assert_eq!(decoded.spec().sample_rate, 16_000);
        assert_eq!(decoded.spec().bits_per_sample, 16);
        assert_eq!(decoded.spec().sample_format, hound::SampleFormat::Int);
        assert_eq!(
            decoded
                .samples::<i16>()
                .map(Result::unwrap)
                .collect::<Vec<_>>(),
            [0, 16_384, -32_768]
        );
    }

    #[test]
    fn common_native_rates_preserve_duration_and_downmix() {
        for rate in [8_000, 44_100, 48_000, 96_000] {
            let stereo = [0.75, -0.25].repeat(rate as usize / 5);
            let wav = encode_wav(&stereo, 2, rate).unwrap();
            let mut decoded = hound::WavReader::new(Cursor::new(wav)).unwrap();
            assert_eq!(decoded.duration(), 3200);
            let mid = decoded.samples::<i16>().nth(1600).unwrap().unwrap();
            assert!((mid - 8192).abs() <= 4, "rate {rate}: {mid}");
        }
    }
}
