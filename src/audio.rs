use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, SampleFormat, SizedSample};
use rubato::audioadapter_buffers::direct::InterleavedSlice;
use rubato::{Fft, FixedSync, Resampler};
use serde::Serialize;
use std::io::Cursor;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

pub const MAX_RECORDING: Duration = Duration::from_secs(60);
const WAV_RATE: u32 = 16_000;

#[derive(Serialize)]
pub struct Microphone {
    pub id: String,
    pub name: String,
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

pub fn microphones() -> Result<Vec<Microphone>, &'static str> {
    let devices = audio_host()
        .input_devices()
        .map_err(|_| "Couldn't list microphones.")?;
    Ok(devices
        .filter_map(|device| {
            Some(Microphone {
                id: device.id().ok()?.to_string(),
                name: device.description().ok()?.name().into(),
            })
        })
        .collect())
}

pub struct Clip {
    pub wav: Vec<u8>,
    pub audio_ms: u64,
}

pub struct Recording {
    stream: cpal::Stream,
    samples: Arc<Mutex<Vec<f32>>>,
    failed: Arc<AtomicBool>,
    rate: u32,
    channels: usize,
}

impl Recording {
    pub fn start(microphone: Option<&str>, level: &Arc<AtomicU32>) -> Result<Self, &'static str> {
        let device = if let Some(id) = microphone {
            let id: cpal::DeviceId = id.parse().map_err(|_| "Choose a microphone in Settings.")?;
            cpal::host_from_id(id.host())
                .ok()
                .and_then(|host| host.device_by_id(&id))
                .ok_or("The selected microphone is unavailable. Choose another in Settings.")?
        } else {
            audio_host()
                .default_input_device()
                .ok_or("No default microphone is available.")?
        };
        let native = device
            .default_input_config()
            .map_err(|_| "Can't open the microphone. Check your system sound settings.")?;
        let config = native.config();
        let channels = usize::from(config.channels);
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
        let failed = Arc::new(AtomicBool::new(false));

        macro_rules! stream {
            ($sample:ty) => {
                build_stream::<$sample>(&device, config, &samples, &failed, level, max_samples)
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
        .map_err(|_| "Couldn't open the microphone. Check your system microphone permissions.")?;
        stream
            .play()
            .map_err(|_| "Couldn't start recording from the microphone.")?;

        Ok(Self {
            stream,
            samples,
            failed,
            rate: config.sample_rate,
            channels,
        })
    }

    pub fn failed(&self) -> bool {
        self.failed.load(Ordering::Relaxed)
    }

    pub fn finish(self) -> Result<Option<Clip>, &'static str> {
        drop(self.stream);
        if self.failed.load(Ordering::Relaxed) {
            return Err("The microphone stopped working. Try recording again.");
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

fn build_stream<T>(
    device: &cpal::Device,
    config: cpal::StreamConfig,
    samples: &Arc<Mutex<Vec<f32>>>,
    failed: &Arc<AtomicBool>,
    level: &Arc<AtomicU32>,
    max_samples: usize,
) -> Result<cpal::Stream, cpal::Error>
where
    T: SizedSample,
    f32: FromSample<T>,
{
    let samples = Arc::clone(samples);
    let failed = Arc::clone(failed);
    let level = Arc::clone(level);
    device.build_input_stream(
        config,
        move |data: &[T], _| {
            if let Ok(mut buffer) = samples.lock() {
                let remaining = max_samples - buffer.len();
                let start = buffer.len();
                buffer.extend(data.iter().take(remaining).map(|s| s.to_sample::<f32>()));
                let peak = buffer[start..]
                    .iter()
                    .fold(0.0_f32, |peak, sample| peak.max(sample.abs()));
                level.store((peak.clamp(0.0, 1.0) * 1000.0) as u32, Ordering::Relaxed);
            }
        },
        move |_| failed.store(true, Ordering::Relaxed),
        None,
    )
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
