//! tinyasr models: about 35 MB for one language or a few related ones, run by
//! the tinyasr library in `vendor/tinyasr`. `local.rs` downloads and picks them.

use crate::local::{CatalogModel, Engine};
use flate2::read::GzDecoder;
use std::fs::File;
use std::io::{BufReader, Read};
use std::path::Path;
use std::sync::OnceLock;
use tinyasr::lid;

const REPOSITORY: &str = "TelegramMessenger/TinyASR";
const REVISION: &str = "0b8ad96c026b90e3d47e20fa2b3d7b0c87a68239";
const SAMPLE_RATE: usize = 16_000;
/// More threads than this barely make a transcript faster.
const MAX_THREADS: usize = 4;
/// Below this, the detected language is a guess, so the model's main language is used.
const SURE: f32 = 0.5;
/// Silence put before the audio, in samples. Without it, speech that starts right away
/// can go unnoticed.
const LEAD: usize = 8_000;
/// The least audio worth reading, in samples.
const SHORTEST: usize = 3_200;
/// How much louder quiet speech may be made.
const MAX_GAIN: f32 = 30.0;
const LOAD_ERROR: &str =
    "Couldn't load the on-device model. Delete it in Setup and download it again.";

/// Files every tinyasr model needs: one finds speech, one tells languages apart.
pub fn shared() -> &'static [CatalogModel; 2] {
    static SHARED: OnceLock<[CatalogModel; 2]> = OnceLock::new();
    SHARED.get_or_init(|| {
        let file = |id: &str, filename: &str, license: &str, size, sha256: &str| CatalogModel {
            id: id.into(),
            name: id.into(),
            description: String::new(),
            repository: REPOSITORY.into(),
            revision: REVISION.into(),
            license: license.into(),
            parameters: String::new(),
            languages: Vec::new(),
            recommended: false,
            filename: filename.into(),
            size,
            sha256: sha256.into(),
            engine: Engine::Tinyasr,
        };
        [
            file(
                "silero-vad",
                "models/silero_vad.onnx.gz",
                "mit",
                1_936_861,
                "4f4fd094f7d05a852d037c5c190c91fd2c0b87047f4f788da63ad7322e7fbc13",
            ),
            file(
                "tinylid",
                "models/tinylid.bin.gz",
                "apache-2.0",
                3_877_996,
                "40237963d6012b31ac8a62a3efe887f0a1a1a07ed6dd99bf0b3e48b739029876",
            ),
        ]
    })
}

pub struct Recognizer {
    models: tinyasr::Models,
    /// Tells the model's languages apart. A model with one language doesn't need it.
    detector: Option<lid::Model>,
}

impl Recognizer {
    pub fn load(model: &Path, vad: &Path, detector: &Path) -> Result<Self, &'static str> {
        let vad = unzip(vad)?;
        let threads = std::thread::available_parallelism()
            .map_or(1, |threads| threads.get())
            .min(MAX_THREADS);
        let mut models = tinyasr::Models::load(tinyasr::Files {
            asr: &unzip(model)?,
            vad: &vad,
        })
        .map_err(|_| LOAD_ERROR)?;
        models.set_threads(threads);
        let detector = if models.langs().len() > 1 {
            let mut detector = lid::Model::from_bytes(&unzip(detector)?).map_err(|_| LOAD_ERROR)?;
            detector.set_vad(&vad).map_err(|_| LOAD_ERROR)?;
            detector.set_threads(threads);
            Some(detector)
        } else {
            None
        };
        Ok(Self { models, detector })
    }

    /// The text in 16 kHz mono audio, or None once `cancelled` says to stop.
    ///
    /// tinyasr skips speech that is much softer than what came before it, so whatever is
    /// left after the last words is read again on its own, until nothing more is heard.
    pub fn transcribe(
        &self,
        pcm: &[f32],
        vocabulary: &[String],
        languages: &[String],
        cancelled: &dyn Fn() -> bool,
    ) -> Result<Option<String>, &'static str> {
        let language = self.language(pcm, languages);
        let phrases = vocabulary.iter().map(String::as_str).collect::<Vec<_>>();
        let mut text = String::new();
        let mut rest = pcm;
        let mut most = MAX_GAIN;
        while rest.len() >= SHORTEST {
            let gain = gain(rest, most);
            let mut pieces =
                tinyasr::Transcription::new(&self.models, &language, tinyasr::DEFAULT_BEAM)
                    .map_err(|_| "The on-device model couldn't transcribe this recording.")?;
            pieces.set_context_phrases(&phrases, tinyasr::DEFAULT_CONTEXT_SCORE);
            pieces.push(&[0.0; LEAD]);
            for chunk in rest.chunks(SAMPLE_RATE) {
                pieces.push(&louder(chunk, gain));
            }
            pieces.finish();
            let mut heard = 0;
            while let Some(words) = pieces.next() {
                heard = (pieces.position() * SAMPLE_RATE as f32) as usize;
                for word in words {
                    if !word.join && !text.is_empty() {
                        text.push(' ');
                    }
                    text.push_str(&word.text);
                }
                if cancelled() {
                    return Ok(None);
                }
            }
            if heard <= LEAD {
                break;
            }
            rest = &rest[(heard - LEAD).min(rest.len())..];
            // Background noise shouldn't be made as loud as speech.
            most = (gain * 8.0).min(MAX_GAIN);
        }
        Ok(Some(text))
    }

    /// The one language to transcribe in: the only one that `chosen` and the model
    /// share, or the one heard among them.
    fn language(&self, pcm: &[f32], chosen: &[String]) -> String {
        let candidates = candidates(&self.models.langs(), chosen);
        let start = &pcm[..pcm.len().min(60 * SAMPLE_RATE)];
        let heard = self
            .detector
            .as_ref()
            .filter(|_| candidates.len() > 1)
            .and_then(|detector| {
                detector.detect(&louder(start, gain(start, MAX_GAIN)), &candidates)
            })
            .filter(|(_, sure)| *sure >= SURE)
            .map(|(language, _)| language);
        heard.unwrap_or_else(|| candidates.first().copied().unwrap_or_default().to_owned())
    }
}

/// The model's languages that `chosen` names, or all of them when it names none.
/// The model may add a script or variant to the code, such as `uz-Latn`.
fn candidates<'a>(model: &[&'a str], chosen: &[String]) -> Vec<&'a str> {
    let base = |code: &str| {
        code.split(['-', '_'])
            .next()
            .unwrap_or_default()
            .to_lowercase()
    };
    let shared = model
        .iter()
        .copied()
        .filter(|code| chosen.iter().any(|chosen| base(chosen) == base(code)))
        .collect::<Vec<_>>();
    if shared.is_empty() {
        model.to_vec()
    } else {
        shared
    }
}

/// How much louder to make the audio, up to `most` times, so that a quiet microphone
/// reaches the level the models expect.
fn gain(pcm: &[f32], most: f32) -> f32 {
    let mut levels = pcm
        .chunks(SAMPLE_RATE / 50)
        .map(|frame| (frame.iter().map(|s| s * s).sum::<f32>() / frame.len() as f32).sqrt())
        .collect::<Vec<_>>();
    levels.sort_by(f32::total_cmp);
    let speech = levels.get(levels.len() * 9 / 10).copied().unwrap_or(0.0);
    let peak = pcm.iter().fold(0.0_f32, |peak, s| peak.max(s.abs()));
    (0.1 / speech.max(1e-6))
        .min(0.95 / peak.max(1e-6))
        .clamp(1.0, most)
}

fn louder(pcm: &[f32], gain: f32) -> Vec<f32> {
    pcm.iter().map(|sample| sample * gain).collect()
}

fn unzip(path: &Path) -> Result<Vec<u8>, &'static str> {
    let file = File::open(path).map_err(|_| LOAD_ERROR)?;
    let mut bytes = Vec::new();
    GzDecoder::new(BufReader::new(file))
        .read_to_end(&mut bytes)
        .map_err(|_| LOAD_ERROR)?;
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_quiet_audio_is_made_louder() {
        let tone = |level: f32| {
            (0..SAMPLE_RATE)
                .map(|i| level * (i as f32 * 0.2).sin())
                .collect::<Vec<_>>()
        };
        assert_eq!(gain(&tone(0.5), MAX_GAIN), 1.0);
        let quiet = tone(0.01);
        let raised = gain(&quiet, MAX_GAIN);
        assert!((10.0..20.0).contains(&raised), "{raised}");
        assert_eq!(gain(&quiet, 4.0), 4.0);
        assert_eq!(gain(&[0.0; 400], MAX_GAIN), MAX_GAIN);
        // One loud click must not be pushed past full scale.
        let mut click = quiet.clone();
        click[0] = 0.9;
        assert!(gain(&click, MAX_GAIN) * 0.9 <= 0.96);
        assert_eq!(gain(&[], MAX_GAIN), MAX_GAIN);
    }

    #[test]
    fn chosen_languages_narrow_down_the_model() {
        let chosen = |codes: &[&str]| {
            codes
                .iter()
                .map(|code| (*code).to_owned())
                .collect::<Vec<_>>()
        };
        let model = ["en", "ru", "uk"];
        assert_eq!(candidates(&model, &chosen(&["ru"])), ["ru"]);
        assert_eq!(
            candidates(&model, &chosen(&["uk", "en", "fr"])),
            ["en", "uk"]
        );
        assert_eq!(candidates(&model, &[]), model);
        assert_eq!(candidates(&model, &chosen(&["ja"])), model);
        assert_eq!(
            candidates(&["uz-Latn", "uz-Cyrl", "en"], &chosen(&["uz"])),
            ["uz-Latn", "uz-Cyrl"]
        );
    }
}
