use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{ErrorKind, FromSample, SampleFormat, SizedSample};
use rubato::audioadapter_buffers::direct::InterleavedSlice;
use rubato::{Fft, FixedSync, Resampler};
use serde::Serialize;
use std::io::{Cursor, Read, Seek};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

pub const MAX_RECORDING: Duration = Duration::from_secs(60);
const WAV_RATE: u32 = 16_000;
const NO_INPUT_TIMEOUT: Duration = Duration::from_secs(5);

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
    let default_channels = host
        .default_input_device()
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
        default_channels,
        outputs,
    })
}

fn find_device(id: &str) -> Option<cpal::Device> {
    let id: cpal::DeviceId = id.parse().ok()?;
    cpal::host_from_id(id.host()).ok()?.device_by_id(&id)
}

pub struct Clip {
    pub wav: Vec<u8>,
    pub audio_ms: u64,
}

pub struct Recording {
    stream: cpal::Stream,
    samples: Arc<Mutex<Vec<f32>>>,
    failure: Arc<OnceLock<ErrorKind>>,
    opened_at: Instant,
    rate: u32,
    channels: usize,
}

impl Recording {
    pub fn start(
        microphone: Option<&str>,
        channel: Option<u16>,
        level: &Arc<AtomicU32>,
    ) -> Result<Self, &'static str> {
        let device = if let Some(id) = microphone {
            find_device(id).ok_or(
                "The selected microphone is unavailable. Choose another in Settings → Sound.",
            )?
        } else {
            audio_host()
                .default_input_device()
                .ok_or("No default microphone is available. Choose an input in Settings → Sound.")?
        };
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
        let channels = if channel.is_some() {
            1
        } else {
            usize::from(config.channels)
        };
        let max_samples = (config.sample_rate as usize)
            .checked_mul(channels)
            .and_then(|size| size.checked_mul(MAX_RECORDING.as_secs() as usize))
            .filter(|&size| size > 0)
            .ok_or("The microphone reported an invalid sample rate or channel count.")?;
        let mut buffer = Vec::new();
        buffer
            .try_reserve_exact(max_samples)
            .map_err(|_| "Not enough memory for this microphone format.")?;
        let samples = Arc::new(Mutex::new(buffer));
        let failure = Arc::new(OnceLock::new());

        macro_rules! stream {
            ($sample:ty) => {
                build_stream::<$sample>(
                    &device,
                    config,
                    &samples,
                    &failure,
                    level,
                    max_samples,
                    channel,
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
            stream,
            samples,
            failure,
            opened_at: Instant::now(),
            rate: config.sample_rate,
            channels,
        })
    }

    pub fn failure(&self) -> Option<&'static str> {
        if let Some(&kind) = self.failure.get() {
            return Some(microphone_error(kind));
        }
        if self.opened_at.elapsed() >= NO_INPUT_TIMEOUT
            && self.samples.lock().is_ok_and(|samples| samples.is_empty())
        {
            return Some(
                "The microphone sent no audio. Check the input level and selected microphone in Settings → Sound.",
            );
        }
        None
    }

    /// Returns a function that encodes the audio recorded so far, for the live
    /// preview, on whichever thread calls it. Recording continues meanwhile.
    pub fn snapshot(&self) -> impl FnOnce() -> Option<Clip> + Send + 'static {
        let (samples, channels, rate) = (Arc::clone(&self.samples), self.channels, self.rate);
        move || {
            let samples = samples.lock().ok()?.clone();
            if samples.len() / channels < (rate / 2) as usize {
                return None;
            }
            let audio_ms = (samples.len() / channels) as u64 * 1000 / u64::from(rate);
            let wav = encode_wav(&samples, channels, rate).ok()?;
            Some(Clip { wav, audio_ms })
        }
    }

    pub fn finish(self) -> Result<Option<Clip>, &'static str> {
        drop(self.stream);
        if let Some(&kind) = self.failure.get() {
            return Err(microphone_error(kind));
        }
        let samples = std::mem::take(&mut *self.samples.lock().unwrap_or_else(|e| e.into_inner()));
        // A quick tap may deliver no audio or only a partial input buffer.
        if samples.len() / self.channels < (self.rate / 10) as usize {
            return Ok(None);
        }
        let wav = encode_wav(&samples, self.channels, self.rate)?;
        let audio_ms = (samples.len() / self.channels) as u64 * 1000 / u64::from(self.rate);
        Ok(Some(Clip { wav, audio_ms }))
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
    samples: &Arc<Mutex<Vec<f32>>>,
    failure: &Arc<OnceLock<ErrorKind>>,
    level: &Arc<AtomicU32>,
    max_samples: usize,
    channel: Option<usize>,
) -> Result<cpal::Stream, cpal::Error>
where
    T: SizedSample,
    f32: FromSample<T>,
{
    let samples = Arc::clone(samples);
    let failure = Arc::clone(failure);
    let level = Arc::clone(level);
    let channels = usize::from(config.channels);
    device.build_input_stream(
        config,
        move |data: &[T], _| {
            if let Ok(mut buffer) = samples.lock() {
                let remaining = max_samples - buffer.len();
                let start = buffer.len();
                if let Some(channel) = channel {
                    buffer.extend(
                        data.chunks_exact(channels)
                            .take(remaining)
                            .map(|frame| frame[channel].to_sample::<f32>()),
                    );
                } else {
                    buffer.extend(data.iter().take(remaining).map(|s| s.to_sample::<f32>()));
                }
                let peak = buffer[start..]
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

pub fn load_clip(path: &Path) -> Result<Clip, &'static str> {
    let error = "Couldn't read that WAV file. Choose a PCM or float WAV recording.";
    let file = std::fs::File::open(path).map_err(|_| error)?;
    let (samples, channels, rate) = read_wav(std::io::BufReader::new(file))?;
    let audio_ms = (samples.len() / channels) as u64 * 1000 / u64::from(rate);
    if audio_ms < 100 {
        return Err("Choose a WAV recording at least a tenth of a second long.");
    }
    Ok(Clip {
        wav: encode_wav(&samples, channels, rate)?,
        audio_ms,
    })
}

fn read_wav(reader: impl Read + Seek) -> Result<(Vec<f32>, usize, u32), &'static str> {
    let error = "Couldn't read that WAV file. Choose a PCM or float WAV recording.";
    let mut reader = hound::WavReader::new(reader).map_err(|_| error)?;
    let spec = reader.spec();
    if !(1..=32).contains(&spec.channels) || !(1000..=192_000).contains(&spec.sample_rate) {
        return Err("Choose a WAV file with a supported sample rate and channel count.");
    }
    if reader.duration() > spec.sample_rate * 600 || reader.len() > 32_000_000 {
        return Err("Choose a WAV file up to 10 minutes and 32 million audio samples.");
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
    .map_err(|_| error)?;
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
        let start = (elapsed_ms.min(600_000) as usize * output_rate / 1000).min(frames);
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

fn encode_wav(samples: &[f32], channels: usize, rate: u32) -> Result<Vec<u8>, &'static str> {
    let mono: Vec<f32> = samples
        .chunks_exact(channels)
        .map(|frame| {
            frame
                .iter()
                .map(|sample| if sample.is_finite() { *sample } else { 0.0 })
                .sum::<f32>()
                / channels as f32
        })
        .collect();
    let mono = if rate == WAV_RATE {
        mono
    } else {
        // The FFT resampler low-pass filters before downsampling and compensates for its delay.
        let error = "Couldn't resample microphone audio.";
        let mut resampler =
            Fft::<f32>::new(rate as usize, WAV_RATE as usize, 1024, 1, FixedSync::Input)
                .map_err(|_| error)?;
        let input = InterleavedSlice::new(&mono, 1, mono.len()).map_err(|_| error)?;
        resampler
            .process_all(&input, mono.len(), None)
            .map_err(|_| error)?
            .take_data()
    };

    let error = "Couldn't encode the recorded audio as WAV.";
    let mut bytes = Cursor::new(Vec::with_capacity(44 + mono.len() * 2));
    let spec = hound::WavSpec {
        channels: 1,
        sample_rate: WAV_RATE,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let mut writer = hound::WavWriter::new(&mut bytes, spec).map_err(|_| error)?;
    for sample in mono {
        let pcm = (sample.clamp(-1.0, 1.0) * 32_768.0).round() as i16;
        writer.write_sample(pcm).map_err(|_| error)?;
    }
    writer.finalize().map_err(|_| error)?;
    Ok(bytes.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;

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
